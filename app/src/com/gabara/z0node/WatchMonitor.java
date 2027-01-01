package com.gabara.z0node;

import android.content.Context;
import android.os.SystemClock;

import java.io.ByteArrayOutputStream;
import java.io.File;
import java.io.FileInputStream;
import java.io.FileOutputStream;
import java.nio.charset.StandardCharsets;
import java.util.Arrays;
import java.util.Map;

/**
 * v3.2.0 Phase 1: Android owner of the isolated read-only live-balance scanner.
 *
 * Owned by {@link NodeService}. It runs the pure {@link WatchScanner} state machine on one
 * background worker thread and wires it to the real pieces:
 *
 * <ul>
 *   <li>z0d local RPC on 127.0.0.1:9930 ({@code data/rpc-token}): getinfo, getheaders;</li>
 *   <li>an isolated watch-only {@code z0-wallet-rpc} child on 127.0.0.1:9941 opened on
 *       {@code data/watch/z0-wallet.json} with {@code --sync-every 0}, the bearer token in
 *       {@code run/watch-rpc-token}, the node token file {@code data/rpc-token} and a 0600
 *       passphrase file written from {@link ViewVault#open} and deleted as soon as the port
 *       accepts. No prover/auto flags; the child environment never carries the hot wallet
 *       passphrase or prover variables (the create-watch wallet is watch-only: the rpc runs
 *       with keys=None and a prover is never configured); logs go to logs/watch-rpc.log;</li>
 *   <li>atomic 0600 writes of {@code run/watch.snapshot.json} and {@code run/watch.scan.json};</li>
 *   <li>opt-out / identity-mismatch cleanup: stop the child, {@link ViewVault#wipe}, delete
 *       {@code data/watch/z0-wallet.json}, watch tmp files, {@code run/watch-rpc-token},
 *       {@code run/watch.scan.json}, {@code run/watch.snapshot.json} and stale
 *       {@code run/secrets/watchrpc-*} files; on an identity mismatch also POST
 *       {@code /api/watch/disable} to the loopback dashboard so the stale binding is reset.</li>
 * </ul>
 *
 * The sealed secret is the watch-only wallet's passphrase (it decrypts a file holding only the
 * full view key); spending keys never enter this path. Neither the passphrase, the view key, the
 * watch RPC token nor any balance/address is ever written to a log.
 */
final class WatchMonitor {
    private static final String WATCH_WALLET_REL = "data/watch/z0-wallet.json";
    /** The primary wallet whose public header defines the bound identity (dashboard basis). */
    private static final String PRIMARY_WALLET_REL = "data/wallet/z0-wallet.json";
    private static final String WATCH_DIR_REL = "data/watch";
    private static final String SETTINGS_FILE = "watch.json";
    private static final String SNAPSHOT_FILE = "watch.snapshot.json";
    private static final String SNAPSHOT_TMP = "watch.snapshot.json.tmp";
    private static final String SCAN_FILE = "watch.scan.json";
    private static final String SCAN_TMP = "watch.scan.json.tmp";
    private static final String WATCH_TOKEN_FILE = "watch-rpc-token";
    private static final String WATCH_RPC_LOG = "watch-rpc.log";
    private static final String SECRETS_DIR = "secrets";
    private static final String SECRETS_PREFIX = "watchrpc-";
    private static final long RPC_LOG_MAX_BYTES = 2L * 1024L * 1024L;
    private static final long RPC_START_WAIT_MS = 25000L;
    private static final long RPC_STOP_WAIT_MS = 3000L;
    private static final long WORKER_WAIT_MS = 1000L;
    private static final int MAX_SETTINGS_BYTES = 64 * 1024;
    private static final int MAX_SCAN_BYTES = 256 * 1024;
    private static final int MAX_BONDS_BYTES = 1024 * 1024;
    // Matches the reader bound in WatchBonds (16 MiB / up to 65536 claim rows): the writer emits
    // full claim history, so a small cap here would turn a valid large cache into "absent".
    private static final int MAX_STAKING_BYTES = 16 * 1024 * 1024;
    private static final int HEADER_PREFIX_BYTES = 4096;

    private static final String[] ENV_SCRUB = {"Z0_WALLET_PASSPHRASE", "Z0_RESTORE_PHRASE", "Z0_WALLET_FILE", "Z0_PROVER", "Z0_PA2_PROVER", "Z0_SA2_PROVER", "Z0_WATCH_WALLET_PASSPHRASE"};

    private final Context ctx;
    private final File base;
    private final File run;
    private final File data;
    private final File logs;
    private final File bin;
    private final String machineId;

    private final Object lock = new Object();
    private final Object procLock = new Object();
    /** Serialises the wipe/scan decision against enrolment and revocation (review fixes). */
    private final Object decisionLock = new Object();

    private final WatchScanner scanner;
    private final LiveNode nodeRpc;
    private final LiveWallet walletRpc;

    private volatile boolean started = false;
    private volatile boolean stopped = false;
    private volatile boolean quiescing = false;
    /** Set while a wipe runs so a spawn waiting for the port aborts and no new spawn starts. */
    private volatile boolean wipePending = false;
    /**
     * Set for the whole bridge enrolment (POST /api/watch/enroll -> ViewVault.seal ->
     * POST /api/watch/enable): the worker must not wipe the fresh watch material while
     * run/watch.json is still disabled, and no rpc may spawn/scan meanwhile.
     */
    private volatile boolean enrolling = false;
    /**
     * Bumped whenever the watch material is wiped or a new enrolment starts. A scan cycle
     * captures it before running and every snapshot/checkpoint write is discarded when it moved,
     * so a revocation/enrolment can never be followed by a stale Live/Green snapshot write.
     */
    private volatile long materialGeneration = 0;
    /** Generation captured for the cycle currently running on the worker thread. */
    private volatile long cycleGeneration = -1;
    /** True once the current rpc child was observed printing its own watch-only serving line. */
    private boolean rpcTrusted = false;
    private Thread worker;
    /**
     * Worker generation (written under {@link #lock}): bumped whenever a worker is started or
     * stopped. A superseded worker exits on its own epoch check even when a newer start has
     * already cleared {@link #stopped} (Stop all services teardown cancelled by ACTION_START).
     */
    private volatile int workerEpoch = 0;

