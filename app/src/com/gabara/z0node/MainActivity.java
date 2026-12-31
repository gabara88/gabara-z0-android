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
        // WP2 C2 (F027): opening the app restarts a user-stopped or dead service (idempotent).
        maybeStartServiceOnOpen();
        handler.post(poll);
    }

    /** WP2 C2 (F027/F085): singleTop launcher taps while this screen is resumed arrive here. */
    @Override
    protected void onNewIntent(Intent intent) {
        super.onNewIntent(intent);
        setIntent(intent);
        maybeStartServiceOnOpen();
    }

    /**
     * WP2 C2 (F027): documented open-app semantics — opening the app restarts a service the
     * owner stopped with "Stop all services" (run/user-stopped) or one whose keeper heartbeat is
     * not fresh. Idempotent: NodeService ignores ACTION_START while its loop is alive.
     */
    private void maybeStartServiceOnOpen() {
        File run = new File(new File(getFilesDir(), "z0"), "run");
        boolean userStopped = new File(run, "user-stopped").exists();
        KeeperHeartbeat.State ks = KeeperHeartbeat.parse(readTextOrNull(new File(run, "keeper.heartbeat")), System.currentTimeMillis() / 1000);
        if (!KeeperHeartbeat.shouldStartOnOpen(userStopped, ks.alive == Boolean.TRUE)) return;
        try {
            Intent svc = new Intent(this, NodeService.class);
            svc.setAction(NodeService.ACTION_START);
            startForegroundService(svc);
        } catch (Throwable ignored) {
        }
    }

    /** Bounded text read: null when the file is absent/unreadable, "" when empty, truncated at 4 KiB. */
    private static String readTextOrNull(File f) {
        if (!f.isFile()) return null;
        try (FileInputStream in = new FileInputStream(f)) {
            ByteArrayOutputStream bo = new ByteArrayOutputStream();
            byte[] buf = new byte[256];
            int r;
            while ((r = in.read(buf)) > 0) {
                bo.write(buf, 0, r);
                if (bo.size() > 4096) return "";
            }
            return new String(bo.toByteArray(), "UTF-8");
        } catch (Throwable t) {
            return null;
        }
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
        // WP2 C3 (F076): a tiny measured rate is never rounded to "0 MB/day".
        if (mbPerDay > 0 && mbPerDay < 1.0) return "Below 1 MB/day";
        return Math.round(mbPerDay) + " MB/day";
    }

    private static String optStr(JSONObject o, String k, String dflt) {
        if (o == null || o.isNull(k)) return dflt;
        String v = o.optString(k, "");
        return v == null || v.isEmpty() ? dflt : v;
    }

    /** Explicit JSON null / missing -> null; a numeric value -> Integer. */
    private static Integer optIntOrNull(JSONObject o, String k) {
        if (o == null || !o.has(k) || o.isNull(k)) return null;
        Object v = o.opt(k);
        return v instanceof Number ? Integer.valueOf(((Number) v).intValue()) : null;
    }

    /** Explicit JSON null / missing -> null; a boolean value -> Boolean. */
    private static Boolean optBoolOrNull(JSONObject o, String k) {
        if (o == null || !o.has(k) || o.isNull(k)) return null;
        Object v = o.opt(k);
        return v instanceof Boolean ? (Boolean) v : null;
    }

    private static int toneColor(String tone) {
        if ("ok".equals(tone)) return EMER;
        if ("bad".equals(tone)) return RED;
        if ("info".equals(tone)) return BLUE;
        return AMBER;
    }

    private void refresh() {
        File base = new File(getFilesDir(), "z0");
        File run = new File(base, "run");
        PowerManager pm = (PowerManager) getSystemService(POWER_SERVICE);
        boolean exempt = pm != null && pm.isIgnoringBatteryOptimizations(getPackageName());
        String appVer = read(new File(run, "app-version")).trim();
        boolean tokenReady = new File(run, "dashboard-token").isFile();
        // WP2 C2 (D3, F043/F059/F082): the foreground service card is driven by the keeper
        // heartbeat file run/keeper.heartbeat through the shared KeeperHeartbeat helper (10 s
        // freshness: true = running, false = stopped, null = not detected yet), never a
        // process-table probe.
        long nowS = System.currentTimeMillis() / 1000;
        KeeperHeartbeat.State ks = KeeperHeartbeat.parse(readTextOrNull(new File(run, "keeper.heartbeat")), nowS);
        boolean userStopped = new File(run, "user-stopped").exists();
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
        // WP2 C2 review (G7): an empty/unparseable heartbeat has no age (ageSecs null) - never
        // print "null s ago"; say the heartbeat is unreadable instead.
        String keepLine;
        if (ks.alive == Boolean.TRUE && ks.ageSecs != null) {
            keepLine = "Foreground service is running (watchdog heartbeat " + ks.ageSecs + " s ago).";
        } else if (ks.alive == Boolean.TRUE) {
            keepLine = "Foreground service is running.";
        } else if (ks.alive == Boolean.FALSE) {
            keepLine = ks.ageSecs != null
                    ? "Foreground service watchdog is stopped (last heartbeat " + ks.ageSecs + " s ago)."
                    : "Foreground service watchdog is stopped (last heartbeat unreadable — no heartbeat yet or unknown).";
        } else if (userStopped) {
            keepLine = "Foreground service is stopped (Stop all services). Open the app again or tap Start node service.";
        } else {
            keepLine = "Foreground service not detected yet.";
        }
        bgLine += "\n" + keepLine;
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
            setAdvanced(null, appVer, tokenReady, -1, -1, -1, -1, -1, -1, -1, -1, false, false, SyncPolicy.OFFLINE, false, -1, null);
            return;
        }

        // WP2 C1 (F046): a manager.state older than 45 s, a run/stopped or run/user-stopped
        // marker, or the terminal stopped state (ACTION_STOP / ctl stop-all) is not live: the
        // screen shows Stopped/offline and zero PIDs instead of stale "running" values.
        boolean stopMarker = new File(run, "stopped").exists() || userStopped;
        long updated = st.optLong("updated", 0);
        // WP2 C2 fix round 2: freshness on its own, independent of the stop markers, so a fresh
        // pending/blocked migration state still renders its card while run/stopped exists.
        boolean stateFresh = updated > 0 && nowS >= updated && nowS - updated <= SyncPolicy.STATE_MAX_AGE_SECS;
        boolean live = SyncPolicy.stateLive(updated, nowS, stopMarker || st.optBoolean("stopped", false));
        boolean stateStale = !stateFresh;
        int z0dPid = live ? st.optInt("z0d_pid", 0) : 0;
        int voterPid = live ? st.optInt("voter_pid", 0) : 0;
        int dashPid = live ? st.optInt("dashboard_pid", 0) : 0;
        int minerPid = live ? st.optInt("miner_pid", 0) : 0;
        boolean rpcOk = live && st.optBoolean("rpc_ok", false);
        int height = live ? st.optInt("height", -1) : -1;
        int peers = live ? st.optInt("peers", -1) : -1;
        int restarts = live ? st.optInt("restarts_z0d", 0) : -1;
        // An RPC sample older than 60 s (or from before the last RPC failure) is not trusted:
        // peers_out / tip_age_secs / stalled are then unknown (null), never a stale number.
        boolean hasSampleAt = st.has("rpc_sample_at");
        long sampleAt = st.optLong("rpc_sample_at", -1);
        boolean sampleOk = !hasSampleAt || (rpcOk && SyncPolicy.sampleFresh(sampleAt, nowS)); // legacy state without the field is trusted while live
        Integer peersOut = (live && rpcOk && sampleOk) ? optIntOrNull(st, "peers_out") : null;
        Integer tipAge = (live && rpcOk && sampleOk) ? optIntOrNull(st, "tip_age_secs") : null;
        Boolean tipStalled = (live && rpcOk && sampleOk) ? optBoolOrNull(st, "stalled") : null;
        boolean replaying = live && st.optBoolean("replay_active", false);
        int replayPct = replaying ? st.optInt("replay_percent", -1) : -1;
        String replayKind = live ? optStr(st, "replay_kind", "") : "";
        JSONObject sg = live ? st.optJSONObject("storage") : null;
        boolean lowStop = live && (st.optBoolean("low_storage_stop", false) || (sg != null && sg.optBoolean("low_storage_stop", false)));
        int hu = live ? st.optInt("height_unchanged_secs", -1) : -1;
        boolean progStalled = live && st.optBoolean("progress_stalled", false);
        boolean running = z0dPid > 0;
        // The state written by NodeService (one D1 rule); SyncPolicy.evaluate is the fallback for
        // an older manager.state without sync_state. Migration states are "starting".
        String reported = live ? optStr(st, "sync_state", "") : "";
        String syncState = !live ? SyncPolicy.OFFLINE
                : st.optBoolean("migration_pending", false) ? SyncPolicy.STARTING
                : SyncPolicy.known(reported) ? reported
                : SyncPolicy.evaluate(running, rpcOk, height, replaying, lowStop, peersOut, tipAge, tipStalled, progStalled);

        // WP2 C2 (F032): while the v3 migration is pending or blocked the service is alive and
        // retrying; the node card explains the update instead of "Node stopped — tap Start".
        // WP2 C2 fix round 2: decided from the state's own freshness/pending/stopped fields, not
        // from `live` (false whenever run/stopped exists), so the blocked reason the notification
        // points to still renders while the node is stopped by the owner's run/stopped marker.
        boolean migPending = stateFresh && !st.optBoolean("stopped", false) && st.optBoolean("migration_pending", false);
        boolean migBlocked = migPending && st.optBoolean("migration_blocked", false);
        String migWhy = optStr(st, "migration_reason", "");
        if (migWhy.isEmpty()) migWhy = optStr(st, "migration_note", "");

        // ---- header + node card (process status, not a sync claim) ----
        // WP2 C1 (review): the low-storage hold stops z0d, so the D1 state is "paused" while
        // running is false; the header/node card then show a low-storage wording, never
        // "z0d is not running. Tap Start node service below."
        boolean pausedHold = !running && SyncPolicy.PAUSED.equals(syncState);
        if (migPending) {
            headerDot.setTextColor(migBlocked ? RED : AMBER);
            headerStatus.setText(migBlocked ? "Update blocked" : "Updating");
            nodeValue.setText(migBlocked ? "Update blocked" : "Updating app files…");
            nodeValue.setTextColor(migBlocked ? RED : AMBER);
            String migLine1 = (migBlocked ? "The update did not run and nothing was changed: " : "Waiting: ")
                    + (migWhy.isEmpty() ? "the app is preparing its bundled files" : migWhy);
            String migLine2 = migBlocked ? "The node stays stopped until this is resolved. See docs/MIGRATION_V3.md."
                    : "The node starts automatically when this finishes (retried every few seconds).";
            nodeSub.setText(migLine1 + "\n" + migLine2);
        } else {
            headerDot.setTextColor(running ? (rpcOk ? EMER : AMBER) : (pausedHold ? AMBER : RED));
            headerStatus.setText(running ? (rpcOk ? "Online" : "Starting") : (pausedHold ? "Paused" : "Stopped"));
            nodeValue.setText(running ? (rpcOk ? "Running" : "Node starting…") : (pausedHold ? "Paused — low storage" : "Node stopped"));
            nodeValue.setTextColor(running ? (rpcOk ? EMER : AMBER) : (pausedHold ? AMBER : RED));
            String nodeLine1;
            if (!live) nodeLine1 = stopMarker ? "The node is stopped." : "No fresh state from the node service (state is stale) — the service may have been stopped by Android.";
            else if (pausedHold) nodeLine1 = "Low-storage stop is active: the node paused to protect your data. Free space to at least 8 GB (it resumes automatically) or tap Start node service.";
            else if (!running) nodeLine1 = "z0d is not running. Tap Start node service below.";
            else if (rpcOk) nodeLine1 = "z0d RPC responding" + (peers >= 0 ? " · " + peers + " peer" + (peers == 1 ? "" : "s") + (peersOut != null ? " (" + peersOut + " outbound)" : "") : "");
            else nodeLine1 = "z0d process is up — waiting for the loopback RPC.";
            // WP2 C2 (F080/F104): the restart counter is since service start (monotonic per instance).
            String nodeLine2 = "Watchdog restarts: " + (live ? String.valueOf(restarts) : "—") + " (since service start)" + (stateStale && !stopMarker ? " · state is stale" : "");
            nodeSub.setText(nodeLine1 + "\n" + nodeLine2);
        }

        // ---- synchronisation card: the one D1 state (WP2 C1) ----
        // The first replay after a core update (replay_kind first_after_update from
        // run/replay-pending.json) uses the documented headline; SyncPolicy.label stays the
        // default label for every other state and replay. The subtext below carries the detail.
        String syncHeadline = SyncPolicy.label(syncState, replayPct);
        if (SyncPolicy.REPLAYING.equals(syncState) && "first_after_update".equals(replayKind)) {
            syncHeadline = "First replay after the core update" + (replayPct >= 0 && replayPct < 100 ? " " + replayPct + "%" : "…");
        }
        syncValue.setText(syncHeadline);
        syncValue.setTextColor(toneColor(SyncPolicy.tone(syncState)));
        String heightTxt = height > 0 ? String.format("Height %,d", height) : "Height —";
        String peersTxt = peers >= 0 ? " · " + peers + " peer" + (peers == 1 ? "" : "s") + (peersOut != null ? " (" + peersOut + " outbound)" : "") : "";
        String ageTxt = (tipAge != null && tipAge >= 0) ? (SyncPolicy.SYNCED.equals(syncState) ? " · tip is " + fmtDur(tipAge) + " old" : " · tip " + fmtDur(tipAge) + " old") : " · tip age unknown";
        String syncSubTxt = heightTxt + peersTxt + ageTxt;
        if (SyncPolicy.REPLAYING.equals(syncState)) {
            String pct = replayPct >= 0 ? " (" + replayPct + "% in the z0d log)" : "";
            syncSubTxt = ("first_after_update".equals(replayKind) ? "First replay of the stored chain after the core update" : "Replaying saved blocks")
                    + " — z0d reopens the saved blocks from the last checkpoint (or the whole store when no usable checkpoint exists); proofs already verified are not checked again" + pct
                    + ".\nRestarts are paused while the replay makes progress; RPC and syncing resume when it finishes.";
        } else if (SyncPolicy.OFFLINE.equals(syncState)) {
            syncSubTxt = stopMarker ? "The node is stopped."
                    : stateStale ? "The node service has not reported for " + (updated > 0 ? fmtDur(Math.max(0, nowS - updated)) : "a while") + " — showing stopped."
                    : "The node will sync with the network once it is running.";
        } else if (SyncPolicy.STARTING.equals(syncState)) syncSubTxt += "\nWaiting for the node RPC and the stored chain to open.";
        else if (SyncPolicy.PAUSED.equals(syncState)) syncSubTxt += "\nLow-storage stop is active — the node paused to protect your data.";
        else if (SyncPolicy.NO_PEERS.equals(syncState)) syncSubTxt += "\nNo outbound peers — the node cannot download new blocks.";
        else if (SyncPolicy.STALLED.equals(syncState)) syncSubTxt += (progStalled && hu >= 0 ? "\nNo new block height for " + fmtDur(hu) + " — the tip is frozen; the watchdog restarts z0d after 15 minutes without progress." : "\nThe local tip is older than expected or a finality conflict was reported.");
        else if (SyncPolicy.UNKNOWN.equals(syncState)) syncSubTxt += "\nThe stall report (tip age / lanes) is unavailable right now — sync state unknown.";
        else if (SyncPolicy.CATCHING_UP.equals(syncState)) syncSubTxt += "\nInitial sync or catch-up in progress — storage estimates are calculated after synchronisation.";
        syncSub.setText(syncSubTxt);
        if (migPending) {
            // WP2 C2 (F032): the sync card reports the update, never a stale offline node
            syncValue.setText(migBlocked ? "Update blocked" : "Updating…");
            syncValue.setTextColor(migBlocked ? RED : AMBER);
            // WP2 C3 (F146): a pending or blocked migration with a recorded reason (e.g. a
            // leftover wallet/prover process that did not stop within 15 s of SIGTERM) shows it
            // here with the recovery action, instead of a generic sentence.
            String why = st.optString("migration_reason", st.optString("migration_note", ""));
            syncSub.setText(!why.isEmpty() ? "Update migration waiting: " + why
                    : migBlocked
                    ? "The update did not run and nothing was changed. The node stays stopped until this is resolved (see the Node card and docs/MIGRATION_V3.md)."
                    : "Updating app files — the node starts automatically when this finishes.");
        }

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
        // Estimates are held at "Calculating after synchronisation" until the node is synced.
        boolean syncing = !SyncPolicy.SYNCED.equals(syncState) && !SyncPolicy.OFFLINE.equals(syncState);

        storageValue.setText(freeMb >= 0 ? fmtMb(freeMb) + " free" : "—");
        storageValue.setTextColor(FG);
        String storageSubTxt;
        if (migPending) {
            // WP2 C2 review (G7): the storage card follows the migration card ("Updating app
            // files…" / "Update blocked") instead of claiming an initial synchronisation.
            storageSubTxt = migBlocked ? "Update blocked — nothing was changed; estimates appear after the update."
                    : "Updating app files — estimates appear after the update.";
        } else if (SyncPolicy.REPLAYING.equals(syncState)) {
            storageSubTxt = "first_after_update".equals(replayKind)
                    ? "First replay of the stored chain after the core update — estimates appear after it finishes."
                    : "Replaying saved blocks — estimates appear after the replay finishes.";
        } else if (syncing) {
            storageSubTxt = "Initial synchronisation in progress — estimates appear after sync.";
        } else {
            storageSubTxt = "Physical (allocated) measurements from the last 6 hours.";
        }
        storageSub.setText(storageSubTxt);
        storageRows[0].setText(freeMb >= 0 ? fmtMb(freeMb) : "—");                                         // available storage
        storageRows[1].setText(allocMb >= 0 ? fmtMb(allocMb) : (logicalMb >= 0 ? fmtMb(logicalMb) : "—")); // physical blockchain size
        if (logicalMb >= 0 && allocMb >= 0) storageRows[2].setText(fmtMb(Math.max(0, logicalMb - allocMb))); // actual space reclaimed
        else storageRows[2].setText("—");
        String growthTxt, lifeTxt;
        if (migPending) {
            growthTxt = migBlocked ? "Update blocked" : "Updating app files";
            lifeTxt = growthTxt;
        } else if (syncing) {
            growthTxt = "Calculating after synchronisation";
            lifeTxt = "Calculating after synchronisation";
        } else if (!running) {
            growthTxt = "Waiting for node";
            lifeTxt = "Waiting for node";
        } else if ("estimate".equals(fstate) && physRate >= 0) {
            // WP2 C3 (F076): fractional measured values from the service are shown honestly:
            // under 1 MB/day and under one day (0 = at/below the reserve) are labelled in words.
            growthTxt = (physRate < 1.0 ? "Below 1 MB/day" : fmtRate(physRate)) + " (measured)";
            lifeTxt = physDaysStop < 0 ? "—" : physDaysStop < 1.0 ? "Less than a day (to 5 GiB reserve)" : "~" + Math.round(physDaysStop) + " days (to 5 GiB reserve)";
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

        setAdvanced(st, appVer, tokenReady, z0dPid, voterPid, dashPid, minerPid, height, peers, restarts, thermal, stateStale, live, syncState, progStalled, hu, replayKind);
    }

    private void setAdvanced(JSONObject st, String appVer, boolean tokenReady, int z0dPid, int voterPid, int dashPid, int minerPid, int height, int peers, int restarts, int thermal, boolean stale, boolean live, String syncState, boolean progStalled, int hu, String replayKind) {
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
            if (live && st.optBoolean("replay_active", false)) {
                String rkTxt = "first_after_update".equals(replayKind) ? "first after core update" : "restart".equals(replayKind) ? "restart replay" : "in progress";
                sb.append("Replay: ").append(rkTxt).append(st.optInt("replay_percent", -1) >= 0 ? " (" + st.optInt("replay_percent", -1) + "%)" : "").append('\n');
            }
            // WP2 C2 (F034): the raw miner guard state (paused reason/detail/rate limit) when
            // reported. WP2 C2 review (G7): only from a live manager.state - a stale or stopped
            // state never shows an old miner state as current.
            JSONObject mj = st.optJSONObject("miner_state");
            if (live && mj != null && mj.length() > 0) sb.append("Miner state: ").append(mj.toString()).append('\n');
            else sb.append("Miner state: — (not running / stale state ignored)\n");
        }
        sb.append("Device: ").append(Build.MANUFACTURER).append(' ').append(Build.MODEL)
                .append(" · Android ").append(Build.VERSION.RELEASE).append(" (API ").append(Build.VERSION.SDK_INT).append(")\n");
        sb.append("ABIs: ").append(Build.SUPPORTED_ABIS == null ? "?" : java.util.Arrays.toString(Build.SUPPORTED_ABIS)).append('\n');
        if (st != null) {
            long nowSA = System.currentTimeMillis() / 1000;
            long updated = st.optLong("updated", 0);
            // Values from a stale/stopped state are never shown as current (WP2 C1).
            boolean rpcOkAdv = live && st.optBoolean("rpc_ok", false);
            boolean hasSampleAt = st.has("rpc_sample_at");
            long sampleAt = st.optLong("rpc_sample_at", -1);
            boolean sampleOk = !hasSampleAt || (rpcOkAdv && SyncPolicy.sampleFresh(sampleAt, nowSA));
            Integer tipShow = (live && rpcOkAdv && sampleOk) ? optIntOrNull(st, "tip_age_secs") : null;
            sb.append("PIDs — z0d: ").append(z0dPid).append(", voter: ").append(voterPid).append(", dashboard: ").append(dashPid).append(", miner: ").append(minerPid).append('\n');
            sb.append("Sync state: ").append(syncState)
                    .append(" · progress stalled: ").append(live ? (progStalled ? "yes" : "no") : "—")
                    .append(" · height unchanged: ").append(live && hu >= 0 ? fmtDur(hu) : "—").append('\n');
            sb.append("RPC: ").append(live ? (rpcOkAdv ? "ok" : "no answer") : "—")
                    .append(" · height: ").append(live ? String.valueOf(height) : "—")
                    .append(" · peers: ").append(live && peers >= 0 ? String.valueOf(peers) : "—")
                    .append(" · tip age: ").append(tipShow != null ? tipShow + " s" : "—")
                    .append(" · RPC sample: ").append(live && sampleAt > 0 ? fmtDur(Math.max(0, nowSA - sampleAt)) + " ago" : "—").append('\n');
            sb.append("Thermal status: ").append(thermal).append(" · z0d restarts (watchdog): ").append(live ? String.valueOf(restarts) : "—")
                    .append(" · state: ").append(live ? "live" : "stale/stopped (ignored)")
                    .append(" · updated: ").append(updated > 0 ? fmtDur(Math.max(0, nowSA - updated)) + " ago" : "—").append(stale ? " (stale)" : "").append('\n');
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
