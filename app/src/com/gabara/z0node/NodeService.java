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
import java.text.SimpleDateFormat;
import java.util.ArrayList;
import java.util.Collections;
import java.util.Date;
import java.util.List;
import java.util.Locale;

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
    private static final long STORAGE_ALLOC_SAMPLE_MS = 10L * 60 * 1000;
    private static final long STORAGE_SCAN_EVERY_MS = 60L * 1000;
    private static final int STORAGE_ALLOC_MAX_LINES = 200;

    File base, bin, data, logs, run;

    private volatile boolean stopped = false;
    private Thread loop;
    private PowerManager.WakeLock wake;
    private WifiManager.WifiLock wifi;
    private ConnectivityManager.NetworkCallback netCb;
    private long lastNetLog = 0;

    // watchdog state
    private int lastHeight = -1;
    private long lastHeightChange = 0;
    private int rpcFails = 0;
    private long firstSeenZ0d = 0;
    private final List<Long> z0dRestarts = new ArrayList<>();
    private final List<Long> dashRestarts = new ArrayList<>();
    private long lastUpdater = 0;
    private long lastStorageWarn = 0;
    private int lastThermal = -1;
    private long lastNotif = 0;
    private long lastStateWrite = 0;
    private long assetStamp = -1;
    private int bootCounter = 0;
    private long votedAtStart = 0;
    private volatile boolean netAvailable = true;
    // storage protection state
    private final boolean[] tierWarned = new boolean[STORAGE_TIERS_MB.length];
    private volatile String lowWarn = "";
    private long lastDataMissingLog = 0;
    private long lowStopSentPid = 0;
    private long lowStopSentAt = 0;
    private long lastLowLog = 0;
    // Storage accounting v2 (StoragePolicy/StorageScan): the latest allocation reading of the
    // data directory (null when the last scan failed: reported as unavailable, never as a stale
    // or partial number) and the last scan time on the monotonic clock.
    private StorageScan.Snapshot allocSnap = null;
    private String allocError = "";
    private String allocErrorLogged = "";
    private long lastAllocScanAt = 0;
    // last computed telemetry, persisted across ticks: the RPC check (every 5th tick), the
    // thermal/battery/storage check (every 15th) and the state writer (every 15th) run on
    // different ticks, so the writer must read these fields rather than that tick's locals.
    private boolean stateRpcOk = false;
    private int stateHeight = -1;
    // rc11: chain-tip freshness for the native node screen's synchronisation card (from getinfo
    // peers and getstallreport tip_age/stalled). -1 = not reported yet.
    private int statePeers = -1;
    private int statePeersOut = -1;
    private int stateTipAge = -1;
    private int stateStalled = -1;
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
    private long lastAppUpdater = 0;
    // Optional pool miner (disabled by default): run/miner.want enables it, run/miner.json
    // configures it. Guards: thermal status >= 3, battery temperature >= temp_limit_c, and
    // charging-only mode when the tablet is not on USB/AC power.
    private JSONObject minerCfgCache = null;
    private long minerCfgRead = 0;
    private final List<Long> minerRestarts = new ArrayList<>();
    private long lastMinerGuardLog = 0;
    private String lastMinerGuard = "";
    private volatile String appVersion = "?";
    private volatile String voterAddrLogged = "";
    private long lastSimLogged = -1;

    @Override
    public void onCreate() {
        super.onCreate();
        base = new File(getFilesDir(), "z0");
        // rc11: a fresh installation is one whose app data directory did not exist before this
        // first start. Recorded once in run/install.json; Storage Saver's default-on automatic
        // activation only ever arms for fresh installations (upgrades stay untouched).
        boolean freshInstall = !base.exists();
        bin = new File(base, "bin");
        data = new File(base, "data");
        logs = new File(base, "logs");
        run = new File(base, "run");
        bin.mkdirs();
        data.mkdirs();
        logs.mkdirs();
        run.mkdirs();
        appVersion = readAppVersion();
        writeText(new File(run, "app-version"), appVersion + "\n");
        try {
            File inst = new File(run, "install.json");
            if (!inst.exists()) {
                JSONObject ij = new JSONObject();
                ij.put("fresh", freshInstall);
                ij.put("at", System.currentTimeMillis() / 1000);
                ij.put("version", appVersion);
                writeText(inst, ij.toString() + "\n");
            }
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
        try {
            extractAssets();
        } catch (Throwable t) {
            log("asset extract failed: " + t);
        }
        log("service created (Gabara Z0 Node " + appVersion + ", Android SDK " + Build.VERSION.SDK_INT + ")");
    }

    /**
     * CPU % of z0d (delta of utime+stime from /proc/&lt;pid&gt;/stat over the last sample) and the
     * uptimes of z0d, z0-voter and z0-dashboard from their /proc/&lt;pid&gt;/stat start times against
     * SystemClock.elapsedRealtime(). Anything unreadable stays -1 and is simply omitted.
     */
    private void batterySample(int z0dPid) {
        long nowMs = SystemClock.elapsedRealtime();
        stateUptime = nowMs / 1000;
        stateZ0dUp = stateVoterUp = stateDashUp = stateMinerUp = -1;
        long[] z = z0dPid != 0 ? procStat(z0dPid) : null;
        if (z != null) {
            stateZ0dUp = nowMs / 1000 - z[1] / 100;
            if (lastCpuTicks >= 0 && nowMs - lastCpuAt >= 1000) {
                long dt = nowMs - lastCpuAt;
                long dticks = z[0] - lastCpuTicks;
                if (dticks >= 0) stateCpuPct = Math.round(dticks * 1000.0 / dt * 100.0) / 100.0;
            }
            lastCpuTicks = z[0];
            lastCpuAt = nowMs;
        }
        List<Integer> v = pidsOf("z0-voter");
        if (!v.isEmpty()) {
            long[] s = procStat(v.get(0));
            if (s != null) stateVoterUp = nowMs / 1000 - s[1] / 100;
        }
        List<Integer> d = pidsOf("z0-dashboard");
        if (!d.isEmpty()) {
            long[] s = procStat(d.get(0));
            if (s != null) stateDashUp = nowMs / 1000 - s[1] / 100;
        }
        List<Integer> mn = pidsOf("z0-miner");
        if (!mn.isEmpty()) {
            long[] s = procStat(mn.get(0));
            if (s != null) stateMinerUp = nowMs / 1000 - s[1] / 100;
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

    /** "versionName (versionCode)" of the installed app, e.g. "2.2.0-rc11 (28)". */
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
            stopped = true;
            // Manual "Stop All Services": remember the choice so the watchdog alarm, the boot
            // receiver and START_STICKY do not restart the services by themselves. Opening the
            // app again (ACTION_START) clears the marker and starts everything normally.
            writeText(new File(run, "user-stopped"), "1\n");
            cancelWatchdogAlarm();
            killAll();
            stopForeground(true);
            stopSelf();
            return START_NOT_STICKY;
        }
        new File(run, "user-stopped").delete();
        startForegroundCompat("Gabara Z0 Node starting…");
        scheduleWatchdogAlarm();
        if (loop == null) {
            stopped = false;
            loop = new Thread(this::runLoop, "z0-watchdog");
            loop.start();
        }
        return START_STICKY;
    }

    @Override
    public void onDestroy() {
        stopped = true;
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

    /** Copy the bundled binaries / installed-releases.json from the APK assets when the APK changed. */
    private void extractAssets() throws IOException {
        long stamp;
        try {
            stamp = getPackageManager().getPackageInfo(getPackageName(), 0).lastUpdateTime;
        } catch (Throwable t) {
            stamp = 0;
        }
        File stampFile = new File(run, "assets.stamp");
        String old = stampFile.exists() ? readText(stampFile).trim() : "";
        boolean complete = old.equals(String.valueOf(stamp)) && new File(bin, "z0d").exists() && new File(bin, "z0-dashboard").exists()
                && new File(bin, "z0-wallet").exists() && new File(data, "genesis.json").exists()
                && new File(data, "payment-suites").isDirectory() && new File(data, "stake-suites").isDirectory();
        if (complete) return;
        String[] names = {"z0d", "z0-voter", "z0-dashboard", "z0-updater", "z0-wallet", "z0-wallet-rpc", "z0-miner", "pa2-prover", "sa2-prover"};
        for (String n : names) {
            File out = new File(bin, n);
            File tmp = new File(bin, n + ".new");
            try (InputStream in = getAssets().open("bin/" + n); OutputStream os = new FileOutputStream(tmp)) {
                byte[] buf = new byte[1 << 16];
                int r;
                while ((r = in.read(buf)) > 0) os.write(buf, 0, r);
            }
            if (out.exists()) out.delete();
            tmp.renameTo(out);
            out.setExecutable(true, false);
            out.setReadable(true, false);
        }
        try {
            File inst = new File(data, "installed-releases.json");
            if (!inst.exists()) {
                try (InputStream in = getAssets().open("bin/installed-releases.json"); OutputStream os = new FileOutputStream(inst)) {
                    byte[] buf = new byte[8192];
                    int r;
                    while ((r = in.read(buf)) > 0) os.write(buf, 0, r);
                }
            }
        } catch (Throwable t) {
            log("installed-releases.json not written: " + t);
        }
        // The network bundle (genesis.json, payment-suite keys, stake-suite keys, epoch roots) is
        // copied into the data dir when a file is missing; existing files are never overwritten
        // (an upgraded device keeps its own genesis/keys).
        try {
            copyAssetDirMissing("network", data);
        } catch (Throwable t) {
            log("network bundle extract: " + t);
        }
        writeText(stampFile, String.valueOf(stamp));
        log("assets extracted (stamp " + stamp + ")");
    }

    /** Recursively copy assets under `path` into `dst`, skipping files that already exist. */
    private void copyAssetDirMissing(String path, File dst) throws IOException {
        String[] kids = getAssets().list(path);
        if (kids == null || kids.length == 0) return;
        dst.mkdirs();
        for (String k : kids) {
            String child = path + "/" + k;
            String[] sub = getAssets().list(child);
            File out = new File(dst, k);
            if (sub != null && sub.length > 0) {
                copyAssetDirMissing(child, out);
            } else if (!out.exists()) {
                try {
                    File tmp = new File(dst, k + ".new");
                    try (InputStream in = getAssets().open(child); OutputStream os = new FileOutputStream(tmp)) {
                        byte[] buf = new byte[1 << 16];
                        int r;
                        while ((r = in.read(buf)) > 0) os.write(buf, 0, r);
                    }
                    out.delete();
                    tmp.renameTo(out);
                } catch (Throwable t) {
                    log("network asset " + child + ": " + t);
                }
            }
        }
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

    // ---------------------------------------------------------------- the watchdog loop

    /** True when this device can run the bundled ARM64 (arm64-v8a) z0 binaries. */
    static boolean abiSupported() {
        try {
            for (String a : Build.SUPPORTED_ABIS) if ("arm64-v8a".equals(a)) return true;
        } catch (Throwable ignored) {
        }
        return false;
    }

    private void runLoop() {
        int n = 0;
        // this service's watchdog loop is the "keeper" now: the dashboard shows run/keeper.pid as alive
        writeText(new File(run, "keeper.pid"), String.valueOf(android.os.Process.myPid()));
        if (!abiSupported()) {
            // Phase 21: clearly reject unsupported CPU architectures (the z0 binaries are
            // arm64-v8a only). Keep the foreground service alive, write the reason where the
            // app screen and the dashboard can show it, and start nothing.
            String abis = Build.SUPPORTED_ABIS == null ? "unknown" : java.util.Arrays.toString(Build.SUPPORTED_ABIS);
            String msg = "unsupported CPU architecture " + abis + ": Gabara z0 Node needs an ARM64 (arm64-v8a) device";
            log(msg);
            writeText(new File(run, "unsupported-arch"), msg);
            try {
                JSONObject o = new JSONObject();
                o.put("updated", System.currentTimeMillis() / 1000);
                o.put("unsupported_arch", true);
                o.put("reason", msg);
                o.put("app_version", appVersion);
                o.put("device", deviceInfo());
                writeText(new File(run, "manager.state"), o.toString());
            } catch (Throwable ignored) {
            }
            return;
        }
        while (!stopped) {
            try {
                tick(n);
            } catch (Throwable t) {
                log("tick error: " + t);
            }
            n++;
            try {
                Thread.sleep(2000);
            } catch (InterruptedException e) {
                break;
            }
        }
    }

    private void tick(int n) {
        // adopt whatever survived a service restart
        int z0d = pidsOf("z0d").isEmpty() ? 0 : pidsOf("z0d").get(0);
        long now = SystemClock.elapsedRealtime();

        // --- dashboard control actions (run/ctl), same protocol the shell supervisor used ---
        File ctl = new File(run, "ctl");
        if (ctl.exists()) {
            String cmd = readText(ctl).trim();
            ctl.delete();
            if (cmd.equals("start")) {
                new File(run, "stopped").delete();
                log("ctl: start");
            } else if (cmd.equals("stop")) {
                writeText(new File(run, "stopped"), "1");
                log("ctl: stop");
                if (z0d != 0) kill(z0d);
            } else if (cmd.equals("restart")) {
                new File(run, "stopped").delete();
                log("ctl: restart");
                if (z0d != 0) kill(z0d);
            } else if (cmd.equals("miner-start")) {
                writeText(new File(run, "miner.want"), "1");
                log("ctl: miner-start (miner enabled; guard rules apply)");
            } else if (cmd.equals("miner-stop")) {
                new File(run, "miner.want").delete();
                log("ctl: miner-stop");
                for (int p : pidsOf("z0-miner")) kill(p);
            } else if (cmd.equals("miner-restart")) {
                writeText(new File(run, "miner.want"), "1");
                log("ctl: miner-restart");
                for (int p : pidsOf("z0-miner")) kill(p);
            } else if (cmd.equals("wallet-enable") || cmd.equals("wallet-disable")) {
                log("ctl: " + cmd + " ignored — wallet mode is set in the dashboard Settings (run/wallet.mode)");
            } else if (cmd.equals("stop-all")) {
                // Manual Stop All Services from the dashboard: stop every process, stop the
                // foreground service and stay stopped until the app is opened again.
                log("ctl: stop-all — stopping every service");
                writeText(new File(run, "user-stopped"), "1\n");
                cancelWatchdogAlarm();
                killAll();
                stopped = true;
                new android.os.Handler(getMainLooper()).post(() -> {
                    try {
                        stopForeground(true);
                    } catch (Throwable ignored) {
                    }
                    stopSelf();
                });
                return;
            } else {
                log("ctl: unknown command '" + cmd + "' ignored");
            }
        }

        // --- optional pool miner: start/stop + thermal / battery / charging guards ---
        tickMiner(n, now);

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
                kill(p);
            }
        }

        // --- ensure z0d (unless stopped from the dashboard: run/stopped) ---
        if (z0d == 0) {
            firstSeenZ0d = 0;
            lastHeight = -1;
            rpcFails = 0;
            stateRpcOk = false;
            stateHeight = -1;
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
            } else if (canRestart(z0dRestarts, 5, 10 * 60 * 1000L)) {
                rotateIfBig(new File(logs, "z0d.log"), 4L * 1024 * 1024);
                List<String> a = new ArrayList<>();
                a.add("--network"); a.add("main");
                a.add("--voter"); a.add(voterAddr());
                Collections.addAll(a, SEEDS);
                a.add("--max-inbound"); a.add("16");
                a.add("--advertise"); a.add("auto");
                a.add(data.getAbsolutePath());
                a.add("127.0.0.1:9930");
                a.add("0.0.0.0:9931");
                try {
                    spawn("z0d", a.toArray(new String[0]), new File(logs, "z0d.log"));
                    log("started z0d");
                } catch (Throwable t) {
                    log("start z0d failed: " + t);
                }
            } else {
                log("z0d restart rate limit reached — waiting");
                if (n % 30 == 0) z0dRestarts.clear(); // retry after a minute window anyway
            }
        } else if (firstSeenZ0d == 0) {
            firstSeenZ0d = now;
            log("z0d running pid " + z0d);
        }

        // --- ensure dashboard (loopback only: credentials never cross the network) ---
        if (pidsOf("z0-dashboard").isEmpty() && canRestart(dashRestarts, 5, 10 * 60 * 1000L)) {
            rotateIfBig(new File(logs, "dashboard.log"), 2L * 1024 * 1024);
            try {
                spawn("z0-dashboard", new String[]{"--base", base.getAbsolutePath(), "--listen", "127.0.0.1:8080"}, new File(logs, "dashboard.log"));
                log("started z0-dashboard");
            } catch (Throwable t) {
                log("start dashboard failed: " + t);
            }
        }

        // --- update check every 6 h (official z0 upstream releases) ---
        if (now - lastUpdater > 6L * 3600 * 1000 || lastUpdater == 0) {
            lastUpdater = now;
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
        if (n % 5 == 0 && z0d != 0) {
            String resp = rpc("getinfo");
            if (resp != null) {
                height = intField(resp, "\"height\":");
                if (height >= 0) {
                    rpcOk = true;
                    rpcFails = 0;
                    // rc11 sync telemetry for the native node screen: peers (getinfo) and the tip
                    // freshness / stalled flag (getstallreport). Read-only RPC calls.
                    int pi = resp.indexOf("\"peers\":");
                    if (pi >= 0) {
                        String ps = resp.substring(pi);
                        int pc = intField(ps, "\"count\":");
                        int po = intField(ps, "\"outbound\":");
                        if (pc >= 0) statePeers = pc;
                        if (po >= 0) statePeersOut = po;
                    }
                    String sr = rpc("getstallreport");
                    if (sr != null) {
                        int ta = intField(sr, "\"tip_age\":");
                        if (ta >= 0) stateTipAge = ta;
                        if (sr.contains("\"stalled\":true")) stateStalled = 1;
                        else if (sr.contains("\"stalled\":false")) stateStalled = 0;
                    }
                    if (height != lastHeight) {
                        lastHeight = height;
                        lastHeightChange = now;
                    } else if (netAvailable && now - firstSeenZ0d > 15L * 60 * 1000 && lastHeightChange > 0 && now - lastHeightChange > 15L * 60 * 1000) {
                        log("STALL: height " + height + " unchanged for 15 min -> restarting z0d");
                        lastHeightChange = now;
                        kill(z0d);
                    }
                }
            }
            if (resp == null) {
                rpcFails++;
                // no RPC answer for ~3 min while the process exists
                if (rpcFails >= 18 && now - firstSeenZ0d > 3L * 60 * 1000) {
                    log("RPC unreachable for 3 min -> restarting z0d");
                    rpcFails = 0;
                    kill(z0d);
                }
            }
            stateRpcOk = rpcOk;
            stateHeight = rpcOk ? height : -1;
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
                    log("LOW STORAGE SHUTDOWN: free " + freeMb + " MB < " + LOW_STORAGE_STOP_MB + " MB — stopping z0d gracefully (SIGTERM); it stays down until free >= " + LOW_STORAGE_RESUME_MB + " MB");
                }
                List<Integer> z = pidsOf("z0d");
                if (!z.isEmpty()) {
                    int pid = z.get(0);
                    long nowMs = SystemClock.elapsedRealtime();
                    if (lowStopSentPid != pid) {
                        lowStopSentPid = pid;
                        lowStopSentAt = nowMs;
                        kill(pid); // SIGTERM = z0d's graceful stop (a second signal would exit at once)
                        log("low-storage stop: SIGTERM sent to z0d pid " + pid);
                    } else if (nowMs - lowStopSentAt > 120_000L && nowMs - lastLowLog > 300_000L) {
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
            if (flag.delete()) log("low-storage hold cleared: free " + free + " MB >= " + LOW_STORAGE_RESUME_MB + " MB — z0d may start again");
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

    private void writeState(boolean rpcOk, int height, int thermal, float batTemp, long freeMb) {
        try {
            JSONObject o = new JSONObject();
            o.put("updated", System.currentTimeMillis() / 1000);
            List<Integer> z = pidsOf("z0d");
            List<Integer> v = pidsOf("z0-voter");
            List<Integer> d = pidsOf("z0-dashboard");
            List<Integer> mn = pidsOf("z0-miner");
            o.put("z0d_pid", z.isEmpty() ? 0 : z.get(0));
            o.put("voter_pid", v.isEmpty() ? 0 : v.get(0));
            o.put("dashboard_pid", d.isEmpty() ? 0 : d.get(0));
            o.put("miner_pid", mn.isEmpty() ? 0 : mn.get(0));
            o.put("rpc_ok", rpcOk);
            o.put("height", height);
            if (statePeers >= 0) o.put("peers", statePeers);
            if (statePeersOut >= 0) o.put("peers_out", statePeersOut);
            if (stateTipAge >= 0) o.put("tip_age_secs", stateTipAge);
            if (stateStalled >= 0) o.put("stalled", stateStalled == 1);
            o.put("net", netAvailable);
            o.put("restarts_z0d", z0dRestarts.size());
            o.put("thermal", thermal);
            o.put("battery_temp", batTemp);
            o.put("free_mb", freeMb);
            o.put("storage", storageEstimate(freeMb));
            o.put("app_version", appVersion);
            long sim = simFreeMb();
            if (sim >= 0) o.put("storage_sim_mb", sim);
            if (stateCpuPct >= 0) o.put("cpu_percent", stateCpuPct);
            if (stateBatLevel >= 0) o.put("battery_level", stateBatLevel);
            if (!stateBatStatus.isEmpty()) o.put("battery_status", stateBatStatus);
            o.put("usb_powered", stateUsb);
            o.put("ac_powered", stateAc);
            o.put("uptime_secs", stateUptime);
            if (stateZ0dUp >= 0) o.put("z0d_uptime_s", stateZ0dUp);
            if (stateVoterUp >= 0) o.put("voter_uptime_s", stateVoterUp);
            if (stateDashUp >= 0) o.put("dash_uptime_s", stateDashUp);
            if (stateMinerUp >= 0) o.put("miner_uptime_s", stateMinerUp);
            o.put("device", deviceInfo());
            writeText(new File(run, "manager.state"), o.toString());
        } catch (Throwable ignored) {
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
            writeText(hf, sb.toString());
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
            writeText(hf, sb.toString());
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
            StoragePolicy.Forecast fc = null;
            if (allocSnap != null) {
                File af = new File(run, STORAGE_ALLOC_HISTORY);
                StoragePolicy.Sample[] rows = StoragePolicy.parseHistory(af.exists() ? readText(af) : "");
                fc = StoragePolicy.estimate(rows, SystemClock.elapsedRealtime());
                s.put("allocated_mb", allocSnap.allocated / 1048576L);
                s.put("alloc_src", "lstat");
                s.put("alloc_files", allocSnap.files);
                s.put("temporary_write", allocSnap.temporaryWrite);
                s.put("temporary_mb", allocSnap.temporary / 1048576L);
                s.put("forecast_state", fc.state);
                s.put("physical_samples", fc.samples);
                s.put("physical_window_min", fc.windowMin);
                if (fc.physicalBytesPerDay != null) s.put("physical_mb_per_day", Math.round(fc.physicalBytesPerDay / 1048576.0));
                else s.put("physical_mb_per_day", JSONObject.NULL);
                if (fc.daysToStop != null) {
                    s.put("days_to_stop_physical", Math.round(fc.daysToStop * 10.0) / 10.0);
                    s.put("physical_stop_at", System.currentTimeMillis() / 1000 + Math.round(fc.daysToStop * 86400.0));
                } else {
                    s.put("days_to_stop_physical", JSONObject.NULL);
                    s.put("physical_stop_at", JSONObject.NULL);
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
                if (!allocError.isEmpty()) s.put("alloc_error", allocError);
            }
        } catch (Throwable ignored) {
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
            String s = new String(bo.toByteArray(), StandardCharsets.UTF_8);
            if (s.contains("\"error\":\"") && !s.contains("\"error\":null")) return null;
            return s;
        } catch (Throwable t) {
            return null;
        }
    }

    private static int intField(String s, String key) {
        int i = s.indexOf(key);
        if (i < 0) return -1;
        int j = i + key.length();
        while (j < s.length() && (s.charAt(j) == ' ' || s.charAt(j) == '"')) j++;
        int k = j;
        while (k < s.length() && Character.isDigit(s.charAt(k))) k++;
        if (k == j) return -1;
        try {
            return Integer.parseInt(s.substring(j, k));
        } catch (NumberFormatException e) {
            return -1;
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

    /** run/miner.json (re-read at most every 10 s), or null when absent/has no address. */
    private JSONObject minerConfig() {
        long nowMs = System.currentTimeMillis();
        if (minerCfgCache != null && nowMs - minerCfgRead < 10_000) return minerCfgCache;
        minerCfgRead = nowMs;
        try {
            File f = new File(run, "miner.json");
            if (!f.exists()) {
                minerCfgCache = null;
                return null;
            }
            JSONObject o = new JSONObject(readText(f));
            if (o.optString("address", "").trim().isEmpty()) {
                minerCfgCache = null;
                return null;
            }
            minerCfgCache = o;
            return o;
        } catch (Throwable t) {
            minerCfgCache = null;
            return null;
        }
    }

    /** Start/stop the optional official pool miner and pause it under thermal/battery/power guards. */
    private void tickMiner(int n, long now) {
        try {
            boolean want = new File(run, "miner.want").exists();
            List<Integer> ps = pidsOf("z0-miner");
            int pid = ps.isEmpty() ? 0 : ps.get(0);
            if (!want) {
                if (pid != 0) {
                    kill(pid);
                    log("miner stopped (miner.want removed)");
                }
                return;
            }
            JSONObject cfg = minerConfig();
            if (cfg == null) {
                if (pid != 0) {
                    kill(pid);
                    log("miner stopped: run/miner.json has no reward address");
                }
                return;
            }
            // Hard ceiling 45 C on top of the configured limit (30..70 from the dashboard) so a
            // mis-set config can never run the miner at a battery-damaging temperature.
            int tempLimit = Math.min(Math.max(30, cfg.optInt("temp_limit_c", 40)), 45);
            boolean chargingOnly = cfg.optBoolean("charging_only", true);
            String guard = "";
            if (stateUptime <= 0) {
                guard = "waiting for the first battery/thermal sample";
            } else if (stateThermal >= 3) {
                guard = "thermal status " + stateThermal;
            } else if (stateBatTemp >= tempLimit) {
                guard = "battery " + stateBatTemp + " C >= limit " + tempLimit + " C";
            } else if (chargingOnly && !(stateUsb || stateAc)) {
                guard = "not charging (charging-only mining)";
            }
            if (pid != 0 && !guard.isEmpty()) {
                kill(pid);
                if (!guard.equals(lastMinerGuard) || now - lastMinerGuardLog > 300_000L) {
                    lastMinerGuardLog = now;
                    lastMinerGuard = guard;
                    log("miner paused: " + guard);
                }
                return;
            }
            if (pid == 0 && guard.isEmpty()) {
                if (!new File(bin, "z0-miner").exists()) {
                    log("miner requested but bin/z0-miner is missing");
                    return;
                }
                if (canRestart(minerRestarts, 5, 10 * 60 * 1000L)) {
                    String addr = cfg.optString("address", "").trim();
                    String site = cfg.optString("pool_site", "https://pool.z0.network").trim();
                    String rig = cfg.optString("rig", "rig1").trim();
                    if (site.isEmpty()) site = "https://pool.z0.network";
                    if (rig.isEmpty()) rig = "rig1";
                    int workers = Math.max(1, Math.min(64, cfg.optInt("cpu_workers", 1)));
                    int perfCap = perfMinerCap();
                    if (perfCap > 0 && workers > perfCap) workers = perfCap;
                    List<String> a = new ArrayList<>();
                    a.add("--address"); a.add(addr);
                    a.add("--network"); a.add("main");
                    a.add("--engine"); a.add("cpu");
                    a.add("--cpu-workers"); a.add(String.valueOf(workers));
                    a.add("--rig"); a.add(rig);
                    a.add("--pool-site"); a.add(site);
                    rotateIfBig(new File(logs, "miner.log"), 1L * 1024 * 1024);
                    try {
                        spawn("z0-miner", a.toArray(new String[0]), new File(logs, "miner.log"));
                        lastMinerGuard = "";
                        log("started z0-miner (cpu workers " + workers + ", rig " + rig + ", pool " + site + ")");
                    } catch (Throwable t) {
                        log("start z0-miner failed: " + t);
                    }
                }
            }
        } catch (Throwable t) {
            log("miner tick error: " + t);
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
        // wallet processes first: stopping them wipes the in-memory passphrase / session, then
        // the node, voter, dashboard and miner
        for (String name : new String[]{"z0-wallet-rpc", "z0-wallet", "pa2-prover", "sa2-prover", "z0d", "z0-voter", "z0-dashboard", "z0-updater", "z0-miner"}) {
            for (int p : pidsOf(name)) kill(p);
        }
        log("stopped by user: processes killed");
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
