package com.gabara.z0node;

import android.app.Activity;
import android.app.AlertDialog;
import android.content.Intent;
import android.content.SharedPreferences;
import android.graphics.Color;
import android.graphics.Typeface;
import android.graphics.drawable.GradientDrawable;
import android.net.Uri;
import android.os.Build;
import android.os.Bundle;
import android.os.Handler;
import android.os.Looper;
import android.os.PowerManager;
import android.provider.Settings;
import android.util.TypedValue;
import android.view.Gravity;
import android.view.View;
import android.widget.Button;
import android.widget.LinearLayout;
import android.widget.ScrollView;
import android.widget.TextView;

import org.json.JSONObject;

import java.io.ByteArrayOutputStream;
import java.io.File;
import java.io.FileInputStream;

/**
 * Native "Node screen" (rc11 redesign). A dark, card-based status screen that matches the
 * dashboard: node, synchronisation, storage (with Gabara Storage Saver), battery temperature and
 * background operation. Process IDs, log paths and ADB instructions live in a collapsed Advanced
 * section. Data comes from run/manager.state (written by NodeService every ~30 s) and, when the
 * dashboard is running, the dashboard's compact run/storage-saver.json.
 */
public class MainActivity extends Activity {
    private static final int BG = 0xFF070B14;
    private static final int CARD = 0xFF0E1726;
    private static final int CARD_2 = 0xFF131E30;
    private static final int STROKE = 0xFF1E2A3F;
    private static final int FG = 0xFFE9EFFC;
    private static final int FG2 = 0xFFBCC9E0;
    private static final int MUT = 0xFF8A9BB8;
    private static final int TURQ = 0xFF46EBD5;
    private static final int EMER = 0xFF34D399;
    private static final int AMBER = 0xFFFBBF24;
    private static final int RED = 0xFFF87171;
    private static final int BLUE = 0xFF60A5FA;

    private final Handler handler = new Handler(Looper.getMainLooper());
    private final Runnable poll = new Runnable() {
        @Override
        public void run() {
            refresh();
            handler.postDelayed(this, 2000);
        }
    };

    // Header
    private TextView headerDot, headerStatus;
    // Cards
    private TextView nodeValue, nodeSub, syncValue, syncSub, storageValue, storageSub, battValue, battSub, bgValue, bgSub;
    private final TextView[] storageRows = new TextView[6];
    private TextView advToggle, advWarning, advRows;
    private LinearLayout advancedBox;
    private Button allowBgBtn;
    private boolean advancedOpen = false;
    /**
     * True while this screen is launching its own child activity or system prompt (the control
     * panel, or the battery-exemption Settings dialog). F038/F1: such self-launched prompts pause
     * this activity with isFinishing()==false and must not be reported as the app being left.
     */
    private boolean selfNav = false;
    /**
     * R1: the battery-exemption Settings prompt was launched and its return is pending. Persisted
     * (same SharedPreferences file as DashboardActivity's lock marker) so an activity relaunch
     * or process death while Settings is open still reports the return to the dashboard.
     */
    private static final String LOCK_PREFS = "z0node_lock";
    private static final String BATTERY_PROMPT_PREF_KEY = "battery_prompt_pending";

    @Override
    protected void onCreate(Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        getWindow().setStatusBarColor(BG);
        getWindow().setNavigationBarColor(BG);

        ScrollView sv = new ScrollView(this);
        sv.setBackgroundColor(BG);
        sv.setFillViewport(true);
        LinearLayout root = new LinearLayout(this);
        root.setOrientation(LinearLayout.VERTICAL);
        root.setBackgroundColor(BG);
        int pad = dp(16);
        root.setPadding(pad, dp(14), pad, dp(24));
        sv.addView(root);

        root.addView(buildHeader());
        root.addView(buildNodeCard());
        root.addView(buildSyncCard());
        root.addView(buildStorageCard());
        root.addView(buildBatteryCard());
        root.addView(buildBackgroundCard());
        root.addView(buildActions());
        root.addView(buildAdvanced());

        setContentView(sv);

        // Opening the app starts the service (foreground activity -> allowed on every Android).
        try {
            Intent svc = new Intent(this, NodeService.class);
            svc.setAction(NodeService.ACTION_START);
            startForegroundService(svc);
        } catch (Throwable ignored) {
        }
    }

    // ------------------------------------------------------------------ layout builders