    // Process state (guarded by procLock).
    private Process rpcProc;
    private File rpcPassFile;
    private long rpcNextStartMs = 0;
    private int rpcFailStreak = 0;
    private long lastSpawnFailLogMs = 0;
    private long lastCycleLogMs = 0;
    private String lastCycleLog = "";
    private long lastWipeLogMs = 0;

    WatchMonitor(Context ctx, File base, File run, File data, File logs, File bin, String machineId) {
        this.ctx = ctx;
        this.base = base;
        this.run = run;
        this.data = data;
        this.logs = logs;
        this.bin = bin;
        this.machineId = machineId == null ? "" : machineId;
        this.nodeRpc = new LiveNode();
        this.walletRpc = new LiveWallet();
        final StoreImpl store = new StoreImpl();
        WatchScanner.Clock clk = new WatchScanner.Clock() {
            public long nowSec() {
                return System.currentTimeMillis() / 1000L;
            }

            public long nowMs() {
                return SystemClock.elapsedRealtime();
            }
        };
        this.scanner = new WatchScanner(nodeRpc, walletRpc, clk, store);
    }

    // ---------------------------------------------------------------- lifecycle API (NodeService)

    /**
     * Start the worker (idempotent while running). A monitor that was stopped before its first
     * worker ever started (a stop during migration, then the migration completes) is started
     * again: otherwise live balances would stay dead for the rest of the service run.
     */
    void start() {
        synchronized (lock) {
            if (started && !stopped) return;
            started = true;
            stopped = false;
            scanner.requestCycle();
            startWorkerLocked();
        }
    }

    /** Caller holds {@link #lock}. */
    private void startWorkerLocked() {
        final int epoch = ++workerEpoch;
        worker = new Thread(() -> workerLoop(epoch), "z0-watch-scanner");
        worker.setDaemon(true);
        worker.start();
    }

    /**
     * Restart the worker after a "Stop all services" teardown that already called {@link #stop()}
     * was superseded by a newer ACTION_START (the service keeps running). No-op unless the
     * monitor was started and is currently stopped. Safe while a superseded teardown thread is
     * still finishing its own stop(): the worker epoch makes the older worker exit.
     */
    void reviveAfterCancelledStop() {
        synchronized (lock) {
            if (!stopped) return;
            started = true;
            stopped = false;
            scanner.requestCycle();
            startWorkerLocked();
        }
    }

    /** Every ~2 s from NodeService.tick: wake the worker so a due cycle starts promptly. */
    void onTick(long nowMs) {
        notifyWorker();
    }

    /** Node getinfo sample from NodeService.tick (every 10 s; ok=false when z0d is down). */
    void onNodeSample(boolean ok, long height, String tip) {
        scanner.onNodeSample(ok, height, tip == null ? "" : tip);
        notifyWorker();
    }

    /** Enrolment finished / resume after restore: run a cycle as soon as possible. */
    void wake() {
        scanner.requestCycle();
        notifyWorker();
    }

    /** Stop the worker and the watch-only rpc (killAll, onDestroy). */
    void stop() {
        Thread t;
        synchronized (lock) {
            stopped = true;
            workerEpoch++; // the running worker exits even if a newer start clears stopped
            t = worker;
            lock.notifyAll();
        }
        stopRpc("stop");
        notifyWorker();
        if (t != null && t != Thread.currentThread()) {
            try {
                t.join(6000L);
            } catch (InterruptedException e) {
                Thread.currentThread().interrupt();
            }
            try {
                if (t.isAlive()) t.interrupt();
            } catch (Throwable ignored) {
            }
        }
        // Do NOT delete every run/secrets/watchrpc-* here: stopRpc already deleted this
        // generation's passphrase file, and a concurrent ACTION_START may have revived the
        // monitor and written a fresh worker's passphrase file that must survive (review fix).
    }

    /** Restore/migration quiesce: stop the child and block respawns until {@link #resume()}. */
    void stopForQuiesce() {
        quiescing = true;
        stopRpc("quiesce");
        notifyWorker();
    }

    /** End of restore/migration quiescence: allow cycles again and wake. */
    void resume() {
        quiescing = false;
        scanner.requestCycle();
        notifyWorker();
    }

    /** Bridge revocation (/api/watch/disable already sent): stop and wipe all watch material now. */
    void wipeNow() {
        performWipe(false, "revoked from the app");
        scanner.resetState();
        notifyWorker();
    }

    /**
     * Bridge enrolment started (POST /api/watch/enroll -> seal -> POST /api/watch/enable):
     * hold the worker's wipe/scan decisions for the whole sequence, invalidate in-flight cycle
     * writes, stop any old watch-only rpc and block new spawns. Without this the ~1 s decision
     * loop can see the freshly created watch wallet while run/watch.json is still disabled and
     * wipe it before enable is posted (review fix).
     */
    void beginEnroll() {
        synchronized (decisionLock) {
            enrolling = true;
            materialGeneration++;
        }
        stopRpc("enrolling");
        notifyWorker();
    }

    /** Bridge enrolment finished (success or failure): release the hold and wake the worker. */
    void endEnroll() {
        synchronized (decisionLock) {
            enrolling = false;
        }
        scanner.requestCycle();
        notifyWorker();
    }

    // ---------------------------------------------------------------- worker

    private void notifyWorker() {
        synchronized (lock) {
            lock.notifyAll();
        }
    }

    private boolean workerAlive(int epoch) {
        return !stopped && epoch == workerEpoch;
    }

