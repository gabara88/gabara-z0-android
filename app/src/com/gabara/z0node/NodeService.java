package com.gabara.z0node;

import android.app.ActivityManager;
import android.app.AlarmManager;
import android.app.Notification;
import android.app.NotificationChannel;
import android.app.NotificationManager;
import android.app.PendingIntent;
import android.app.Service;
import android.content.Context;
import android.content.Intent;
import android.content.IntentFilter;
import android.content.SharedPreferences;
import android.net.ConnectivityManager;
import android.net.Network;
import android.net.NetworkRequest;
import android.net.wifi.WifiManager;
import android.os.BatteryManager;
import android.os.Build;
import android.os.IBinder;
import android.os.PowerManager;
import android.os.StatFs;
import android.os.SystemClock;
import android.system.Os;
import android.system.OsConstants;

import org.json.JSONArray;
import org.json.JSONObject;

import java.io.BufferedReader;
import java.io.ByteArrayOutputStream;
import java.io.File;
import java.io.FileInputStream;
import java.io.FileOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.io.InputStreamReader;
import java.io.OutputStream;
import java.net.HttpURLConnection;
import java.net.URL;
import java.nio.charset.StandardCharsets;
import java.security.MessageDigest;
import java.security.SecureRandom;
import java.text.SimpleDateFormat;
import java.util.ArrayList;
import java.util.Collections;
import java.util.Date;
import java.util.LinkedHashMap;
import java.util.LinkedHashSet;
import java.util.List;
import java.util.Locale;
import java.util.Map;

/**
 * Z0 Node foreground service: runs and watches the z0 node (z0d, which starts z0-voter itself),
 * the read-only web dashboard and the update checker, with a persistent notification, a partial
 * wake lock and a Wi-Fi lock. All state lives in the app's private files dir (files/z0):
 *
 *   files/z0/bin/    z0d  z0-voter  z0-dashboard  z0-updater   (copied from the APK assets)
 *   files/z0/data/   chain store + network bundle + voter key + rpc-token
 *   files/z0/logs/   z0d.log  dashboard.log  updater.log  service.log
 *   files/z0/run/    dashboard-token  updates.json  manager.state  storage.stat
 *
 * Watchdog duties of the loop (every 2 s): start missing processes (rate limited), kill duplicate
 * processes, RPC health check (3 min without an answer -> restart node), chain-stall detection
 * (height unchanged for 15 min -> restart node), thermal / battery / storage monitoring, log
 * rotation, update check every 6 h. Journals are never deleted: restarts reuse the same files.
 */
public class NodeService extends Service {
    public static final String ACTION_START = "com.gabara.z0node.START";
    public static final String ACTION_STOP = "com.gabara.z0node.STOP";
    /** WP2 C2 (F085/F027): set by WatchdogReceiver so a racing alarm can never clear a user stop. */
    static final String EXTRA_ALARM = "com.gabara.z0node.ALARM";
    private static final String CHANNEL = "z0node";
    private static final int NOTIF_ID = 1;

    // The voter's own HTTP endpoint (z0d runs z0-voter, which answers on this host:port for
    // wallet pairing). Loopback by default: nothing of the node answers on the Wi-Fi interface.
    // An owner who really wants to pair a wallet over the LAN can put "<tablet-lan-ip>:39771"
    // (no scheme, no spaces) in files/z0/run/voter.addr; z0-voter then listens on 0.0.0.0:39771.
    private static final String VOTER_ADDR_DEFAULT = "127.0.0.1:39771";
    private static final String APP_UPDATE_DEFAULT_SOURCE = "gabara88/gabara-z0-android";
    // Acceptance-test hook: files/z0/run/storage.sim-mb, when present and a non-negative
    // integer, replaces the real free-space reading (MB) so the storage tiers, the low-storage
    // stop and the recovery above 8 GB can be exercised without filling the device. Never
    // created by the app; removing the file restores the real StatFs value.
    private static final String STORAGE_SIM_FILE = "storage.sim-mb";
    private static final String[] SEEDS = {
            "--seed", "seed1.z0.network:9931#046abab4f4ff9fd8d494b9a8edee4dae69d51da753406020c064d5b470fcfe43",
            "--seed", "seed2.z0.network:9931#45afacfa78de89d4cdebde41898beedc074e0b4a9027f25534728162dac4ef08",
            "--seed", "seed3.z0.network:9931#4e7e82b8f015d75876fedfc2a20dbac540831b00aadfde2646dfce06d9504bad",
    };
    // Storage protection (free MB on the volume that holds the data dir): warnings at 30/20/10/5 GB,
    // a graceful z0d stop below 5 GB (SIGTERM, journal intact) and a hold until free >= 8 GB.
    private static final long[] STORAGE_TIERS_MB = {30L * 1024, 20L * 1024, 10L * 1024, 5L * 1024};
    private static final String[] STORAGE_TIER_NAMES = {"30 GB", "20 GB", "10 GB", "5 GB"};
    private static final long LOW_STORAGE_STOP_MB = 5L * 1024;
    private static final long LOW_STORAGE_RESUME_MB = 8L * 1024;
    private static final long TIER_HYSTERESIS_MB = 1024;
    // (rc11) No hardcoded growth fallback: until the history has a real measured window the
    // logical estimate stays unset ("pending") and the dashboard shows its sync/collecting state.
    // Version-2 allocated-space history (StoragePolicy): the data directory is lstat-scanned
    // at most once a minute from the 30 s storage tick, and a sample is appended every 10 min
    // to run/storage.alloc.history (last 24 h of the newest mount, at most 200 lines). The old
    // logical-size history (run/storage.history) keeps being written for compatibility; the two
    // schemas are never mixed.
    private static final String STORAGE_ALLOC_HISTORY = "storage.alloc.history";
    // v3.2.0: the dashboard writes run/storage.fill-since (Unix seconds) the first time it observes
    // the retention window full AND a reclaim pass; the post-fill forecast window is computed over
    // v2 samples whose wall time is at/after that marker. Ignored when older than 7 days, in the
    // future, or when the mount changed (no samples after it on the current mount).
    private static final String STORAGE_FILL_SINCE_FILE = "storage.fill-since";
    private static final long FILL_SINCE_MAX_AGE_SECS = 7L * 86400L;
    private static final long STORAGE_ALLOC_SAMPLE_MS = 10L * 60 * 1000;
    private static final long STORAGE_SCAN_EVERY_MS = 60L * 1000;
    private static final int STORAGE_ALLOC_MAX_LINES = 200;

    File base, bin, data, logs, run;

    // WP2 C2 (F085): start/stop state machine. `stopped` is written under loopLock (ACTION_STOP,
    // ctl stop-all, onDestroy, onStartCommand) and read everywhere; `loop` is the live watchdog
    // thread (guarded by loopLock), null when no loop is running. A loop that exits while
    // !stopped restarts itself in runLoopEntry's finally block, so the service is never left
    // foreground without a live watchdog loop.
    private final Object loopLock = new Object();
    private volatile boolean stopped = true;
    private Thread loop;
    // WP2 C2 review (G1): set under loopLock when the loop parked on an unsupported CPU
    // architecture; the runLoopEntry finally-restart never restarts a parked loop (terminal
    // until the next ACTION_START starts a fresh one).
    private boolean loopTerminal = false;
    // WP2 C2 review (G2): incremented under loopLock on every ACTION_START. The ACTION_STOP
    // worker and the ctl stop-all teardown capture it synchronously and skip the teardown when
    // a newer start arrived in the meantime.
    private long startGen = 0;
    private PowerManager.WakeLock wake;
    private WifiManager.WifiLock wifi;
    private ConnectivityManager.NetworkCallback netCb;
    private long lastNetLog = 0;

    // watchdog state
    private int lastHeight = -1;
    private long lastHeightChange = 0;
    private int rpcFails = 0;
    private long firstSeenZ0d = 0;
    // WP2 C2 (F031/F058/F080/F081/F104/F105): the z0d automatic-restart budget (5 restarts per
    // 10 min, no clear shortcut, monotonic "since service start" counter) and the single-SIGTERM
    // rule (one SIGTERM per z0d process identified by pid + /proc starttime).
    private final WatchdogPolicy watchdog = new WatchdogPolicy();
    private final List<Long> dashRestarts = new ArrayList<>();
    private long lastStallNoPeerLog = 0;
    private long lastStateFailLog = 0;
    private long lastUpdater = 0;
    private long lastStorageWarn = 0;
    private int lastThermal = -1;
    private long lastNotif = 0;
    private long lastStateWrite = 0;
    private long assetStamp = -1;
    // v3.0.0 asset / core migration (run/migration-v3.json) and first-replay progress.
    private static final String MIGRATION_FILE = "migration-v3.json";
    private static final long MIGRATION_SPACE_MARGIN_BYTES = 256L * 1024 * 1024;
    private static final long REPLAY_PROGRESS_TIMEOUT_MS = 60L * 60 * 1000;
    private static final long REPLAY_LOG_FRESH_MS = 30L * 60 * 1000;
    private boolean freshInstall = false;
    // WP2 C3 (F024): the install origin proven by persisted files (run/install.json, run/migration-v3.json)
    // for the migration in progress; never the in-memory freshInstall flag.
    private boolean migrationFreshOrigin = false;
    private volatile String coreVersion = "";
    private volatile String coreRunningVersion = "";
    private volatile boolean migrationBlocked = false;
    private String migrationBlockedReason = "";
    private String migrationNoteLogged = "";
    // WP2 C2 fix round 2: the log dedup for identical repeated blocks / deferrals lives in its
    // own fields, separate from the state fields cleared at the start of every retry attempt
    // (so the pending state never shows a stale blocked reason / note, yet a block that repeats
    // every 60 s is still logged only once).
    private String migrationLastBlockLogged = "";
    private String migrationLastDeferLogged = "";
    private long migrationRetryAt = 0;
    // Throttle for refreshMigrationProgress() (heartbeat + pending state during staging/verify).
    private long lastMigrationRefresh = 0;
    // WP2 C3 (F146): leftover wallet/prover processes are signalled once per pid (bounded wait 15 s).
    // WP2 C3 review: per attempt only — stopForMigration() resets these three at the start of
    // every attempt, so each attempt gives newly seen pids the full 15 s and signals a reused
    // pid again (walletStopPids is keyed by pid within one attempt only).
    private boolean walletStopSignalled = false;
    private long walletStopSignalledAt = 0;
    private final java.util.Set<Integer> walletStopPids = new java.util.HashSet<>();
    // WP2 C3 (F025): a ctl restart asked for during a healthy z0d replay is deferred once and
    // applied when the replay ends.
    private boolean pendingCtlRestart = false;
    private volatile boolean replayActive = false;
    private volatile int replayPercent = -1;
    // WP2 C3 review (F025): the z0d process whose own log output is watched for the replay/open
    // state. logs/z0d.log is appended across restarts, so the previous process's "height" and
    // "RPC on" lines must not count as this process's store-open confirmation: replayLogFrom is
    // the byte offset where the current process's output starts (-1 = unknown start, an adopted
    // z0d: the whole log tail decides, the legacy rule). z0dSpawnLogFrom is the log length
    // recorded just before z0d was spawned, handed to the next pid seen. z0dOpenConfirmed turns
    // true once this process wrote its own "height H (replayed R blocks)" / "RPC on http" line
    // or answered getinfo: until then a freshly spawned z0d is treated as not yet open (it may
    // be in the first ~1% of a replay, which prints no loading line), so a ctl restart waits
    // instead of SIGTERMing a replaying node.
    private int replayLogPid = 0;
    private long replayLogFrom = -1;
    private long z0dSpawnLogFrom = -1;
    private boolean z0dOpenConfirmed = false;
    // WP2 C1 (F107): run/replay-pending.json is written by the migration that replaces z0d /
    // run/core-version with a NEW core (never on a fresh install) and deleted when that first
    // replay completes. replayKind is "first_after_update" when the replay started with the
    // marker present, else "restart" (an unclean stop; the marker is kept across a crash so the
    // next replay is still the first after the update); "" when no replay runs.
    private static final String REPLAY_PENDING_FILE = "replay-pending.json";
    private boolean replaySawActive = false;
    private volatile String replayKind = "";
    private int lastReplayPercent = -1;
    private long lastReplayProgressAt = 0;
    private long lastReplayWarnAt = 0;
    private int lastReplayedBlocks = -1;
    private int bootCounter = 0;
    private long votedAtStart = 0;
    private volatile boolean netAvailable = true;
    // storage protection state
    private final boolean[] tierWarned = new boolean[STORAGE_TIERS_MB.length];
    private volatile String lowWarn = "";
    private long lastDataMissingLog = 0;
    private long lastLowLog = 0;
    // Storage accounting v2 (StoragePolicy/StorageScan): the latest allocation reading of the
    // data directory (null when the last scan failed: reported as unavailable, never as a stale
    // or partial number) and the last scan time on the monotonic clock.
    private StorageScan.Snapshot allocSnap = null;
    private String allocError = "";
    private String allocErrorLogged = "";
    // WP2 C3 (A4): storageEstimate() logs an internal error once instead of returning an empty object silently.
    private boolean storageEstErrorLogged = false;
    private long lastAllocScanAt = 0;
    // last computed telemetry, persisted across ticks: the RPC check (every 5th tick), the
    // thermal/battery/storage check (every 15th) and the state writer (every 15th) run on
    // different ticks, so the writer must read these fields rather than that tick's locals.
    private boolean stateRpcOk = false;
    private int stateHeight = -1;
    // rc11 / WP2 C1: chain-tip freshness for the native node screen's synchronisation card.
    // Structured samples from getinfo (peers.count / peers.outbound, top-level version/height)
    // and getstallreport (top-level tip_age / stalled). -1 = no sample: the values are cleared on
    // any failed getinfo/getstallreport and when z0d exits, never carried over (F017/F045).
    private int statePeers = -1;
    private int statePeersOut = -1;
    private int stateTipAge = -1;
    private int stateStalled = -1;
    // Epoch seconds of the last successful getinfo sample (0 = none).
    private volatile long rpcSampleAt = 0;
    private int stateThermal = -1;
    private float stateBatTemp = -1f;
    private long stateFreeMb = -1;
    // Android 16's app sandbox cannot read /proc/stat, /proc/uptime or run dumpsys, so the
    // battery/thermal/uptime/CPU telemetry comes from the Java APIs here and is written to
    // run/manager.state; the dashboard merges it into its status and soak.jsonl.
    private double stateCpuPct = -1;
    private long lastCpuTicks = -1;
    private long lastCpuAt = 0;
    private int stateBatLevel = -1;
    private String stateBatStatus = "";
    private boolean stateUsb = false;
    private boolean stateAc = false;
    private long stateUptime = 0;
    private long stateZ0dUp = -1, stateVoterUp = -1, stateDashUp = -1, stateMinerUp = -1;
    // WP2 C2 (F108): the pid each uptime sample belongs to and when the sample was taken (epoch
    // seconds). The dashboard uses a sample only when its pid matches the live process and the
    // sample is fresh (<= 45 s), so a respawned process never shows the old uptime.
    private int stateZ0dPid = 0, stateVoterPid = 0, stateDashPid = 0, stateMinerPid = 0;
    private long stateZ0dUpAt = 0, stateVoterUpAt = 0, stateDashUpAt = 0, stateMinerUpAt = 0;
    private long lastAppUpdater = 0;
    // Optional pool miner (disabled by default): run/miner.want enables it, run/miner.json
    // configures it. WP2 C2 (F034/F090): the guard/state machine (MinerGuard) decides pause,
    // stop and start; the single-SIGTERM stop record lives here.
    private final MinerGuard minerGuard = new MinerGuard();
    // WP2 C2 review (G3): the running service's miner guard, used by the static restore
    // quiesce (quiesceForRestore) through killMinerExpected() so a restore kill of z0-miner is
    // never counted as a miner crash on the next restart.
    private static volatile MinerGuard sMinerGuard;
    // v3.2.0 Phase 1: the isolated read-only live-balance scanner (WatchMonitor owns the
    // watch-only z0-wallet-rpc on 127.0.0.1:9941 and writes run/watch.snapshot.json). Null until
    // onCreate; static so the bridge hooks (watchWake/watchWipe) and the static restore quiesce
    // can reach the running service.
    private static volatile WatchMonitor sWatch;
    // v3.2.0 Phase 2: Android wallet-alert delivery. A z0-alerts poller thread inside the
    // foreground service polls the loopback dashboard (GET /api/alerts/outbox?after=<cursor>),
    // posts through WalletAlerts using the pure WalletAlertsPolicy.deliver orchestration and
    // acknowledges delivered seqs plus the real notification permission/blocked state
    // (POST /api/alerts/ack). Cursor, delivered ids and pending acks live in SharedPreferences
    // "z0_alerts" so they survive a service/app restart (no duplicate notifications). Nothing
    // sensitive is stored there: seq numbers, opaque dedupe ids, category booleans and
    // permission strings only — never amounts or event text. The CSRF token stays in memory.
    private static volatile NodeService sRunning;
    private static final String ALERTS_PREFS = "z0_alerts";
    private static final String ALERTS_PREF_LAST_SEQ = "last_seq";
    private static final String ALERTS_PREF_ACKED_SEQ = "acked_seq";
    private static final String ALERTS_PREF_DELIVERED = "delivered_ids";
    private static final String ALERTS_PREF_UNACKED = "unacked_delivered";
    private static final String ALERTS_PREF_CATEGORIES = "categories";
    private static final String ALERTS_PREF_NOTIFICATIONS = "notifications";
    private static final String ALERTS_PREF_PERMISSION = "permission";
    private static final String ALERTS_PREF_BLOCKED = "system_blocked";
    private static final String ALERTS_PREF_LAST_POLL_OK = "last_poll_ok_at";
    private static final String ALERTS_PREF_LAST_ACK_OK = "last_ack_ok_at";
    private static final String ALERTS_ORIGIN = "http://127.0.0.1:8080";
    private static final int ALERTS_CONNECT_MS = 1500;
    private static final int ALERTS_READ_MS = 15000;
    private static final int ALERTS_OUTBOX_MAX_BYTES = 256 * 1024;
    private static final int ALERTS_PAGE_MAX_BYTES = 4 * 1024 * 1024;
    private static final long ALERTS_POLL_BUSY_MS = 2000L;
    private static final long ALERTS_POLL_IDLE_MS = 10000L;
    private static final long ALERTS_POLL_NONET_MS = 30000L;
    private static final long ALERTS_BACKOFF_MIN_MS = 10000L;
    private static final long ALERTS_BACKOFF_MAX_MS = 60000L;
    private static final long ALERTS_ACK_HEARTBEAT_MS = 60000L;
    private static final int ALERTS_POLL_FAIL = 0, ALERTS_POLL_IDLE = 1, ALERTS_POLL_BUSY = 2;
    private final Object alertsWake = new Object();
    private boolean alertsWakeFlag = false;
    private Thread alertsThread;
    private volatile boolean alertsPaused = false; // set while a migration owns the services
    private volatile String alertsCsrf = "";       // per-dashboard-process CSRF token (memory only)
    private volatile String alertsCsrfToken = "";  // dashboard token the cached CSRF belongs to
    private long alertsFailLogged = 0L;
    private long minerStopPid = 0, minerStopAt = 0, lastMinerWaitLog = 0;
    private volatile String appVersion = "?";
    private volatile String voterAddrLogged = "";
    private long lastSimLogged = -1;
    // Per-install random host id (run/machine-id, 0600, never backed up), passed to every
    // child process as Z0_MACHINE_ID so the vote journal binds to this installation
    // (patches/android-journal-safety.patch).
    private volatile String machineId = "";
    // Restore quiescence: the watchdog tick and quiesceForRestore() are mutually exclusive via
    // SUPERVISE_LOCK + quiescing, so no tick can spawn z0d/z0-dashboard while a restore runs.
    private static final Object SUPERVISE_LOCK = new Object();
    private static volatile boolean quiescing = false;
    private static volatile File sRunDir, sLogFile;
    private boolean restorePendingLogged = false;

    @Override
    public void onCreate() {
        super.onCreate();
        base = new File(getFilesDir(), "z0");
        // rc11: a fresh installation is one whose app data directory did not exist before this
        // first start. Recorded once in run/install.json; Storage Saver's default-on automatic
        // activation only ever arms for fresh installations (upgrades stay untouched).
        freshInstall = !base.exists();
        bin = new File(base, "bin");
        data = new File(base, "data");
        logs = new File(base, "logs");
        run = new File(base, "run");
        bin.mkdirs();
        data.mkdirs();
        logs.mkdirs();
        run.mkdirs();
        // WP2 C2 (F084): a process killed mid-write may leave a stale temp file behind.
        // writeTextAtomic names its temp <file>.<tid>.<hex>.v3tmp (unique per call), so the
        // cleanup matches the ".v3tmp" suffix in run/ and only removes files older than 60 s
        // (never a temp that is being written right now).
        cleanupRunTmps();
        // WP4 F147/F100: a service start means no app update is pending any more (the install
        // either did not happen or the app was replaced); clear the install-pending marker,
        // drop a success outcome, and delete leftover verified update files once the installed
        // versionCode reached the version recorded in update.apk.verified.
        try {
            new File(run, "update.pending").delete();
            File instOut = new File(run, "app-update-install.json");
            if (instOut.isFile() && readText(instOut).contains("\"ok\":true")) instOut.delete();
            AppUpdate.cleanupInstalledUpdateFiles(new File(base, "updates"), appVersionCode());
        } catch (Throwable ignored) {
        }
        sMinerGuard = minerGuard;
        sRunDir = run;
        sRunning = this;
        sLogFile = new File(logs, "service.log");
        machineId = ensureMachineId();
        // v3.2.0 Phase 1: construct the watch-only live-balance monitor (no threads or processes
        // yet: it starts from runLoop once the bundled files have migrated and before any read).
        try {
            sWatch = new WatchMonitor(getApplicationContext(), base, run, data, logs, bin, machineId);
        } catch (Throwable t) {
            sWatch = null;
            log("watch monitor init failed: " + t);
        }
        appVersion = readAppVersion();
        writeText(new File(run, "app-version"), appVersion + "\n");
        try {
            // run/install.json: written on first start; an existing fresh:true entry recorded by
            // a DIFFERENT app version is an in-place update and is rewritten to fresh:false (an
            // upgraded installation is never fresh). BackupManager writes fresh:false after a
            // restore; a missing install.json is treated as fresh by BackupZip.isFreshInstall.
            File inst = new File(run, "install.json");
            String cur = null;
            if (inst.exists()) {
                try {
                    cur = new String(readAllBytes(inst), StandardCharsets.UTF_8);
                } catch (Throwable ignored) {
                }
            }
            String next = BackupPolicy.installJsonForStart(cur, !freshInstall, appVersion, System.currentTimeMillis() / 1000);
            if (next != null) writeText(inst, next + "\n");
        } catch (Throwable ignored) {
        }

        loadTierState();
        // Ensure the app-specific external dirs exist on every volume (the microSD card path is
        // recorded in run/volumes.txt for the sdcard migration script). Harmless if there is none.
        try {
            File[] vols = getExternalFilesDirs(null);
            StringBuilder vb = new StringBuilder();
            if (vols != null) for (File v : vols) if (v != null) vb.append(v.getAbsolutePath()).append('\n');
            writeText(new File(run, "volumes.txt"), vb.toString());
        } catch (Throwable ignored) {
        }

        createChannel();
        acquireLocks();
        registerNetwork();
        // v3.0.0: the bundled binaries and network bundle are staged, verified and applied by the
        // migration (runMigrationV3) on the watchdog thread BEFORE the node is started; never on
        // the main thread and never before the old processes are stopped gracefully.
        log("service created (Gabara Z0 Node " + appVersion + ", Android SDK " + Build.VERSION.SDK_INT + ", fresh install: " + freshInstall + ")");
    }

    /**
     * CPU % of z0d (delta of utime+stime from /proc/&lt;pid&gt;/stat over the last sample) and the
     * uptimes of z0d, z0-voter, z0-dashboard and z0-miner from their /proc/&lt;pid&gt;/stat start
     * times against SystemClock.elapsedRealtime(). Anything unreadable stays -1 and is simply
     * omitted. WP2 C2 (F108/A4): every uptime sample records the pid it belongs to and the wall
     * time it was taken; when z0d is absent the z0d CPU value is cleared (never a stale value).
     */
    private void batterySample(int z0dPid) {
        long nowMs = SystemClock.elapsedRealtime();
        long wall = System.currentTimeMillis() / 1000;
        stateUptime = nowMs / 1000;
        stateZ0dUp = stateVoterUp = stateDashUp = stateMinerUp = -1;
        stateZ0dPid = stateVoterPid = stateDashPid = stateMinerPid = 0;
        stateZ0dUpAt = stateVoterUpAt = stateDashUpAt = stateMinerUpAt = 0;
        long[] z = z0dPid != 0 ? procStat(z0dPid) : null;
        if (z != null) {
            stateZ0dUp = nowMs / 1000 - z[1] / 100;
            stateZ0dPid = z0dPid;
            stateZ0dUpAt = wall;
            if (lastCpuTicks >= 0 && nowMs - lastCpuAt >= 1000) {
                long dt = nowMs - lastCpuAt;
                long dticks = z[0] - lastCpuTicks;
                if (dticks >= 0) stateCpuPct = Math.round(dticks * 1000.0 / dt * 100.0) / 100.0;
            }
            lastCpuTicks = z[0];
            lastCpuAt = nowMs;
        } else {
            // WP2 C2 (A4): no z0d -> no stale z0d CPU percentage
            stateCpuPct = -1;
            lastCpuTicks = -1;
            lastCpuAt = 0;
        }
        List<Integer> v = pidsOf("z0-voter");
        if (!v.isEmpty()) {
            long[] s = procStat(v.get(0));
            if (s != null) {
                stateVoterUp = nowMs / 1000 - s[1] / 100;
                stateVoterPid = v.get(0);
                stateVoterUpAt = wall;
            }
        }
        List<Integer> d = pidsOf("z0-dashboard");
        if (!d.isEmpty()) {
            long[] s = procStat(d.get(0));
            if (s != null) {
                stateDashUp = nowMs / 1000 - s[1] / 100;
                stateDashPid = d.get(0);
                stateDashUpAt = wall;
            }
        }
        List<Integer> mn = pidsOf("z0-miner");
        if (!mn.isEmpty()) {
            long[] s = procStat(mn.get(0));
            if (s != null) {
                stateMinerUp = nowMs / 1000 - s[1] / 100;
                stateMinerPid = mn.get(0);
                stateMinerUpAt = wall;
            }
        }
    }