    private View buildHeader() {
        LinearLayout row = new LinearLayout(this);
        row.setOrientation(LinearLayout.HORIZONTAL);
        row.setGravity(Gravity.CENTER_VERTICAL);

        TextView mark = new TextView(this);
        mark.setText("G");
        mark.setTextColor(Color.WHITE);
        mark.setTextSize(TypedValue.COMPLEX_UNIT_SP, 20);
        mark.setTypeface(Typeface.DEFAULT_BOLD);
        mark.setGravity(Gravity.CENTER);
        GradientDrawable ring = new GradientDrawable();
        ring.setShape(GradientDrawable.OVAL);
        ring.setColor(Color.BLACK);
        ring.setStroke(dp(2), TURQ);
        mark.setBackground(ring);
        LinearLayout.LayoutParams mlp = new LinearLayout.LayoutParams(dp(44), dp(44));
        mlp.rightMargin = dp(12);
        row.addView(mark, mlp);

        LinearLayout titles = new LinearLayout(this);
        titles.setOrientation(LinearLayout.VERTICAL);
        TextView t = new TextView(this);
        t.setText("Gabara Z0");
        t.setTextColor(FG);
        t.setTextSize(TypedValue.COMPLEX_UNIT_SP, 21);
        t.setTypeface(Typeface.DEFAULT_BOLD);
        TextView st = new TextView(this);
        st.setText("Node · Storage Saver · Dashboard");
        st.setTextColor(MUT);
        st.setTextSize(TypedValue.COMPLEX_UNIT_SP, 12);
        titles.addView(t);
        titles.addView(st);
        row.addView(titles, new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f));