    private void workerLoop(int epoch) {
        deleteSecretTemps();
        boolean gateWas = false;
        while (workerAlive(epoch)) {
            try {
                boolean gated = quiescing || enrolling || new File(run, "update.pending").isFile();
                if (gated) {
                    if (!gateWas) stopRpc("gate");
                    gateWas = true;
                } else {
                    if (gateWas) {
                        gateWas = false;
                        scanner.requestCycle();
                    }
                    boolean wiped = handleDecision();
                    if (!wiped && workerAlive(epoch) && !quiescing && !enrolling && !wipePending) {
                        long now = SystemClock.elapsedRealtime();
                        if (scanner.dueNow(now)) {
                            final long gen = materialGeneration;
                            cycleGeneration = gen;
                            WatchScanner.CycleResult r;
                            try {
                                r = scanner.runCycle();
                            } catch (Throwable t) {
                                r = WatchScanner.CycleResult.of(WatchScanner.CycleResult.KEEP_PREVIOUS, "cycle error: " + shortErr(t));
                            }
                            // A revoke or a new enrolment can complete while the cycle is blocked
                            // in an RPC: its writes were discarded by StoreImpl; drop the result
                            // as well so no Live/Green state is applied after the wipe.
                            if (workerAlive(epoch) && gen == materialGeneration && !wipePending && !enrolling) {
                                long done = SystemClock.elapsedRealtime();
                                scanner.onCycleDone(r, done);
                                logCycle(r);
                            } else {
                                // The cycle finished after a revoke/enrol/stop changed the
                                // generation: release inFlight so a later enrolment can scan
                                // (review fix: otherwise dueNow() stayed false forever).
                                scanner.abandonCycle();
                            }
                        }
                    }
                }
            } catch (Throwable t) {
                logThrottled("scanner worker error: " + shortErr(t), 60000L);
            }
            synchronized (lock) {
                if (!workerAlive(epoch)) break;
                try {
                    lock.wait(WORKER_WAIT_MS);
                } catch (InterruptedException e) {
                    if (!workerAlive(epoch)) break;
                }
            }
        }
        // stop() bumps the epoch before it stops the child itself; a superseded worker leaves the
        // child and secret temps of the newer generation alone.
        if (epoch == workerEpoch) {
            stopRpc("worker exit");
            deleteSecretTemps();
        }
    }

    private void logCycle(WatchScanner.CycleResult r) {
        if (r == null) return;
        if (r.kind == WatchScanner.CycleResult.LIVE) {
            // One concise line per live cycle (height only, never an amount or address).
            if (r.nodeHeight != lastCycleLogHeight()) {
                storeLog("live snapshot at height " + r.nodeHeight + " (canonical full-view scan)");
                lastLiveHeight = r.nodeHeight;
            }
            return;
        }
        if (r.kind == WatchScanner.CycleResult.BEHIND) {
            storeLog("catching up: scan at " + r.scanHeight + ", node at " + r.nodeHeight);
            return;
        }
        if (r.kind == WatchScanner.CycleResult.DISCONNECTED || r.kind == WatchScanner.CycleResult.KEEP_PREVIOUS) {
            logThrottled("cycle " + (r.kind == WatchScanner.CycleResult.DISCONNECTED ? "disconnected" : "kept previous") + ": " + r.reason, 60000L);
        }
    }

    private volatile long lastLiveHeight = -1;

    private long lastCycleLogHeight() {
        return lastLiveHeight;
    }

    // ---------------------------------------------------------------- decision / wipe

    /**
     * Compare run/watch.json with the watch-wallet material and the sealed file; wipe on
     * opt-out, corrupt settings or identity mismatch (and POST /api/watch/disable on mismatch).
     * Returns true when a wipe was performed.
     */
    private boolean handleDecision() {
        synchronized (decisionLock) {
            if (enrolling) return false;
            String settingsText = readTextCapped(new File(run, SETTINGS_FILE), MAX_SETTINGS_BYTES);
            String matId = readMaterialIdentity();
            boolean hasSealed = ViewVault.has(ctx);
            boolean hasMaterial = new File(base, WATCH_WALLET_REL).isFile() || new File(run, SCAN_FILE).isFile()
                    || new File(run, SNAPSHOT_FILE).isFile() || new File(run, WATCH_TOKEN_FILE).isFile();
            WatchPolicy.Decision d = WatchPolicy.decide(settingsText, matId, hasSealed || hasMaterial);
            if (d.wipe) {
                long now = SystemClock.elapsedRealtime();
                if (now - lastWipeLogMs > 5000L || !d.identityMismatch) {
                    performWipe(d.identityMismatch, d.reason);
                    lastWipeLogMs = now;
                }
                return true;
            }
            if (!d.watchOn) {
                stopRpc("monitoring disabled");
            } else if (!d.materialReady) {
                stopRpc("watch wallet material missing");
            }
            return false;
        }
    }

    private void performWipe(boolean identityMismatch, String reason) {
        synchronized (decisionLock) {
            wipePending = true;
            materialGeneration++; // any in-flight cycle write is discarded from here on
            try {
                stopRpc("wipe");
                try {
                    ViewVault.wipe(ctx);
                } catch (Throwable ignored) {
                }
                deleteQuiet(new File(base, WATCH_WALLET_REL));
                File wdir = new File(base, WATCH_DIR_REL);
                File[] kids = wdir.listFiles();
                if (kids != null) {
                    for (File k : kids) {
                        if (k.getName().contains(".tmp")) deleteQuiet(k);
                    }
                }
                deleteQuiet(new File(run, WATCH_TOKEN_FILE));
                deleteQuiet(new File(run, SCAN_FILE));
                deleteQuiet(new File(run, SCAN_TMP));
                deleteQuiet(new File(run, SNAPSHOT_FILE));
                deleteQuiet(new File(run, SNAPSHOT_TMP));
                deleteSecretTemps();
                scanner.resetState();
                synchronized (procLock) {
                    rpcFailStreak = 0;
                    rpcNextStartMs = 0;
                }
                storeLog("watch scanner: wiped watch material (" + reason + ")");
                if (identityMismatch) {
                    boolean ok = postDashboardDisable();
                    storeLog("watch scanner: dashboard watch disabled after identity mismatch: " + (ok ? "ok" : "unavailable"));
                }
            } finally {
                wipePending = false;
                notifyWorker();
            }
        }
    }

    private void deleteSecretTemps() {
        File dir = new File(run, SECRETS_DIR);
        File[] files = dir.listFiles();
        if (files == null) return;
        for (File f : files) {
            if (f.getName().startsWith(SECRETS_PREFIX)) deleteQuiet(f);
        }
    }