    /** {utime+stime, starttime} in clock ticks (USER_HZ 100) from /proc/&lt;pid&gt;/stat, or null. */
    private static long[] procStat(int pid) {
        try {
            String s = new String(readAllBytes(new File("/proc/" + pid + "/stat")), StandardCharsets.UTF_8);
            int k = s.lastIndexOf(')');
            if (k < 0) return null;
            String[] f = s.substring(k + 1).trim().split("\\s+");
            // f[0] = state (field 3), so field n is f[n - 3]: utime 14, stime 15, starttime 22
            if (f.length < 20) return null;
            long ticks = Long.parseLong(f[11]) + Long.parseLong(f[12]);
            long start = Long.parseLong(f[19]);
            return new long[]{ticks, start};
        } catch (Throwable t) {
            return null;
        }
    }

    /** "versionName (versionCode)" of the installed app, e.g. "2.2.0 (29)". */
    private String readAppVersion() {
        try {
            android.content.pm.PackageInfo pi = getPackageManager().getPackageInfo(getPackageName(), 0);
            String name = pi.versionName == null ? "?" : pi.versionName;
            return name + " (" + pi.versionCode + ")";
        } catch (Throwable t) {
            return "?";
        }
    }

    /** Voter endpoint: files/z0/run/voter.addr if it is a valid host:port, else loopback. */
    private String voterAddr() {
        String addr = VOTER_ADDR_DEFAULT;
        try {
            String s = readText(new File(run, "voter.addr")).trim();
            if (!s.isEmpty() && s.length() <= 64 && s.indexOf(':') > 0 && s.indexOf(' ') < 0
                    && s.indexOf('\n') < 0 && s.indexOf('\r') < 0 && s.indexOf('\t') < 0) {
                addr = s;
            }
        } catch (Throwable ignored) {
        }
        if (!addr.equals(voterAddrLogged)) {
            voterAddrLogged = addr;
            log("voter endpoint " + addr + (addr.equals(VOTER_ADDR_DEFAULT) ? " (loopback only)" : " (from run/voter.addr)"));
        }
        return addr;
    }

    @Override
    public int onStartCommand(Intent intent, int flags, int startId) {
        String action = intent == null ? null : intent.getAction();
        if (ACTION_STOP.equals(action)) {
            // WP2 C2 (F085): the stop flag is set synchronously under loopLock; a live loop
            // re-checks it and exits, and runLoopEntry never restarts a stopped loop. The start
            // generation is captured here so a later ACTION_START (G2) cancels this teardown.
            final long gen;
            synchronized (loopLock) {
                stopped = true;
                gen = startGen;
            }
            // v3.2.0 Phase 2: wake the alert delivery poller so it exits promptly and cleanly
            // (its cursor, delivered ids and pending acks are already in SharedPreferences).
            wakeAlertsPoller();
            // Manual "Stop All Services": remember the choice so the watchdog alarm, the boot
            // receiver and START_STICKY do not restart the services by themselves. Opening the
            // app again (ACTION_START) clears the marker and starts everything normally.
            writeText(new File(run, "user-stopped"), "1\n");
            cancelWatchdogAlarm();
            // WP2 C1 (F046): take SUPERVISE_LOCK around killAll + the terminal state so an
            // in-flight tick cannot spawn z0d again after killAll; leave a terminal manager.state
            // (pids 0, stopped true, offline) so the native screen and the dashboard show
            // Stopped at once, and remove the keeper files. The lock can be held by an in-flight
            // tick (RPC timeouts), so the work runs on a worker thread, never on the main thread
            // (ANR risk); the stop flag and the user-stopped marker are set synchronously above.
            // WP2 C2 review (G2): an ACTION_START that arrives while this worker waits for the
            // lock sets stopped=false and bumps startGen; the worker then skips killAll / the
            // terminal state / the keeper-file deletion / stopForeground / stopSelf entirely
            // (the new start owns the service). stopForeground/stopSelf run in finally only
            // when the service is still stopped with the same generation; repeated ACTION_STOPs
            // stay idempotent. WP2 C2 fix round 2: the final check and stopForeground/stopSelf
            // run on the main looper (serialized with onStartCommand, like ctl stop-all) and
            // stopSelf(startId) only stops this stop's own start, so an ACTION_START can never
            // be caught between the check and the stop.
            final int stopStartId = startId;
            Thread stopper = new Thread(() -> {
                try {
                    synchronized (SUPERVISE_LOCK) {
                        boolean proceed;
                        boolean killed = false;
                        synchronized (loopLock) {
                            proceed = stopped && gen == startGen;
                        }
                        if (proceed) {
                            killAll();
                            killed = true;
                        }
                        synchronized (loopLock) {
                            proceed = proceed && stopped && gen == startGen;
                        }
                        if (proceed) {
                            writeFinalStoppedState();
                            deleteKeeperFiles();
                        } else if (killed) {
                            // v3.2.0 Phase 1: a newer ACTION_START superseded this stop after
                            // killAll had already stopped the live-balance monitor: bring its
                            // worker back (the service keeps running).
                            reviveWatchAfterCancelledStop();
                        }
                    }
                } catch (Throwable t) {
                    log("stop-all error: " + t);
                } finally {
                    // WP2 C2 fix round 2: main looper (serialized with onStartCommand) +
                    // stopSelf(stopStartId): an ACTION_START that arrives before the check bumps
                    // startGen/stopped and cancels the stop, and one that arrives after is a
                    // newer start id that stopSelf(stopStartId) cannot stop.
                    new android.os.Handler(getMainLooper()).post(() -> {
                        boolean stopNow;
                        synchronized (loopLock) {
                            stopNow = stopped && gen == startGen;
                        }
                        if (stopNow) {
                            try {
                                stopForeground(true);
                            } catch (Throwable ignored) {
                            }
                            stopSelf(stopStartId);
                        }
                    });
                }
            }, "z0-stop-all");
            stopper.start();
            return START_NOT_STICKY;
        }
        // WP2 C2 (F085/F027): a racing 15-min alarm or a START_STICKY restart must never clear
        // the owner's "Stop all services" marker. The alarm is tagged EXTRA_ALARM; the check and
        // the marker delete happen on the main thread (single-threaded onStartCommand), so an
        // alarm that arrives after the marker exists stops here (stopSelf keeps the 5 s
        // foreground-start contract). ACTION_START (the user opened the app / tapped Start)
        // always clears the marker.
        boolean fromAlarm = intent != null && intent.getBooleanExtra(EXTRA_ALARM, false);
        if ((fromAlarm || intent == null) && new File(run, "user-stopped").exists()) {
            stopSelf();
            return START_NOT_STICKY;
        }
        new File(run, "user-stopped").delete();
        startForegroundCompat("Gabara Z0 Node starting…");
        scheduleWatchdogAlarm();
        synchronized (loopLock) {
            startGen++; // WP2 C2 review (G2): invalidates any ACTION_STOP / ctl stop-all teardown in progress
            stopped = false; // cancels a teardown in progress (the worker and a live loop re-check it)
            // WP2 C2 fix round 2: cleared unconditionally, before the liveness branch. A parked
            // unsupported-architecture loop that is already exiting (it saw stopped just before
            // this start, its finally has not run yet) is still alive, so the branch below would
            // skip the restart; with loopTerminal=true its finally would not restart either,
            // leaving the service foreground with no watchdog. Cleared here, that finally
            // restarts a fresh loop because !stopped && !loopTerminal.
            loopTerminal = false;
            Thread cur = loop;
            if (cur == null || !cur.isAlive()) {
                loop = new Thread(this::runLoopEntry, "z0-watchdog");
                loop.start();
            }
            // v3.2.0 Phase 2: start the wallet-alert delivery poller (z0-alerts thread). It only
            // talks to the loopback dashboard, never takes SUPERVISE_LOCK and exits on stopped.
            Thread at = alertsThread;
            if (at == null || !at.isAlive()) {
                at = new Thread(this::runAlertsLoop, "z0-alerts");
                at.setDaemon(true);
                alertsThread = at;
                at.start();
            }
        }
        // v3.2.0 Phase 1: a "Stop all services" teardown that already stopped the live-balance
        // monitor may have been superseded by this start (the service keeps running): restart
        // its worker. No-op when the monitor was not stopped (and never lifts a restore or
        // migration quiesce, which only the restore/migration code paths end).
        reviveWatchAfterCancelledStop();
        // v3.2.0 Phase 2: first outbox poll right away (not after the first wait).
        wakeAlertsPoller();
        return START_STICKY;
    }

    /**
     * WP2 C2 (F085): the watchdog thread entry. Whatever way runLoop ends (stop, error), the
     * loop reference is cleared and — when the service is not stopped — a fresh loop is started
     * (after a short pause for an abnormal exit). The service is therefore never foreground
     * without a live loop, and a dead Thread reference is never left behind.
     */
    private void runLoopEntry() {
        boolean normal = false;
        try {
            runLoop();
            normal = true;
        } catch (Throwable t) {
            log("watchdog loop error: " + t);
        } finally {
            synchronized (loopLock) {
                if (loop == Thread.currentThread()) {
                    loop = null; // a dead reference is never left behind
                    // WP2 C2 review (G1): a loop that parked on an unsupported CPU architecture
                    // is terminal for this start (loopTerminal): it wrote the unsupported-arch
                    // state and kept the heartbeat fresh while parked, so it must never be
                    // restarted here in a hot loop. A later ACTION_START starts a fresh loop.
                    if (!stopped && !loopTerminal) {
                        // a start arrived while this loop was exiting, or it died unexpectedly
                        if (!normal) {
                            try {
                                Thread.sleep(2000);
                            } catch (InterruptedException ignored) {
                            }
                        }
                        loop = new Thread(this::runLoopEntry, "z0-watchdog");
                        loop.start();
                    }
                }
            }
        }
    }

    @Override
    public void onDestroy() {
        synchronized (loopLock) {
            stopped = true;
        }
        // v3.2.0 Phase 2: stop the wallet-alert poller (best effort, bounded join). The cursor,
        // delivered ids and any pending ack are already committed in SharedPreferences, so the
        // next service start resumes exactly where it stopped without duplicating a notification.
        wakeAlertsPoller();
        Thread alertPoller = alertsThread;
        alertsThread = null;
        if (alertPoller != null) {
            try {
                alertPoller.interrupt();
                alertPoller.join(1000);
            } catch (InterruptedException ignored) {
            }
        }
        if (sRunning == this) sRunning = null;
        // v3.2.0 Phase 1: stop the isolated watch-only live-balance monitor and its rpc child
        // (never restarted after a destroy; run/watch.sealed and the watch material stay on disk
        // so the next service start resumes without user action).
        WatchMonitor wm = sWatch;
        sWatch = null;
        if (wm != null) {
            try {
                wm.stop();
            } catch (Throwable ignored) {
            }
        }
        deleteKeeperFiles();
        try {
            if (netCb != null) ((ConnectivityManager) getSystemService(CONNECTIVITY_SERVICE)).unregisterNetworkCallback(netCb);
        } catch (Throwable ignored) {
        }
        try {
            if (wifi != null && wifi.isHeld()) wifi.release();
        } catch (Throwable ignored) {
        }
        try {
            if (wake != null && wake.isHeld()) wake.release();
        } catch (Throwable ignored) {
        }
        // WP2 C2 (F090): a graceful service destroy must not leave the miner hashing
        // unsupervised (single SIGTERM + log; the 15-min alarm and START_STICKY remain the
        // recovery path after an abrupt process death).
        try {
            // WP3 F004 (D2): a destroyed service is a stop — the owner's miner enable request
            // (run/miner.want) is cleared so the miner never comes back by itself after a
            // reboot, an app update or reopening the app following Stop all services.
            boolean hadWant = new File(run, "miner.want").delete();
            new File(run, MinerActive.FILE_NAME).delete();
            List<Integer> mp = pidsOf("z0-miner");
            if (!mp.isEmpty()) {
                for (int p : mp) killMinerExpected(p);
                log("miner stopped: service destroyed (SIGTERM sent to pid " + mp + ")" + (hadWant ? " — miner request cleared" : ""));
            } else if (hadWant) {
                log("miner disabled: run/miner.want removed (service destroyed)");
            }
        } catch (Throwable t) {
            log("miner stop on destroy: " + t);
        }
        log("service destroyed");
        super.onDestroy();
    }

    @Override
    public IBinder onBind(Intent intent) {
        return null;
    }

    // ---------------------------------------------------------------- setup helpers

    private void createChannel() {
        NotificationChannel ch = new NotificationChannel(CHANNEL, "Z0 Node", NotificationManager.IMPORTANCE_LOW);
        ch.setDescription("Z0 node, voter and dashboard");
        ((NotificationManager) getSystemService(NOTIFICATION_SERVICE)).createNotificationChannel(ch);
        WalletAlerts.ensureChannel(this);
    }