        LinearLayout chip = new LinearLayout(this);
        chip.setOrientation(LinearLayout.HORIZONTAL);
        chip.setGravity(Gravity.CENTER_VERTICAL);
        GradientDrawable cbg = new GradientDrawable();
        cbg.setCornerRadius(dp(999));
        cbg.setColor(CARD_2);
        cbg.setStroke(dp(1), STROKE);
        chip.setBackground(cbg);
        chip.setPadding(dp(10), dp(5), dp(10), dp(5));
        headerDot = new TextView(this);
        headerDot.setText("●");
        headerDot.setTextSize(TypedValue.COMPLEX_UNIT_SP, 10);
        headerDot.setTextColor(MUT);
        headerStatus = new TextView(this);
        headerStatus.setText("Starting");
        headerStatus.setTextColor(FG2);
        headerStatus.setTextSize(TypedValue.COMPLEX_UNIT_SP, 12);
        headerStatus.setTypeface(Typeface.DEFAULT_BOLD);
        headerStatus.setPadding(dp(5), 0, 0, 0);
        chip.addView(headerDot);
        chip.addView(headerStatus);
        row.addView(chip);
        return row;
    }

    private LinearLayout card() {
        LinearLayout c = new LinearLayout(this);
        c.setOrientation(LinearLayout.VERTICAL);
        GradientDrawable bg = new GradientDrawable();
        bg.setCornerRadius(dp(18));
        bg.setColor(CARD);
        bg.setStroke(dp(1), STROKE);
        c.setBackground(bg);
        c.setPadding(dp(15), dp(14), dp(15), dp(14));
        LinearLayout.LayoutParams lp = new LinearLayout.LayoutParams(LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT);
        lp.topMargin = dp(12);
        c.setLayoutParams(lp);
        return c;
    }

    private TextView title(String text, int color) {
        TextView t = new TextView(this);
        t.setText(text);
        t.setTextColor(color);
        t.setTextSize(TypedValue.COMPLEX_UNIT_SP, 12);
        t.setTypeface(Typeface.DEFAULT_BOLD);
        t.setAllCaps(false);
        t.setLetterSpacing(0.04f);
        return t;
    }

    private TextView big(String text, int color) {
        TextView t = new TextView(this);
        t.setText(text);
        t.setTextColor(color);
        t.setTextSize(TypedValue.COMPLEX_UNIT_SP, 26);
        t.setTypeface(Typeface.DEFAULT_BOLD);
        t.setPadding(0, dp(4), 0, 0);
        return t;
    }

    private TextView small(String text, int color) {
        TextView t = new TextView(this);
        t.setText(text);
        t.setTextColor(color);
        t.setTextSize(TypedValue.COMPLEX_UNIT_SP, 12.5f);
        t.setLineSpacing(0, 1.15f);
        return t;
    }

    private LinearLayout row(String label, TextView value) {
        LinearLayout r = new LinearLayout(this);
        r.setOrientation(LinearLayout.HORIZONTAL);
        r.setPadding(0, dp(5), 0, 0);
        TextView l = new TextView(this);
        l.setText(label);
        l.setTextColor(MUT);
        l.setTextSize(TypedValue.COMPLEX_UNIT_SP, 12.5f);
        r.addView(l, new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f));
        value.setTextColor(FG2);
        value.setTextSize(TypedValue.COMPLEX_UNIT_SP, 12.5f);
        value.setTypeface(Typeface.DEFAULT_BOLD);
        value.setGravity(Gravity.END);
        r.addView(value);
        return r;
    }

    private View buildNodeCard() {
        LinearLayout c = card();
        c.addView(title("NODE STATUS", TURQ));
        nodeValue = big("Starting…", FG);
        c.addView(nodeValue);
        nodeSub = small("Waiting for the node service…", MUT);
        nodeSub.setPadding(0, dp(2), 0, 0);
        c.addView(nodeSub);
        return c;
    }

    private View buildSyncCard() {
        LinearLayout c = card();
        c.addView(title("SYNCHRONISATION", BLUE));
        syncValue = big("Starting…", FG);
        c.addView(syncValue);
        syncSub = small("Waiting for the node RPC…", MUT);
        syncSub.setPadding(0, dp(2), 0, 0);
        c.addView(syncSub);
        return c;
    }

    private View buildStorageCard() {
        LinearLayout c = card();
        c.addView(title("STORAGE", EMER));
        storageValue = big("—", FG);
        c.addView(storageValue);
        storageSub = small("Waiting for storage telemetry…", MUT);
        storageSub.setPadding(0, dp(2), 0, dp(4));
        c.addView(storageSub);
        String[] labels = {
                "Available storage",
                "Physical blockchain size",
                "Actual space reclaimed",
                "Measured daily growth",
                "Estimated remaining lifespan",
                "Storage Saver",
        };
        for (int i = 0; i < labels.length; i++) {
            storageRows[i] = new TextView(this);
            storageRows[i].setText("—");
            c.addView(row(labels[i], storageRows[i]));
        }
        return c;
    }

    private View buildBatteryCard() {
        LinearLayout c = card();
        c.addView(title("BATTERY TEMPERATURE", AMBER));
        battValue = big("—", FG);
        c.addView(battValue);
        battSub = small("Waiting for the battery reading…", MUT);
        battSub.setPadding(0, dp(2), 0, 0);
        c.addView(battSub);
        return c;
    }

    private View buildBackgroundCard() {
        LinearLayout c = card();
        c.addView(title("BACKGROUND OPERATION", FG2));
        bgValue = big("Checking…", FG);
        c.addView(bgValue);
        bgSub = small("Reading the battery optimisation setting…", MUT);
        bgSub.setPadding(0, dp(2), 0, dp(8));
        c.addView(bgSub);
        allowBgBtn = outlineButton("Allow running in the background", TURQ);
        allowBgBtn.setOnClickListener(v -> requestBatteryExemption());
        c.addView(allowBgBtn);
        return c;
    }

    private View buildActions() {
        LinearLayout box = new LinearLayout(this);
        box.setOrientation(LinearLayout.VERTICAL);
        LinearLayout.LayoutParams lp = new LinearLayout.LayoutParams(LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT);
        lp.topMargin = dp(14);
        box.setLayoutParams(lp);

        Button open = new Button(this);
        open.setText("Open control panel");
        open.setAllCaps(false);
        open.setTextColor(0xFF03160E);
        open.setTextSize(TypedValue.COMPLEX_UNIT_SP, 15);
        open.setTypeface(Typeface.DEFAULT_BOLD);
        GradientDrawable fill = new GradientDrawable();
        fill.setCornerRadius(dp(14));
        fill.setColor(TURQ);
        open.setBackground(fill);
        open.setOnClickListener(v -> {
            selfNav = true;
            try {
                startActivity(new Intent(this, DashboardActivity.class));
            } catch (Throwable ignored) {
                selfNav = false;
            }
        });
        box.addView(open, new LinearLayout.LayoutParams(LinearLayout.LayoutParams.MATCH_PARENT, dp(50)));

        LinearLayout row = new LinearLayout(this);
        row.setOrientation(LinearLayout.HORIZONTAL);
        LinearLayout.LayoutParams rlp = new LinearLayout.LayoutParams(LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT);
        rlp.topMargin = dp(8);
        Button start = outlineButton("Start node service", EMER);
        start.setOnClickListener(v -> {
            try {
                Intent svc = new Intent(this, NodeService.class);
                svc.setAction(NodeService.ACTION_START);
                startForegroundService(svc);
            } catch (Throwable ignored) {
            }
        });
        Button stop = outlineButton("Stop all services", RED);
        stop.setOnClickListener(v -> confirmStopAll());
        LinearLayout.LayoutParams half = new LinearLayout.LayoutParams(0, dp(46), 1f);
        half.rightMargin = dp(4);
        LinearLayout.LayoutParams half2 = new LinearLayout.LayoutParams(0, dp(46), 1f);
        half2.leftMargin = dp(4);
        row.addView(start, half);
        row.addView(stop, half2);
        box.addView(row, rlp);

        // Moved here from the dashboard's old native toolbar: reload the dashboard page inside
        // the app (same as a browser refresh) and bring the control panel to the front.
        Button reload = outlineButton("Reload control panel", FG2);
        reload.setOnClickListener(v -> {
            selfNav = true;
            try {
                Intent i = new Intent(this, DashboardActivity.class);
                i.putExtra(DashboardActivity.EXTRA_RELOAD, true);
                i.addFlags(Intent.FLAG_ACTIVITY_CLEAR_TOP | Intent.FLAG_ACTIVITY_SINGLE_TOP);
                startActivity(i);
            } catch (Throwable ignored) {
                selfNav = false;
            }
        });
        LinearLayout.LayoutParams rlp2 = new LinearLayout.LayoutParams(LinearLayout.LayoutParams.MATCH_PARENT, dp(46));
        rlp2.topMargin = dp(8);
        box.addView(reload, rlp2);
        return box;
    }

    private View buildAdvanced() {
        LinearLayout box = new LinearLayout(this);
        box.setOrientation(LinearLayout.VERTICAL);
        GradientDrawable bg = new GradientDrawable();
        bg.setCornerRadius(dp(18));
        bg.setColor(CARD);
        bg.setStroke(dp(1), STROKE);
        box.setBackground(bg);
        box.setPadding(dp(15), dp(12), dp(15), dp(12));
        LinearLayout.LayoutParams lp = new LinearLayout.LayoutParams(LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT);
        lp.topMargin = dp(12);
        box.setLayoutParams(lp);

        advToggle = new TextView(this);
        advToggle.setText("▸  Advanced — device, process IDs, logs, ADB");
        advToggle.setTextColor(FG2);
        advToggle.setTextSize(TypedValue.COMPLEX_UNIT_SP, 13);
        advToggle.setTypeface(Typeface.DEFAULT_BOLD);
        advToggle.setPadding(0, dp(2), 0, dp(2));
        advToggle.setOnClickListener(v -> {
            advancedOpen = !advancedOpen;
            advancedBox.setVisibility(advancedOpen ? View.VISIBLE : View.GONE);
            advToggle.setText((advancedOpen ? "▾" : "▸") + "  Advanced — device, process IDs, logs, ADB");
        });
        box.addView(advToggle);

        advancedBox = new LinearLayout(this);
        advancedBox.setOrientation(LinearLayout.VERTICAL);
        advancedBox.setVisibility(View.GONE);
        advWarning = new TextView(this);
        advWarning.setTextColor(RED);
        advWarning.setTextSize(TypedValue.COMPLEX_UNIT_SP, 12.5f);
        advWarning.setPadding(0, dp(6), 0, dp(2));
        advWarning.setVisibility(View.GONE);
        advancedBox.addView(advWarning);
        advRows = small("", FG2);
        advRows.setTypeface(Typeface.MONOSPACE);
        advRows.setTextSize(TypedValue.COMPLEX_UNIT_SP, 11.5f);
        advRows.setPadding(0, dp(8), 0, dp(2));
        advancedBox.addView(advRows);
        box.addView(advancedBox);
        return box;
    }

    private Button outlineButton(String text, int color) {
        Button b = new Button(this);
        b.setText(text);
        b.setAllCaps(false);
        b.setTextColor(color);
        b.setTextSize(TypedValue.COMPLEX_UNIT_SP, 13);
        b.setTypeface(Typeface.DEFAULT_BOLD);
        GradientDrawable g = new GradientDrawable();
        g.setCornerRadius(dp(13));
        g.setColor(CARD_2);
        g.setStroke(dp(1), STROKE);
        b.setBackground(g);
        return b;
    }

    private void confirmStopAll() {
        new AlertDialog.Builder(this)
                .setTitle("Stop all services?")
                .setMessage("The node, voter, wallet/staking daemon, dashboard and miner stop until the service is started again. The node stays stopped after a reboot until you tap Start node service.")
                .setNegativeButton("Cancel", null)
                .setPositiveButton("Stop all", (d, w) -> {
                    try {
                        Intent svc = new Intent(this, NodeService.class);
                        svc.setAction(NodeService.ACTION_STOP);
                        startService(svc);
                    } catch (Throwable ignored) {
                    }
                })
                .show();
    }

    /**
     * R1: persist the battery-exemption Settings prompt marker so a recreated activity / new
     * process still reports the return to the dashboard.
     */
    private void persistBatteryPrompt(boolean on) {
        try {
            getSharedPreferences(LOCK_PREFS, MODE_PRIVATE).edit().putBoolean(BATTERY_PROMPT_PREF_KEY, on).apply();
        } catch (Throwable ignored) {
        }
    }

    /** R1: read AND clear the persisted battery-exemption prompt marker in one step. */
    private boolean consumeBatteryPrompt() {
        try {
            SharedPreferences sp = getSharedPreferences(LOCK_PREFS, MODE_PRIVATE);
            boolean v = sp.getBoolean(BATTERY_PROMPT_PREF_KEY, false);
            if (v) sp.edit().putBoolean(BATTERY_PROMPT_PREF_KEY, false).apply();
            return v;
        } catch (Throwable t) {
            return false;
        }
    }

    private void requestBatteryExemption() {
        // F038/F1: the system Settings prompt is this screen's own prompt — it must not trigger
        // the dashboard background lock when the user comes back from it. R1: it IS a system
        // prompt, so when it returns the dashboard must ask for the device credential again
        // (reported to DashboardActivity through notePromptReauth()).
        selfNav = true;
        try {
            PowerManager pm = (PowerManager) getSystemService(POWER_SERVICE);
            if (pm.isIgnoringBatteryOptimizations(getPackageName())) {
                selfNav = false;
                return;
            }
            persistBatteryPrompt(true);
            Intent i = new Intent(Settings.ACTION_REQUEST_IGNORE_BATTERY_OPTIMIZATIONS, Uri.parse("package:" + getPackageName()));
            startActivity(i);
        } catch (Throwable t) {
            try {
                persistBatteryPrompt(true);
                startActivity(new Intent(Settings.ACTION_IGNORE_BATTERY_OPTIMIZATION_SETTINGS));
            } catch (Throwable ignored) {
                persistBatteryPrompt(false);
                selfNav = false;
            }
        }
    }

    @Override
    protected void onResume() {
        super.onResume();
        selfNav = false;
        // R1: only a return from the battery-exemption Settings prompt reports a prompt return
        // (the marker is set right before that Settings launch and cleared here).
        if (consumeBatteryPrompt()) DashboardActivity.notePromptReauth();
        handler.post(poll);
    }

    @Override
    protected void onPause() {
        super.onPause();
        handler.removeCallbacks(poll);
        // F038: if the app is backgrounded while the Node screen is on top, the dashboard locks on return.
        // Our own child launches/Settings prompt (selfNav) do not lock.
        if (!selfNav && !isFinishing() && !isChangingConfigurations()) DashboardActivity.noteAppBackgrounded();
    }

    // ------------------------------------------------------------------ refresh

    private String read(File f) {
        try (FileInputStream in = new FileInputStream(f)) {
            ByteArrayOutputStream bo = new ByteArrayOutputStream();
            byte[] buf = new byte[4096];
            int r;
            while ((r = in.read(buf)) > 0) bo.write(buf, 0, r);
            return new String(bo.toByteArray(), "UTF-8");
        } catch (Throwable t) {
            return "";
        }
    }

    private static String fmtDur(long secs) {
        if (secs < 0) return "—";
        if (secs < 60) return secs + " s";
        if (secs < 3600) return (secs / 60) + " min";
        if (secs < 86400) return (secs / 3600) + " h " + ((secs % 3600) / 60) + " min";
        return (secs / 86400) + " d " + ((secs % 86400) / 3600) + " h";
    }

    private static String fmtMb(double mb) {
        if (mb < 0 || Double.isNaN(mb)) return "—";
        if (mb >= 1048576) return String.format("%.2f TB", mb / 1048576.0);
        if (mb >= 1024) return String.format("%.1f GB", mb / 1024.0);
        return Math.round(mb) + " MB";
    }

    private static String fmtRate(double mbPerDay) {
        if (mbPerDay >= 1024) return String.format("%.2f GB/day", mbPerDay / 1024.0);
        return Math.round(mbPerDay) + " MB/day";
    }

    private static String optStr(JSONObject o, String k, String dflt) {
        if (o == null || o.isNull(k)) return dflt;
        String v = o.optString(k, "");
        return v == null || v.isEmpty() ? dflt : v;
    }

    private void refresh() {
        File base = new File(getFilesDir(), "z0");
        File run = new File(base, "run");
        PowerManager pm = (PowerManager) getSystemService(POWER_SERVICE);
        boolean exempt = pm != null && pm.isIgnoringBatteryOptimizations(getPackageName());
        String appVer = read(new File(run, "app-version")).trim();
        boolean tokenReady = new File(run, "dashboard-token").isFile();
        boolean keeperAlive = false;
        try {
            String kp = read(new File(run, "keeper.pid")).trim();
            if (!kp.isEmpty()) keeperAlive = new File("/proc/" + kp).exists();
        } catch (Throwable ignored) {
        }
        String savRaw = read(new File(run, "storage-saver.json"));
        JSONObject sav = null;
        try {
            if (!savRaw.trim().isEmpty()) sav = new JSONObject(savRaw);
        } catch (Throwable ignored) {
        }

        // Background card works even before manager.state exists.
        bgValue.setText(exempt ? "Allowed" : "Restricted");
        bgValue.setTextColor(exempt ? EMER : AMBER);
        String bgLine = (exempt ? "Battery optimisation exemption is ON." : "Battery optimisation exemption is OFF — Android may put the node to sleep.");
        bgLine += keeperAlive ? "\nForeground service is running (keeper pid alive)." : "\nForeground service keeper not detected yet.";
        bgSub.setText(bgLine);
        allowBgBtn.setVisibility(exempt ? View.GONE : View.VISIBLE);

        JSONObject st;
        try {
            st = new JSONObject(read(new File(run, "manager.state")));
        } catch (Throwable t) {
            headerDot.setTextColor(MUT);
            headerStatus.setText("Starting");
            nodeValue.setText("Starting…");
            nodeValue.setTextColor(FG);
            nodeSub.setText("The node service is starting. State appears here as soon as the first status is written.");
            syncValue.setText("Starting…");
            syncValue.setTextColor(FG);
            syncSub.setText("Waiting for the node RPC…");
            storageValue.setText("—");
            storageSub.setText("Waiting for storage telemetry…");
            for (TextView v : storageRows) v.setText("—");
            battValue.setText("—");
            battSub.setText("Waiting for the battery reading…");
            setAdvanced(null, appVer, tokenReady, -1, -1, -1, -1, -1, -1, -1, -1, false);
            return;
        }

        long updated = st.optLong("updated", 0);
        long nowS = System.currentTimeMillis() / 1000;
        boolean stale = updated > 0 && nowS - updated > 90;
        int z0dPid = st.optInt("z0d_pid", 0);
        int voterPid = st.optInt("voter_pid", 0);
        int dashPid = st.optInt("dashboard_pid", 0);
        int minerPid = st.optInt("miner_pid", 0);
        boolean rpcOk = st.optBoolean("rpc_ok", false);
        int height = st.optInt("height", -1);
        int peers = st.optInt("peers", -1);
        int peersOut = st.optInt("peers_out", -1);
        int tipAge = st.optInt("tip_age_secs", -1);
        boolean stalled = st.optBoolean("stalled", false);
        int restarts = st.optInt("restarts_z0d", 0);
        JSONObject sg = st.optJSONObject("storage");

        // ---- header + node card ----
        boolean running = z0dPid > 0;
        headerDot.setTextColor(running ? (rpcOk ? EMER : AMBER) : RED);
        headerStatus.setText(running ? (rpcOk ? "Online" : "Starting") : "Stopped");
        nodeValue.setText(running ? (rpcOk ? "Running" : "Node starting…") : "Node stopped");
        nodeValue.setTextColor(running ? (rpcOk ? EMER : AMBER) : RED);
        String nodeLine1;
        if (!running) nodeLine1 = "z0d is not running. Tap Start node service below.";
        else if (rpcOk) nodeLine1 = "z0d RPC responding" + (peers >= 0 ? " · " + peers + " peer" + (peers == 1 ? "" : "s") + (peersOut >= 0 ? " (" + peersOut + " outbound)" : "") : "");
        else nodeLine1 = "z0d process is up — waiting for the loopback RPC.";
        String nodeLine2 = "Watchdog restarts: " + restarts + (stale ? " · state is stale" : "");
        nodeSub.setText(nodeLine1 + "\n" + nodeLine2);

        // ---- synchronisation card (same caught-up rule as Storage Saver) ----
        boolean caught = running && rpcOk && height > 0 && peersOut >= 1 && !stalled && tipAge >= 0 && tipAge <= 600;
        // z0 3.0.0 first replay: the core validates the stored chain once after the upgrade; the
        // real percentage comes from the z0d log (run/manager.state replay_active/replay_percent).
        boolean replaying = running && st.optBoolean("replay_active", false);
        int replayPct = st.optInt("replay_percent", -1);
        String syncText;
        int syncColor;
        if (replaying) {
            syncText = "Replaying saved blocks" + (replayPct >= 0 ? " " + replayPct + "%" : "…");
            syncColor = BLUE;
        } else if (!running) {
            syncText = "Node offline";
            syncColor = RED;
        } else if (!rpcOk || height <= 0) {
            syncText = "Starting…";
            syncColor = AMBER;
        } else if (caught) {
            syncText = "Synchronised";
            syncColor = EMER;
        } else if (stalled) {
            syncText = "Stalled";
            syncColor = AMBER;
        } else {
            syncText = "Synchronising…";
            syncColor = BLUE;
        }
        syncValue.setText(syncText);
        syncValue.setTextColor(syncColor);
        String heightTxt = height > 0 ? String.format("Height %,d", height) : "Height —";
        String peersTxt = peers >= 0 ? " · " + peers + " peer" + (peers == 1 ? "" : "s") : "";
        String ageTxt = tipAge >= 0 ? (caught ? " · tip is " + fmtDur(tipAge) + " old" : " · last block " + fmtDur(tipAge) + " ago") : "";
        String syncSubTxt = heightTxt + peersTxt + ageTxt;
        if (replaying) {
            syncSubTxt = "First replay of the stored chain after the core update — z0d is validating stored blocks"
                    + (replayPct >= 0 ? " (" + replayPct + "% in the z0d log)" : "") + ".\nRestarts are paused while the replay makes progress; RPC and syncing resume when it finishes.";
        } else if (!running) syncSubTxt = "The node will sync with the network once it is running.";
        else if (!caught && rpcOk && height > 0) syncSubTxt += "\nInitial sync or catch-up in progress — storage estimates are calculated after synchronisation.";
        syncSub.setText(syncSubTxt);

        // ---- storage card ----
        double freeMb = sg != null && sg.has("available_mb") && !sg.isNull("available_mb") ? sg.optDouble("available_mb", -1) : st.optDouble("free_mb", -1);
        double allocMb = sg != null && sg.has("allocated_mb") && !sg.isNull("allocated_mb") ? sg.optDouble("allocated_mb", -1) : -1;
        double logicalMb = sg != null ? sg.optDouble("logical_mb", sg.optDouble("data_mb", -1)) : -1;
        String fstate = sg != null ? optStr(sg, "forecast_state", "") : "";
        double physRate = sg != null && sg.has("physical_mb_per_day") && !sg.isNull("physical_mb_per_day") ? sg.optDouble("physical_mb_per_day", -1) : -1;
        double physDaysStop = sg != null && sg.has("days_to_stop_physical") && !sg.isNull("days_to_stop_physical") ? sg.optDouble("days_to_stop_physical", -1) : -1;
        String saverLabel = sav != null ? optStr(sav, "label", "") : "";
        String saverDetail = sav != null ? optStr(sav, "detail", "") : "";
        long savUpdated = sav != null ? sav.optLong("updated", 0) : 0;
        if (savUpdated > 0 && nowS - savUpdated > 120) saverLabel = "";
        boolean syncing = running && ((rpcOk && height > 0 && !caught) || replaying);

        storageValue.setText(freeMb >= 0 ? fmtMb(freeMb) + " free" : "—");
        storageValue.setTextColor(FG);
        storageSub.setText(replaying ? "First replay of stored blocks in progress — estimates appear after it finishes." : syncing ? "Initial synchronisation in progress — estimates appear after sync." : "Physical (allocated) measurements from the last 6 hours.");
        storageRows[0].setText(freeMb >= 0 ? fmtMb(freeMb) : "—");                                         // available storage
        storageRows[1].setText(allocMb >= 0 ? fmtMb(allocMb) : (logicalMb >= 0 ? fmtMb(logicalMb) : "—")); // physical blockchain size
        if (logicalMb >= 0 && allocMb >= 0) storageRows[2].setText(fmtMb(Math.max(0, logicalMb - allocMb))); // actual space reclaimed
        else storageRows[2].setText("—");
        String growthTxt, lifeTxt;
        if (syncing) {
            growthTxt = "Calculating after synchronisation";
            lifeTxt = "Calculating after synchronisation";
        } else if (!running) {
            growthTxt = "Waiting for node";
            lifeTxt = "Waiting for node";
        } else if ("estimate".equals(fstate) && physRate >= 0) {
            growthTxt = fmtRate(physRate) + " (measured)";
            lifeTxt = physDaysStop > 0 ? "~" + Math.round(physDaysStop) + " days (to 5 GiB reserve)" : "—";
        } else if ("variable".equals(fstate)) {
            growthTxt = "Growth varies";
            lifeTxt = "Collecting samples";
        } else if ("flat or shrinking".equals(fstate)) {
            growthTxt = "Not growing";
            lifeTxt = "Not growing";
        } else if ("unavailable".equals(fstate)) {
            growthTxt = "Unavailable";
            lifeTxt = "Unavailable";
        } else {
            growthTxt = "Collecting samples";
            lifeTxt = "Collecting samples";
        }
        storageRows[3].setText(growthTxt);
        storageRows[4].setText(lifeTxt);
        if (!saverLabel.isEmpty()) {
            storageRows[5].setText(saverLabel);
            storageRows[5].setTextColor("Active".equals(saverLabel) ? EMER : "Error".equals(saverLabel) ? RED : "Activation pending".equals(saverLabel) ? AMBER : FG2);
        } else {
            storageRows[5].setText("—");
            storageRows[5].setTextColor(FG2);
        }

        // ---- battery temperature card ----
        float batTemp = (float) st.optDouble("battery_temp", -1.0);
        int batLevel = st.optInt("battery_level", -1);
        String batStatus = optStr(st, "battery_status", "");
        boolean usb = st.optBoolean("usb_powered", false);
        int thermal = st.optInt("thermal", -1);
        if (batTemp > 0) {
            int color = batTemp >= 42f ? RED : batTemp >= 38f ? AMBER : EMER;
            battValue.setText(String.format("%.1f °C", batTemp));
            battValue.setTextColor(color);
        } else {
            battValue.setText("—");
            battValue.setTextColor(FG);
        }
        StringBuilder bl = new StringBuilder();
        if (batLevel >= 0) bl.append("Battery ").append(batLevel).append('%');
        if (!batStatus.isEmpty()) bl.append(" · ").append(batStatus);
        if (usb) bl.append(" · USB powered");
        else if (st.optBoolean("ac_powered", false)) bl.append(" · AC powered");
        if (thermal >= 0) bl.append("\nAndroid thermal status: ").append(thermal).append(thermal >= 3 ? " (high — the miner pauses automatically)" : "");
        if (bl.length() == 0) bl.append("Waiting for the battery reading…");
        battSub.setText(bl.toString());

        setAdvanced(st, appVer, tokenReady, z0dPid, voterPid, dashPid, minerPid, height, peers, restarts, thermal, stale);
    }

    private void setAdvanced(JSONObject st, String appVer, boolean tokenReady, int z0dPid, int voterPid, int dashPid, int minerPid, int height, int peers, int restarts, int thermal, boolean stale) {
        boolean abiOk = false;
        try {
            for (String a : Build.SUPPORTED_ABIS) if ("arm64-v8a".equals(a)) abiOk = true;
        } catch (Throwable ignored) {
        }
        if (!abiOk) {
            advWarning.setVisibility(View.VISIBLE);
            advWarning.setText("UNSUPPORTED CPU ARCHITECTURE\nThis app needs an ARM64 (arm64-v8a) device. The z0 node, voter and wallet binaries cannot run on this CPU, so the node will not be started.");
        } else {
            advWarning.setVisibility(View.GONE);
        }
        StringBuilder sb = new StringBuilder();
        sb.append("App: Gabara Z0 Node ").append(appVer.isEmpty() ? "?" : appVer).append('\n');
        if (st != null) {
            String cv = optStr(st, "core_version", "");
            String rv = optStr(st, "core_running_version", "");
            if (!cv.isEmpty()) sb.append("Embedded core (z0d): ").append(cv).append(rv.isEmpty() ? "" : " · running z0d reports " + rv).append('\n');
            if (st.optBoolean("replay_active", false)) sb.append("First replay: in progress").append(st.optInt("replay_percent", -1) >= 0 ? " (" + st.optInt("replay_percent", -1) + "%)" : "").append('\n');
        }
        sb.append("Device: ").append(Build.MANUFACTURER).append(' ').append(Build.MODEL)
                .append(" · Android ").append(Build.VERSION.RELEASE).append(" (API ").append(Build.VERSION.SDK_INT).append(")\n");
        sb.append("ABIs: ").append(Build.SUPPORTED_ABIS == null ? "?" : java.util.Arrays.toString(Build.SUPPORTED_ABIS)).append('\n');
        if (st != null) {
            sb.append("PIDs — z0d: ").append(z0dPid).append(", voter: ").append(voterPid).append(", dashboard: ").append(dashPid).append(", miner: ").append(minerPid).append('\n');
            sb.append("RPC: ").append(st.optBoolean("rpc_ok", false) ? "ok" : "no answer").append(" · height: ").append(height)
                    .append(" · peers: ").append(peers).append(" · tip age: ").append(st.optInt("tip_age_secs", -1)).append(" s\n");
            sb.append("Thermal status: ").append(thermal).append(" · z0d restarts (watchdog): ").append(restarts)
                    .append(" · state updated: ").append(fmtDur(st.optLong("updated", 0) > 0 ? Math.max(0, System.currentTimeMillis() / 1000 - st.optLong("updated", 0)) : -1)).append(stale ? " ago (stale)" : " ago").append('\n');
        } else {
            sb.append("PIDs — waiting for run/manager.state\n");
        }
        sb.append("Dashboard (loopback only): http://127.0.0.1:8080/\n");
        sb.append("Dashboard token: ").append(tokenReady ? "hidden — view, copy or regenerate it in Settings → Access & security" : "(not created yet)").append('\n');
        sb.append("From a PC over USB: adb forward tcp:18080 tcp:8080 then open http://127.0.0.1:18080/\n");
        sb.append("Logs: files/z0/logs/  (z0d.log, service.log, dashboard.log, updater.log, wallet-rpc.log, wallet-daemon.log, miner.log)");
        advRows.setText(sb.toString());
    }

    private int dp(int v) {
        return (int) (v * getResources().getDisplayMetrics().density + 0.5f);
    }
}