    /**
     * Best-effort POST /api/watch/disable to the loopback dashboard (device cookie + CSRF).
     * Review defence: only send the session cookie to a listener on 127.0.0.1:8080 when our own
     * z0-dashboard process is running AND an unauthenticated GET / answers with the dashboard's
     * sign-in page; a foreign listener on the port (e.g. while the dashboard is down) therefore
     * never receives the cookie.
     */
    private boolean postDashboardDisable() {
        try {
            String token = WatchRpcClient.readToken(new File(run, "dashboard-token"));
            if (token.isEmpty()) return false;
            if (!dashboardProcessRunning()) return false;
            // Unauthenticated probe (no cookie): the sign-in page marker must be present.
            try {
                java.net.HttpURLConnection p = (java.net.HttpURLConnection) new java.net.URL("http://127.0.0.1:8080/").openConnection();
                p.setConnectTimeout(2000);
                p.setReadTimeout(4000);
                p.setRequestMethod("GET");
                int pc = p.getResponseCode();
                String probe = pc / 100 == 2 ? readStreamCapped(p.getInputStream(), 256 * 1024) : "";
                p.disconnect();
                if (pc != 200 || probe == null || !probe.contains("Gabara z0 Node \u2014 sign in")) return false;
            } catch (Throwable t) {
                return false;
            }
            String csrf = "";
            try {
                java.net.HttpURLConnection g = (java.net.HttpURLConnection) new java.net.URL("http://127.0.0.1:8080/").openConnection();
                g.setConnectTimeout(2000);
                g.setReadTimeout(4000);
                g.setRequestMethod("GET");
                g.setRequestProperty("Cookie", "z0dash=" + token);
                if (g.getResponseCode() / 100 == 2) {
                    String html = readStreamCapped(g.getInputStream(), 2 * 1024 * 1024);
                    csrf = VoteJournalRecovery.csrfTokenFromHtml(html);
                }
                g.disconnect();
            } catch (Throwable ignored) {
            }
            if (csrf.isEmpty()) return false;
            java.net.HttpURLConnection c = (java.net.HttpURLConnection) new java.net.URL("http://127.0.0.1:8080/api/watch/disable").openConnection();
            try {
                byte[] body = "{}".getBytes(StandardCharsets.UTF_8);
                c.setConnectTimeout(2000);
                c.setReadTimeout(8000);
                c.setRequestMethod("POST");
                c.setDoOutput(true);
                c.setRequestProperty("Cookie", "z0dash=" + token);
                c.setRequestProperty("X-Z0-CSRF", csrf);
                c.setRequestProperty("Content-Type", "application/json");
                c.setFixedLengthStreamingMode(body.length);
                try (java.io.OutputStream os = c.getOutputStream()) {
                    os.write(body);
                    os.flush();
                }
                int code = c.getResponseCode();
                if (code / 100 == 2) readStreamCapped(c.getInputStream(), 256 * 1024);
                return code / 100 == 2;
            } finally {
                c.disconnect();
            }
        } catch (Throwable t) {
            return false;
        }
    }

    /**
     * Find and terminate our own orphaned watch-only z0-wallet-rpc processes (same uid,
     * cmdline matches WatchPolicy.isWatchRpcCmdline, pid != current rpcProc). Returns true when
     * any was signalled. Never touches a hot wallet-rpc (isWatchRpcCmdline requires the watch
     * wallet/port); failures are ignored.
     */
    private boolean reapOwnWatchRpcOrphans() {
        Process own;
        synchronized (procLock) {
            own = rpcProc;
        }
        int ownPid = own == null ? -1 : pidOf(own);
        File proc = new File("/proc");
        File[] ds = proc.listFiles();
        if (ds == null) return false;
        boolean found = false;
        for (File d : ds) {
            if (!isNumericName(d.getName()) || d.getName().equals(String.valueOf(ownPid))) continue;
            String cmd = readTextCapped(new File(d, "cmdline"), 4096);
            if (!isWatchRpcProcCmdline(cmd)) continue;
            try {
                android.os.Process.sendSignal(Integer.parseInt(d.getName()), 15);
                found = true;
            } catch (Throwable ignored) {
            }
        }
        if (found) {
            sleepQuietMs(600);
            for (File d : ds) {
                if (!isNumericName(d.getName()) || d.getName().equals(String.valueOf(ownPid))) continue;
                String cmd = readTextCapped(new File(d, "cmdline"), 4096);
                if (isWatchRpcProcCmdline(cmd)) {
                    try {
                        android.os.Process.sendSignal(Integer.parseInt(d.getName()), 9);
                    } catch (Throwable ignored) {
                    }
                }
            }
            storeLog("watch scanner: reaped an orphaned watch-only rpc process");
        }
        return found;
    }

    /** /proc/<pid>/cmdline is NUL-separated; match the watch-only rpc argv via WatchPolicy. */
    private static boolean isWatchRpcProcCmdline(String cmd) {
        if (cmd == null || cmd.isEmpty()) return false;
        return WatchPolicy.isWatchRpcCmdline(Arrays.asList(cmd.split("\u0000")));
    }

    private static boolean isNumericName(String s) {
        if (s == null || s.isEmpty()) return false;
        for (int i = 0; i < s.length(); i++) {
            char c = s.charAt(i);
            if (c < '0' || c > '9') return false;
        }
        return true;
    }

    private static void sleepQuietMs(long ms) {
        try {
            Thread.sleep(ms);
        } catch (InterruptedException e) {
            Thread.currentThread().interrupt();
        }
    }

    /** True when this app's z0-dashboard child process is alive (own-uid /proc scan). */
    private boolean dashboardProcessRunning() {
        File proc = new File("/proc");
        File[] ds = proc.listFiles();
        if (ds == null) return false;
        for (File d : ds) {
            String name = d.getName();
            if (name.isEmpty()) continue;
            boolean digits = true;
            for (int i = 0; i < name.length(); i++) {
                char c = name.charAt(i);
                if (c < '0' || c > '9') {
                    digits = false;
                    break;
                }
            }
            if (!digits) continue;
            String cmd = readTextCapped(new File(d, "cmdline"), 4096);
            if (cmd != null && cmd.indexOf("z0-dashboard") >= 0) return true;
        }
        return false;
    }

    // ---------------------------------------------------------------- watch-only rpc process

    private boolean gateBlocksSpawn() {
        return stopped || quiescing || wipePending || enrolling || new File(run, "update.pending").isFile();
    }