    private void acquireLocks() {
        try {
            PowerManager pm = (PowerManager) getSystemService(POWER_SERVICE);
            wake = pm.newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "z0node:node");
            wake.setReferenceCounted(false);
            wake.acquire();
        } catch (Throwable t) {
            log("wake lock: " + t);
        }
        try {
            WifiManager wm = (WifiManager) getApplicationContext().getSystemService(WIFI_SERVICE);
            wifi = wm.createWifiLock(WifiManager.WIFI_MODE_FULL_HIGH_PERF, "z0node:wifi");
            wifi.setReferenceCounted(false);
            wifi.acquire();
        } catch (Throwable t) {
            log("wifi lock: " + t);
        }
    }

    @SuppressWarnings("deprecation")
    private void registerNetwork() {
        try {
            final ConnectivityManager cm = (ConnectivityManager) getSystemService(CONNECTIVITY_SERVICE);
            netCb = new ConnectivityManager.NetworkCallback() {
                @Override
                public void onAvailable(Network network) {
                    netAvailable = true;
                    log("network available");
                    // v3.2.0 Phase 2: retry the wallet-alert poll immediately after connectivity returns.
                    wakeAlertsPoller();
                }

                @Override
                public void onLost(Network network) {
                    boolean stillOnline;
                    try {
                        stillOnline = cm.getActiveNetwork() != null;
                    } catch (Throwable t) {
                        stillOnline = false;
                    }
                    netAvailable = stillOnline;
                    log("network lost");
                }
            };
            cm.registerNetworkCallback(new NetworkRequest.Builder().build(), netCb);
        } catch (Throwable t) {
            log("network callback: " + t);
        }
    }

    /** Periodic alarm that re-arms the service if Android dropped it (e.g. OEM battery manager). */
    private void scheduleWatchdogAlarm() {
        try {
            AlarmManager am = (AlarmManager) getSystemService(ALARM_SERVICE);
            Intent i = new Intent(this, WatchdogReceiver.class);
            PendingIntent pi = PendingIntent.getBroadcast(this, 0, i, PendingIntent.FLAG_UPDATE_CURRENT | PendingIntent.FLAG_IMMUTABLE);
            am.setInexactRepeating(AlarmManager.ELAPSED_REALTIME_WAKEUP,
                    SystemClock.elapsedRealtime() + 15L * 60 * 1000, 15L * 60 * 1000, pi);
        } catch (Throwable t) {
            log("watchdog alarm: " + t);
        }
    }

    /** Cancel the periodic watchdog alarm (used by the manual Stop All Services action). */
    private void cancelWatchdogAlarm() {
        try {
            AlarmManager am = (AlarmManager) getSystemService(ALARM_SERVICE);
            Intent i = new Intent(this, WatchdogReceiver.class);
            PendingIntent pi = PendingIntent.getBroadcast(this, 0, i, PendingIntent.FLAG_UPDATE_CURRENT | PendingIntent.FLAG_IMMUTABLE);
            am.cancel(pi);
        } catch (Throwable t) {
            log("watchdog alarm cancel: " + t);
        }
    }

    // ---------------------------------------------------------------- v3.0.0 asset migration

    /**
     * Make sure the app-managed files under files/z0 match this APK (the v3.0.0 migration):
     * the binaries in bin/ and the mainnet network bundle in data/ (genesis.json,
     * payment-suites/, stake-suites/, epoch-roots/), plus data/installed-releases.json and
     * run/core-version, and the one-time legacy data/z0d.json pruning-key migration. Returns
     * true when everything is verified (run/migration-v3.json complete for this versionCode).
     * Returns false while it must wait (low storage, a wallet operation in progress, a process
     * still stopping) or when it is blocked (an unknown modification of a required network file,
     * an invalid z0d.json, unreadable bundled manifests); in the blocked case nothing has been
     * changed. Never touches blocks.z0, the voter directory, wallets, backups or settings other
     * than the three legacy pruning keys of data/z0d.json.
     */
    private boolean ensureMigratedV3() {
        int code = appVersionCode();
        File marker = new File(run, MIGRATION_FILE);
        JSONObject m = readJsonFile(marker);
        if (m != null && m.optBoolean("complete", false) && m.optInt("code", -1) == code) {
            if (coreVersion.isEmpty()) coreVersion = readText(new File(run, "core-version")).trim();
            migrationBlocked = false;
            migrationBlockedReason = "";
            migrationNoteLogged = "";
            migrationLastBlockLogged = "";
            migrationLastDeferLogged = "";
            return true;
        }
        long now = SystemClock.elapsedRealtime();
        if (now < migrationRetryAt) return false;
        // WP2 C2 fix round 2: a new attempt starts clean. The previous attempt's blocked flag,
        // reason and deferral note are dropped before the pending state is written, so the state
        // refreshed through the slow path (stop wait, staging, renames, verification) shows
        // "Updating app files…" and never a stale "Update blocked" reason while the files are in
        // fact being replaced. The log dedup for repeated identical blocks / deferrals lives in
        // migrationLastBlockLogged / migrationLastDeferLogged, not in these state fields.
        migrationBlocked = false;
        migrationBlockedReason = "";
        migrationNoteLogged = "";
        // WP2 C2 review (F032): announce the pending migration (manager.state) and refresh the
        // keeper heartbeat BEFORE the slow part (stop wait up to 45 s, staging/hashing), so the
        // app shows "Updating app files…" instead of a stopped watchdog while the service works.
        writeKeeperHeartbeat();
        writeMigrationState();
        lastMigrationRefresh = SystemClock.elapsedRealtime();
        try {
            return runMigrationV3(marker, code);
        } catch (Throwable t) {
            log("migration error: " + t);
            return deferMigration(marker, "migration error: " + t);
        } finally {
            migrationRetryAt = SystemClock.elapsedRealtime() + (migrationBlocked ? 60_000L : 15_000L);
        }
    }

    /**
     * WP2 C2 fix round 2: keep run/keeper.heartbeat and the pending manager.state fresh through
     * the slow staging / rename / verification phases (at most one refresh every 2 s). Both
     * writes honour the stopped rule (writeKeeperHeartbeat under loopLock, writeMigrationState
     * under SUPERVISE_LOCK), so a stop during the migration is never overwritten.
     */
    private void refreshMigrationProgress() {
        long nowMs = SystemClock.elapsedRealtime();
        if (nowMs - lastMigrationRefresh < 2000L) return;
        lastMigrationRefresh = nowMs;
        writeKeeperHeartbeat();
        writeMigrationState();
    }

    /**
     * WP2 C2 fix round 2: SHA-256 of a file while refreshing the migration heartbeat/state
     * between 64 KiB reads (hashing one large binary on slow storage can take longer than the
     * 10 s heartbeat freshness). Throws IOException on a read failure like AppUpdate.sha256Hex.
     */
    private String hashMigrationFile(File f) throws IOException {
        try (InputStream in = new FileInputStream(f)) {
            MessageDigest md;
            try {
                md = MessageDigest.getInstance("SHA-256");
            } catch (Exception e) {
                throw new IllegalStateException("SHA-256 is not available", e);
            }
            byte[] buf = new byte[1 << 16];
            int r;
            while ((r = in.read(buf)) > 0) {
                md.update(buf, 0, r);
                refreshMigrationProgress();
            }
            return hex(md.digest());
        }
    }

    /** Non-throwing hashMigrationFile() for the verification/compare loops ("" on failure). */
    private String hashOrEmptyProgress(File f) {
        try {
            return hashMigrationFile(f);
        } catch (Throwable t) {
            return "";
        }
    }

    private boolean runMigrationV3(File marker, int code) {
        // WP2 C3 (F024): the install origin is proven from persisted files, never the in-memory
        // freshInstall flag (false on every start after an update): install.json
        // "origin":"fresh" (or "origin":"upgrade" -> false), a bare "fresh":true only with a
        // recorded 3.x version (a fresh 2.2.0/rc11 install wrote fresh:true + "2.2.0 (29)"), or
        // a migration marker that recorded complete:true with fresh:true. A fresh 3.0.x install
        // that receives an update is therefore not treated as a 2.2.0 upgrade, while a direct
        // 2.2.0 -> v3 update still gets the 2.2.0 legacy stock rule for a keyless z0d.json.
        migrationFreshOrigin = AssetSync.freshV3Origin(readOptional(new File(run, "install.json")), readOptional(marker));
        Map<String, String> bundle = AssetSync.parseManifest(readAssetText("network-manifest.txt"));
        Map<String, String> legacy = AssetSync.parseManifest(readAssetText("network-legacy.txt"));
        Map<String, String> binMan = AssetSync.parseManifest(readAssetText("bin/SHA256SUMS"));
        String bundledCore = readAssetText("bin/core-version.txt");
        if (bundledCore != null) bundledCore = bundledCore.trim();
        if (bundle == null || legacy == null || binMan == null || bundledCore == null || bundledCore.isEmpty()) {
            return blockMigration(marker, "the bundled asset manifests are missing or unreadable (incomplete build)");
        }
        for (String b : AssetSync.BINARIES) {
            if (!binMan.containsKey(b)) return blockMigration(marker, "the bundled binary manifest has no entry for " + b);
        }
        if (!binMan.containsKey("installed-releases.json") || !binMan.containsKey("core-version.txt")) {
            return blockMigration(marker, "the bundled binary manifest is incomplete");
        }
        // --- space: files are staged one at a time next to their target; keep a margin free.
        long freeBytes = -1;
        try {
            freeBytes = new StatFs(data.getAbsolutePath()).getAvailableBytes();
        } catch (Throwable ignored) {
        }
        if (!AssetSync.hasStagingSpace(freeBytes)) {
            return deferMigration(marker, "low storage: " + (freeBytes >> 20) + " MB free is below the " + (AssetSync.STAGING_MARGIN_BYTES >> 20) + " MB needed to stage the v3.0.0 update");
        }
        // --- plan from file hashes only (read-only)
        Map<String, String> live = new LinkedHashMap<>();
        LinkedHashSet<String> paths = new LinkedHashSet<>(bundle.keySet());
        paths.addAll(legacy.keySet());
        for (String p : paths) {
            File f = safeChild(data, p);
            if (f == null) return blockMigration(marker, "unsafe path in the network manifest: " + p);
            if (f.isFile()) {
                try {
                    // WP2 C2 fix round 2: hashMigrationFile refreshes the heartbeat/state while it
                    // reads, so the planning hash of the network bundle never ages them out.
                    live.put(p, hashMigrationFile(f));
                } catch (IOException e) {
                    return deferMigration(marker, "cannot read data/" + p + ": " + e);
                }
            }
        }
        AssetSync.Plan plan = AssetSync.planNetwork(bundle, legacy, live);
        if (plan.blocked != null) return blockMigration(marker, plan.blocked);
        if (!plan.modified.isEmpty()) {
            return blockMigration(marker, "unknown modification of required network file(s) " + plan.modified + " — left untouched, update stopped");
        }
        // --- what already matches the bundle?
        boolean binsOk = true;
        for (Map.Entry<String, String> e : binMan.entrySet()) {
            File f = new File(bin, e.getKey());
            if (!f.isFile() || !e.getValue().equals(hashOrEmptyProgress(f))) {
                binsOk = false;
                break;
            }
        }
        File ir = new File(data, "installed-releases.json");
        boolean irOk = ir.isFile() && binMan.get("installed-releases.json").equals(hashOrEmptyProgress(ir));
        boolean netOk = plan.install.isEmpty() && plan.retire.isEmpty();
        boolean coreOk = bundledCore.equals(readText(new File(run, "core-version")).trim());
        // --- legacy z0d.json pruning keys: decide first, change only after the files are in
        File cfg = new File(data, "z0d.json");
        JSONObject cfgObj = null;
        if (cfg.exists()) {
            try {
                cfgObj = new JSONObject(readText(cfg));
            } catch (Throwable t) {
                return blockMigration(marker, "data/z0d.json is not a valid JSON object — left unchanged (" + t.getMessage() + ")");
            }
        }
        boolean archiveTrue = cfgObj != null && cfgObj.opt("archive") instanceof Boolean && cfgObj.optBoolean("archive", false);
        boolean wfTrue = cfgObj != null && cfgObj.has("prune_without_finality") && cfgObj.opt("prune_without_finality") instanceof Boolean && cfgObj.optBoolean("prune_without_finality", false);
        boolean wfFalse = cfgObj != null && cfgObj.has("prune_without_finality") && cfgObj.opt("prune_without_finality") instanceof Boolean && !cfgObj.optBoolean("prune_without_finality", true);
        boolean hasDepth = cfgObj != null && cfgObj.has("prune_depth") && cfgObj.opt("prune_depth") instanceof Number;
        // WP2 C3 (F024): a persisted fresh v3 origin keeps a keyless z0d.json untouched (KEEP);
        // a 2.2.0 upgrade still gets the 2.2.0 stock rule (40,320 / false).
        AssetSync.ConfigAction action = AssetSync.configAction(migrationFreshOrigin, archiveTrue, wfTrue, wfFalse, hasDepth);
        boolean cfgOk = action == AssetSync.ConfigAction.KEEP || (cfgObj != null && cfgActionApplied(cfgObj, action));
        if (binsOk && irOk && netOk && coreOk && cfgOk) {
            finalizeMigration(marker, code, bundledCore, action, plan);
            return true;
        }
        // --- something must change: stop the node and its helpers gracefully first. A wallet
        // operation in progress is never interrupted; the migration waits for it.
        if (!stopForMigration()) {
            // WP2 C3 (F146): a leftover wallet/prover process that did not stop within 15 s of
            // SIGTERM blocks the migration with a visible reason + recovery action (already
            // recorded by blockMigration inside stopForMigration); never overwrite it with a
            // silent deferral here.
            if (migrationBlocked) return false;
            return deferMigration(marker, "waiting for the running services / wallet operation to finish before the v3.0.0 update");
        }
        // --- stage and verify EVERY file before renaming anything into place
        List<File[]> renames = new ArrayList<>();
        List<File> staged = new ArrayList<>();
        try {
            // WP2 C2 review (F032): staging/hashing can take a while: refresh the keeper
            // heartbeat and the pending manager.state between staged files (no-op once the
            // service is stopped; WP2 C2 fix round 2: also inside stageAsset's copy loop).
            for (Map.Entry<String, String> e : binMan.entrySet()) {
                refreshMigrationProgress();
                String name = e.getKey();
                File out = new File(bin, name);
                if (out.isFile() && e.getValue().equals(hashOrEmptyProgress(out))) continue;
                File tmp = new File(bin, name + ".v3tmp");
                if (!stageAsset("bin/" + name, tmp, e.getValue())) return failMigration(marker, "staged bin/" + name + " failed its checksum");
                renames.add(new File[]{tmp, out});
                staged.add(tmp);
            }
            if (!irOk) {
                File tmp = new File(data, "installed-releases.json.v3tmp");
                if (!stageAsset("bin/installed-releases.json", tmp, binMan.get("installed-releases.json"))) return failMigration(marker, "staged installed-releases.json failed its checksum");
                renames.add(new File[]{tmp, ir});
                staged.add(tmp);
            }
            if (!coreOk) {
                File tmp = new File(run, "core-version.v3tmp");
                if (!stageText(tmp, bundledCore + "\n")) return failMigration(marker, "cannot stage run/core-version");
                renames.add(new File[]{tmp, new File(run, "core-version")});
                staged.add(tmp);
            }
            for (String p : plan.install) {
                refreshMigrationProgress(); // WP2 C2 fix round 2: keep the heartbeat and the pending state fresh while staging
                File out = safeChild(data, p);
                if (out == null) return failMigration(marker, "unsafe path in the network manifest: " + p);
                File parent = out.getParentFile();
                if (parent != null && !parent.isDirectory() && !parent.mkdirs()) return failMigration(marker, "cannot create the directory for data/" + p);
                File tmp = new File(parent, out.getName() + ".v3tmp");
                if (!stageAsset("network/" + p, tmp, bundle.get(p))) return failMigration(marker, "staged network/" + p + " failed its checksum");
                renames.add(new File[]{tmp, out});
                staged.add(tmp);
            }
        } catch (Throwable t) {
            return failMigration(marker, "staging failed: " + t);
        }
        // --- every staged file passed its checksum: apply with atomic renames in the same directory
        // WP2 C1 (F107): replacing the bundled core (bin/z0d or run/core-version) on an existing
        // installation records run/replay-pending.json, so the next replay is reported as the
        // first replay after the core update; it is deleted when that replay completes.
        // WP2 C3 review: "existing installation" is the in-memory !freshInstall flag (the app
        // data directory existed before this start), NOT the persisted origin: a fresh 3.0.x
        // install that later receives a core update is an existing installation too and must
        // record the marker, while the very first start (freshInstall) never does.
        String prevCore = readText(new File(run, "core-version")).trim();
        boolean coreApplied = false;
        for (File[] r : renames) {
            if (!replaceFile(r[0], r[1])) return failMigration(marker, "cannot replace " + r[1].getName());
            String n = r[1].getName();
            boolean inBin = bin.equals(r[1].getParentFile());
            if (!coreApplied && !freshInstall && ((inBin && "z0d".equals(n)) || "core-version".equals(n))) {
                coreApplied = true;
                writeReplayPending(bundledCore, prevCore);
            }
        }
        if (!plan.retire.isEmpty()) {
            File sup = new File(data, "network-superseded-v2");
            if (!sup.isDirectory() && !sup.mkdirs()) return failMigration(marker, "cannot create data/network-superseded-v2");
            for (String p : plan.retire) {
                File src = safeChild(data, p);
                if (src == null || !src.isFile()) continue;
                File dst = new File(sup, p.replace('/', File.separatorChar));
                if (dst.getParentFile() != null) dst.getParentFile().mkdirs();
                if (!replaceFile(src, dst)) return failMigration(marker, "cannot move the superseded data/" + p + " aside");
            }
        }
        for (String b : AssetSync.BINARIES) new File(bin, b).setExecutable(true, false);
        fsyncDir(bin);
        fsyncDir(data);
        refreshMigrationProgress(); // WP2 C2 fix round 2: refresh before the post-update verification pass
        // --- legacy z0d.json pruning keys (other settings stay untouched)
        if (!cfgOk) {
            try {
                JSONObject out = cfgObj != null ? cfgObj : new JSONObject();
                if (action == AssetSync.ConfigAction.CHECKPOINT_ONLY) {
                    out.put("prune_without_finality", false);
                } else if (action == AssetSync.ConfigAction.LEGACY_STOCK) {
                    out.put("prune_depth", AssetSync.LEGACY_STOCK_DEPTH);
                    out.put("prune_without_finality", false);
                }
                File bak = new File(run, "z0d.json.before-v3");
                if (cfg.exists() && !bak.exists()) writeText(bak, readText(cfg));
                if (!writeTextAtomic(cfg, out.toString())) return failMigration(marker, "cannot write data/z0d.json");
                fsyncDir(data);
            } catch (Throwable t) {
                return failMigration(marker, "saving data/z0d.json failed: " + t);
            }
        }
        // --- post-verification: every app-managed file now matches the bundled manifests
        String bad = verifyBundled(binMan, bundle, bundledCore);
        if (bad != null) return failMigration(marker, "post-update verification failed: " + bad);
        finalizeMigration(marker, code, bundledCore, action, plan);
        return true;
    }

    private boolean cfgActionApplied(JSONObject o, AssetSync.ConfigAction action) {
        boolean wfFalse = o.has("prune_without_finality") && o.opt("prune_without_finality") instanceof Boolean && !o.optBoolean("prune_without_finality", true);
        if (action == AssetSync.ConfigAction.CHECKPOINT_ONLY) return wfFalse;
        if (action == AssetSync.ConfigAction.LEGACY_STOCK) {
            Object d = o.opt("prune_depth");
            long dv = d instanceof Number ? ((Number) d).longValue() : -1L;
            return wfFalse && dv == AssetSync.LEGACY_STOCK_DEPTH;
        }
        return true;
    }

    /** WP2 C3 (F146): any leftover wallet/prover process (z0-wallet-rpc, z0-wallet, pa2/sa2-prover). */
    private boolean walletLeftoversAlive() {
        for (String w : new String[]{"z0-wallet-rpc", "z0-wallet", "pa2-prover", "sa2-prover"}) {
            if (!pidsOf(w).isEmpty()) return true;
        }
        return false;
    }

    /**
     * Stop the node, voter, dashboard, miner and updater gracefully. WP2 C3 (F146): a wallet or
     * staking-daemon/prover process left behind by the app update is stopped explicitly instead
     * of deferring forever: one SIGTERM per pid (the wallet file and the staking journal are
     * crash-safe), a bounded wait of at most 15 s (refreshMigrationProgress keeps the heartbeat
     * and the pending state fresh), and then a visible block with a recovery action.
     *
     * WP2 C3 review (F146):
     *  - the supervisors are stopped FIRST, the old z0-dashboard before the wallet/prover pass:
     *    a still-running dashboard respawns z0-wallet-rpc from its wallet CLI job finalizer when
     *    a CLI child is SIGTERMed, so the order matters;
     *  - the wallet/prover leftovers are re-scanned inside the bounded wait (and while the
     *    services shut down) and every pid that appears is SIGTERMed once per attempt;
     *  - the per-attempt state (walletStopPids / walletStopSignalled / walletStopSignalledAt) is
     *    reset at the start of every attempt, so a retry gives newly seen pids the full 15 s wait
     *    and signals a reused pid number again.
     */
    private boolean stopForMigration() {
        // v3.2.0 Phase 2: pause the wallet-alert poller while the migration owns the services
        // (it keeps its thread and its cursor; runLoop resumes it once the migration completes).
        alertsPaused = true;
        wakeAlertsPoller();
        // v3.2.0 Phase 1: quiesce the isolated watch-only live-balance monitor first: its rpc is
        // stopped now and it cannot respawn while the migration is pending; the leftover loop
        // below then covers any watch-only z0-wallet-rpc that did not stop. A deferred/blocked
        // migration attempt is retried and may still succeed in this same service run, so the
        // monitor is quiesced (not permanently stopped) and is resumed after the migration
        // completes in runLoop.
        WatchMonitor wm = sWatch;
        if (wm != null) {
            try {
                wm.stopForQuiesce();
            } catch (Throwable ignored) {
            }
        }
        walletStopPids.clear();
        walletStopSignalled = false;
        walletStopSignalledAt = 0;
        // 1. Supervisors first: updater, old dashboard, miner, z0d (which stops z0-voter itself),
        //    then z0-voter when no z0d is running.
        List<Integer> z = new ArrayList<>(pidsOf("z0d"));
        List<Integer> v = new ArrayList<>(pidsOf("z0-voter"));
        List<Integer> m = new ArrayList<>(pidsOf("z0-miner"));
        List<Integer> d = new ArrayList<>(pidsOf("z0-dashboard"));
        List<Integer> u = new ArrayList<>(pidsOf("z0-updater"));
        boolean services = !(z.isEmpty() && v.isEmpty() && m.isEmpty() && d.isEmpty() && u.isEmpty());
        if (services) {
            log("migration: stopping running services before replacing app-managed files (z0d " + z + ", voter " + v + ", dashboard " + d + ", miner " + m + ")");
            for (int p : u) kill(p);
            for (int p : d) kill(p);
            for (int p : m) killMinerExpected(p); // WP2 C2 review (G3): expected miner exit, not a crash
            for (int p : z) kill(p); // SIGTERM = z0d's graceful stop; it stops z0-voter itself
            for (int p : v) if (z.isEmpty()) kill(p);
        }
        // 2. Leftover wallet/prover processes: one SIGTERM per pid seen in this attempt, re-scanned
        //    while waiting so a process that appears meanwhile is signalled once too; the wait is
        //    bounded to 15 s from the first signal of this attempt.
        List<String> names = new ArrayList<>();
        while (true) {
            boolean anyLeft = false;
            long nowLoop = SystemClock.elapsedRealtime();
            for (String w : new String[]{"z0-wallet-rpc", "z0-wallet", "pa2-prover", "sa2-prover"}) {
                for (int p : pidsOf(w)) {
                    anyLeft = true;
                    if (walletStopPids.add(p)) {
                        if (!walletStopSignalled) {
                            walletStopSignalled = true;
                            walletStopSignalledAt = nowLoop;
                        }
                        names.add(w + " pid " + p);
                        log("migration: stopping leftover " + p + " (SIGTERM; wallet file and staking journal are crash-safe)");
                        kill(p); // SIGTERM once per pid in this attempt (AppUpdate.install already required an idle wallet)
                    }
                }
            }
            if (!anyLeft) break;
            if (SystemClock.elapsedRealtime() >= walletStopSignalledAt + 15_000L) break;
            refreshMigrationProgress();
            try {
                Thread.sleep(250);
            } catch (InterruptedException e) {
                break;
            }
            if (stopped) break;
        }
        if (walletLeftoversAlive()) {
            blockMigration(new File(run, MIGRATION_FILE),
                    "leftover wallet/prover process still running after the update (" + String.join(", ", names)
                            + ") — it did not stop within 15 s of SIGTERM. The storage migration is waiting and the node was not started. "
                            + "Recovery: tap Stop all services in the Gabara Z0 Node app (web dashboard: System -> Services -> Stop all services), or restart the device, then open the app again; nothing was changed.");
            return false; // visible reason, 60 s retry (migrationBlocked), nothing changed
        }
        if (!names.isEmpty()) log("migration: leftover wallet/prover processes stopped");
        walletStopSignalled = false;
        walletStopSignalledAt = 0;
        walletStopPids.clear();
        if (!services) return true;
        // 3. Wait (up to 45 s) for the services to stop gracefully; keep the heartbeat and the
        //    pending migration state fresh meanwhile (WP2 C2 review F032), and catch a wallet /
        //    prover process that appears while the old services shut down (signalled once).
        long deadline = SystemClock.elapsedRealtime() + 45_000L;
        long lastRefresh = 0;
        while (SystemClock.elapsedRealtime() < deadline && !stopped) {
            for (String w : new String[]{"z0-wallet-rpc", "z0-wallet", "pa2-prover", "sa2-prover"}) {
                for (int p : pidsOf(w)) {
                    if (walletStopPids.add(p)) {
                        names.add(w + " pid " + p);
                        log("migration: stopping leftover " + p + " (SIGTERM; wallet file and staking journal are crash-safe)");
                        kill(p);
                    }
                }
            }
            if (pidsOf("z0d").isEmpty() && pidsOf("z0-voter").isEmpty() && pidsOf("z0-miner").isEmpty()
                    && pidsOf("z0-dashboard").isEmpty() && pidsOf("z0-updater").isEmpty() && !walletLeftoversAlive()) {
                log("migration: services stopped");
                walletStopPids.clear();
                return true;
            }
            // WP2 C2 review (F032): keep the keeper heartbeat and the pending migration state
            // fresh while the services are given time to stop gracefully (the wait can last up
            // to 45 s; without this the heartbeat aged out and the app reported the watchdog as
            // stopped during a working migration). Both writes honour the stopped rule.
            long nowWait = SystemClock.elapsedRealtime();
            if (nowWait - lastRefresh >= 2000L) {
                lastRefresh = nowWait;
                lastMigrationRefresh = nowWait;
                writeKeeperHeartbeat();
                writeMigrationState();
            }
            try {
                Thread.sleep(250);
            } catch (InterruptedException e) {
                break;
            }
        }
        log("migration: services still stopping — will retry");
        return false;
    }

    private String verifyBundled(Map<String, String> binMan, Map<String, String> bundle, String bundledCore) {
        // WP2 C2 fix round 2: every hash here refreshes the keeper heartbeat and the pending
        // manager.state while it reads (hashOrEmptyProgress -> refreshMigrationProgress, throttled
        // to 2 s), so re-hashing ~93 MB on slow storage never ages them past 10 s / 45 s.
        for (Map.Entry<String, String> e : binMan.entrySet()) {
            File f = new File(bin, e.getKey());
            if (!f.isFile()) return "bin/" + e.getKey() + " is missing";
            if (!e.getValue().equals(hashOrEmptyProgress(f))) return "bin/" + e.getKey() + " does not match the bundled checksum";
        }
        File ir = new File(data, "installed-releases.json");
        if (!ir.isFile() || !binMan.get("installed-releases.json").equals(hashOrEmptyProgress(ir))) return "data/installed-releases.json does not match the bundled file";
        for (Map.Entry<String, String> e : bundle.entrySet()) {
            File f = safeChild(data, e.getKey());
            if (f == null) return "unsafe path " + e.getKey();
            if (!f.isFile()) return "data/" + e.getKey() + " is missing";
            if (!e.getValue().equals(hashOrEmptyProgress(f))) return "data/" + e.getKey() + " does not match the bundled checksum";
        }
        if (!bundledCore.equals(readText(new File(run, "core-version")).trim())) return "run/core-version does not match the bundled core (" + bundledCore + ")";
        return null;
    }

    /** Record that the core was just replaced: the next completed replay is the first after the update. */
    private void writeReplayPending(String bundledCore, String prevCore) {
        try {
            JSONObject o = new JSONObject();
            o.put("core", bundledCore == null ? "" : bundledCore);
            o.put("from", prevCore == null ? "" : prevCore);
            o.put("at", System.currentTimeMillis() / 1000);
            writeTextAtomic(new File(run, REPLAY_PENDING_FILE), o.toString());
        } catch (Throwable ignored) {
        }
    }

    private void finalizeMigration(File marker, int code, String bundledCore, AssetSync.ConfigAction action, AssetSync.Plan plan) {
        coreVersion = bundledCore;
        writeText(new File(run, "core-version"), bundledCore + "\n");
        cleanupStaleTmps();
        try {
            JSONObject o = new JSONObject();
            o.put("version", "3.0.0");
            o.put("code", code);
            o.put("complete", true);
            o.put("fresh", migrationFreshOrigin);
            o.put("core", bundledCore);
            o.put("config_action", action.name());
            o.put("network_installed", plan.install.size());
            o.put("network_kept", plan.keep.size());
            o.put("network_modified", new JSONArray(plan.modified));
            o.put("network_left_alone", new JSONArray(plan.leftAlone));
            o.put("at", System.currentTimeMillis() / 1000);
            writeTextAtomic(marker, o.toString());
        } catch (Throwable t) {
            log("migration marker write failed: " + t);
        }
        migrationBlocked = false;
        migrationBlockedReason = "";
        migrationNoteLogged = "";
        migrationLastBlockLogged = "";
        migrationLastDeferLogged = "";
        log("migration complete: core " + bundledCore + ", network installed " + plan.install.size() + " / kept " + plan.keep.size()
                + ", config " + action + (plan.leftAlone.isEmpty() ? "" : ", left alone " + plan.leftAlone));
    }

    private boolean deferMigration(File marker, String reason) {
        // WP2 C2 review (G6/#31): a deferred attempt is not a block. Clear any blocked flag and
        // its reason from an earlier attempt so a later deferral never shows "Update blocked"
        // with a stale reason (writeMigrationState then emits the note only).
        migrationBlocked = false;
        migrationBlockedReason = "";
        migrationLastBlockLogged = "";
        migrationNoteLogged = reason;
        // WP2 C2 fix round 2: log and rewrite the marker only when the deferral reason changed
        // (a deferral streak that repeats the same reason every 15 s is logged once), while the
        // state note is always emitted by writeMigrationState.
        if (!reason.equals(migrationLastDeferLogged)) {
            migrationLastDeferLogged = reason;
            log("migration deferred: " + reason);
            writeMigrationMarker(marker, false, reason);
        }
        return false;
    }

    private boolean blockMigration(File marker, String reason) {
        migrationBlocked = true;
        migrationNoteLogged = ""; // WP2 C2 review (G6/#31): a block carries its reason, never a stale deferral note
        migrationLastDeferLogged = "";
        migrationBlockedReason = reason;
        // WP2 C2 fix round 2: the dedup uses the separate last-logged field, so clearing the
        // state fields at the start of a retry never re-logs the same MIGRATION BLOCKED line
        // every 60 s; a transition (deferral in between, finalize) clears it and logs again.
        if (!reason.equals(migrationLastBlockLogged)) {
            migrationLastBlockLogged = reason;
            log("MIGRATION BLOCKED (nothing was changed): " + reason);
        }
        writeMigrationMarker(marker, false, reason);
        return false;
    }

    private boolean failMigration(File marker, String reason) {
        cleanupStaleTmps();
        return deferMigration(marker, reason);
    }

    private void writeMigrationMarker(File marker, boolean complete, String note) {
        try {
            JSONObject o = new JSONObject();
            o.put("version", "3.0.0");
            o.put("code", appVersionCode());
            o.put("complete", complete);
            o.put("fresh", migrationFreshOrigin);
            o.put("core", AssetSync.bundledCoreVersion());
            if (note != null && !note.isEmpty()) o.put("note", note);
            o.put("at", System.currentTimeMillis() / 1000);
            writeTextAtomic(marker, o.toString());
        } catch (Throwable ignored) {
        }
    }

    /**
     * WP2 C2 review (F084): remove orphaned run/*.v3tmp files left by a process killed between
     * the temp write and the atomic rename. writeTextAtomic uses a unique per-call name
     * "&lt;file&gt;.&lt;tid&gt;.&lt;hex&gt;".v3tmp, so the suffix is the only stable part; only files older
     * than 60 s are deleted so a temp written right now is never removed. Bounded to the single
     * run/ directory.
     */
    private void cleanupRunTmps() {
        try {
            File[] kids = run == null ? null : run.listFiles();
            if (kids == null) return;
            long cutoff = System.currentTimeMillis() - 60_000L;
            for (File k : kids) {
                if (k.isDirectory() || !k.getName().contains(".v3tmp")) continue;
                if (k.lastModified() <= cutoff) k.delete();
            }
        } catch (Throwable ignored) {
        }
    }

    private void cleanupStaleTmps() {
        try {
            if (bin.isDirectory()) {
                File[] kids = bin.listFiles();
                if (kids != null) for (File k : kids) {
                    String n = k.getName();
                    if (n.endsWith(".new") || n.endsWith(".v3tmp")) k.delete();
                }
            }
            deleteTmps(data, 0);
            File cv = new File(run, "core-version.v3tmp");
            cv.delete();
        } catch (Throwable ignored) {
        }
    }

    private static void deleteTmps(File dir, int depth) {
        if (dir == null || depth > 4) return;
        File[] kids = dir.listFiles();
        if (kids == null) return;
        for (File k : kids) {
            String n = k.getName();
            if (n.endsWith(".v3tmp")) k.delete();
            else if (n.endsWith(".new") && depth >= 0 && !k.isDirectory()) k.delete();
            else if (k.isDirectory() && !n.equals("voter") && !n.equals("backups") && !n.equals("archive") && !n.equals("previous-device")) deleteTmps(k, depth + 1);
        }
    }

    /** Stage one APK asset into `tmp`, fsync it and verify its SHA-256 before anything is replaced. */
    private boolean stageAsset(String assetPath, File tmp, String wantSha256) {
        try {
            if (tmp.getParentFile() != null) tmp.getParentFile().mkdirs();
            MessageDigest md = MessageDigest.getInstance("SHA-256");
            long total = 0;
            try (InputStream in = getAssets().open(assetPath); FileOutputStream os = new FileOutputStream(tmp)) {
                byte[] buf = new byte[1 << 16];
                int r;
                while ((r = in.read(buf)) > 0) {
                    os.write(buf, 0, r);
                    md.update(buf, 0, r);
                    total += r;
                    // WP2 C2 fix round 2: keep the heartbeat/state fresh while one large asset
                    // (e.g. the 16.5 MB z0d binary) is copied and fsynced on slow storage.
                    refreshMigrationProgress();
                }
                refreshMigrationProgress();
                os.flush();
                os.getFD().sync();
            }
            String got = hex(md.digest());
            if (total == 0 || wantSha256 == null || !got.equalsIgnoreCase(wantSha256)) {
                tmp.delete();
                log("migration: " + assetPath + " failed its checksum while staging");
                return false;
            }
            return true;
        } catch (Throwable t) {
            tmp.delete();
            log("migration: staging " + assetPath + " failed: " + t);
            return false;
        }
    }

    private boolean stageText(File tmp, String text) {
        try {
            if (tmp.getParentFile() != null) tmp.getParentFile().mkdirs();
            try (FileOutputStream os = new FileOutputStream(tmp)) {
                os.write(text.getBytes(StandardCharsets.UTF_8));
                os.flush();
                os.getFD().sync();
            }
            return true;
        } catch (Throwable t) {
            tmp.delete();
            return false;
        }
    }

    /** Atomically replace `out` with `tmp` (same directory; POSIX rename over the old file). */
    private static boolean replaceFile(File tmp, File out) {
        try {
            Os.rename(tmp.getAbsolutePath(), out.getAbsolutePath());
            return true;
        } catch (Throwable ignored) {
        }
        if (out.exists() && !out.delete()) return false;
        return tmp.renameTo(out);
    }

    private static void fsyncDir(File dir) {
        try {
            java.io.FileDescriptor fd = Os.open(dir.getAbsolutePath(), OsConstants.O_RDONLY, 0);
            try {
                Os.fsync(fd);
            } finally {
                try {
                    Os.close(fd);
                } catch (Throwable ignored) {
                }
            }
        } catch (Throwable ignored) {
        }
    }

    private boolean writeTextAtomic(File f, String s) {
        // WP2 C1 (review): the temp name is unique per call (thread id + nanoTime) so two writers
        // can never share a temp file; it still ends in ".v3tmp": cleanupStaleTmps/deleteTmps
        // remove leftovers under bin/ and data/ after the migration, and cleanupRunTmps removes
        // run/*.v3tmp orphans older than 60 s on service create (WP2 C2 review, F084). The
        // manager.state writers are additionally serialized under SUPERVISE_LOCK.
        File tmp = new File(f.getParentFile(), f.getName() + "." + Thread.currentThread().getId() + "." + Long.toHexString(System.nanoTime()) + ".v3tmp");
        try (FileOutputStream os = new FileOutputStream(tmp)) {
            os.write(s.getBytes(StandardCharsets.UTF_8));
            os.flush();
            os.getFD().sync();
        } catch (Throwable t) {
            tmp.delete();
            return false;
        }
        if (!replaceFile(tmp, f)) {
            tmp.delete();
            return false;
        }
        return true;
    }

    /** Resolve a manifest path under `root`, refusing anything that would escape it. */
    private static File safeChild(File root, String relPath) {
        if (!AssetSync.isSafeRelPath(relPath)) return null;
        try {
            File f = new File(root, relPath.replace('/', File.separatorChar));
            String rr = root.getCanonicalPath();
            String cc = f.getCanonicalPath();
            if (!cc.startsWith(rr + File.separator)) return null;
            return f;
        } catch (Throwable t) {
            return null;
        }
    }

    private String readAssetText(String path) {
        try (InputStream in = getAssets().open(path)) {
            ByteArrayOutputStream bo = new ByteArrayOutputStream();
            byte[] buf = new byte[8192];
            int r;
            while ((r = in.read(buf)) > 0) {
                bo.write(buf, 0, r);
                if (bo.size() > 2 << 20) return null;
            }
            return new String(bo.toByteArray(), StandardCharsets.UTF_8);
        } catch (Throwable t) {
            return null;
        }
    }

    private static JSONObject readJsonFile(File f) {
        try {
            if (f.isFile()) return new JSONObject(readText(f));
        } catch (Throwable ignored) {
        }
        return null;
    }

    private static String hashOrEmpty(File f) {
        try {
            return AppUpdate.sha256Hex(f);
        } catch (Throwable t) {
            return "";
        }
    }

    private int appVersionCode() {
        try {
            return (int) getPackageManager().getPackageInfo(getPackageName(), 0).getLongVersionCode();
        } catch (Throwable t) {
            return 0;
        }
    }

    private static String hex(byte[] b) {
        char[] h = "0123456789abcdef".toCharArray();
        StringBuilder sb = new StringBuilder(b.length * 2);
        for (byte x : b) sb.append(h[(x >> 4) & 0xf]).append(h[x & 0xf]);
        return sb.toString();
    }

    // ---------------------------------------------------------------- notification

    private void startForegroundCompat(String text) {
        Notification n = buildNotification(text);
        if (Build.VERSION.SDK_INT >= 29) {
            startForeground(NOTIF_ID, n, android.content.pm.ServiceInfo.FOREGROUND_SERVICE_TYPE_DATA_SYNC);
        } else {
            startForeground(NOTIF_ID, n);
        }
    }

    private Notification buildNotification(String text) {
        Intent open = new Intent(this, MainActivity.class);
        PendingIntent pi = PendingIntent.getActivity(this, 0, open, PendingIntent.FLAG_UPDATE_CURRENT | PendingIntent.FLAG_IMMUTABLE);
        return new Notification.Builder(this, CHANNEL)
                .setSmallIcon(android.R.drawable.stat_notify_sync)
                .setContentTitle("Gabara Z0 Node")
                .setContentText(text)
                .setOngoing(true)
                .setContentIntent(pi)
                .build();
    }

    private void updateNotification(String text) {
        try {
            ((NotificationManager) getSystemService(NOTIFICATION_SERVICE)).notify(NOTIF_ID, buildNotification(text));
        } catch (Throwable ignored) {
        }
    }

    // ---------------------------------------------------------------- process helpers

    static List<Integer> pidsOf(String name) {
        List<Integer> out = new ArrayList<>();
        File proc = new File("/proc");
        String[] dirs = proc.list();
        if (dirs == null) return out;
        for (String d : dirs) {
            if (d.isEmpty() || !Character.isDigit(d.charAt(0))) continue;
            int pid;
            try {
                pid = Integer.parseInt(d);
            } catch (NumberFormatException e) {
                continue;
            }
            if (pid == android.os.Process.myPid()) continue;
            try {
                byte[] raw = readAllBytes(new File("/proc/" + d + "/cmdline"));
                int n = 0;
                while (n < raw.length && raw[n] != 0) n++;
                if (n == 0) continue;
                String argv0 = new String(raw, 0, n, StandardCharsets.UTF_8);
                int slash = argv0.lastIndexOf('/');
                String baseName = slash >= 0 ? argv0.substring(slash + 1) : argv0;
                if (baseName.equals(name)) out.add(pid);
            } catch (Throwable ignored) {
            }
        }
        Collections.sort(out);
        return out;
    }

    private static byte[] readAllBytes(File f) throws IOException {
        try (FileInputStream in = new FileInputStream(f)) {
            ByteArrayOutputStream bo = new ByteArrayOutputStream();
            byte[] buf = new byte[4096];
            int r;
            while ((r = in.read(buf)) > 0) bo.write(buf, 0, r);
            return bo.toByteArray();
        }
    }

    static void kill(int pid) {
        try {
            Os.kill(pid, OsConstants.SIGTERM);
        } catch (Throwable ignored) {
        }
    }

    /**
     * The per-install Android host id: run/machine-id (32 random bytes as 64 hex chars, 0600).
     * Created once on the first service start; never exported in a backup, so every installation
     * keeps its own id. Only its domain-separated SHA3 hash reaches the vote journal header.
     * Returns "" when it cannot be created/read (the node still runs; the journal host binding
     * falls back to the previous inert behaviour and creation is retried next service start).
     */
    private String ensureMachineId() {
        try {
            File f = new File(run, "machine-id");
            String cur = readText(f).trim();
            if (cur.length() >= 16) {
                if (!loggedMachineId) {
                    loggedMachineId = true;
                    log("machine-id: loaded (" + cur.length() + " chars)");
                }
                return cur;
            }
            byte[] b = new byte[32];
            new SecureRandom().nextBytes(b);
            String id = hex(b);
            if (!writeTextAtomic(f, id + "\n")) {
                log("machine-id: could not write run/machine-id");
                return "";
            }
            try {
                f.setReadable(false, false);
                f.setReadable(true, true);
                f.setWritable(false, false);
                f.setWritable(true, true);
            } catch (Throwable ignored) {
            }
            loggedMachineId = true;
            log("machine-id: created (" + id.length() + " chars, run/machine-id 0600)");
            return id;
        } catch (Throwable t) {
            log("machine-id: " + t);
            return "";
        }
    }

    private boolean loggedMachineId = false;

    /** Write run/ctl atomically (the dashboard/restore restart requests). */
    static void writeCtl(String cmd) {
        try {
            File runDir = sRunDir;
            if (runDir == null) return;
            if (!runDir.isDirectory()) runDir.mkdirs();
            File ctl = new File(runDir, "ctl");
            File tmp = new File(runDir, "ctl.tmp");
            try (FileOutputStream os = new FileOutputStream(tmp)) {
                os.write(cmd.getBytes(StandardCharsets.UTF_8));
                os.getFD().sync();
            }
            if (!tmp.renameTo(ctl)) {
                ctl.delete();
                tmp.renameTo(ctl);
            }
        } catch (Throwable ignored) {
        }
    }

    /**
     * Stop everything for a restore: refuse while a wallet operation runs, take the watchdog
     * lock so no tick can spawn a process meanwhile, SIGTERM z0-updater/z0-dashboard/z0-miner/
     * z0d once and z0-voter once z0d is gone (or after 12 s), and wait up to 45 s. Returns null
     * when every service is gone (the caller MUST call {@link #resumeAfterRestore} in a finally
     * block); otherwise returns the user-facing error and restarts services itself.
     */
    static String quiesceForRestore() {
        // v3.2.0 Phase 1: the isolated watch-only live-balance rpc shares the z0-wallet-rpc
        // binary name but is never a signing wallet operation: stop it (bounded) and exclude
        // its command line from the hot-wallet checks below so an enabled live-balance monitor
        // never blocks a backup restore. tick() and the monitor both respect quiescing, so it
        // cannot respawn until resumeAfterRestore().
        WatchMonitor wm = sWatch;
        if (wm != null) {
            try {
                wm.stopForQuiesce();
            } catch (Throwable ignored) {
            }
        }
        String[] walletProcs = {"z0-wallet-rpc", "z0-wallet", "pa2-prover", "sa2-prover"};
        for (String w : walletProcs) {
            if (!hotWalletPids(w).isEmpty()) {
                // Refused before the restore starts: the caller does NOT reach its finally block,
                // so lift the watch-monitor quiesce here (it must keep running while the signing
                // wallet finishes its operation).
                if (wm != null) {
                    try {
                        wm.resume();
                    } catch (Throwable ignored) {
                    }
                }
                return "A wallet operation is running — wait for it to finish before restoring. Nothing was changed.";
            }
        }
        quiescing = true;
        try {
            synchronized (SUPERVISE_LOCK) {
                // waits for an in-flight tick to finish; quiescing blocks the next one
            }
            long start = SystemClock.elapsedRealtime();
            long deadline = start + 45_000L;
            boolean signalled = false;
            java.util.Set<Integer> voterKilled = new java.util.HashSet<>();
            while (SystemClock.elapsedRealtime() < deadline) {
                for (String w : walletProcs) {
                    if (!hotWalletPids(w).isEmpty()) {
                        resumeAfterRestore(true);
                        return "A wallet operation started while restoring — nothing was changed. Wait for it to finish and try again.";
                    }
                }
                List<Integer> z = pidsOf("z0d");
                if (!signalled) {
                    signalled = true;
                    for (int p : pidsOf("z0-updater")) kill(p);
                    for (int p : pidsOf("z0-dashboard")) kill(p);
                    // WP2 C2 review (G3): the restore's kill of z0-miner is expected, never a crash
                    for (int p : pidsOf("z0-miner")) killMinerExpected(p);
                    for (int p : z) kill(p); // SIGTERM = z0d's graceful stop
                    slog("restore: stopping services (z0d " + z + ")");
                }
                if (z.isEmpty() || SystemClock.elapsedRealtime() - start > 12_000L) {
                    for (int p : pidsOf("z0-voter")) {
                        if (voterKilled.add(p)) kill(p);
                    }
                }
                if (pidsOf("z0-updater").isEmpty() && pidsOf("z0-dashboard").isEmpty() && pidsOf("z0-miner").isEmpty()
                        && pidsOf("z0d").isEmpty() && pidsOf("z0-voter").isEmpty()) {
                    slog("restore: services stopped");
                    return null;
                }
                try {
                    Thread.sleep(200);
                } catch (InterruptedException e) {
                    break;
                }
            }
            slog("restore: services did not stop in time");
            resumeAfterRestore(true);
            return "The running services did not stop in time — nothing was restored. Try again.";
        } catch (Throwable t) {
            resumeAfterRestore(true);
            return "Could not stop the running services — nothing was restored. Try again. (" + t + ")";
        }
    }

    /** End restore quiescence; with restart (the normal case) request a node restart. */
    static void resumeAfterRestore(boolean restart) {
        try {
            if (restart) writeCtl("restart");
        } finally {
            quiescing = false;
            // v3.2.0 Phase 1: let the live-balance monitor restart its watch-only rpc once the
            // node is back (it reports disconnected while z0d is down).
            WatchMonitor wm = sWatch;
            if (wm != null) {
                try {
                    wm.resume();
                    wm.wake();
                } catch (Throwable ignored) {
                }
            }
            // v3.2.0 Phase 2: let the wallet-alert poller poll again now the restore is over.
            alertsWake();
        }
    }

    /** v3.2.0 Phase 1: bridge hooks (DashboardActivity watchEnrol/watchRevoke). */
    static void watchWake() {
        WatchMonitor wm = sWatch;
        if (wm != null) {
            try {
                wm.wake();
            } catch (Throwable ignored) {
            }
        }
    }

    /**
     * v3.2.0 Phase 1 (review fix): hold the watch monitor for the whole bridge enrolment
     * sequence (POST /api/watch/enroll -> ViewVault.seal -> POST /api/watch/enable) so its
     * decision loop cannot wipe the freshly created watch material while watch.json is still
     * disabled and no rpc can spawn/scan the half-enrolled wallet.
     */
    static void watchBeginEnroll() {
        WatchMonitor wm = sWatch;
        if (wm != null) {
            try {
                wm.beginEnroll();
            } catch (Throwable ignored) {
            }
        }
    }

    /** Release the enrolment hold (success or failure) and wake the worker. */
    static void watchEndEnroll() {
        WatchMonitor wm = sWatch;
        if (wm != null) {
            try {
                wm.endEnroll();
            } catch (Throwable ignored) {
            }
        }
    }

    /**
     * v3.2.0 Phase 1: a Stop all services / ACTION_STOP teardown that already called
     * WatchMonitor.stop() was superseded by a newer ACTION_START, so the service (and its
     * watchdog loop) keeps running: restart the monitor worker. No-op unless the monitor was
     * started and is stopped (never touches a restore/migration quiesce or onDestroy teardown).
     */
    private static void reviveWatchAfterCancelledStop() {
        WatchMonitor wm = sWatch;
        if (wm != null) {
            try {
                wm.reviveAfterCancelledStop();
            } catch (Throwable ignored) {
            }
        }
    }

    /** Stop the watch-only rpc and wipe the watch material + sealed secret (revocation). */
    static void watchWipe() {
        WatchMonitor wm = sWatch;
        if (wm != null) {
            try {
                wm.wipeNow();
            } catch (Throwable ignored) {
            }
        }
    }

    /**
     * The command line of /proc/&lt;pid&gt;/cmdline (NUL-separated argv), or null when unreadable.
     * Used only to tell the isolated watch-only rpc from the signing wallet's processes.
     */
    static String[] cmdlineArgs(int pid) {
        try {
            byte[] raw = readAllBytes(new File("/proc/" + pid + "/cmdline"));
            ArrayList<String> out = new ArrayList<>();
            int start = 0;
            for (int i = 0; i <= raw.length; i++) {
                if (i == raw.length || raw[i] == 0) {
                    if (i > start) out.add(new String(raw, start, i - start, StandardCharsets.UTF_8));
                    start = i + 1;
                }
            }
            return out.toArray(new String[0]);
        } catch (Throwable t) {
            return null;
        }
    }

    /** True when the pid is the isolated watch-only live-balance rpc (never a hot-wallet process). */
    static boolean pidIsWatchRpc(int pid) {
        String[] args = cmdlineArgs(pid);
        return args != null && WatchPolicy.isWatchRpcCmdline(args);
    }

    /**
     * Pids named {@code name} that are NOT the watch-only live-balance rpc. The hot-wallet
     * checks (restore quiesce) use this so the monitor's z0-wallet-rpc never blocks a restore;
     * killAll/stopForMigration still use pidsOf and stop every z0-wallet-rpc after watch.stop().
     */
    static List<Integer> hotWalletPids(String name) {
        List<Integer> out = new ArrayList<>();
        for (int p : pidsOf(name)) {
            if (!pidIsWatchRpc(p)) out.add(p);
        }
        return out;
    }

    /**
     * v3.2.0: targeted quiesce for the voter-path vote-journal recovery. Stops ONLY z0d
     * (SIGTERM = its graceful stop) and its child z0-voter — the writers of data/voter/votes —
     * while the local dashboard (and the rest of the service) keeps running, so the recovery
     * request still reaches the dashboard endpoint. Same SUPERVISE_LOCK + quiescing gate as
     * quiesceForRestore, so no watchdog tick can respawn z0d meanwhile. Returns null when z0d
     * and z0-voter are gone (the caller MUST call resumeAfterRestore(true) in a finally block);
     * otherwise returns the user-facing error and resumes the services itself.
     */
    static String quiesceForVoterRecovery() {
        quiescing = true;
        try {
            synchronized (SUPERVISE_LOCK) {
                // waits for an in-flight tick to finish; quiescing blocks the next one
            }
            long start = SystemClock.elapsedRealtime();
            long deadline = start + 45_000L;
            boolean signalled = false;
            java.util.Set<Integer> voterKilled = new java.util.HashSet<>();
            while (SystemClock.elapsedRealtime() < deadline) {
                List<Integer> z = pidsOf("z0d");
                if (!signalled) {
                    signalled = true;
                    for (int p : z) kill(p); // SIGTERM = z0d's graceful stop
                    slog("recovery: stopping node and voter (z0d " + z + ")");
                }
                if (z.isEmpty() || SystemClock.elapsedRealtime() - start > 12_000L) {
                    for (int p : pidsOf("z0-voter")) {
                        if (voterKilled.add(p)) kill(p);
                    }
                }
                if (pidsOf("z0d").isEmpty() && pidsOf("z0-voter").isEmpty()) {
                    slog("recovery: node and voter stopped");
                    return null;
                }
                try {
                    Thread.sleep(200);
                } catch (InterruptedException e) {
                    break;
                }
            }
            slog("recovery: node and voter did not stop in time");
            resumeAfterRestore(true);
            return "The node and voter did not stop in time — nothing was changed. Try again.";
        } catch (Throwable t) {
            resumeAfterRestore(true);
            return "Could not stop the node and voter — nothing was changed. Try again. (" + t + ")";
        }
    }

    /** Log line from a static method (uses the service log file captured in onCreate). */
    private static void slog(String msg) {
        try {
            File f = sLogFile;
            if (f == null) return;
            try (FileOutputStream os = new FileOutputStream(f, true)) {
                os.write((stamp() + " " + msg + "\n").getBytes(StandardCharsets.UTF_8));
            }
        } catch (Throwable ignored) {
        }
    }

    private boolean canRestart(List<Long> stamps, int max, long windowMs) {
        long now = SystemClock.elapsedRealtime();
        while (!stamps.isEmpty() && now - stamps.get(0) > windowMs) stamps.remove(0);
        if (stamps.size() >= max) return false;
        stamps.add(now);
        return true;
    }

    private Process spawn(String name, String[] args, File logFile) throws IOException {
        List<String> cmd = new ArrayList<>();
        cmd.add(new File(bin, name).getAbsolutePath());
        Collections.addAll(cmd, args);
        ProcessBuilder pb = new ProcessBuilder(cmd);
        pb.directory(data);
        // Per-install host id for the vote/journal binding (z0d, dashboard and their children
        // z0-voter, z0-wallet, z0-wallet-rpc and the staking daemon inherit it).
        if (!machineId.isEmpty()) pb.environment().put("Z0_MACHINE_ID", machineId);
        // R4: with patches/android-log-privacy.patch applied z0d logs only the voter fingerprint at
        // voter-key creation, not the pairing code (z0v1:...); the code is shown only through the
        // fresh-auth gated dashboard flow (Settings/Voting -> Show pairing code).
        pb.environment().put("Z0_NO_PAIRING_CODE_LOG", "1");
        // WP2 F090 follow-up (Phase 1): z0-miner is built with patches/miner-parent-watch.patch.
        // With Z0_MINER_PARENT_WATCH=1 it records its parent pid at startup (this app process)
        // and stops itself with exit code 0 (logs/miner.log "parent process exited; miner
        // stopping") within ~1-2 s of this process dying abruptly (crash / OOM), so a crashed
        // service can never leave the miner hashing without the thermal/battery/charging
        // guards. Only z0-miner gets the variable and its argv is unchanged; the other children
        // ignore it and manual runs of z0-miner (without the variable) behave as before.
        if ("z0-miner".equals(name)) pb.environment().put("Z0_MINER_PARENT_WATCH", "1");
        pb.redirectErrorStream(true);
        pb.redirectOutput(ProcessBuilder.Redirect.appendTo(logFile));
        return pb.start();
    }

    /**
     * Keep a live log bounded without breaking the writers or the dashboard's log parsing: when
     * the file exceeds {@code max}, the newest half is kept (starting on a line boundary) and
     * written back IN PLACE. The running process holds the same inode with O_APPEND, so its next
     * line lands at the new end of file. Renaming the file (the old behaviour) left the process
     * writing to the renamed inode while the dashboard read an empty/old file — which made the
     * mining hashrate/shares and the node log tails disappear until the next restart.
     */
    private static void rotateIfBig(File f, long max) {
        try {
            long len = f.length();
            if (!f.exists() || len <= max) return;
            long keep = Math.max(4096L, max / 2);
            keep = Math.min(keep, len);
            byte[] buf = new byte[(int) keep];
            try (java.io.RandomAccessFile raf = new java.io.RandomAccessFile(f, "r")) {
                raf.seek(len - keep);
                raf.readFully(buf);
            }
            // drop the partial first line so the trimmed file starts on a line boundary
            int start = 0;
            while (start < buf.length && buf[start] != '\n') start++;
            if (start < buf.length) start++;
            try (FileOutputStream os = new FileOutputStream(f, false)) {
                os.write(buf, start, buf.length - start);
            }
        } catch (Throwable ignored) {
        }
    }

    /**
     * R4 follow-up: mask any "z0v1:..." pairing code in an existing log file (written by an
     * earlier app version before Z0_NO_PAIRING_CODE_LOG=1 was passed to z0d). The file is
     * rewritten IN PLACE (FileOutputStream overwrite, same technique as rotateIfBig) only when
     * something changed; the caller guarantees the writer (z0d) is not running. Returns the
     * number of codes masked (0 when the file is absent, empty, oversized or already clean),
     * or -1 when reading/writing failed. Never throws.
     */
    private static int scrubZ0dLog(File f) {
        try {
            if (!f.isFile()) return 0;
            long len = f.length();
            if (len <= 0 || len > 16L * 1024L * 1024L) return 0;
            byte[] buf = new byte[(int) len];
            try (FileInputStream in = new FileInputStream(f)) {
                int off = 0;
                while (off < buf.length) {
                    int r = in.read(buf, off, buf.length - off);
                    if (r < 0) break;
                    off += r;
                }
                if (off != buf.length) return -1;
            }
            String old = new String(buf, StandardCharsets.UTF_8);
            String masked = LogScrub.maskPairingCodes(old);
            if (masked.equals(old)) return 0;
            int n = LogScrub.countPairingCodes(old);
            try (FileOutputStream os = new FileOutputStream(f, false)) {
                os.write(masked.getBytes(StandardCharsets.UTF_8));
            }
            return n;
        } catch (Throwable t) {
            return -1;
        }
    }

    // ---------------------------------------------------------------- the watchdog loop

    /** True when this device can run the bundled ARM64 (arm64-v8a) z0 binaries. */
    static boolean abiSupported() {
        try {
            for (String a : Build.SUPPORTED_ABIS) if ("arm64-v8a".equals(a)) return true;
        } catch (Throwable ignored) {
        }
        return false;
    }

    /**
     * WP2 D3: run/keeper.heartbeat "&lt;epoch_secs&gt; &lt;pid&gt;\n", rewritten every tick; keeper_alive is
     * true iff &lt;= 10 s old. WP2 C2 review (G2/#33): every heartbeat write takes loopLock and
     * checks `stopped` inside the lock, and deleteKeeperFiles() takes the same lock, so no
     * heartbeat write can ever land after ACTION_STOP / ctl stop-all / onDestroy deleted the
     * keeper files (stopped is set under loopLock before any deletion).
     */
    private void writeKeeperHeartbeat() {
        synchronized (loopLock) {
            if (stopped) return;
            writeTextAtomic(new File(run, "keeper.heartbeat"), (System.currentTimeMillis() / 1000) + " " + android.os.Process.myPid() + "\n");
        }
    }

    /**
     * WP2 C2 (F032): while the v3 migration is pending or blocked the loop still answers
     * run/ctl, keeps the notification and manager.state fresh and writes the heartbeat (the
     * caller writes it). Returns true when the loop must stop (ctl stop-all).
     */
    private boolean serviceWhileMigrationPending() {
        long now = SystemClock.elapsedRealtime();
        if (handleCtl(0, -1, now)) return true;
        updateNotification(migrationBlocked ? "Update blocked - open the app for details" : "Updating app files…");
        writeMigrationState();
        return false;
    }

    /**
     * run/ctl protocol shared by tick() and the migration wait (same command strings as the
     * shell supervisor; the dashboard only writes run/ctl). Returns true after ctl stop-all
     * (the loop must stop).
     */
    private boolean handleCtl(int z0d, long z0dTicks, long now) {
        File ctl = new File(run, "ctl");
        if (!ctl.exists()) return false;
        String cmd = readText(ctl).trim();
        ctl.delete();
        if (cmd.equals("start")) {
            new File(run, "stopped").delete();
            if (z0d == 0) watchdog.onManualRestart();
            log("ctl: start");
        } else if (cmd.equals("stop")) {
            writeText(new File(run, "stopped"), "1");
            watchdog.onCtlStop();
            log("ctl: stop");
            if (z0d != 0) gracefulStopZ0d(z0d, z0dTicks, "ctl stop");
        } else if (cmd.equals("restart")) {
            new File(run, "stopped").delete();
            watchdog.onManualRestart();
            if (z0d != 0 && (replayActive || !z0dOpenConfirmed)) {
                // WP2 C3 (F025): never SIGTERM a node that is replaying its saved blocks, or a
                // freshly started z0d that has not yet confirmed its store is open (the
                // "loading blocks N%" line only appears after ~1% of the store, so the replay is
                // invisible before that; tick() refreshed the state just before this call). The
                // restart is deferred once and applied when the node is confirmed open and not
                // replaying (tick() consumes it).
                pendingCtlRestart = true;
                log(replayActive
                        ? "ctl: restart deferred — z0d is replaying saved blocks" + (replayPercent >= 0 ? " (" + replayPercent + "%)" : "") + "; restarting when the replay finishes"
                        : "ctl: restart deferred — z0d has not confirmed that its block store is open yet (starting or replaying); restarting when it is open");
            } else {
                pendingCtlRestart = false;
                log("ctl: restart");
                if (z0d != 0) gracefulStopZ0d(z0d, z0dTicks, "ctl restart");
            }
        } else if (cmd.equals("miner-start")) {
            writeText(new File(run, "miner.want"), "1");
            minerGuard.onManualStart(now);
            log("ctl: miner-start (miner enabled; guard rules apply)");
        } else if (cmd.equals("miner-stop")) {
            new File(run, "miner.want").delete();
            minerGuard.onManualStop();
            log("ctl: miner-stop");
            for (int p : pidsOf("z0-miner")) stopMinerExpected(p, now);
        } else if (cmd.equals("miner-restart")) {
            writeText(new File(run, "miner.want"), "1");
            minerGuard.onManualStop();
            minerGuard.onManualStart(now);
            log("ctl: miner-restart");
            for (int p : pidsOf("z0-miner")) stopMinerExpected(p, now);
        } else if (cmd.equals("wallet-enable") || cmd.equals("wallet-disable")) {
            log("ctl: " + cmd + " ignored — wallet mode is set in the dashboard Settings (run/wallet.mode)");
        } else if (cmd.equals("stop-all")) {
            // Manual Stop All Services from the dashboard: stop every process, stop the
            // foreground service and stay stopped until the app is opened again.
            log("ctl: stop-all — stopping every service");
            // WP2 C2 fix round 2: snapshot the generation and set stopped under loopLock FIRST;
            // the side effects (run/user-stopped marker, watchdog alarm cancel, killAll) run only
            // while this stop is still in force, so an ACTION_START that interleaves here is
            // never left marked user-stopped with the alarm cancelled (before, the G2 abort path
            // skipped the stop yet kept the marker written after ACTION_START's delete and the
            // cancelled alarm: the UI showed stopped while z0d ran, WatchdogReceiver skipped and
            // a later START_STICKY self-stop orphaned z0d).
            final long gen;
            synchronized (loopLock) {
                stopped = true;
                gen = startGen;
            }
            final boolean[] sideEffects = {false};
            boolean stillStopped;
            synchronized (loopLock) {
                stillStopped = stopped && gen == startGen;
            }
            if (stillStopped) {
                writeText(new File(run, "user-stopped"), "1\n");
                cancelWatchdogAlarm();
                sideEffects[0] = true;
                killAll();
                // WP2 C2 review (G2): re-check after killAll; a newer ACTION_START (generation
                // changed) keeps the service and its supervisor alive.
                synchronized (loopLock) {
                    stillStopped = stopped && gen == startGen;
                }
                // v3.2.0 Phase 1: the stop was superseded after killAll stopped the live-balance
                // monitor: bring its worker back while the service keeps running.
                if (!stillStopped) reviveWatchAfterCancelledStop();
            }
            // WP2 C1 (F046): terminal stopped state (pids 0, rpc_ok false, stopped true,
            // offline) and the keeper files removed.
            if (stillStopped) {
                writeFinalStoppedState();
                deleteKeeperFiles();
            }
            new android.os.Handler(getMainLooper()).post(() -> {
                boolean stopNow;
                boolean undo;
                synchronized (loopLock) {
                    stopNow = stopped && gen == startGen;
                    undo = !stopped && gen != startGen;
                }
                if (stopNow) {
                    try {
                        stopForeground(true);
                    } catch (Throwable ignored) {
                    }
                    stopSelf();
                } else if (undo && sideEffects[0]) {
                    // WP2 C2 fix round 2: an ACTION_START superseded this stop after the side
                    // effects were applied (its own delete/schedule may have run before ours).
                    // Undo them on the main looper (serialized with onStartCommand) so a running
                    // service is neither marked user-stopped nor left without its alarm.
                    new File(run, "user-stopped").delete();
                    scheduleWatchdogAlarm();
                }
            });
            return true;
        } else {
            log("ctl: unknown command '" + cmd + "' ignored");
        }
        return false;
    }

    /**
     * WP2 C1 (review): the unsupported-architecture manager.state, serialized with the other
     * manager.state writers under SUPERVISE_LOCK and skipped once the service is stopped, so it
     * can never overwrite a terminal stopped state (WP2 C2 review G1: refreshed every 30 s while
     * the parked loop keeps the keeper heartbeat fresh).
     */
    private void writeUnsupportedArchState(String msg) {
        synchronized (SUPERVISE_LOCK) {
            if (stopped) return;
            try {
                JSONObject o = new JSONObject();
                o.put("updated", System.currentTimeMillis() / 1000);
                o.put("unsupported_arch", true);
                o.put("reason", msg);
                o.put("app_version", appVersion);
                o.put("device", deviceInfo());
                writeManagerState(o);
            } catch (Throwable ignored) {
            }
        }
    }

    private void runLoop() {
        int n = 0;
        // this service's watchdog loop is the "keeper": run/keeper.pid stays as diagnostics only,
        // run/keeper.heartbeat is the liveness signal (D3), rewritten every tick below.
        // WP2 C2 review (#33): both writes happen under loopLock with the stopped check, so a
        // loop that lost the race against ACTION_STOP / onDestroy never recreates a keeper file.
        synchronized (loopLock) {
            if (stopped) return;
            writeText(new File(run, "keeper.pid"), String.valueOf(android.os.Process.myPid()));
            writeKeeperHeartbeat();
        }
        if (!abiSupported()) {
            // Phase 21: clearly reject unsupported CPU architectures (the z0 binaries are
            // arm64-v8a only). Keep the foreground service alive, write the reason where the
            // app screen and the dashboard can show it, and start nothing.
            // WP2 C2 review (G1): this branch is TERMINAL for this start (loopTerminal): instead
            // of returning into runLoopEntry's finally-restart (which would spin forever with
            // no delay, rewriting files and fsyncing every pass), the thread parks here until
            // stopped, keeping the keeper heartbeat fresh every 2 s and the unsupported-arch
            // manager.state fresh every 30 s. A later ACTION_START starts a fresh loop.
            String abis = Build.SUPPORTED_ABIS == null ? "unknown" : java.util.Arrays.toString(Build.SUPPORTED_ABIS);
            String msg = "unsupported CPU architecture " + abis + ": Gabara z0 Node needs an ARM64 (arm64-v8a) device";
            log(msg);
            writeText(new File(run, "unsupported-arch"), msg);
            synchronized (loopLock) {
                if (loop == Thread.currentThread()) loopTerminal = true;
            }
            for (int k = 0; ; k++) {
                if (stopped) return;
                if (k % 15 == 0) writeUnsupportedArchState(msg);
                writeKeeperHeartbeat();
                try {
                    Thread.sleep(2000);
                } catch (InterruptedException e) {
                    return;
                }
            }
        }
        // WP2 C3 (F055): after the ABI check and before the migration / node start, seed
        // run/onboarding.json for an existing installation so the first-run wizard stays closed.
        if (stopped) return;
        ensureOnboardingSeed();
        boolean migrated = false;
        while (!stopped) {
            synchronized (loopLock) {
                if (stopped) return;
            }
            writeKeeperHeartbeat();
            if (!migrated) {
                // v3.0.0: stage, verify and apply the bundled binaries/network bundle and the
                // legacy config migration BEFORE anything is started; never start the node on a
                // half-updated directory.
                if (stopped) break;
                migrated = ensureMigratedV3();
                // WP2 C1 (review): ACTION_STOP may have raced the migration; never write the
                // migration state (or anything else) once the service is stopped.
                if (stopped) break;
                if (!migrated) {
                    // WP2 C2 (F032): keep run/ctl, the notification, the state and the heartbeat
                    // alive while the migration is pending or blocked.
                    try {
                        if (serviceWhileMigrationPending()) return;
                    } catch (Throwable t) {
                        log("migration tick error: " + t);
                    }
                    // WP2 C2 review (F032): the wait iterations are not ticks: they must not
                    // advance the tick counter (carrying n over delayed the first post-migration
                    // manager.state write by up to ~28 s).
                    try {
                        Thread.sleep(2000);
                    } catch (InterruptedException e) {
                        return;
                    }
                    continue;
                }
                // WP2 C2 review (F032): the slow migration path wrote a migration_pending
                // manager.state (and refreshed it while it waited/staged). Flip manager.state
                // back at once on success instead of waiting for the next 30 s write, so
                // status and the native screen never show a stale pending/blocked update.
                writeState(false, -1, stateThermal, stateBatTemp, stateFreeMb);
                // v3.2.0 Phase 1: start the isolated watch-only live-balance monitor after the
                // bundled binaries are in place (it stays idle unless run/watch.json enables it
                // and the sealed material matches the bound wallet identity).
                WatchMonitor wm = sWatch;
                if (wm != null) {
                    try {
                        wm.start();
                        // Lift the stopForMigration quiesce (no-op when it was never quiesced): a
                        // deferred/blocked migration attempt may have quiesced the monitor before
                        // this attempt completed in the same service run.
                        wm.resume();
                    } catch (Throwable t) {
                        log("watch monitor start failed: " + t);
                    }
                }
                // v3.2.0 Phase 2: the migration is done — let the wallet-alert poller resume
                // (it was paused by stopForMigration; cursor and delivered ids were kept).
                alertsPaused = false;
                wakeAlertsPoller();
            }
            try {
                tick(n);
            } catch (Throwable t) {
                log("tick error: " + t);
            }
            n++;
            try {
                Thread.sleep(2000);
            } catch (InterruptedException e) {
                return;
            }
        }
    }

    private void writeMigrationState() {
        // WP2 C1 (review): manager.state writers are serialized under SUPERVISE_LOCK, and a stop
        // (ACTION_STOP / ctl stop-all / unsupported arch) must never be overwritten by a
        // migration state.
        synchronized (SUPERVISE_LOCK) {
            if (stopped) return;
            try {
                JSONObject o = new JSONObject();
                o.put("updated", System.currentTimeMillis() / 1000);
                o.put("rpc_ok", false);
                o.put("height", -1);
                o.put("migration_pending", true);
                o.put("migration_blocked", migrationBlocked);
                // WP2 C3 (F146): the recovery action the native screen and the dashboard show.
                o.put("migration_action", migrationBlocked ? "stop-all-or-reboot" : "wait");
                // WP2 C2 review (G6/#31): a blocked migration carries its reason only; a deferred
                // one carries its note only (never a stale reason from an earlier block).
                if (migrationBlocked && !migrationBlockedReason.isEmpty()) o.put("migration_reason", migrationBlockedReason);
                if (!migrationBlocked && !migrationNoteLogged.isEmpty()) o.put("migration_note", migrationNoteLogged);
                o.put("core_version", coreVersion);
                o.put("app_version", appVersion);
                o.put("device", deviceInfo());
                // WP2 C1: an explicit empty/offline state (no process runs while the migration stages
                // files) so the dashboard and the native screen never read a stale running state.
                o.put("z0d_pid", 0);
                o.put("voter_pid", 0);
                o.put("dashboard_pid", 0);
                o.put("miner_pid", 0);
                o.put("stopped", false);
                o.put("sync_state", SyncPolicy.OFFLINE);
                o.put("progress_stalled", false);
                o.put("replay_active", false);
                o.put("rpc_sample_at", 0);
                o.put("low_storage_stop", new File(run, "low_storage.flag").exists());
                // WP2 C2 (F032/F058/F080): the watchdog restart counter, the retry countdown and
                // the owner's user-stopped marker stay visible while the migration waits.
                o.put("restarts_z0d", watchdog.restartsZ0d());
                long nowE = SystemClock.elapsedRealtime();
                long retryIn = migrationRetryAt > nowE ? Math.max(0L, (migrationRetryAt - nowE + 999L) / 1000L) : 0L;
                o.put("migration_retry_in_secs", retryIn);
                o.put("user_stopped", new File(run, "user-stopped").exists());
                writeManagerState(o);
            } catch (Throwable ignored) {
            }
        }
    }

    /** WP2 C2 (F084): one atomic manager.state writer; a failed write is logged at most every 5 min. */
    private void writeManagerState(JSONObject o) {
        if (!writeTextAtomic(new File(run, "manager.state"), o.toString())) {
            long nowE = SystemClock.elapsedRealtime();
            if (nowE - lastStateFailLog > 300_000L) {
                lastStateFailLog = nowE;
                log("manager.state write failed");
            }
        }
    }

    /**
     * WP2 C2 (F031): one SIGTERM per z0d process (pid + /proc starttime). A second signal would
     * exit z0d at once and risk a half-written store, so a z0d that does not finish its graceful
     * stop is never signalled twice (a wait line is logged every 5 min).
     */
    private boolean gracefulStopZ0d(int pid, long startTicks, String reason) {
        if (pid == 0) return false;
        long now = SystemClock.elapsedRealtime();
        if (watchdog.requestStop(pid, startTicks, now, reason)) {
            kill(pid);
            log("SIGTERM sent to z0d pid " + pid + " (" + reason + ")");
            return true;
        }
        if (watchdog.takeWaitLog(pid, startTicks, now)) {
            log("z0d pid " + pid + " still stopping " + ((now - watchdog.stopSentAtMs()) / 1000) + " s after SIGTERM (" + watchdog.stopReason() + ") — waiting, no second signal");
        }
        return false;
    }

    /** WP2 C2: one SIGTERM per z0-miner pid; a hung miner is never signalled twice (logged every 5 min). */
    private void stopMinerOnce(int pid, long now) {
        if (pid == 0) return;
        if (minerStopPid != pid) {
            minerStopPid = pid;
            minerStopAt = now;
            kill(pid);
            log("SIGTERM sent to z0-miner pid " + pid);
        } else if (now - minerStopAt > 120_000L && now - lastMinerWaitLog > 300_000L) {
            lastMinerWaitLog = now;
            log("z0-miner pid " + pid + " still running 2 min after SIGTERM — waiting, no second signal");
        }
    }

    /**
     * WP2 C2 review (G3): every intentional SIGTERM sent to a z0-miner pid goes through here:
     * MinerGuard is told first that this pid's exit is expected (expectedStop = true,
     * stopPid = pid), so an external kill (restore quiesce, migration stop, duplicate cleanup,
     * ctl miner-stop/restart, stop-all, onDestroy) is never counted as a miner crash on the
     * next restart. Static so the static restore quiesce can use the running service's guard.
     */
    private static void killMinerExpected(int pid) {
        if (pid == 0) return;
        MinerGuard g = sMinerGuard;
        if (g != null) g.noteExpectedStop(pid);
        kill(pid);
    }

    /** WP2 C2 review (G3): expected-stop miner SIGTERM with the single-SIGTERM-per-pid logging. */
    private void stopMinerExpected(int pid, long now) {
        if (pid == 0) return;
        minerGuard.noteExpectedStop(pid);
        // WP3 F005: no process runs these arguments once the miner is told to stop.
        new File(run, MinerActive.FILE_NAME).delete();
        stopMinerOnce(pid, now);
    }

    private void tick(int n) {
        synchronized (SUPERVISE_LOCK) {
        if (quiescing || stopped) return; // a restore is quiescing the services, or the service was stopped: spawn nothing
        // adopt whatever survived a service restart
        int z0d = pidsOf("z0d").isEmpty() ? 0 : pidsOf("z0d").get(0);
        long now = SystemClock.elapsedRealtime();
        // v3.2.0 Phase 1: non-blocking wake-up of the isolated watch-only live-balance monitor
        // (the worker thread decides what is due; this tick never waits on the scanner).
        WatchMonitor wmTick = sWatch;
        if (wmTick != null) {
            try {
                wmTick.onTick(now);
            } catch (Throwable ignored) {
            }
        }
        long[] zst = z0d != 0 ? procStat(z0d) : null;
        long zTicks = zst != null ? zst[1] : -1;
        // WP2 C2 (F031): one stop record per z0d process (pid + /proc starttime); a new or
        // adopted z0d clears the previous process's record so a recycled pid is never confused.
        watchdog.observeZ0d(z0d, zTicks);
        // WP2 C2 review (F031/G4): service the stopping state once per tick, whoever sent the
        // SIGTERM (stall, RPC unreachable, ctl stop/restart, low storage): a z0d that is still
        // running after its single SIGTERM gets the documented wait line every 5 min, exactly
        // once per window (WatchdogPolicy.takeWaitLog is shared with gracefulStopZ0d).
        if (z0d != 0 && watchdog.isStopping(z0d, zTicks) && watchdog.takeWaitLog(z0d, zTicks, now)) {
            log("z0d pid " + z0d + " still stopping " + ((now - watchdog.stopSentAtMs()) / 1000) + " s after SIGTERM (" + watchdog.stopReason() + ") — waiting, no second signal");
        }

        // WP2 C3 review (F025): refresh the replay / store-open state from what the CURRENT z0d
        // wrote to logs/z0d.log BEFORE run/ctl is handled. It used to be sampled only every 5th
        // tick, after handleCtl, so a restart requested in the first <= 10 s of a replay reached
        // gracefulStopZ0d and SIGTERMed the replaying z0d.
        boolean replayHealthyNow = false;
        if (z0d != 0) {
            if (z0d != replayLogPid) {
                // First sight of this z0d process: its own log output starts where logs/z0d.log
                // ended when we spawned it. For an adopted process (service restart) the start
                // offset is unknown and the whole log tail decides (legacy rule).
                replayLogPid = z0d;
                replayLogFrom = z0dSpawnLogFrom;
                z0dSpawnLogFrom = -1;
                z0dOpenConfirmed = replayLogFrom < 0;
            }
            replayHealthyNow = updateReplay(readReplayState(), now);
        }

        // --- dashboard control actions (run/ctl), same protocol the shell supervisor used ---
        if (handleCtl(z0d, zTicks, now)) return;

        // --- duplicates (keep the oldest process by start time, kill the rest) ---
        // Do NOT order by pid number: Android recycles pids after ~32768, so a newer process can
        // have a smaller pid than an older one. A child forked by z0-dashboard (df/dumpsys/wallet
        // helpers) also briefly shows the parent's cmdline in /proc/<pid>/cmdline until execve,
        // which looks like a duplicate dashboard. Keep the process with the earliest start time
        // (field 22 of /proc/<pid>/stat) and never act on a process younger than 5 s — transient
        // forks are gone by then, while a real duplicate is older and gets terminated.
        for (String name : new String[]{"z0d", "z0-voter", "z0-dashboard", "z0-miner"}) {
            List<Integer> ps = pidsOf(name);
            if (ps.size() < 2) continue;
            int keep = ps.get(0);
            long oldest = Long.MAX_VALUE;
            for (int p : ps) {
                long[] st = procStat(p);
                if (st != null && st[1] < oldest) {
                    oldest = st[1];
                    keep = p;
                }
            }
            long nowMs = SystemClock.elapsedRealtime();
            for (int p : ps) {
                if (p == keep) continue;
                long[] st = procStat(p);
                long ageMs = st != null ? nowMs - st[1] * 10L : -1; // USER_HZ 100 → 10 ms per tick
                if (ageMs < 5000) continue; // unreadable or a brand-new fork, not a real duplicate
                log("duplicate " + name + " pid " + p + " killed");
                // WP2 C2 review (G3): a killed duplicate z0-miner is an expected exit (not a crash)
                if ("z0-miner".equals(name)) killMinerExpected(p);
                else kill(p);
            }
        }

        // --- restored installation waiting for activation: z0-voter must not run --------
        // While run/restore.pending.json exists the restored keys must not sign votes: z0d is
        // started without --voter and any z0-voter process is stopped.
        final boolean restorePending = new File(run, "restore.pending.json").isFile();
        if (restorePending) {
            for (int p : pidsOf("z0-voter")) {
                log("restore pending: stopping z0-voter pid " + p);
                kill(p);
            }
        }

        // --- ensure z0d (unless stopped from the dashboard: run/stopped) ---
        if (z0d == 0) {
            firstSeenZ0d = 0;
            lastHeight = -1;
            lastHeightChange = 0;
            rpcFails = 0;
            stateRpcOk = false;
            stateHeight = -1;
            // WP2 C1 (F045/F017): no z0d -> no RPC sample; clear peers/tip/stall so a stopped
            // node never reports the last values it had. The replay marker file is kept.
            statePeers = -1;
            statePeersOut = -1;
            stateTipAge = -1;
            stateStalled = -1;
            rpcSampleAt = 0;
            replayActive = false;
            replayPercent = -1;
            lastReplayPercent = -1;
            lastReplayProgressAt = 0;
            lastReplayWarnAt = 0;
            replaySawActive = false;
            replayKind = "";
            pendingCtlRestart = false; // WP2 C3 (F025): a deferred restart dies with the z0d process
            // WP2 C3 review (F025): the replay/open state belongs to the z0d process that wrote it.
            replayLogPid = 0;
            replayLogFrom = -1;
            z0dOpenConfirmed = false;
            z0dSpawnLogFrom = -1;
            if (new File(run, "stopped").exists()) {
                // stopped on purpose from the dashboard: leave the node down until "start"
            } else if (!data.isDirectory()) {
                // data dir missing (e.g. it is a symlink to a microSD card that is not mounted):
                // never start z0d on an empty directory — wait for the volume to come back.
                if (lastDataMissingLog == 0 || now - lastDataMissingLog > 600_000L) {
                    lastDataMissingLog = now;
                    log("data dir missing (" + data.getAbsolutePath() + ") — z0d not started; waiting for the volume");
                }
            } else if (lowStorageHold()) {
                // low-storage shutdown in effect: z0d stays down until free space recovers
                watchdog.onLowStorageHold();
            } else {
                // WP2 C2 (F058/F080/F081/F104/F105): at most 5 automatic restarts per 10 min,
                // no clear shortcut; the initial start, a manual Start/Restart and the
                // low-storage resume consume no budget and are not counted. restarts_z0d is the
                // monotonic watchdog restart count since service start.
                WatchdogPolicy.StartKind kind = watchdog.nextStartKind();
                boolean allowed = kind != WatchdogPolicy.StartKind.AUTO || watchdog.autoAllowed(now);
                if (!allowed) {
                    if (watchdog.markRateLimited(now)) {
                        log("z0d restart rate limit reached (5 automatic restarts in 10 min) — waiting "
                                + ((watchdog.autoRetryAtMs(now) - now + 999) / 1000) + " s; manual Start/Restart is not limited");
                    }
                } else {
                    if (watchdog.clearRateLimited()) log("z0d restart rate limit cleared — starting z0d again");
                    watchdog.onStarted(kind, now); // AUTO: stamp + restartsZ0d++; INITIAL/MANUAL/RESUME: neither
                rotateIfBig(new File(logs, "z0d.log"), 4L * 1024 * 1024);
                // R4 follow-up (finding 18): z0d from v3.0.3 and earlier wrote the pairing code
                // (z0v1:...) to z0d.log. Mask any such code in the existing log (now bounded by
                // rotateIfBig) before z0d starts again; z0d is not running in this branch.
                try {
                    int masked = scrubZ0dLog(new File(logs, "z0d.log"));
                    if (masked > 0) log("z0d.log: masked " + masked + " pairing code(s) written by an earlier version");
                    else if (masked < 0) log("z0d.log: could not scrub pairing codes from the existing log");
                } catch (Throwable t) {
                    log("z0d.log: pairing-code scrub failed: " + t);
                }
                List<String> a = new ArrayList<>();
                a.add("--network"); a.add("main");
                if (!restorePending) {
                    restorePendingLogged = false;
                    a.add("--voter"); a.add(voterAddr());
                } else if (!restorePendingLogged) {
                    restorePendingLogged = true;
                    log("restore pending: z0-voter stays stopped until signing is activated (Settings -> Backup & recovery)");
                }
                Collections.addAll(a, SEEDS);
                a.add("--max-inbound"); a.add("16");
                a.add("--advertise"); a.add("auto");
                a.add(data.getAbsolutePath());
                a.add("127.0.0.1:9930");
                a.add("0.0.0.0:9931");
                if (stopped) return; // WP2 C2 review (G2): never spawn after a stop landed mid-tick
                // WP2 C3 review (F025): remember where logs/z0d.log ends before z0d starts, so
                // the replay/open state of the new process is read from its own lines only.
                long spawnLogFrom = new File(logs, "z0d.log").length();
                try {
                    spawn("z0d", a.toArray(new String[0]), new File(logs, "z0d.log"));
                    z0dSpawnLogFrom = spawnLogFrom;
                    log("started z0d (" + kind + ")");
                } catch (Throwable t) {
                    z0dSpawnLogFrom = -1;
                    log("start z0d failed: " + t);
                }
                }
            }
        } else if (firstSeenZ0d == 0) {
            firstSeenZ0d = now;
            watchdog.onAdopted();
            log("z0d running pid " + z0d);
        }

        // --- ensure dashboard (loopback only: credentials never cross the network) ---
        if (pidsOf("z0-dashboard").isEmpty() && canRestart(dashRestarts, 5, 10 * 60 * 1000L)) {
            if (stopped) return; // WP2 C2 review (G2): never spawn after a stop landed mid-tick
            rotateIfBig(new File(logs, "dashboard.log"), 2L * 1024 * 1024);
            try {
                spawn("z0-dashboard", new String[]{"--base", base.getAbsolutePath(), "--listen", "127.0.0.1:8080"}, new File(logs, "dashboard.log"));
                log("started z0-dashboard");
                // v3.2.0 Phase 2: poll the outbox now the dashboard process is (re)starting.
                wakeAlertsPoller();
            } catch (Throwable t) {
                log("start dashboard failed: " + t);
            }
        }

        // --- update check every 6 h (official z0 upstream releases) ---
        if (now - lastUpdater > 6L * 3600 * 1000 || lastUpdater == 0) {
            lastUpdater = now;
            if (stopped) return; // WP2 C2 review (G2): never spawn after a stop landed mid-tick
            try {
                rotateIfBig(new File(logs, "updater.log"), 1L * 1024 * 1024);
                spawn("z0-updater", new String[]{"--out", new File(run, "updates.json").getAbsolutePath(),
                        "--installed", new File(data, "installed-releases.json").getAbsolutePath()}, new File(logs, "updater.log"));
            } catch (Throwable t) {
                log("updater: " + t);
            }
        }

        // --- Gabara app update check every 12 h (separate from the upstream check above) ---
        // Uses the default project repository (APP_UPDATE_DEFAULT_SOURCE) when
        // run/app-update-source.txt does not exist, or the repository saved in that file; an
        // existing empty file means the owner cleared the source, so nothing is checked.
        // Automatic checks can be turned off with run/app-update-auto = "0". It only writes
        // run/app-updates.json — nothing is downloaded or installed without the owner tapping
        // "Install update" in the dashboard.
        if (now - lastAppUpdater > 12L * 3600 * 1000 || lastAppUpdater == 0) {
            lastAppUpdater = now;
            try {
                File srcFile = new File(run, "app-update-source.txt");
                String src = readText(srcFile).trim();
                String auto = readText(new File(run, "app-update-auto")).trim();
                boolean useDefault = !srcFile.exists();
                if ((!src.isEmpty() || useDefault) && !auto.equals("0") && new File(bin, "z0-updater").exists()) {
                    if (stopped) return; // WP2 C2 review (G2): never spawn after a stop landed mid-tick
                    rotateIfBig(new File(logs, "updater.log"), 1L * 1024 * 1024);
                    List<String> a = new ArrayList<>();
                    a.add("--app");
                    a.add("--out"); a.add(new File(run, "app-updates.json").getAbsolutePath());
                    a.add("--source-file"); a.add(srcFile.getAbsolutePath());
                    a.add("--version-file"); a.add(new File(run, "app-version").getAbsolutePath());
                    spawn("z0-updater", a.toArray(new String[0]), new File(logs, "updater.log"));
                    log("app update check started (source " + (src.isEmpty() ? "default " + APP_UPDATE_DEFAULT_SOURCE : src) + ")");
                }
            } catch (Throwable t) {
                log("app updater: " + t);
            }
        }

        // --- RPC health + chain stall every 5th loop (10 s) ---
        boolean rpcOk = false;
        int height = -1;
        long sampleHeight = -1;
        String nodeTip = "";
        if (n % 5 == 0 && z0d != 0) {
            // z0 3.0.0 replays the stored block store when it opens ("z0d: loading blocks N%"),
            // once after the update, or after an unclean stop: RPC is not listening yet. A
            // healthy replay must never be restarted for the missing RPC answer or a still tip.
            // WP2 C3 review (F025): the replay / store-open state was refreshed from the current
            // z0d's own log output at the top of this tick (before handleCtl); the RPC block uses
            // that same sample instead of reading the log a second time.
            boolean replayHealthy = replayHealthyNow;
            // WP2 C3 (F025): a ctl restart deferred while z0d was replaying its saved blocks (or
            // before it confirmed its store is open) is applied once updateReplay() has cleared
            // replayActive and the store is confirmed open (single-SIGTERM path).
            if (!replayActive && z0dOpenConfirmed && pendingCtlRestart) {
                pendingCtlRestart = false;
                if (!watchdog.isStopping(z0d, zTicks)) {
                    log("ctl: restart (deferred during the replay)");
                    gracefulStopZ0d(z0d, zTicks, "ctl restart");
                }
            }
            if (watchdog.isStopping(z0d, zTicks)) {
                // WP2 C2 (F031): a stopping z0d is expected to stop answering — no RPC or stall
                // trigger while it shuts down (the stop record is per pid + starttime).
                rpcFails = 0;
            } else {
            // WP2 D2 (F017): parse the RPC replies structurally (NodeRpcJson). z0d sorts JSON
            // keys alphabetically, so the top-level version / height / tip_age must be read from
            // the parsed result object, never by substring search.
            String resp = rpc("getinfo");
            NodeRpcJson.Info info = resp == null ? null : NodeRpcJson.parseInfo(resp);
            boolean okInfo = info != null && info.ok();
            if (okInfo) {
                height = (int) Math.min(info.height, Integer.MAX_VALUE);
                sampleHeight = info.height;
                nodeTip = info.tip == null ? "" : info.tip;
                rpcOk = true;
                rpcFails = 0;
                rpcSampleAt = System.currentTimeMillis() / 1000;
                if (info.version != null && !info.version.isEmpty()) coreRunningVersion = info.version; // top-level getinfo version
                statePeers = info.peersCount != null ? info.peersCount.intValue() : -1;
                statePeersOut = info.peersOutbound != null ? info.peersOutbound.intValue() : -1;
                // The node answers RPC, so its store is open: any pending first-replay marker
                // is consumed (covers replays shorter than one 10 s sample). WP2 C3 review
                // (F025): a getinfo answer is also this process's store-open confirmation.
                z0dOpenConfirmed = true;
                consumeReplayPendingIfOpen();
                String sr = rpc("getstallreport");
                NodeRpcJson.Stall st = sr == null ? null : NodeRpcJson.parseStall(sr);
                // Top-level result.tip_age / result.stalled only; cleared on failure, never kept.
                stateTipAge = (st != null && st.tipAge != null && st.tipAge.longValue() >= 0) ? (int) Math.min(st.tipAge.longValue(), Integer.MAX_VALUE) : -1;
                stateStalled = (st != null && st.stalled != null) ? (st.stalled.booleanValue() ? 1 : 0) : -1;
                if (height != lastHeight) {
                    lastHeight = height;
                    lastHeightChange = now;
                } else if (!replayHealthy && netAvailable && now - firstSeenZ0d > 15L * 60 * 1000 && lastHeightChange > 0 && now - lastHeightChange > 15L * 60 * 1000) {
                    // WP2 C2 (F057): a 15-min stall restart needs at least one outbound peer (or,
                    // when the outbound count is unknown, one peer in total). With 0/unknown peers
                    // the node cannot download blocks: log (throttled) and reset the clock.
                    boolean hasPeer = statePeersOut >= 1 || (statePeersOut < 0 && statePeers >= 1);
                    if (hasPeer) {
                        log("STALL: height " + height + " unchanged for 15 min with " + statePeers + " peer(s) (" + statePeersOut + " outbound) -> restarting z0d pid " + z0d);
                        lastHeightChange = now;
                        gracefulStopZ0d(z0d, zTicks, "stall: height unchanged 15 min with peers");
                    } else {
                        if (now - lastStallNoPeerLog > 600_000L) {
                            lastStallNoPeerLog = now;
                            log("STALL: height " + height + " unchanged for 15 min but peers out=" + statePeersOut + " total=" + statePeers + " — not restarting; waiting for peers");
                        }
                        lastHeightChange = now; // back off: a fresh 15 min window once peers exist
                    }
                }
            } else {
                // No valid getinfo answer (unreachable, malformed or a top-level RPC error):
                // clear every sample so the sync state falls back to starting/unknown (F045).
                rpcOk = false;
                height = -1;
                rpcSampleAt = 0;
                statePeers = -1;
                statePeersOut = -1;
                stateTipAge = -1;
                stateStalled = -1;
                if (replayHealthy) {
                    // the node is replaying its store with logged progress: not a failure
                    rpcFails = 0;
                } else {
                    rpcFails++;
                    // no RPC answer for ~3 min while the process exists
                    if (rpcFails >= 18 && now - firstSeenZ0d > 3L * 60 * 1000) {
                        log("RPC unreachable for 3 min -> restarting z0d pid " + z0d);
                        rpcFails = 0;
                        gracefulStopZ0d(z0d, zTicks, "RPC unreachable 3 min");
                    }
                }
            }
            }
            stateRpcOk = rpcOk;
            stateHeight = rpcOk ? height : -1;
        }
        // v3.2.0 Phase 1: feed the live-balance scanner the node tip sample (or a failure sample
        // when z0d is not running / answering) every 10 s; a changed tip or a recovery triggers a
        // refresh cycle within one sample.
        if (n % 5 == 0) {
            WatchMonitor wmSample = sWatch;
            if (wmSample != null) {
                try {
                    if (z0d != 0 && rpcOk && sampleHeight > 0) wmSample.onNodeSample(true, sampleHeight, nodeTip);
                    else wmSample.onNodeSample(false, 0, "");
                } catch (Throwable ignored) {
                }
            }
        }

        // --- thermal / battery / storage every 15th loop (30 s) ---
        int thermal = -1;
        float batTemp = -1;
        long freeMb = -1;
        if (n % 15 == 1) {
            thermal = thermalStatus();
            batTemp = -1f;
            stateBatLevel = -1;
            stateBatStatus = "";
            stateUsb = false;
            stateAc = false;
            try {
                Intent bi = registerReceiver(null, new IntentFilter(Intent.ACTION_BATTERY_CHANGED));
                if (bi != null) {
                    int t = bi.getIntExtra(BatteryManager.EXTRA_TEMPERATURE, -1);
                    if (t > 0) batTemp = t / 10.0f;
                    int lvl = bi.getIntExtra(BatteryManager.EXTRA_LEVEL, -1);
                    int scale = bi.getIntExtra(BatteryManager.EXTRA_SCALE, -1);
                    if (lvl >= 0 && scale > 0) stateBatLevel = Math.round(lvl * 100f / scale);
                    int st = bi.getIntExtra(BatteryManager.EXTRA_STATUS, -1);
                    stateBatStatus = st == BatteryManager.BATTERY_STATUS_CHARGING ? "charging"
                            : st == BatteryManager.BATTERY_STATUS_DISCHARGING ? "discharging"
                            : st == BatteryManager.BATTERY_STATUS_NOT_CHARGING ? "not charging"
                            : st == BatteryManager.BATTERY_STATUS_FULL ? "full" : "unknown";
                    int pl = bi.getIntExtra(BatteryManager.EXTRA_PLUGGED, 0);
                    stateUsb = pl == BatteryManager.BATTERY_PLUGGED_USB;
                    stateAc = pl == BatteryManager.BATTERY_PLUGGED_AC;
                }
            } catch (Throwable ignored) {
            }
            batterySample(z0d);
            freeMb = freeMb();
            sampleStorage(freeMb);
            if (thermal != lastThermal) {
                lastThermal = thermal;
                log("thermal status " + thermal);
            }
            if (freeMb >= 0) checkStorageTiers(freeMb);
            stateThermal = thermal;
            stateBatTemp = batTemp;
            stateFreeMb = freeMb;
            rotateIfBig(new File(logs, "service.log"), 2L * 1024 * 1024);
        }

        // --- optional pool miner: after the telemetry block so the guards use the fresh 30 s
        // battery/thermal sample on the same tick (WP2 C2 F034/F090) ---
        tickMiner(n, now);

        // --- notification + manager.state every ~30 s ---
        if (n % 15 == 3 || n == 1) {
            String txt = "node " + (pidsOf("z0d").isEmpty() ? "down" : "up") + (stateHeight >= 0 ? " · height " + stateHeight : "") +
                    " · voter " + (pidsOf("z0-voter").isEmpty() ? "down" : "ok");
            if (stateThermal > 0) txt += " · thermal " + stateThermal;
            if (!lowWarn.isEmpty()) txt += " · LOW STORAGE < " + lowWarn;
            updateNotification(txt);
            writeState(stateRpcOk, stateHeight, stateThermal, stateBatTemp, stateFreeMb);
        }
        }
    }

    // ---------------------------------------------------------------- storage protection

    /** Reload which tiers were already warned (run/storage.warn: lowest tier index warned, -1 none). */
    private void loadTierState() {
        try {
            int w = Integer.parseInt(readText(new File(run, "storage.warn")).trim());
            for (int i = 0; i <= w && i < tierWarned.length; i++) tierWarned[i] = true;
        } catch (Throwable ignored) {
        }
    }

    private void saveTierState() {
        int lowest = -1;
        for (int i = 0; i < tierWarned.length; i++) if (tierWarned[i]) lowest = i;
        writeText(new File(run, "storage.warn"), String.valueOf(lowest));
    }

    private String tierName(long freeMb) {
        String name = "";
        for (int i = 0; i < STORAGE_TIERS_MB.length; i++) {
            if (freeMb < STORAGE_TIERS_MB[i]) name = STORAGE_TIER_NAMES[i]; else break;
        }
        return name;
    }

    /**
     * Tier warnings at 30 / 20 / 10 / 5 GB free (logged once per crossing, re-armed when free
     * rises 1 GB above the tier) and the safe low-storage shutdown: below 5 GB z0d gets SIGTERM
     * (its graceful stop: peers dropped, node lock taken, no half-written block; z0-voter exits
     * with it, the vote journal is fsynced and untouched), a low_storage.flag is written and the
     * watchdog keeps z0d down until free space is back above 8 GB.
     */
    private void checkStorageTiers(long freeMb) {
        try {
            boolean changed = false;
            for (int i = 0; i < STORAGE_TIERS_MB.length; i++) {
                if (freeMb < STORAGE_TIERS_MB[i] && !tierWarned[i]) {
                    tierWarned[i] = true;
                    changed = true;
                    log("STORAGE WARNING: free " + freeMb + " MB is below the " + STORAGE_TIER_NAMES[i] + " threshold (" + STORAGE_TIERS_MB[i] + " MB)");
                } else if (freeMb > STORAGE_TIERS_MB[i] + TIER_HYSTERESIS_MB && tierWarned[i]) {
                    tierWarned[i] = false;
                    changed = true;
                    log("storage recovered above " + STORAGE_TIER_NAMES[i] + " (free " + freeMb + " MB)");
                }
            }
            if (changed) saveTierState();
            lowWarn = tierName(freeMb);
            if (freeMb < LOW_STORAGE_STOP_MB) {
                File flag = new File(run, "low_storage.flag");
                if (!flag.exists()) {
                    JSONObject f = new JSONObject();
                    f.put("at", System.currentTimeMillis() / 1000);
                    f.put("free_mb", freeMb);
                    writeText(flag, f.toString());
                    watchdog.onLowStorageHold();
                    log("LOW STORAGE SHUTDOWN: free " + freeMb + " MB < " + LOW_STORAGE_STOP_MB + " MB — stopping z0d gracefully (SIGTERM); it stays down until free >= " + LOW_STORAGE_RESUME_MB + " MB");
                }
                List<Integer> z = pidsOf("z0d");
                if (!z.isEmpty()) {
                    int pid = z.get(0);
                    long nowMs = SystemClock.elapsedRealtime();
                    long[] st = procStat(pid);
                    long ticks = st != null ? st[1] : -1;
                    // WP2 C2 (F031): the same single-SIGTERM-per-process rule as every other stop
                    if (!watchdog.isStopping(pid, ticks)) {
                        gracefulStopZ0d(pid, ticks, "low storage: free " + freeMb + " MB < " + LOW_STORAGE_STOP_MB + " MB");
                    } else if (nowMs - watchdog.stopSentAtMs() > 120_000L && nowMs - lastLowLog > 300_000L) {
                        lastLowLog = nowMs;
                        log("low-storage stop: z0d pid " + pid + " still running 2 min after SIGTERM — waiting, no second signal");
                    }
                }
            }
        } catch (Throwable t) {
            log("storage check error: " + t);
        }
    }

    /** True while a low-storage shutdown holds z0d down (flag present and free still below resume). */
    private boolean lowStorageHold() {
        File flag = new File(run, "low_storage.flag");
        if (!flag.exists()) return false;
        long free = freeMb();
        if (free >= LOW_STORAGE_RESUME_MB) {
            if (flag.delete()) {
                // WP2 C2 (F058): the resume after a low-storage hold is a RESUME start (no budget, no count)
                watchdog.onLowStorageCleared();
                log("low-storage hold cleared: free " + free + " MB >= " + LOW_STORAGE_RESUME_MB + " MB — z0d may start again");
            }
            return false;
        }
        long nowMs = SystemClock.elapsedRealtime();
        if (nowMs - lastLowLog > 600_000L) {
            lastLowLog = nowMs;
            log("low-storage hold: z0d stays stopped (free " + free + " MB < " + LOW_STORAGE_RESUME_MB + " MB resume threshold)");
        }
        return true;
    }

    /**
     * Device / hardware / OS details for the dashboard's System → Device page (Phase 21).
     * Read from the Android SDK only — nothing is hardcoded to a specific manufacturer.
     */
    private JSONObject deviceInfo() {
        JSONObject d = new JSONObject();
        try {
            d.put("manufacturer", Build.MANUFACTURER == null ? "" : Build.MANUFACTURER);
            d.put("brand", Build.BRAND == null ? "" : Build.BRAND);
            d.put("model", Build.MODEL == null ? "" : Build.MODEL);
            d.put("device", Build.DEVICE == null ? "" : Build.DEVICE);
            d.put("hardware", Build.HARDWARE == null ? "" : Build.HARDWARE);
            d.put("release", Build.VERSION.RELEASE == null ? "" : Build.VERSION.RELEASE);
            d.put("sdk", Build.VERSION.SDK_INT);
            JSONArray abis = new JSONArray();
            for (String a : Build.SUPPORTED_ABIS) abis.put(a);
            d.put("abis", abis);
            d.put("abi_supported", abiSupported());
            d.put("cores", Runtime.getRuntime().availableProcessors());
            try {
                ActivityManager am = (ActivityManager) getSystemService(ACTIVITY_SERVICE);
                ActivityManager.MemoryInfo mi = new ActivityManager.MemoryInfo();
                am.getMemoryInfo(mi);
                d.put("ram_total_mb", mi.totalMem / (1024L * 1024L));
                d.put("ram_avail_mb", mi.availMem / (1024L * 1024L));
            } catch (Throwable ignored) {
            }
            try {
                StatFs sf = new StatFs(base.getAbsolutePath());
                d.put("storage_total_mb", sf.getTotalBytes() / (1024L * 1024L));
                d.put("storage_free_mb", sf.getAvailableBytes() / (1024L * 1024L));
            } catch (Throwable ignored) {
            }
            try {
                android.util.DisplayMetrics dm = getResources().getDisplayMetrics();
                d.put("screen_w_px", dm.widthPixels);
                d.put("screen_h_px", dm.heightPixels);
                d.put("density_dpi", dm.densityDpi);
            } catch (Throwable ignored) {
            }
        } catch (Throwable ignored) {
        }
        return d;
    }

    /**
     * Miner worker cap from run/perf.json (Settings → Performance): low profile = 1 thread,
     * balanced = 2, custom = its miner_max_workers. 0 means no cap. The node, voter, wallet
     * and staking processes are never affected by performance profiles.
     */
    private int perfMinerCap() {
        try {
            JSONObject p = new JSONObject(readText(new File(run, "perf.json")));
            String prof = p.optString("profile", "auto");
            if ("low".equals(prof)) return 1;
            if ("balanced".equals(prof)) return 2;
            if ("custom".equals(prof) && !p.isNull("miner_max_workers")) return Math.max(1, Math.min(64, p.optInt("miner_max_workers", 64)));
        } catch (Throwable ignored) {
        }
        return 0;
    }

    /** WP3 F088: the Performance profile name (run/perf.json, "auto" when unset/unreadable). */
    private String perfProfile() {
        try {
            JSONObject p = new JSONObject(readText(new File(run, "perf.json")));
            String prof = p.optString("profile", "auto");
            return prof == null || prof.isEmpty() ? "auto" : prof;
        } catch (Throwable ignored) {
            return "auto";
        }
    }

    /**
     * Parse the last "z0d: loading blocks N%" / "z0d: height ..." lines of z0d.log.
     *
     * WP2 C3 review (F025): logs/z0d.log is appended across restarts, so the previous process's
     * "height H (replayed R blocks)" / "RPC on http" lines must not be read as the current
     * process's store-open confirmation. When the current z0d was spawned by this service
     * (replayLogPid set, replayLogFrom >= 0), only the bytes from replayLogFrom on are parsed:
     * before the new process writes anything — or while it is in the first ~1% of a replay,
     * where node.rs prints no "loading blocks" line yet — the state is "starting" (replaying,
     * opened and ready all false). An adopted z0d (replayLogFrom < 0) keeps the legacy
     * whole-tail rule. A log shorter than replayLogFrom (rotated/removed) yields "starting"
     * until the process answers RPC (z0dOpenConfirmed).
     */
    private ReplayLog.State readReplayState() {
        try {
            File f = new File(logs, "z0d.log");
            if (!f.isFile()) return new ReplayLog.State();
            long len = f.length();
            long from = Math.max(0L, len - 64L * 1024);
            if (replayLogPid != 0) {
                if (replayLogFrom < 0) {
                    from = Math.max(0L, len - 64L * 1024);
                } else {
                    if (replayLogFrom > len) return new ReplayLog.State();
                    from = Math.max(from, replayLogFrom);
                }
            }
            int take = (int) Math.min(len - from, 64L * 1024);
            if (take <= 0) return new ReplayLog.State();
            byte[] buf = new byte[take];
            try (java.io.RandomAccessFile raf = new java.io.RandomAccessFile(f, "r")) {
                raf.seek(from);
                raf.readFully(buf);
            }
            return ReplayLog.parse(new String(buf, StandardCharsets.UTF_8));
        } catch (Throwable t) {
            return new ReplayLog.State();
        }
    }

    /**
     * Track the first-replay progress from the z0d log. Returns true while the replay is
     * healthy: z0d is replaying its block store and either the log was written recently or the
     * logged share advanced within the progress timeout. A healthy replay suppresses the
     * RPC-unreachable and stall restarts (never restart a node that is making progress).
     * WP2 C3 review (F025): the current process's own "height H (replayed R blocks)" or
     * "RPC on http" line marks its store as confirmed open (z0dOpenConfirmed).
     */
    private boolean updateReplay(ReplayLog.State rp, long now) {
        if (rp.opened || rp.ready) z0dOpenConfirmed = true;
        if (rp.replaying) {
            if (rp.percent != lastReplayPercent) {
                lastReplayPercent = rp.percent;
                lastReplayProgressAt = now;
            } else if (lastReplayProgressAt == 0) {
                lastReplayProgressAt = now;
            }
            replayActive = true;
            replayPercent = rp.percent;
            // WP2 C1 (F107): the first replay with run/replay-pending.json present is the first
            // replay after a core update; any other replay is an unclean-stop/restart replay.
            if (!replaySawActive) {
                replaySawActive = true;
                replayKind = new File(run, REPLAY_PENDING_FILE).isFile() ? "first_after_update" : "restart";
            }
            long logMtime = 0;
            try {
                logMtime = new File(logs, "z0d.log").lastModified();
            } catch (Throwable ignored) {
            }
            boolean freshLog = logMtime > 0 && Math.abs(System.currentTimeMillis() - logMtime) < REPLAY_LOG_FRESH_MS;
            long sinceProgress = lastReplayProgressAt > 0 ? now - lastReplayProgressAt : -1;
            boolean healthy = ReplayLog.isHealthy(freshLog, sinceProgress, REPLAY_PROGRESS_TIMEOUT_MS);
            if (healthy && firstSeenZ0d > 0 && now - firstSeenZ0d > 10L * 60 * 1000 && lastReplayWarnAt == 0) {
                lastReplayWarnAt = now;
                log("first replay in progress (" + rp.summary() + ") — restarts are suppressed while it makes progress");
            } else if (!healthy && now - lastReplayWarnAt > 600_000L) {
                lastReplayWarnAt = now;
                log("first replay: no progress logged for a while (" + rp.summary() + ")");
            }
            return healthy;
        }
        replayActive = false;
        replayPercent = -1;
        lastReplayPercent = -1;
        lastReplayProgressAt = 0;
        lastReplayWarnAt = 0;
        // The replay completed (the store opened or RPC is serving): consume the pending marker
        // and clear the replay kind. A replay that never got this far keeps the marker.
        if (replaySawActive && (rp.opened || rp.ready)) {
            replaySawActive = false;
            replayKind = "";
            new File(run, REPLAY_PENDING_FILE).delete();
        }
        if (rp.replayedBlocks >= 0 && rp.replayedBlocks != lastReplayedBlocks) {
            lastReplayedBlocks = rp.replayedBlocks;
            log("z0d opened its block store: height " + rp.height + ", replayed " + rp.replayedBlocks + " blocks");
        }
        return false;
    }

    /**
     * WP2 C1 (F107): once the node answers getinfo its store is open, so a replay is finished.
     * Consume a pending first-replay marker that was never seen as an active replay (a replay
     * shorter than one 10 s RPC sample). A replay that is still running keeps the marker.
     */
    private void consumeReplayPendingIfOpen() {
        if (replaySawActive || replayActive) return;
        File p = new File(run, REPLAY_PENDING_FILE);
        if (p.isFile()) {
            p.delete();
            if (!"first_after_update".equals(replayKind)) replayKind = "";
            // WP2 C1 (review finding 30): record a replay that finished before the first 10 s RPC
            // sample so the first-after-update replay is never silently lost.
            log("first replay finished before the first RPC sample — run/replay-pending.json consumed");
        }
    }

    /** Seconds the z0d height has been unchanged (watchdog progress clock), or -1 when unknown. */
    private int heightUnchangedSecs() {
        if (lastHeight < 0 || lastHeightChange <= 0) return -1;
        long s = (SystemClock.elapsedRealtime() - lastHeightChange) / 1000L;
        return s < 0 ? -1 : (int) Math.min(s, Integer.MAX_VALUE);
    }

    private void writeState(boolean rpcOk, int height, int thermal, float batTemp, long freeMb) {
        writeState(rpcOk, height, thermal, batTemp, freeMb, false);
    }

    /**
     * Write run/manager.state atomically (D4). With terminal=true this is the final stopped state
     * (ACTION_STOP / ctl stop-all): pids 0, rpc_ok false, stopped true, sync_state "offline" and
     * no samples. Otherwise the fields carry the WP2 D1 sync state computed by SyncPolicy from
     * the same inputs the dashboard uses (structured RPC samples, replay, low storage, height
     * progress clock).
     */
    private void writeState(boolean rpcOk, int height, int thermal, float batTemp, long freeMb, boolean terminal) {
        // WP2 C1 (review): every manager.state writer is serialized under SUPERVISE_LOCK
        // (tick() and writeFinalStoppedState() already hold it; synchronized is reentrant), so
        // the terminal stopped state and an in-flight state write can never interleave.
        synchronized (SUPERVISE_LOCK) {
        // WP2 C2 fix round 2: a non-terminal state write never lands once the service is
        // stopped. The terminal stopped state (ACTION_STOP / ctl stop-all) or onDestroy may have
        // set stopped while this thread waited for the lock; without this guard the loop's
        // post-migration writeState could overwrite the terminal state with stopped:false and a
        // dead pid as current.
        if (!terminal && stopped) return;
        try {
            JSONObject o = new JSONObject();
            o.put("updated", System.currentTimeMillis() / 1000);
            List<Integer> z = terminal ? Collections.<Integer>emptyList() : pidsOf("z0d");
            List<Integer> v = terminal ? Collections.<Integer>emptyList() : pidsOf("z0-voter");
            List<Integer> d = terminal ? Collections.<Integer>emptyList() : pidsOf("z0-dashboard");
            List<Integer> mn = terminal ? Collections.<Integer>emptyList() : pidsOf("z0-miner");
            // WP2 C2 (F108): *_pid is the pid the uptime sample belongs to (or the live pid when
            // no sample exists yet); the terminal stopped state always reports 0.
            o.put("z0d_pid", terminal ? 0 : (stateZ0dPid > 0 ? stateZ0dPid : (z.isEmpty() ? 0 : z.get(0))));
            o.put("voter_pid", terminal ? 0 : (stateVoterPid > 0 ? stateVoterPid : (v.isEmpty() ? 0 : v.get(0))));
            o.put("dashboard_pid", terminal ? 0 : (stateDashPid > 0 ? stateDashPid : (d.isEmpty() ? 0 : d.get(0))));
            o.put("miner_pid", terminal ? 0 : (stateMinerPid > 0 ? stateMinerPid : (mn.isEmpty() ? 0 : mn.get(0))));
            boolean running = !z.isEmpty();
            boolean lowStop = new File(run, "low_storage.flag").exists();
            boolean rep = !terminal && replayActive;
            Integer peersOut = (!terminal && statePeersOut >= 0) ? Integer.valueOf(statePeersOut) : null;
            Integer tipAge = (!terminal && stateTipAge >= 0) ? Integer.valueOf(stateTipAge) : null;
            Boolean tipStalled = (!terminal && stateStalled >= 0) ? Boolean.valueOf(stateStalled == 1) : null;
            int hu = (terminal || !rpcOk || height <= 0) ? -1 : heightUnchangedSecs();
            boolean progressStalled = SyncPolicy.progressStalled(hu < 0 ? 0 : hu, running, rpcOk, height);
            String syncState = terminal ? SyncPolicy.OFFLINE
                    : SyncPolicy.evaluate(running, rpcOk, height, rep, lowStop, peersOut, tipAge, tipStalled, progressStalled);
            o.put("rpc_ok", rpcOk);
            o.put("height", height);
            // Explicit null when the sample is missing (never a stale value) and always present.
            o.put("peers", (!terminal && statePeers >= 0) ? statePeers : JSONObject.NULL);
            o.put("peers_out", peersOut != null ? peersOut : JSONObject.NULL);
            o.put("tip_age_secs", tipAge != null ? tipAge : JSONObject.NULL);
            o.put("stalled", tipStalled != null ? tipStalled : JSONObject.NULL);
            o.put("rpc_sample_at", (!terminal && rpcSampleAt > 0) ? rpcSampleAt : 0);
            o.put("low_storage_stop", lowStop);
            o.put("progress_stalled", progressStalled);
            o.put("height_unchanged_secs", hu >= 0 ? hu : JSONObject.NULL);
            o.put("sync_state", syncState);
            o.put("stopped", terminal);
            o.put("net", netAvailable);
            // WP2 C2 (F058/F080/F104): the monotonic watchdog restart count since service start
            o.put("restarts_z0d", watchdog.restartsZ0d());
            // WP3 review fix (F035): before the first telemetry sample the fields hold -1
            // (thermal, battery_temp, free_mb). Emit JSON null for "no reading yet" so the
            // dashboard shows "—" instead of -1 °C / -1 MB after every service start.
            o.put("thermal", thermal >= 0 ? thermal : JSONObject.NULL);
            o.put("battery_temp", batTemp >= 0 ? batTemp : JSONObject.NULL);
            o.put("free_mb", freeMb >= 0 ? freeMb : JSONObject.NULL);
            o.put("storage", storageEstimate(freeMb));
            o.put("app_version", appVersion);
            if (!coreVersion.isEmpty()) o.put("core_version", coreVersion);
            if (!coreRunningVersion.isEmpty()) o.put("core_running_version", coreRunningVersion);
            o.put("replay_active", rep);
            o.put("replay_kind", rep && !replayKind.isEmpty() ? replayKind : JSONObject.NULL);
            if (rep && replayPercent >= 0) o.put("replay_percent", replayPercent);
            if (lastReplayedBlocks >= 0) o.put("replayed_blocks", lastReplayedBlocks);
            long sim = simFreeMb();
            if (sim >= 0) o.put("storage_sim_mb", sim);
            if (stateCpuPct >= 0) o.put("cpu_percent", stateCpuPct);
            if (stateBatLevel >= 0) o.put("battery_level", stateBatLevel);
            if (!stateBatStatus.isEmpty()) o.put("battery_status", stateBatStatus);
            o.put("usb_powered", stateUsb);
            o.put("ac_powered", stateAc);
            o.put("uptime_secs", stateUptime);
            // WP2 C2 (F108): each uptime sample is paired with its pid (*_pid above) and the
            // wall time it was taken (*_uptime_at); never written for the terminal state.
            if (!terminal && stateZ0dUp >= 0) {
                o.put("z0d_uptime_s", stateZ0dUp);
                o.put("z0d_uptime_at", stateZ0dUpAt);
            }
            if (!terminal && stateVoterUp >= 0) {
                o.put("voter_uptime_s", stateVoterUp);
                o.put("voter_uptime_at", stateVoterUpAt);
            }
            if (!terminal && stateDashUp >= 0) {
                o.put("dash_uptime_s", stateDashUp);
                o.put("dash_uptime_at", stateDashUpAt);
            }
            if (!terminal && stateMinerUp >= 0) {
                o.put("miner_uptime_s", stateMinerUp);
                o.put("miner_uptime_at", stateMinerUpAt);
            }
            // WP2 C2 (F034): the miner guard state (want, running, paused, reason, detail,
            // paused_since, rate_limited, restarts) for the dashboard Mining page and status.
            // WP2 C2 review (G7): the terminal stopped state never reports a running miner (the
            // process may still be exiting right after killAll()).
            JSONObject ms = minerStateJson();
            if (terminal) ms.put("running", false);
            o.put("miner_state", ms);
            o.put("device", deviceInfo());
            writeManagerState(o);
        } catch (Throwable ignored) {
        }
        }
    }

    /** WP2 C2 (F034): manager.state "miner_state" from the guard + the live process. */
    private JSONObject minerStateJson() {
        JSONObject m = new JSONObject();
        try {
            m.put("want", new File(run, "miner.want").exists());
            m.put("running", !pidsOf("z0-miner").isEmpty());
            m.put("paused", minerGuard.paused());
            m.put("reason", minerGuard.reason());
            m.put("detail", minerGuard.detail());
            long ps = minerGuard.pausedSinceMs();
            if (minerGuard.paused() && ps > 0) {
                long ageS = Math.max(0L, SystemClock.elapsedRealtime() - ps) / 1000L;
                m.put("paused_since", System.currentTimeMillis() / 1000 - ageS);
            } else {
                m.put("paused_since", JSONObject.NULL);
            }
            m.put("rate_limited", minerGuard.rateLimited());
            m.put("restarts", minerGuard.restarts());
        } catch (Throwable ignored) {
        }
        return m;
    }

    /** Terminal state for ACTION_STOP / ctl stop-all: pids 0, rpc_ok false, stopped true, offline. */
    private void writeFinalStoppedState() {
        synchronized (SUPERVISE_LOCK) {
            writeState(false, -1, stateThermal, stateBatTemp, stateFreeMb, true);
        }
    }

    /**
     * WP2 D3: the keeper diagnostics/heartbeat files are removed when the service stops.
     * WP2 C2 review (G2/#33): serialized with writeKeeperHeartbeat() under loopLock, so a
     * heartbeat write that started before the stop completes first and none can follow.
     */
    private void deleteKeeperFiles() {
        synchronized (loopLock) {
            new File(run, "keeper.pid").delete();
            new File(run, "keeper.heartbeat").delete();
        }
    }

    /**
     * Sample the data directory's allocation (StorageScan: st_blocks * 512 per inode, logical
     * file lengths, StatFs available space) at most once a minute, and append a version-2
     * sample to run/storage.alloc.history every 10 minutes (StoragePolicy). A failed scan leaves
     * the reading unavailable (never a stale or partial number) and is logged once per error.
     * Simulated free space (storage.sim-mb, acceptance hook) replaces the available bytes.
     */
    private void sampleStorage(long simFreeMb) {
        try {
            long nowElapsed = SystemClock.elapsedRealtime();
            if (nowElapsed < lastAllocScanAt || nowElapsed - lastAllocScanAt < STORAGE_SCAN_EVERY_MS) return;
            lastAllocScanAt = nowElapsed;
            StorageScan.Snapshot snap;
            try {
                snap = StorageScan.read(data);
            } catch (Throwable t) {
                allocSnap = null;
                String err = String.valueOf(t.getMessage() == null ? t.toString() : t.getMessage());
                allocError = err;
                if (!err.equals(allocErrorLogged)) {
                    allocErrorLogged = err;
                    log("storage allocation unavailable: " + err);
                }
                return;
            }
            if (!allocError.isEmpty()) log("storage allocation available again (" + snap.files + " files)");
            allocError = "";
            allocErrorLogged = "";
            allocSnap = snap;
            long nowWall = System.currentTimeMillis();
            long available = simFreeMb >= 0 ? simFreeMb * 1048576L : snap.available;
            File hf = new File(run, STORAGE_ALLOC_HISTORY);
            StoragePolicy.Sample[] rows = StoragePolicy.parseHistory(hf.exists() ? readText(hf) : "");
            int n = rows.length;
            long lastElapsed = n > 0 ? rows[n - 1].elapsed : -1;
            boolean due = n == 0 || nowElapsed < lastElapsed || nowElapsed - lastElapsed >= STORAGE_ALLOC_SAMPLE_MS;
            if (!due) return;
            StoragePolicy.Sample cur = new StoragePolicy.Sample(StoragePolicy.VERSION, snap.mount, nowElapsed, nowWall, snap.logical, snap.allocated, available, !snap.temporaryWrite);
            String[] keep = StoragePolicy.historyToKeep(rows, snap.mount, nowElapsed, STORAGE_ALLOC_MAX_LINES);
            StringBuilder sb = new StringBuilder(StoragePolicy.HEADER).append('\n');
            for (String l : keep) sb.append(l).append('\n');
            sb.append(StoragePolicy.format(cur)).append('\n');
            // WP2 C2 (F084): atomic write; the content is compared first (unchanged -> no write)
            String content = sb.toString();
            String prev = hf.exists() ? readText(hf) : "";
            if (!content.equals(prev)) writeTextAtomic(hf, content);
        } catch (Throwable t) {
            log("storage sample error: " + t);
        }
    }

    /**
     * Storage growth forecast. Two independent, versioned measurements:
     *
     * <b>Physical (v2, StoragePolicy, run/storage.alloc.history):</b> allocated bytes of the data
     * directory (st_blocks * 512, each inode once) sampled every 10 min; the median pairwise
     * allocated slope over the recent stable samples gives physical_mb_per_day, and
     * days_to_stop_physical = (available - 5 GiB) / rate when the trend is steady. Every state
     * that cannot support a number is named in forecast_state instead: insufficient (fewer than
     * 3 stable samples or a span under 20 min), stale (no sample for over 20 min), temporary
     * write (a checkpoint temp file was present), variable, flat or shrinking, unavailable (the
     * allocation scan failed or the history is of another schema/mount). allocated_mb,
     * logical_mb (file lengths), available_mb (app-available space), alloc_src (lstat or
     * unavailable), temporary_write, physical_samples, physical_window_min, physical_stop_at.
     *
     * <b>Logical (v1, run/storage.history, kept for compatibility):</b> data_mb (logical size),
     * mb_per_day, rate_src, window_min, days_left (free / rate to zero), days_to_stop ((free -
     * 5 GB) / rate), full_at / stop_at. Logical sizes are never mixed with allocated ones.
     *
     * Both: stop_threshold_mb (5 GiB), low_storage_stop, warn_tier.
     */
    private JSONObject storageEstimate(long freeMb) {
        JSONObject s = new JSONObject();
        try {
            long size = allocSnap != null ? allocSnap.logical : dirSize(data);
            long now = System.currentTimeMillis();
            File hf = new File(run, "storage.history");
            ArrayList<long[]> samples = new ArrayList<>();
            if (hf.exists()) {
                for (String line : readText(hf).split("\n")) {
                    String[] p = line.trim().split(" ");
                    if (p.length == 2) {
                        try {
                            samples.add(new long[]{Long.parseLong(p[0]), Long.parseLong(p[1])});
                        } catch (NumberFormatException ignored) {
                        }
                    }
                }
            }
            if (samples.isEmpty()) {
                // seed from the pre-history single-sample file
                File f = new File(run, "storage.stat");
                if (f.exists()) {
                    try {
                        JSONObject p = new JSONObject(readText(f));
                        long t = p.optLong("t", 0), sz = p.optLong("size", 0);
                        if (t > 0 && sz > 0) samples.add(new long[]{t, sz});
                    } catch (Throwable ignored) {
                    }
                }
            }
            long lastT = samples.isEmpty() ? 0 : samples.get(samples.size() - 1)[0];
            if (lastT == 0 || now - lastT >= 10L * 60 * 1000) samples.add(new long[]{now, size});
            while (!samples.isEmpty() && now - samples.get(0)[0] > 24L * 3600 * 1000) samples.remove(0);
            while (samples.size() > 200) samples.remove(0);
            StringBuilder sb = new StringBuilder();
            for (long[] p : samples) sb.append(p[0]).append(' ').append(p[1]).append('\n');
            // WP2 C2 (F084): rewrite run/storage.history atomically and ONLY when its content
            // changed (a sample was added or expired); otherwise leave the file untouched.
            String prevHist = hf.exists() ? readText(hf) : "";
            String histContent = sb.toString();
            if (!histContent.equals(prevHist)) writeTextAtomic(hf, histContent);
            double mbPerDay = 0.0;
            boolean measured = false;
            long windowMin = 0;
            ArrayList<long[]> win = new ArrayList<>();
            for (long[] p : samples) if (now - p[0] <= 6L * 3600 * 1000) win.add(p);
            if (win.size() >= 2) {
                long[] a = win.get(0), b = win.get(win.size() - 1);
                long span = b[0] - a[0];
                long grew = b[1] - a[1];
                if (span >= 20L * 60 * 1000 && grew > 0) {
                    mbPerDay = grew / 1048576.0 * (86400000.0 / span);
                    measured = true;
                    windowMin = span / 60000;
                }
            }
            s.put("data_mb", size / 1048576L);
            if (measured) {
                s.put("mb_per_day", Math.round(mbPerDay));
                s.put("rate_src", "measured");
                s.put("window_min", windowMin);
                if (freeMb > 0) {
                    double rate = Math.max(1.0, mbPerDay);
                    double daysZero = freeMb / rate;
                    double daysStop = Math.max(0.0, (freeMb - LOW_STORAGE_STOP_MB) / rate);
                    s.put("days_left", Math.round(daysZero));
                    s.put("days_to_stop", Math.round(daysStop * 10.0) / 10.0);
                    s.put("full_at", now / 1000 + Math.round(daysZero * 86400.0));
                    s.put("stop_at", now / 1000 + Math.round(daysStop * 86400.0));
                }
            } else {
                // rc11: no hardcoded 6,500 MB/day fallback. Until the logical history holds a
                // real measured window these estimates stay unset ("pending"); the dashboard
                // shows "Calculating after synchronisation" / "Collecting samples" instead.
                s.put("mb_per_day", JSONObject.NULL);
                s.put("rate_src", "pending");
                s.put("window_min", 0);
                s.put("days_left", JSONObject.NULL);
                s.put("days_to_stop", JSONObject.NULL);
                s.put("full_at", JSONObject.NULL);
                s.put("stop_at", JSONObject.NULL);
            }
            s.put("stop_threshold_mb", LOW_STORAGE_STOP_MB);
            s.put("low_storage_stop", new File(run, "low_storage.flag").exists());
            s.put("warn_tier", lowWarn);

            // ---- version-2 allocated accounting (StoragePolicy) ----
            s.put("history_version", StoragePolicy.VERSION);
            s.put("logical_mb", size / 1048576L);
            long availBytes = freeMb >= 0 ? freeMb * 1048576L : -1;
            if (availBytes >= 0) s.put("available_mb", availBytes / 1048576L);
            else s.put("available_mb", JSONObject.NULL);
            // v3.2.0 forecast: exact free bytes and the reserve / resume / warning thresholds the
            // service enforces (the dashboard forecast reads them instead of hardcoded numbers).
            long simFc = simFreeMb();
            long availExact = simFc >= 0 ? simFc * 1048576L : (allocSnap != null && allocSnap.available >= 0 ? allocSnap.available : -1);
            if (availExact >= 0) s.put("available_bytes", availExact);
            else s.put("available_bytes", JSONObject.NULL);
            s.put("stop_reserve_bytes", LOW_STORAGE_STOP_MB * 1048576L);
            s.put("resume_bytes", LOW_STORAGE_RESUME_MB * 1048576L);
            JSONArray tierBytes = new JSONArray();
            for (long t : STORAGE_TIERS_MB) tierBytes.put(t * 1048576L);
            s.put("warn_tiers_bytes", tierBytes);
            StoragePolicy.Sample[] rows = new StoragePolicy.Sample[0];
            if (allocSnap != null) {
                File af = new File(run, STORAGE_ALLOC_HISTORY);
                rows = StoragePolicy.parseHistory(af.exists() ? readText(af) : "");
            }
            StoragePolicy.Forecast fc = null;
            if (allocSnap != null) {
                fc = StoragePolicy.estimate(rows, SystemClock.elapsedRealtime());
                s.put("allocated_mb", allocSnap.allocated / 1048576L);
                s.put("alloc_src", "lstat");
                s.put("alloc_files", allocSnap.files);
                s.put("temporary_write", allocSnap.temporaryWrite);
                s.put("temporary_mb", allocSnap.temporary / 1048576L);
                s.put("forecast_state", fc.state);
                s.put("physical_samples", fc.samples);
                s.put("physical_window_min", fc.windowMin);
                // WP2 C3 (F076): fractional measured values are kept as they are (never rounded to
                // 0 MiB/day or 0.0 days); only the "estimate" state carries them — every other
                // state (flat/shrinking, variable, insufficient, stale, ...) emits null.
                boolean estState = StoragePolicy.STATE_ESTIMATE.equals(fc.state);
                if (estState && fc.physicalBytesPerDay != null && fc.physicalBytesPerDay > 0) s.put("physical_mb_per_day", fc.physicalBytesPerDay / 1048576.0);
                else s.put("physical_mb_per_day", JSONObject.NULL);
                if (estState && fc.daysToStop != null) {
                    s.put("days_to_stop_physical", fc.daysToStop);
                    s.put("physical_stop_at", System.currentTimeMillis() / 1000 + Math.round(fc.daysToStop * 86400.0));
                } else {
                    s.put("days_to_stop_physical", JSONObject.NULL);
                    s.put("physical_stop_at", JSONObject.NULL);
                }
                // v3.2.0: measured-rate quartiles (uncertainty range) only in the estimate state.
                if (estState && fc.rateLowBytesPerDay != null && fc.rateHighBytesPerDay != null) {
                    s.put("physical_rate_low_mb_per_day", fc.rateLowBytesPerDay / 1048576.0);
                    s.put("physical_rate_high_mb_per_day", fc.rateHighBytesPerDay / 1048576.0);
                } else {
                    s.put("physical_rate_low_mb_per_day", JSONObject.NULL);
                    s.put("physical_rate_high_mb_per_day", JSONObject.NULL);
                }
            } else {
                s.put("allocated_mb", JSONObject.NULL);
                s.put("alloc_src", "unavailable");
                s.put("temporary_write", false);
                s.put("forecast_state", StoragePolicy.STATE_UNAVAILABLE);
                s.put("physical_samples", 0);
                s.put("physical_window_min", 0);
                s.put("physical_mb_per_day", JSONObject.NULL);
                s.put("days_to_stop_physical", JSONObject.NULL);
                s.put("physical_stop_at", JSONObject.NULL);
                s.put("physical_rate_low_mb_per_day", JSONObject.NULL);
                s.put("physical_rate_high_mb_per_day", JSONObject.NULL);
                if (!allocError.isEmpty()) s.put("alloc_error", allocError);
            }
            // ---- v3.2.0 post-fill window (run/storage.fill-since written by the dashboard) ----
            long nowSecs = System.currentTimeMillis() / 1000;
            long marker = readFillSince();
            boolean markerOk = marker > 0 && marker <= nowSecs + 60 && nowSecs - marker <= FILL_SINCE_MAX_AGE_SECS;
            StoragePolicy.Forecast pf = markerOk && allocSnap != null
                    ? StoragePolicy.estimateSince(rows, SystemClock.elapsedRealtime(), marker * 1000L)
                    : null;
            if (pf != null) {
                boolean pEst = StoragePolicy.STATE_ESTIMATE.equals(pf.state);
                s.put("post_fill_state", pf.state);
                s.put("post_fill_samples", pf.samples);
                s.put("post_fill_window_min", pf.windowMin);
                if (pEst && pf.physicalBytesPerDay != null && pf.physicalBytesPerDay > 0) s.put("post_fill_mb_per_day", pf.physicalBytesPerDay / 1048576.0);
                else s.put("post_fill_mb_per_day", JSONObject.NULL);
                if (pEst && pf.rateLowBytesPerDay != null && pf.rateHighBytesPerDay != null) {
                    s.put("post_fill_rate_low_mb_per_day", pf.rateLowBytesPerDay / 1048576.0);
                    s.put("post_fill_rate_high_mb_per_day", pf.rateHighBytesPerDay / 1048576.0);
                } else {
                    s.put("post_fill_rate_low_mb_per_day", JSONObject.NULL);
                    s.put("post_fill_rate_high_mb_per_day", JSONObject.NULL);
                }
                s.put("post_fill_since", marker);
            } else {
                s.put("post_fill_state", StoragePolicy.STATE_INSUFFICIENT);
                s.put("post_fill_samples", 0);
                s.put("post_fill_window_min", 0);
                s.put("post_fill_mb_per_day", JSONObject.NULL);
                s.put("post_fill_rate_low_mb_per_day", JSONObject.NULL);
                s.put("post_fill_rate_high_mb_per_day", JSONObject.NULL);
                s.put("post_fill_since", markerOk ? Long.valueOf(marker) : JSONObject.NULL);
            }
            storageEstErrorLogged = false;
        } catch (Throwable t) {
            // WP2 C3 (A4): an internal error no longer yields a silently empty storage object.
            if (!storageEstErrorLogged) {
                storageEstErrorLogged = true;
                log("storage estimate error: " + t);
            }
        }
        return s;
    }

    private static long dirSize(File f) {
        if (f.isFile()) return f.length();
        long s = 0;
        File[] kids = f.listFiles();
        if (kids != null) for (File k : kids) s += dirSize(k);
        return s;
    }

    // ---------------------------------------------------------------- RPC / sensors

    private String rpc(String method) {
        try {
            String token = readText(new File(data, "rpc-token")).trim();
            if (token.isEmpty()) return null;
            HttpURLConnection c = (HttpURLConnection) new URL("http://127.0.0.1:9930/").openConnection();
            c.setConnectTimeout(1500);
            c.setReadTimeout(4000);
            c.setRequestMethod("POST");
            c.setDoOutput(true);
            c.setRequestProperty("Content-Type", "application/json");
            c.setRequestProperty("Authorization", "Bearer " + token);
            byte[] body = ("{\"method\":\"" + method + "\",\"params\":{}}").getBytes(StandardCharsets.UTF_8);
            c.setFixedLengthStreamingMode(body.length);
            try (OutputStream os = c.getOutputStream()) {
                os.write(body);
            }
            int code = c.getResponseCode();
            InputStream in = code / 100 == 2 ? c.getInputStream() : c.getErrorStream();
            ByteArrayOutputStream bo = new ByteArrayOutputStream();
            if (in != null) {
                byte[] buf = new byte[8192];
                int r;
                while ((r = in.read(buf)) > 0 && bo.size() < 1 << 20) bo.write(buf, 0, r);
                in.close();
            }
            c.disconnect();
            if (code / 100 != 2) return null;
            // WP2 D2: no substring "error" test here — NodeRpcJson.result() rejects a non-null
            // top-level "error" member structurally (a nested "error" string in a valid reply is
            // not an RPC failure).
            return new String(bo.toByteArray(), StandardCharsets.UTF_8);
        } catch (Throwable t) {
            return null;
        }
    }

    @SuppressWarnings("deprecation")
    private int thermalStatus() {
        try {
            if (Build.VERSION.SDK_INT >= 29) {
                PowerManager pm = (PowerManager) getSystemService(POWER_SERVICE);
                return pm.getCurrentThermalStatus();
            }
        } catch (Throwable ignored) {
        }
        return 0;
    }

    private float batteryTemp() {
        try {
            Intent b = registerReceiver(null, new IntentFilter(Intent.ACTION_BATTERY_CHANGED));
            if (b != null) {
                int t = b.getIntExtra(BatteryManager.EXTRA_TEMPERATURE, -1);
                if (t > 0) return t / 10.0f;
            }
        } catch (Throwable ignored) {
        }
        return -1;
    }

    /**
     * run/miner.json, or null when absent/has no address. WP3 review fix (F005): always read
     * fresh from disk. The file is a few hundred bytes and read at most once per 2 s tick; the
     * former 10 s cache meant a Start / Restart issued just after saving spawned z0-miner with
     * the old cached config (old reward address / pool / rig / workers, written to
     * run/miner.active.json as the "active" argv) and left the guard's live fields
     * (temp_limit_c, charging_only) stale. With no cache, handleCtl 'miner-start' /
     * 'miner-restart' and the tickMiner -> startMiner path in the same tick see the saved
     * config as of the command.
     */
    private JSONObject minerConfig() {
        try {
            File f = new File(run, "miner.json");
            if (!f.exists()) return null;
            JSONObject o = new JSONObject(readText(f));
            if (o.optString("address", "").trim().isEmpty()) return null;
            return o;
        } catch (Throwable t) {
            return null;
        }
    }

    /**
     * WP2 C2 (F034/F090): adapter around MinerGuard. The guard owns the pause/stop/start
     * decisions, the guard-resume cooldown, the crash budget and the transition logging; this
     * method reads the live inputs (run/miner.want, run/miner.json, the miner pid and the fresh
     * battery/thermal sample) and applies the returned action (STOP once per pid via
     * stopMinerOnce, START via startMiner).
     */
    private void tickMiner(int n, long now) {
        if (stopped) return; // WP2 C2 fix round 2: never stop/start the miner after a stop landed mid-tick
        try {
            MinerGuard.In in = new MinerGuard.In();
            File wantF = new File(run, "miner.want");
            JSONObject cfg = minerConfig();
            List<Integer> ps = pidsOf("z0-miner");
            in.want = wantF.exists();
            in.configured = cfg != null;
            in.binaryExists = new File(bin, "z0-miner").exists();
            in.pid = ps.isEmpty() ? 0 : ps.get(0);
            if (in.pid == 0) minerStopPid = 0; // the stopped process is gone: a new pid may be signalled
            in.haveSample = stateUptime > 0;
            in.thermal = stateThermal;
            in.batTemp = stateBatTemp;
            in.chargingOnly = cfg != null && cfg.optBoolean("charging_only", true);
            // Hard ceiling 45 C on top of the configured limit (30..70 from the dashboard) so a
            // mis-set config can never run the miner at a battery-damaging temperature.
            in.tempLimit = cfg != null ? Math.min(Math.max(30, cfg.optInt("temp_limit_c", 40)), 45) : 40;
            in.powered = stateUsb || stateAc;
            in.nowMs = now;
            MinerGuard.Out out = minerGuard.decide(in);
            if (out.action == MinerGuard.Out.STOP) stopMinerExpected(in.pid, now);
            else if (out.action == MinerGuard.Out.START) startMiner(cfg, now);
            if (!out.logLine.isEmpty()) log(out.logLine);
        } catch (Throwable t) {
            log("miner tick error: " + t);
        }
    }

    /** WP2 C2: start z0-miner with the configured arguments (a failed spawn counts against the guard). */
    private void startMiner(JSONObject cfg, long now) {
        try {
            // WP3 review fix (F005): never spawn with a config object captured on an earlier
            // tick — re-read run/miner.json as of the spawn (minerConfig() has no cache), so the
            // argv and run/miner.active.json always match the saved config at Start/Restart.
            JSONObject fresh = minerConfig();
            if (fresh == null) return;
            cfg = fresh;
            String addr = cfg.optString("address", "").trim();
            String site = cfg.optString("pool_site", "https://pool.z0.network").trim();
            String rig = cfg.optString("rig", "rig1").trim();
            if (site.isEmpty()) site = "https://pool.z0.network";
            if (rig.isEmpty()) rig = "rig1";
            int configuredWorkers = MinerActive.configuredWorkers(cfg.optInt("cpu_workers", 1));
            int perfCap = perfMinerCap();
            int workers = MinerActive.effectiveWorkers(configuredWorkers, perfCap);
            // WP3 review fix (F088): record the profile cap only when it actually reduced the
            // configured workers (same rule as the stopped-state view in main.rs), so the
            // dashboard never says "capped" when the configured workers already fit the cap.
            int appliedCap = MinerActive.appliedCap(configuredWorkers, perfCap);
            List<String> a = new ArrayList<>();
            a.add("--address"); a.add(addr);
            a.add("--network"); a.add("main");
            a.add("--engine"); a.add("cpu");
            a.add("--cpu-workers"); a.add(String.valueOf(workers));
            a.add("--rig"); a.add(rig);
            a.add("--pool-site"); a.add(site);
            rotateIfBig(new File(logs, "miner.log"), 1L * 1024 * 1024);
            if (stopped) return; // WP2 C2 fix round 2: never spawn z0-miner after a stop landed mid-tick
            try {
                Process mp = spawn("z0-miner", a.toArray(new String[0]), new File(logs, "miner.log"));
                // WP3 F005/F088: remember the argv this process was really spawned with, so the
                // dashboard can mark later edits to the reward address / pool site / rig / CPU
                // workers as "pending — press Restart to apply" and show the effective workers.
                long mpid = 0L;
                try {
                    mpid = mp != null ? mp.pid() : 0L;
                } catch (Throwable ignored) {
                }
                String active = MinerActive.json(addr, site, rig, configuredWorkers, workers, appliedCap, appliedCap > 0 ? perfProfile() : null, mpid, System.currentTimeMillis() / 1000);
                if (!writeTextAtomic(new File(run, MinerActive.FILE_NAME), active)) log("warning: could not write run/" + MinerActive.FILE_NAME);
                log("started z0-miner (cpu workers " + workers + (appliedCap > 0 ? " capped from " + configuredWorkers + " by performance profile" : "") + ", rig " + rig + ", pool " + site + ")");
            } catch (Throwable t) {
                log("start z0-miner failed: " + t);
                minerGuard.onStartFailed(now);
            }
        } catch (Throwable t) {
            log("start z0-miner failed: " + t);
            minerGuard.onStartFailed(now);
        }
    }

    /** The post-fill marker run/storage.fill-since (Unix seconds) written by the dashboard, or -1. */
    private long readFillSince() {
        try {
            File f = new File(run, STORAGE_FILL_SINCE_FILE);
            if (!f.exists()) return -1;
            long v = Long.parseLong(readText(f).trim());
            return v > 0 ? v : -1;
        } catch (Throwable t) {
            return -1;
        }
    }

    /** Simulated free MB from run/storage.sim-mb (acceptance-test hook), or -1 when absent/invalid. */
    private long simFreeMb() {
        File f = new File(run, STORAGE_SIM_FILE);
        if (!f.exists()) return -1;
        try {
            long v = Long.parseLong(readText(f).trim());
            return v >= 0 ? v : -1;
        } catch (Throwable t) {
            return -1;
        }
    }

    private long freeMb() {
        long sim = simFreeMb();
        if (sim != lastSimLogged) {
            lastSimLogged = sim;
            if (sim >= 0) log("storage simulation active: free " + sim + " MB (run/" + STORAGE_SIM_FILE + ", test hook)");
            else log("storage simulation cleared: using the real free-space reading");
        }
        if (sim >= 0) return sim;
        try {
            // the volume that holds the data dir (internal storage, or the microSD card when
            // data is a symlink to the app's external files dir there); StatFs follows symlinks
            String p = data.isDirectory() ? data.getAbsolutePath() : base.getAbsolutePath();
            StatFs st = new StatFs(p);
            return st.getAvailableBytes() / 1048576L;
        } catch (Throwable t) {
            return -1;
        }
    }

    private void killAll() {
        // v3.2.0 Phase 1: stop the live-balance monitor first so it cannot respawn its watch-only
        // z0-wallet-rpc while the processes below are being killed (run/watch.sealed and the
        // watch material stay on disk: monitoring resumes on the next service start). If this
        // teardown is superseded by a newer ACTION_START before it completes, the monitor is
        // revived (reviveWatchAfterCancelledStop) because the service keeps running.
        WatchMonitor wm = sWatch;
        if (wm != null) {
            try {
                wm.stop();
            } catch (Throwable ignored) {
            }
        }
        // WP3 F004 (D2, one-shot mining): Stop all services (ctl stop-all) and ACTION_STOP are a
        // full stop — the owner's miner enable request (run/miner.want) is cleared here, so the
        // miner never restarts by itself after Stop-all + reopening the app, an app update or a
        // reboot. The active-args file goes with it (F005).
        if (new File(run, "miner.want").delete()) log("miner disabled: run/miner.want removed (stop all services)");
        new File(run, MinerActive.FILE_NAME).delete();
        // wallet processes first: stopping them wipes the in-memory passphrase / session, then
        // the node, voter, dashboard and miner
        for (String name : new String[]{"z0-wallet-rpc", "z0-wallet", "pa2-prover", "sa2-prover", "z0d", "z0-voter", "z0-dashboard", "z0-updater"}) {
            for (int p : pidsOf(name)) kill(p);
        }
        // WP2 C2 review (G3): every SIGTERM to a z0-miner pid is an expected stop for MinerGuard
        for (int p : pidsOf("z0-miner")) killMinerExpected(p);
        log("stopped by user: processes killed");
    }

    // ---------------------------------------------------------------- wallet alerts delivery (v3.2.0 Phase 2)

    /** Wake the alert delivery poller of the running service (app resume / restore resume). */
    static void alertsWake() {
        NodeService s = sRunning;
        if (s != null) s.wakeAlertsPoller();
    }

    private void wakeAlertsPoller() {
        synchronized (alertsWake) {
            alertsWakeFlag = true;
            alertsWake.notifyAll();
        }
    }

    /**
     * The z0-alerts poller loop (own thread; never takes SUPERVISE_LOCK, so a slow loopback
     * outbox reply — the route may run the autostake evaluation — can never stall the watchdog,
     * Stop all services or a restore). Waits on alertsWake between polls; woken by service
     * start, app resume, network return, restore resume, migration completion and the dashboard
     * spawn. Exits when `stopped` is set (ACTION_STOP / onDestroy); an unexpected exit while
     * running restarts itself once, like the watchdog loop. Everything is persisted in
     * SharedPreferences "z0_alerts", so the cursor and delivered ids survive the service being
     * destroyed and recreated. Poll failures back off 10 -> 20 -> 40 -> 60 s and log only a
     * static line (never an id, amount or kind).
     */
    private void runAlertsLoop() {
        try {
            long backoff = 0;
            while (!stopped) {
                int r = ALERTS_POLL_IDLE;
                boolean paused = quiescing || alertsPaused;
                if (!paused) {
                    try {
                        r = alertsPollOnce();
                    } catch (Throwable t) {
                        r = ALERTS_POLL_FAIL;
                    }
                }
                long waitMs;
                if (r == ALERTS_POLL_BUSY) {
                    backoff = 0;
                    waitMs = ALERTS_POLL_BUSY_MS;
                } else if (r == ALERTS_POLL_IDLE) {
                    backoff = 0;
                    waitMs = netAvailable ? ALERTS_POLL_IDLE_MS : ALERTS_POLL_NONET_MS;
                } else if (paused) {
                    // Paused for a restore / migration: not a failure, no backoff growth.
                    waitMs = ALERTS_POLL_IDLE_MS;
                } else {
                    backoff = backoff <= 0 ? ALERTS_BACKOFF_MIN_MS : Math.min(ALERTS_BACKOFF_MAX_MS, backoff * 2);
                    waitMs = netAvailable ? backoff : Math.max(backoff, ALERTS_POLL_NONET_MS);
                    if (backoff != alertsFailLogged) {
                        alertsFailLogged = backoff;
                        log("alerts: poll failed; retrying in " + (waitMs / 1000) + " s");
                    }
                }
                if (r != ALERTS_POLL_FAIL && alertsFailLogged != 0) {
                    alertsFailLogged = 0;
                    log("alerts: poll recovered");
                }
                synchronized (alertsWake) {
                    if (!alertsWakeFlag && !stopped) {
                        try {
                            alertsWake.wait(waitMs);
                        } catch (InterruptedException ignored) {
                        }
                    }
                    alertsWakeFlag = false;
                }
            }
        } catch (Throwable t) {
            log("alerts: poller error");
        } finally {
            synchronized (loopLock) {
                if (alertsThread == Thread.currentThread()) {
                    alertsThread = null;
                    if (!stopped) {
                        Thread t = new Thread(this::runAlertsLoop, "z0-alerts");
                        t.setDaemon(true);
                        alertsThread = t;
                        t.start();
                    }
                }
            }
        }
    }

    /**
     * One poll: GET the outbox after the local cursor, post what WalletAlertsPolicy.deliver
     * decides, persist the cursor/delivered ids/queued ack (SharedPreferences commit BEFORE any
     * ack, so a crash cannot re-post an already delivered event), then POST /api/alerts/ack with
     * the delivered seqs and the real permission/blocked report when one is owed (new delivery,
     * cursor moved, permission/blocked changed, or the 60 s heartbeat). Returns
     * ALERTS_POLL_BUSY when something was posted or an ack is owed, ALERTS_POLL_IDLE on a
     * successful poll with nothing to do, ALERTS_POLL_FAIL when the dashboard is unreachable or
     * the reply is not understood. Never throws; never logs ids/amounts/kinds.
     */
    private int alertsPollOnce() {
        if (run == null) return ALERTS_POLL_FAIL;
        String token = readAlertToken(run);
        if (token.isEmpty()) return ALERTS_POLL_FAIL;
        if (!token.equals(alertsCsrfToken)) {
            // Token rotated (regenerate / restored backup): the cached CSRF token belongs to the
            // previous dashboard session; drop it so the next ack fetches a fresh one.
            alertsCsrf = "";
            alertsCsrfToken = token;
        }
        SharedPreferences prefs = getSharedPreferences(ALERTS_PREFS, MODE_PRIVATE);
        long lastSeq = Math.max(0L, prefs.getLong(ALERTS_PREF_LAST_SEQ, 0L));
        long ackedSeq = Math.max(0L, prefs.getLong(ALERTS_PREF_ACKED_SEQ, 0L));
        String body = alertsHttpGet(WalletAlertsPolicy.outboxPath(lastSeq, WalletAlertsPolicy.OUTBOX_DEFAULT_LIMIT), token, ALERTS_OUTBOX_MAX_BYTES);
        if (body == null) return ALERTS_POLL_FAIL;
        WalletAlertsPolicy.Outbox out = WalletAlertsPolicy.parseOutbox(body);
        if (out == null) return ALERTS_POLL_FAIL;
        WalletAlertsPolicy.DeliveredSet delivered = WalletAlertsPolicy.DeliveredSet.parse(prefs.getString(ALERTS_PREF_DELIVERED, ""));
        WalletAlertsPolicy.Progress progress = new WalletAlertsPolicy.Progress();
        progress.lastSeq = lastSeq;
        progress.ackedSeq = ackedSeq;
        final boolean preLocked = WalletAlerts.screenLocked(this);
        boolean permGranted = WalletAlerts.permissionGranted(this);
        boolean blocked = WalletAlerts.systemBlocked(this);
        boolean canPost = permGranted && !blocked;
        WalletAlertsPolicy.PollResult res;
        try {
            res = WalletAlertsPolicy.deliver(out, delivered, progress, canPost, preLocked, new WalletAlertsPolicy.Poster() {
                @Override
                public int post(WalletAlertsPolicy.Alert a, boolean lockedFlag, boolean permissionGranted) {
                    // Evaluate the live lock state again at post time; fail closed (locked) when
                    // either probe says locked.
                    boolean lockedNow = lockedFlag || WalletAlerts.screenLocked(NodeService.this);
                    return WalletAlerts.post(NodeService.this, a, permissionGranted, lockedNow);
                }
            });
        } catch (Throwable t) {
            return ALERTS_POLL_FAIL;
        }
        String permState = WalletAlerts.permissionState(this);
        long now = System.currentTimeMillis() / 1000;
        ArrayList<Long> unacked = parseAlertSeqList(prefs.getString(ALERTS_PREF_UNACKED, ""));
        for (int i = 0; i < res.deliveredSeqs.size(); i++) {
            Long s = res.deliveredSeqs.get(i);
            if (s != null && !unacked.contains(s)) unacked.add(s);
        }
        while (unacked.size() > WalletAlertsPolicy.ACK_MAX_DELIVERED) unacked.remove(0);
        // 5. Persist cursor + delivered ids + queued acks BEFORE acknowledging.
        SharedPreferences.Editor ed = prefs.edit();
        ed.putLong(ALERTS_PREF_LAST_SEQ, progress.lastSeq);
        ed.putString(ALERTS_PREF_DELIVERED, delivered.serialize());
        ed.putString(ALERTS_PREF_UNACKED, joinAlertSeqList(unacked));
        ed.putString(ALERTS_PREF_CATEGORIES, alertsCategoriesJson(out.categories));
        ed.putBoolean(ALERTS_PREF_NOTIFICATIONS, out.notifications);
        ed.putLong(ALERTS_PREF_LAST_POLL_OK, now);
        // Fail closed when the cursor could not be persisted: never acknowledge an alert that
        // this device may re-fetch and re-post after a restart.
        if (!ed.commit()) return ALERTS_POLL_FAIL;
        // 6. Ack when delivered seqs are pending, the cursor moved past the confirmed ack, the
        //    permission/blocked report changed, or the 60 s heartbeat is due.
        String prevPerm = prefs.getString(ALERTS_PREF_PERMISSION, "");
        boolean prevBlocked = prefs.getBoolean(ALERTS_PREF_BLOCKED, false);
        long lastAckOk = prefs.getLong(ALERTS_PREF_LAST_ACK_OK, 0L);
        boolean wantAck = res.needAck || !unacked.isEmpty() || progress.lastSeq > ackedSeq
                || !permState.equals(prevPerm) || blocked != prevBlocked
                || now - lastAckOk >= ALERTS_ACK_HEARTBEAT_MS;
        boolean ackOk = false;
        if (wantAck) {
            String ackBody = WalletAlertsPolicy.ackBody(progress.lastSeq, unacked, permState, blocked, res.skippedDuplicate);
            if (alertsPostAck(ackBody, token)) {
                SharedPreferences.Editor e2 = prefs.edit();
                e2.remove(ALERTS_PREF_UNACKED);
                e2.putLong(ALERTS_PREF_ACKED_SEQ, progress.lastSeq);
                e2.putLong(ALERTS_PREF_LAST_ACK_OK, now);
                e2.putString(ALERTS_PREF_PERMISSION, permState);
                e2.putBoolean(ALERTS_PREF_BLOCKED, blocked);
                if (!e2.commit()) return ALERTS_POLL_FAIL;
                ackOk = true;
            }
        }
        if (res.posted > 0) log("alerts: posted " + res.posted + " notification(s)");
        // 7. Poll again soon when something was posted, an ack is owed or a page had more.
        return (res.posted > 0 || res.needAck || ackOk) ? ALERTS_POLL_BUSY : ALERTS_POLL_IDLE;
    }

    /** Read and shape-check run/dashboard-token (hex 32..128, never logged); "" when absent/unusable. */
    private static String readAlertToken(File runDir) {
        try {
            if (runDir == null) return "";
            File f = new File(runDir, "dashboard-token");
            if (!f.isFile() || f.length() <= 0 || f.length() > 256) return "";
            String t = readText(f).trim();
            if (t.length() < 32 || t.length() > 128) return "";
            for (int i = 0; i < t.length(); i++) {
                char ch = t.charAt(i);
                if (!((ch >= '0' && ch <= '9') || (ch >= 'a' && ch <= 'f') || (ch >= 'A' && ch <= 'F'))) return "";
            }
            return t;
        } catch (Throwable t) {
            return "";
        }
    }

    /** Loopback GET with the device-token cookie; a bounded body for HTTP 200 only, else null. */
    private static String alertsHttpGet(String path, String token, int maxBytes) {
        HttpURLConnection c = null;
        try {
            if (path == null || token == null || token.isEmpty()) return null;
            c = (HttpURLConnection) new URL(ALERTS_ORIGIN + path).openConnection();
            c.setConnectTimeout(ALERTS_CONNECT_MS);
            c.setReadTimeout(ALERTS_READ_MS);
            c.setRequestMethod("GET");
            c.setUseCaches(false);
            c.setRequestProperty("Cookie", "z0dash=" + token);
            c.setRequestProperty("Accept", "application/json");
            c.setRequestProperty("User-Agent", "gabara-z0-node");
            if (c.getResponseCode() != 200) return null;
            return readBoundedHttp(c, maxBytes);
        } catch (Throwable t) {
            return null;
        } finally {
            if (c != null) {
                try {
                    c.disconnect();
                } catch (Throwable ignored) {
                }
            }
        }
    }

    /** Bounded UTF-8 body read; null when it exceeds maxBytes or fails. The stream is always closed. */
    private static String readBoundedHttp(HttpURLConnection c, int maxBytes) {
        try (InputStream in = c.getInputStream()) {
            ByteArrayOutputStream bo = new ByteArrayOutputStream();
            byte[] buf = new byte[8192];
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

    /**
     * POST /api/alerts/ack with the device-token cookie and the per-dashboard-process CSRF
     * token (X-Z0-CSRF, read from the loopback page's meta tag and cached in memory only). A 403
     * (the dashboard restarted and minted a new token) refreshes the CSRF once and retries.
     * Returns true only for a 2xx reply whose JSON says {"ok":true}.
     */
    private boolean alertsPostAck(String body, String token) {
        byte[] payload = (body == null ? "{}" : body).getBytes(StandardCharsets.UTF_8);
        for (int attempt = 0; attempt < 2; attempt++) {
            String csrf = alertsCsrf;
            if (csrf.isEmpty() || !token.equals(alertsCsrfToken)) {
                csrf = VoteJournalRecovery.csrfTokenFromHtml(alertsHttpGet("/", token, ALERTS_PAGE_MAX_BYTES));
                if (csrf.isEmpty()) return false;
                alertsCsrf = csrf;
                alertsCsrfToken = token;
            }
            HttpURLConnection c = null;
            try {
                c = (HttpURLConnection) new URL(ALERTS_ORIGIN + "/api/alerts/ack").openConnection();
                c.setConnectTimeout(ALERTS_CONNECT_MS);
                c.setReadTimeout(ALERTS_READ_MS);
                c.setRequestMethod("POST");
                c.setDoOutput(true);
                c.setUseCaches(false);
                c.setRequestProperty("Cookie", "z0dash=" + token);
                c.setRequestProperty("X-Z0-CSRF", csrf);
                c.setRequestProperty("Content-Type", "application/json");
                c.setRequestProperty("Accept", "application/json");
                c.setRequestProperty("User-Agent", "gabara-z0-node");
                c.setFixedLengthStreamingMode(payload.length);
                try (OutputStream os = c.getOutputStream()) {
                    os.write(payload);
                    os.flush();
                }
                int code = c.getResponseCode();
                if (code == 403 && attempt == 0) {
                    alertsCsrf = ""; // CSRF token rotated by a dashboard restart: refresh and retry once
                    continue;
                }
                if (code / 100 != 2) return false;
                String reply = readBoundedHttp(c, 64 * 1024);
                if (reply == null) return false;
                Object parsed = NodeRpcJson.parse(reply);
                return parsed instanceof Map && Boolean.TRUE.equals(((Map<?, ?>) parsed).get("ok"));
            } catch (Throwable t) {
                return false;
            } finally {
                if (c != null) {
                    try {
                        c.disconnect();
                    } catch (Throwable ignored) {
                    }
                }
            }
        }
        return false;
    }

    /** Parse the comma-separated unacked delivered seq list from SharedPreferences. */
    private static ArrayList<Long> parseAlertSeqList(String stored) {
        ArrayList<Long> out = new ArrayList<Long>();
        if (stored == null || stored.isEmpty()) return out;
        String[] parts = stored.split(",");
        for (int i = 0; i < parts.length; i++) {
            String p = parts[i] == null ? "" : parts[i].trim();
            if (p.isEmpty() || p.length() > 10) continue;
            try {
                long v = Long.parseLong(p);
                if (v >= 1 && v <= WalletAlertsPolicy.ACK_MAX_SEQ && !out.contains(Long.valueOf(v))) out.add(Long.valueOf(v));
            } catch (NumberFormatException ignored) {
            }
        }
        while (out.size() > WalletAlertsPolicy.ACK_MAX_DELIVERED) out.remove(0);
        return out;
    }

    private static String joinAlertSeqList(ArrayList<Long> seqs) {
        StringBuilder sb = new StringBuilder();
        for (int i = 0; i < seqs.size(); i++) {
            if (i > 0) sb.append(',');
            sb.append(seqs.get(i).longValue());
        }
        return sb.toString();
    }

    /** Mirror of the server's per-category toggles (diagnostics only; never used for delivery decisions). */
    private static String alertsCategoriesJson(boolean[] cats) {
        StringBuilder sb = new StringBuilder("{");
        boolean first = true;
        if (cats != null) {
            for (int i = 0; i < WalletAlertsPolicy.KINDS.length; i++) {
                boolean on = i < cats.length && cats[i];
                if (!first) sb.append(',');
                sb.append('"').append(WalletAlertsPolicy.KINDS[i]).append("\":").append(on ? "true" : "false");
                first = false;
            }
        }
        return sb.append('}').toString();
    }

    // ---------------------------------------------------------------- small IO helpers

    private static String readText(File f) {
        try {
            byte[] b = readAllBytes(f);
            return new String(b, StandardCharsets.UTF_8);
        } catch (Throwable t) {
            return "";
        }
    }

    /** WP2 C3 (F024): whole text of a small file, or null when absent/unreadable/empty. */
    private static String readOptional(File f) {
        try {
            if (f != null && f.isFile() && f.length() > 0 && f.length() <= 64 * 1024) {
                return new String(readAllBytes(f), StandardCharsets.UTF_8);
            }
        } catch (Throwable ignored) {
        }
        return null;
    }

    /**
     * WP2 C3 (F055): seed run/onboarding.json {done:true,profile:"existing",seeded:true} for an
     * existing installation that has none, so the first-run wizard is not shown after an upgrade
     * ("Existing installations are not asked again"). Only creates run/onboarding.json when it
     * is absent; never touches wallet, voter, bonds or settings; a fresh install (install.json
     * fresh:true) still gets the wizard, and the wizard can still be opened from Settings.
     */
    private void ensureOnboardingSeed() {
        try {
            File inst = new File(run, "install.json"), onb = new File(run, "onboarding.json");
            if (onb.exists()) return;
            boolean id = new File(data, "wallet/wallet.json").isFile() || new File(data, "wallet/z0-wallet.json").isFile()
                    || new File(data, "voter/voter.key").isFile() || new File(data, "voter/voter.json").isFile();
            String seed = AssetSync.onboardingSeed(inst.isFile() ? readText(inst) : null, false, id);
            if (seed != null && writeTextAtomic(onb, seed + "\n")) log("onboarding: existing installation seeded (wizard stays closed for run/onboarding.json)");
        } catch (Throwable ignored) {
        }
    }

    private static void writeText(File f, String s) {
        try (FileOutputStream os = new FileOutputStream(f)) {
            os.write(s.getBytes(StandardCharsets.UTF_8));
        } catch (Throwable ignored) {
        }
    }

    private static String stamp() {
        return new SimpleDateFormat("yyyy-MM-dd HH:mm:ss", Locale.US).format(new Date());
    }

    void log(String msg) {
        try {
            File f = new File(logs, "service.log");
            try (FileOutputStream os = new FileOutputStream(f, true)) {
                os.write((stamp() + " " + msg + "\n").getBytes(StandardCharsets.UTF_8));
            }
        } catch (Throwable ignored) {
        }
    }
}