    /** Stop the watch-only rpc child (bounded wait) and delete its passphrase file. */
    private void stopRpc(String why) {
        Process p;
        File pf;
        synchronized (procLock) {
            p = rpcProc;
            rpcProc = null;
            rpcTrusted = false;
            pf = rpcPassFile;
            rpcPassFile = null;
            rpcNextStartMs = 0;
            rpcFailStreak = 0;
        }
        deleteQuiet(pf);
        if (p == null) return;
        try {
            p.destroy();
        } catch (Throwable ignored) {
        }
        long end = SystemClock.elapsedRealtime() + RPC_STOP_WAIT_MS;
        boolean exited = false;
        while (SystemClock.elapsedRealtime() < end) {
            try {
                p.exitValue();
                exited = true;
                break;
            } catch (IllegalThreadStateException running) {
                try {
                    Thread.sleep(80);
                } catch (InterruptedException e) {
                    Thread.currentThread().interrupt();
                    break;
                }
            } catch (Throwable t) {
                break;
            }
        }
        if (!exited) {
            try {
                p.destroyForcibly();
            } catch (Throwable ignored) {
            }
        }
        storeLog("watch rpc stopped (" + why + ")");
    }

    /**
     * Ensure the isolated watch-only z0-wallet-rpc is running on 127.0.0.1:9941: unseal the
     * watch-wallet passphrase from ViewVault, write it to a 0600 temp file under run/secrets,
     * spawn the child with --sync-every 0 and no prover/auto flags, delete the passphrase file
     * as soon as the port accepts, and keep the process for reuse. Backoff 2/4/8/15/30/60 s on
     * failures; never spawns while stopped, quiescing or an app update is pending.
     */
    private boolean ensureRpcRunning() {
        synchronized (procLock) {
            if (gateBlocksSpawn()) return false;
            if (rpcProc != null) {
                boolean alive;
                try {
                    alive = rpcProc.isAlive();
                } catch (Throwable t) {
                    alive = false;
                }
                if (alive && rpcTrusted && WatchRpcClient.portOpen(WatchRpcClient.WATCH_RPC_PORT, 400)) return true;
                // Dead or unresponsive child (or a listener we never saw our child serve): reap
                // it and count a failure (backoff 2/4/8/15/30/60 s).
                Process dead = rpcProc;
                rpcProc = null;
                rpcTrusted = false;
                try {
                    if (dead != null) dead.destroy();
                } catch (Throwable ignored) {
                }
                rpcFailStreak++;
                rpcNextStartMs = SystemClock.elapsedRealtime() + WatchPolicy.backoffSecs(rpcFailStreak) * 1000L;
                return false;
            }
            long now = SystemClock.elapsedRealtime();
            if (now < rpcNextStartMs) return false;
            File wallet = new File(base, WATCH_WALLET_REL);
            if (!wallet.isFile() || wallet.length() == 0) return false;
            String settingsText = readTextCapped(new File(run, SETTINGS_FILE), MAX_SETTINGS_BYTES);
            WatchPolicy.Settings s = WatchPolicy.parseWatchSettings(settingsText);
            if (!s.valid || !s.watch || !WatchPolicy.validIdentity(s.boundIdentity)) return false;
            // Review fix: never spawn onto a port another listener already owns. Otherwise the
            // bearer token would be sent to that listener while our child is still loading its
            // wallet and a foreign/leftover listener could answer as the watch RPC.
            if (WatchRpcClient.portOpen(WatchRpcClient.WATCH_RPC_PORT, 250)) {
                // An own watch-only rpc may be an orphan from an earlier abrupt app death (its
                // Process handle is gone, so it is not in rpcProc): reap our own orphan and
                // re-check instead of blocking the port forever (review fix).
                if (reapOwnWatchRpcOrphans()) {
                    sleepQuietMs(800);
                }
                if (WatchRpcClient.portOpen(WatchRpcClient.WATCH_RPC_PORT, 250)) {
                    return spawnFailed(now, "127.0.0.1:" + WatchRpcClient.WATCH_RPC_PORT + " is already in use by another listener");
                }
            }
            // Unseal the watch-only wallet passphrase (never logged). ViewVault.open returns a
            // fresh array the caller owns and wipes.
            byte[] pt = null;
            File passFile = null;
            Process p = null;
            try {
                pt = ViewVault.open(ctx);
                if (pt == null) {
                    return spawnFailed(now, "sealed material unavailable");
                }
                String passHex = WatchPolicy.sealedWatchPass(pt, s.boundIdentity);
                if (passHex == null) {
                    // Tampered/foreign sealed material: wipe it so a fresh enrolment is required.
                    ViewVault.wipe(ctx);
                    return spawnFailed(now, "sealed material invalid or bound to another wallet");
                }
                File secrets = new File(run, SECRETS_DIR);
                if (!secrets.isDirectory()) secrets.mkdirs();
                passFile = new File(secrets, SECRETS_PREFIX + WatchRpcClient.randomHex(8) + ".txt");
                byte[] passBytes = passHex.getBytes(StandardCharsets.US_ASCII);
                try {
                    if (!WatchRpcClient.writePrivate(passFile, passBytes)) {
                        return spawnFailed(now, "cannot stage the passphrase file");
                    }
                } finally {
                    Arrays.fill(passBytes, (byte) 0);
                }
                File tokenFile = new File(run, WATCH_TOKEN_FILE);
                String wtok = WatchRpcClient.readToken(tokenFile);
                if (!WatchRpcClient.isUsableToken(wtok)) {
                    wtok = WatchRpcClient.randomHex(32);
                    if (!WatchRpcClient.writePrivate(tokenFile, wtok + "\n") || !WatchRpcClient.readToken(tokenFile).equals(wtok)) {
                        return spawnFailed(now, "cannot create the watch rpc token");
                    }
                }
                File logFile = new File(logs, WATCH_RPC_LOG);
                rotateIfBig(logFile, RPC_LOG_MAX_BYTES);
                final long logStart = logFile.isFile() ? logFile.length() : 0L;
                // Command line: official z0-wallet-rpc binary, watch-only wallet, loopback
                // listener, token file, node + node token file, passphrase FILE (never argv
                // secret), --sync-every 0 (every read syncs synchronously; no background thread).
                java.util.List<String> cmd = new java.util.ArrayList<String>();
                cmd.add(new File(bin, "z0-wallet-rpc").getAbsolutePath());
                cmd.add("--wallet");
                cmd.add(wallet.getAbsolutePath());
                cmd.add("--listen");
                cmd.add("127.0.0.1:" + WatchRpcClient.WATCH_RPC_PORT);
                cmd.add("--token-file");
                cmd.add(tokenFile.getAbsolutePath());
                cmd.add("--node");
                cmd.add("http://127.0.0.1:" + WatchRpcClient.Z0D_PORT);
                cmd.add("--node-token-file");
                cmd.add(new File(data, "rpc-token").getAbsolutePath());
                cmd.add("--passphrase-file");
                cmd.add(passFile.getAbsolutePath());
                cmd.add("--sync-every");
                cmd.add("0");
                ProcessBuilder pb = new ProcessBuilder(cmd);
                pb.directory(data);
                Map<String, String> env = pb.environment();
                for (String k : ENV_SCRUB) env.remove(k);
                if (!machineId.isEmpty()) env.put("Z0_MACHINE_ID", machineId);
                env.put("Z0_NO_PAIRING_CODE_LOG", "1");
                pb.redirectErrorStream(true);
                pb.redirectOutput(ProcessBuilder.Redirect.appendTo(logFile));
                p = pb.start();
                rpcPassFile = passFile;
                boolean up = waitForRpcReady(p, WatchRpcClient.WATCH_RPC_PORT, RPC_START_WAIT_MS, logFile, logStart);
                if (stopped || quiescing || wipePending || enrolling) up = false; // stop()/quiesce/wipe/enrol raced the spawn wait
                // The rpc reads the passphrase file once at startup: delete it right away.
                deleteQuiet(passFile);
                if (passFile == rpcPassFile) rpcPassFile = null;
                if (!up || !p.isAlive()) {
                    try {
                        p.destroy();
                    } catch (Throwable ignored) {
                    }
                    return spawnFailed(now, "watch rpc did not open 127.0.0.1:" + WatchRpcClient.WATCH_RPC_PORT + " as a watch-only child");
                }
                rpcProc = p;
                rpcTrusted = true;
                rpcFailStreak = 0;
                rpcNextStartMs = 0;
                final Process proc = p;
                Thread waiter = new Thread(() -> watchRpcWaiter(proc), "z0-watch-rpc-wait");
                waiter.setDaemon(true);
                waiter.start();
                storeLog("watch rpc started (pid " + pidOf(p) + ", watch-only, sync-every 0)");
                return true;
            } catch (Throwable t) {
                if (p != null) {
                    try {
                        p.destroy();
                    } catch (Throwable ignored) {
                    }
                }
                return spawnFailed(now, "spawn failed: " + shortErr(t));
            } finally {
                if (pt != null) Arrays.fill(pt, (byte) 0);
                if (passFile != null) {
                    deleteQuiet(passFile);
                    if (passFile == rpcPassFile) rpcPassFile = null;
                }
            }
        }
    }

    private boolean spawnFailed(long nowMs, String why) {
        rpcFailStreak++;
        long delay = WatchPolicy.backoffSecs(rpcFailStreak) * 1000L;
        rpcNextStartMs = nowMs + delay;
        if (nowMs - lastSpawnFailLogMs > 30000L) {
            lastSpawnFailLogMs = nowMs;
            storeLog("watch rpc not running: " + why + " (retry in " + (delay / 1000) + " s)");
        }
        return false;
    }

    private void watchRpcWaiter(Process p) {
        int code = -1;
        try {
            code = p.waitFor();
        } catch (Throwable ignored) {
        }
        boolean expected;
        synchronized (procLock) {
            expected = rpcProc != p;
            if (rpcProc == p) {
                rpcProc = null;
                rpcTrusted = false;
                rpcFailStreak++;
                rpcNextStartMs = SystemClock.elapsedRealtime() + WatchPolicy.backoffSecs(rpcFailStreak) * 1000L;
            }
        }
        storeLog(expected ? "watch rpc stopped (status " + code + ")" : "watch rpc exited (" + code + ")");
        notifyWorker();
    }

    /**
     * Wait until THIS child has opened 127.0.0.1:port as a watch-only server: the port answers
     * AND the child's own log line written after the spawn says it serves the watch-only wallet
     * on that address, and the child is still alive after a short settle. A foreign or stale
     * listener that already owns the port can therefore never be mistaken for our child
     * (review fix: the bearer token is only sent after this returns true).
     */
    private boolean waitForRpcReady(Process p, int port, long timeoutMs, File logFile, long logStart) {
        final String marker = "z0-wallet-rpc: serving ";
        final String addr = " on http://127.0.0.1:" + port + " (watch-only";
        long end = SystemClock.elapsedRealtime() + timeoutMs;
        while (SystemClock.elapsedRealtime() < end) {
            if (stopped || quiescing || wipePending || enrolling) return false;
            boolean served = false;
            String tail = readLogFrom(logFile, logStart, 16 * 1024);
            if (tail != null && tail.contains(marker) && tail.contains(addr)) served = true;
            if (served && WatchRpcClient.portOpen(port, 300)) {
                // Settle briefly: a child whose bind failed exits right away, while a foreign
                // listener would satisfy portOpen without the serving line (never trusted).
                try {
                    Thread.sleep(150);
                } catch (InterruptedException e) {
                    Thread.currentThread().interrupt();
                    return false;
                }
                boolean alive;
                try {
                    alive = p.isAlive();
                } catch (Throwable t) {
                    alive = false;
                }
                return alive && !stopped && !quiescing && !wipePending && !enrolling && WatchRpcClient.portOpen(port, 300);
            }
            try {
                if (!p.isAlive()) return false;
            } catch (Throwable ignored) {
            }
            try {
                Thread.sleep(200);
            } catch (InterruptedException e) {
                Thread.currentThread().interrupt();
                return false;
            }
        }
        return false;
    }

    /** Read at most maxBytes from offset of a log file (null when unreadable). */
    private static String readLogFrom(File f, long offset, int maxBytes) {
        try (FileInputStream in = new FileInputStream(f)) {
            long len = f.length();
            long start = (offset > 0 && offset <= len) ? offset : 0L;
            long skip = start;
            while (skip > 0) {
                long s = in.skip(skip);
                if (s <= 0) break;
                skip -= s;
            }
            ByteArrayOutputStream out = new ByteArrayOutputStream();
            byte[] buf = new byte[4096];
            int n;
            while (out.size() < maxBytes && (n = in.read(buf, 0, Math.min(buf.length, maxBytes - out.size()))) > 0) {
                out.write(buf, 0, n);
            }
            return out.toString("UTF-8");
        } catch (Throwable t) {
            return null;
        }
    }

    private static int pidOf(Process p) {
        try {
            return (int) Process.class.getMethod("pid").invoke(p);
        } catch (Throwable t) {
            return -1;
        }
    }

    // ---------------------------------------------------------------- RPC adapters

    private final class LiveNode implements WatchScanner.Node {
        public WatchRpcJson.NodeInfo getInfo() {
            try {
                String token = WatchRpcClient.readToken(new File(data, "rpc-token"));
                if (token.isEmpty()) return null;
                String body = WatchRpcClient.post(WatchRpcClient.Z0D_PORT, token, "getinfo", "{}", WatchRpcClient.CONNECT_TIMEOUT_MS, WatchRpcClient.RPC_TIMEOUT_MS);
                return body == null ? null : WatchRpcJson.parseNodeInfo(body);
            } catch (Throwable t) {
                return null;
            }
        }

        public String headerIdAt(long height) {
            try {
                String token = WatchRpcClient.readToken(new File(data, "rpc-token"));
                if (token.isEmpty()) return "";
                String body = WatchRpcClient.post(WatchRpcClient.Z0D_PORT, token, "getheaders", "{\"from\":" + height + ",\"count\":1}",
                        WatchRpcClient.CONNECT_TIMEOUT_MS, WatchRpcClient.RPC_TIMEOUT_MS);
                if (body == null) return "";
                WatchRpcJson.HeadersAt h = WatchRpcJson.parseHeadersAt(body, height);
                return h != null && h.ok() ? h.id : "";
            } catch (Throwable t) {
                return "";
            }
        }

        public long rewardMaturityBlocks() {
            try {
                String token = WatchRpcClient.readToken(new File(data, "rpc-token"));
                if (!WatchRpcClient.isUsableToken(token)) return -1;
                String body = WatchRpcClient.post(WatchRpcClient.Z0D_PORT, token, "getstakinginfo", "{}",
                        WatchRpcClient.CONNECT_TIMEOUT_MS, WatchRpcClient.RPC_TIMEOUT_MS);
                // -1 on any failure/invalid reply so the cycle keeps the previous snapshot instead
                // of degrading the immature buckets to zero (security-review fix).
                return body == null ? -1 : WatchRpcJson.parseStakingRewardMaturity(body);
            } catch (Throwable t) {
                return -1;
            }
        }
    }

    private final class LiveWallet implements WatchScanner.Wallet {
        private String call(String method, String params, int readMs) {
            try {
                String token = WatchRpcClient.readToken(new File(run, WATCH_TOKEN_FILE));
                if (!WatchRpcClient.isUsableToken(token)) return null;
                return WatchRpcClient.post(WatchRpcClient.WATCH_RPC_PORT, token, method, params, WatchRpcClient.CONNECT_TIMEOUT_MS, readMs);
            } catch (Throwable t) {
                return null;
            }
        }

        public boolean refresh(long timeoutMs) {
            if (gateBlocksSpawn()) return false;
            if (!ensureRpcRunning()) return false;
            // Long timeout: the first catch-up from the birthday can take minutes and must not be
            // cut short. A sync error comes back as an {"error":…} reply: return false so the
            // scanner keeps the previous snapshot / writes disconnected and backs off; the child
            // stays up and its next refresh retries.
            String body = call("refresh", "{}", (int) Math.min(timeoutMs, WatchRpcClient.REFRESH_TIMEOUT_MS));
            if (body == null) return false;
            return WatchRpcJson.parseRefresh(body) != null;
        }

        public WatchRpcJson.WalletHeight getHeight() {
            String body = call("get_height", "{}", WatchRpcClient.WALLET_READ_TIMEOUT_MS);
            return body == null ? null : WatchRpcJson.parseWalletHeight(body);
        }

        public WatchRpcJson.Balance getBalance() {
            String body = call("get_balance", "{}", WatchRpcClient.WALLET_READ_TIMEOUT_MS);
            return body == null ? null : WatchRpcJson.parseBalance(body);
        }

        public WatchRpcJson.TransfersPage getTransfers(long minHeight) {
            String params = minHeight > 0 ? "{\"in\":true,\"out\":false,\"min_height\":" + minHeight + "}" : "{\"in\":true,\"out\":false}";
            String body = call("get_transfers", params, WatchRpcClient.WALLET_READ_TIMEOUT_MS);
            return body == null ? null : WatchRpcJson.parseTransfers(body);
        }

        public WatchRpcJson.Rewards getRewardAccount() {
            String body = call("get_reward_account", "{}", WatchRpcClient.WALLET_READ_TIMEOUT_MS);
            return body == null ? null : WatchRpcJson.parseRewards(body);
        }
    }

    // ---------------------------------------------------------------- file store

    private final class StoreImpl implements WatchScanner.Store {
        public String readWatchSettings() {
            return readTextCapped(new File(run, SETTINGS_FILE), MAX_SETTINGS_BYTES);
        }

        public String readWatchMaterialIdentity() {
            return readMaterialIdentity();
        }

        public String readScanState() {
            return readTextCapped(new File(run, SCAN_FILE), MAX_SCAN_BYTES);
        }

        public String readBondCache() {
            return readTextCapped(new File(run, "wallet.bonds.json"), MAX_BONDS_BYTES);
        }

        public String readStakingCache() {
            File f = new File(run, "wallet.staking.json");
            if (!f.isFile()) return null; // genuinely absent ("" -> not present)
            String s = readTextCapped(f, MAX_STAKING_BYTES);
            // Existing but unreadable or larger than the reader bound is NOT "absent": hand the
            // parser a malformed sentinel so the ledger cross-check fails closed (KEEP_PREVIOUS)
            // instead of publishing a zero staking-immature bucket (security-review fix).
            return s == null ? "{" : s;
        }

        public void writeScanState(String json) {
            if (json == null) return;
            // The guard and the atomic write are one critical section with performWipe's
            // deletions (decisionLock): an in-flight cycle can never recreate the file after a
            // wipe deleted it (review fix).
            synchronized (decisionLock) {
                if (wipePending || enrolling || cycleGeneration != materialGeneration) return;
                if (!WatchRpcClient.writeAtomicTmp(new File(run, SCAN_FILE), json, SCAN_TMP)) {
                    logThrottled("checkpoint write failed (run/watch.scan.json)", 60000L);
                }
            }
        }

        public void writeSnapshot(String json) {
            if (json == null) return;
            synchronized (decisionLock) {
                if (wipePending || enrolling || cycleGeneration != materialGeneration) return;
                if (!WatchRpcClient.writeAtomicTmp(new File(run, SNAPSHOT_FILE), json, SNAPSHOT_TMP)) {
                    logThrottled("snapshot write failed (run/watch.snapshot.json)", 60000L);
                }
            }
        }

        public void log(String message) {
            storeLog(message);
        }
    }

    /**
     * Identity of the wallet the watch-only material belongs to: the public v2 header prefix
     * of the PRIMARY wallet (data/wallet/z0-wallet.json), the same basis the dashboard binds
     * in run/watch.json and the ViewVault envelope. The watch-only wallet created by
     * `z0-wallet create-watch` has its own random salt, so its header identity is NOT the
     * signing wallet's identity (review fix: checking it wiped every real enrolment). The
     * watch-only material must still exist and carry a readable v2 header. "" when absent.
     */
    private String readMaterialIdentity() {
        String watchPrefix = readPrefix(new File(base, WATCH_WALLET_REL), HEADER_PREFIX_BYTES);
        if (watchPrefix == null || watchPrefix.isEmpty()) return "";
        if (WatchPolicy.identityFromWalletHeaderPrefix(watchPrefix).isEmpty()) return "";
        String primaryPrefix = readPrefix(new File(base, PRIMARY_WALLET_REL), HEADER_PREFIX_BYTES);
        if (primaryPrefix == null || primaryPrefix.isEmpty()) return "";
        return WatchPolicy.identityFromWalletHeaderPrefix(primaryPrefix);
    }

    /**
     * Read only the first maxBytes of a (possibly large) wallet file. The public v2 header sits
     * at the start of the JSON; readTextCapped rejects files larger than its cap, which would
     * reject every real wallet file (emulator finding: material identity was always empty).
     */
    private static String readPrefix(File f, int maxBytes) {
        if (f == null || !f.isFile() || maxBytes <= 0) return null;
        try (FileInputStream in = new FileInputStream(f)) {
            byte[] buf = new byte[Math.min(maxBytes, 8192)];
            int n = in.read(buf, 0, Math.min(buf.length, maxBytes));
            if (n <= 0) return "";
            return new String(buf, 0, n, StandardCharsets.UTF_8);
        } catch (Throwable t) {
            return null;
        }
    }

    // ---------------------------------------------------------------- helpers / logging

    /** Append one line to logs/service.log (or logs/watch.log fallback): never any secret. */
    private void storeLog(String msg) {
        String line = stamp() + " watch: " + msg + "\n";
        try {
            File f = new File(logs, "service.log");
            try (FileOutputStream os = new FileOutputStream(f, true)) {
                os.write(line.getBytes(StandardCharsets.UTF_8));
            }
        } catch (Throwable ignored) {
        }
    }

    private void logThrottled(String msg, long windowMs) {
        long now = SystemClock.elapsedRealtime();
        if (msg != null && msg.equals(lastCycleLog) && now - lastCycleLogMs < windowMs) return;
        lastCycleLog = msg;
        lastCycleLogMs = now;
        storeLog(msg);
    }

    private static String stamp() {
        return new java.text.SimpleDateFormat("yyyy-MM-dd HH:mm:ss", java.util.Locale.US).format(new java.util.Date());
    }

    private static String shortErr(Throwable t) {
        if (t == null) return "unknown error";
        String m = t.getMessage();
        String s = t.getClass().getSimpleName() + (m == null || m.isEmpty() ? "" : ": " + m);
        if (s.length() > 160) s = s.substring(0, 160);
        return s.replaceAll("[\\p{Cntrl}]+", " ");
    }

    private static void deleteQuiet(File f) {
        try {
            if (f != null && f.exists()) f.delete();
        } catch (Throwable ignored) {
        }
    }

    private static String readStreamCapped(java.io.InputStream in, int maxBytes) {
        if (in == null) return "";
        try {
            ByteArrayOutputStream bo = new ByteArrayOutputStream();
            byte[] buf = new byte[8192];
            int r;
            while ((r = in.read(buf)) > 0) {
                bo.write(buf, 0, r);
                if (bo.size() > maxBytes) return "";
            }
            return new String(bo.toByteArray(), StandardCharsets.UTF_8);
        } catch (Throwable t) {
            return "";
        } finally {
            try {
                in.close();
            } catch (Throwable ignored) {
            }
        }
    }

    private static String readTextCapped(File f, int maxBytes) {
        if (f == null || !f.isFile()) return null;
        try (FileInputStream in = new FileInputStream(f)) {
            ByteArrayOutputStream bo = new ByteArrayOutputStream();
            byte[] buf = new byte[4096];
            int r;
            while ((r = in.read(buf)) > 0) {
                bo.write(buf, 0, r);
                if (bo.size() > maxBytes) return null;
            }
            return new String(bo.toByteArray(), StandardCharsets.UTF_8);
        } catch (Throwable t) {
            return null;
        }
    }

    /** In-place bounded log rotation (same inode, so the child's append handle stays valid). */
    private static void rotateIfBig(File f, long max) {
        try {
            long len = f.length();
            if (!f.exists() || len <= max) return;
            byte[] all = new byte[(int) Math.min(len, 8L * 1024L * 1024L)];
            int off = 0;
            try (FileInputStream in = new FileInputStream(f)) {
                int r;
                while (off < all.length && (r = in.read(all, off, all.length - off)) > 0) off += r;
            }
            int keepFrom = off - (int) (max / 2);
            if (keepFrom < 0) keepFrom = 0;
            while (keepFrom < off && all[keepFrom] != '\n') keepFrom++;
            if (keepFrom < off) keepFrom++;
            try (FileOutputStream os = new FileOutputStream(f, false)) {
                os.write(all, keepFrom, off - keepFrom);
            }
        } catch (Throwable ignored) {
        }
    }
}
