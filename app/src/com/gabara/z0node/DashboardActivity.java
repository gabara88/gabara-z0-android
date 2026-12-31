package com.gabara.z0node;

import android.app.Activity;
import android.app.KeyguardManager;
import android.content.BroadcastReceiver;
import android.content.ClipData;
import android.content.ClipDescription;
import android.content.ClipboardManager;
import android.content.Context;
import android.content.Intent;
import android.content.IntentFilter;
import android.content.SharedPreferences;
import android.content.pm.PackageManager;
import android.graphics.Color;
import android.net.Uri;
import android.os.Build;
import android.os.Bundle;
import android.os.Handler;
import android.os.Looper;
import android.os.PersistableBundle;
import android.os.PowerManager;
import android.provider.Settings;
import android.util.TypedValue;
import android.view.Gravity;
import android.view.View;
import android.view.ViewGroup;
import android.view.WindowManager;
import android.webkit.CookieManager;
import android.webkit.JavascriptInterface;
import android.webkit.WebResourceRequest;
import android.webkit.WebSettings;
import android.webkit.WebView;
import android.webkit.WebViewClient;
import android.widget.Button;
import android.widget.FrameLayout;
import android.widget.LinearLayout;
import android.widget.TextView;

import org.json.JSONObject;

import java.io.ByteArrayOutputStream;
import java.io.File;
import java.io.FileInputStream;
import java.text.SimpleDateFormat;
import java.util.Date;
import java.util.Locale;

/**
 * The app's main screen: the dashboard, directly inside Gabara Z0 Node (no external browser).
 *
 * - A WebView pointed at the dashboard on 127.0.0.1:8080 (loopback only). The per-device token
 *   from files/z0/run/dashboard-token is set as the host-only z0dash cookie in-process; it is
 *   never put in a URL, never logged and never sent off the device. Navigation is restricted to
 *   the loopback origin. The dashboard server remembers the browser session and this screen
 *   signs in automatically on every open, so the token is not typed each time.
 * - Device-lock protection: when the screen turns off / the device locks, or the app is left
 *   (Home, Recents, another app — the setting in Settings → Access & security is on, default on)
 *   the WebView is covered by a native lock screen and its rendering + JavaScript timers are
 *   paused; node, staking, voting and mining keep running in the foreground service. The user
 *   unlocks with the system Keyguard prompt (PIN, pattern, password or biometric). R1: returning
 *   from ANY system prompt this activity launched (SAF file pickers, Keyguard confirmations,
 *   Settings, the notification permission dialog) requires the device credential again
 *   (RelockPolicy.shouldLockAfterPrompt) — the only exception is a Keyguard confirmation that
 *   just returned RESULT_OK for a sensitive action, which counts as that authentication; a
 *   cancelled/failed confirmation locks too. The app's own screens (the Node screen and the QR
 *   scanner) are not system prompts and return without an extra lock; leaving the app while one
 *   of them is on top is caught by the background lock. The Node screen's battery-exemption
 *   Settings prompt reports back through notePromptReauth(). R1 follow-up: the pending-prompt
 *   marker is persisted (SharedPreferences "z0node_lock"/"prompt_pending") so an activity
 *   relaunch or process death while a system prompt is on top still locks on return.
 *   The locked state is persisted (SharedPreferences "z0node_lock"/"dashboard_locked") so it
 *   survives an activity relaunch (font scale / display size / locale change) or process death
 *   while the app was backgrounded. The window sets FLAG_SECURE while the dashboard is locked,
 *   while a one-time secret overlay is on screen (Z0Native.setSensitiveScreen), and whenever the
 *   app is in the background (onPause/onStop, R5) so the Recents snapshot is protected on every
 *   supported Android version; on Android 13+ the Recents snapshot is also disabled. The
 *   ordinary dashboard in the foreground stays capturable by the owner. The saved passphrase is
 *   sealed by an auth-bound Android Keystore key (v2; a device-lock confirmation is required
 *   first and the key is usable for 30 s after it) and unsealed only after a verified Keyguard
 *   result arms WalletVault.armUnseal() for that one unseal.
 * - "Forgot access token?" on the sign-in page (and in Settings) recovers access offline after
 *   the same device-credential confirmation.
 * - A native bridge (window.Z0Native) adds what a web page cannot do alone: the Android
 *   Keystore-sealed wallet passphrase, QR scanning, notification/battery permission prompts,
 *   device-lock token recovery, verified app-update download/install, encrypted app backup /
 *   restore, and Stop All Services. Every feature degrades cleanly in a normal browser.
 */
public class DashboardActivity extends Activity {
    private static final String ORIGIN = "http://127.0.0.1:8080";
    private static final int REQ_SCAN = 101;
    private static final int REQ_CRED = 102;
    private static final int REQ_UNLOCK = 103;
    private static final int REQ_RECOVER = 104;
    private static final int REQ_TOKEN = 105;
    private static final int REQ_NOTIF = 106;
    private static final int REQ_BACKUP_EXPORT = 107;
    private static final int REQ_BACKUP_IMPORT = 108;
    private static final int REQ_BACKUP_EXPORT_CRED = 109;
    private static final int REQ_RESTORE_ACTIVATE = 110;
    private static final int REQ_SEAL = 111;
    /** Intent extra: the native Node screen asks this activity to reload its WebView page. */
    public static final String EXTRA_RELOAD = "z0_reload";
    private static final int BG = 0xFF070B14;
    private static final int FG = 0xFFE9EFFC;
    private static final int FG2 = 0xFFBCC9E0;
    private static final int MUT = 0xFF8A9BB8;
    private static final int AMBER = 0xFFFBBF24;

    private FrameLayout content;
    private TextView startText;
    private LinearLayout lockOverlay;
    private TextView lockMsg;
    private WebView web;
    private String lastToken = "";
    private boolean locked = false;
    /** F038/G2: the dashboard was locked before the WebView existed; initWeb() applies the lock. */
    private boolean lockWhenReady = false;
    /** F038/G3: persisted "dashboard is locked" marker (survives an activity relaunch / process death). */
    private static final String LOCK_PREFS = "z0node_lock";
    private static final String LOCK_PREF_KEY = "dashboard_locked";
    /**
     * R1 follow-up: persisted "a system prompt launched by the dashboard is on top" marker (same
     * SharedPreferences file) so a recreated activity / new process still locks on return.
     */
    private static final String PROMPT_PENDING_PREF_KEY = "prompt_pending";
    private boolean destroyed = false;
    /** F038: a one-time secret overlay (recovery phrase, backup key, view key, pairing code) is on screen. */
    private boolean sensitiveScreen = false;
    /** Whether FLAG_SECURE is currently set on the window (locked || sensitiveScreen || backgroundSecure). */
    private boolean secureFlagOn = false;
    /** R5: the app is in the background (onPause/onStop) — FLAG_SECURE protects the Recents snapshot. */
    private boolean backgroundSecure = false;
    /** True while this activity has launched (or is waiting on) its own child activity/prompt. */
    private boolean selfNav = false;
    /** R1: a non-app system prompt (picker/Keyguard/Settings/permission dialog) was launched and its result is pending. */
    private boolean externalPrompt = false;
    /** R1: a Keyguard confirmation returned RESULT_OK since the last resume (counts as authentication). */
    private boolean promptAuthOk = false;
    /** Set by MainActivity/QrScanActivity when they are backgrounded: the dashboard locks on return. */
    private static volatile boolean pendingBgLock = false;
    /** R1: set by MainActivity after its battery-exemption Settings prompt returns. */
    private static volatile boolean pendingPromptReauth = false;
    private boolean pendingUnseal = false;
    private boolean restoreActivateInFlight = false;
    private String pendingScanField = null;
    private String pendingBackupPass = null;
    private String pendingSealPass = null;
    private int loadRetries = 0;
    private final Handler ui = new Handler(Looper.getMainLooper());
    // Sensitive clipboard: one-time outputs are copied with EXTRA_IS_SENSITIVE (Android 13+)
    // and cleared after 45 s or when the app leaves the foreground.
    private static final long CLIP_CLEAR_MS = 45_000L;
    private final Handler clipHandler = new Handler(Looper.getMainLooper());
    private String sensitiveClipText;

    private final BroadcastReceiver screenRx = new BroadcastReceiver() {
        @Override
        public void onReceive(Context c, Intent i) {
            String a = i == null ? "" : String.valueOf(i.getAction());
            if (Intent.ACTION_SCREEN_OFF.equals(a)) {
                pauseWeb();
                // F038/G2: lock even before the WebView exists (lockNow() records lockWhenReady).
                if (lockEnabled() && WalletVault.deviceSecure(DashboardActivity.this)) lockNow();
            }
        }
    };

    @Override
    protected void onCreate(Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        destroyed = false;
        float d = getResources().getDisplayMetrics().density;

        FrameLayout frame = new FrameLayout(this);
        frame.setBackgroundColor(BG);
        LinearLayout root = new LinearLayout(this);
        root.setOrientation(LinearLayout.VERTICAL);

        // No native toolbar: the page has its own header and sidebar. The "Node screen" entry
        // lives in the sidebar below "System" (calls Z0Native.openNodeScreen) and the dashboard
        // reload lives in the native node screen (MainActivity opens this activity with
        // EXTRA_RELOAD); see onNewIntent.
        content = new FrameLayout(this);
        startText = new TextView(this);
        startText.setText("Starting Gabara Z0 Node…");
        startText.setTextColor(FG2);
        startText.setTextSize(16);
        startText.setPadding((int) (20 * d), (int) (24 * d), (int) (20 * d), (int) (20 * d));
        content.addView(startText, new FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT));
        root.addView(content, new LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, 0, 1f));
        frame.addView(root, new FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT));

        lockOverlay = buildLockOverlay(d);
        lockOverlay.setVisibility(View.GONE);
        frame.addView(lockOverlay, new FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT));
        setContentView(frame);

        // F038: on Android 13+ the Recents snapshot shows the app icon instead of a live
        // snapshot of the dashboard (owner screenshots/recordings and FLAG_SECURE are unaffected).
        if (Build.VERSION.SDK_INT >= 33) {
            try {
                setRecentsScreenshotEnabled(false);
            } catch (Throwable ignored) {
            }
        }

        try {
            registerReceiver(screenRx, new IntentFilter(Intent.ACTION_SCREEN_OFF));
        } catch (Throwable ignored) {
        }

        // Opening the app starts the node service (foreground activity -> allowed on every Android).
        try {
            Intent svc = new Intent(this, NodeService.class);
            svc.setAction(NodeService.ACTION_START);
            startForegroundService(svc);
        } catch (Throwable ignored) {
        }
        pollToken();
    }

    private LinearLayout buildLockOverlay(float d) {
        LinearLayout ov = new LinearLayout(this);
        ov.setOrientation(LinearLayout.VERTICAL);
        ov.setGravity(Gravity.CENTER);
        ov.setBackgroundColor(BG);
        int pad = (int) (28 * d);
        ov.setPadding(pad, pad, pad, pad);
        TextView ic = new TextView(this);
        ic.setText("\uD83D\uDD12");
        ic.setTextSize(TypedValue.COMPLEX_UNIT_SP, 40);
        ic.setGravity(Gravity.CENTER);
        ov.addView(ic);
        TextView brand = new TextView(this);
        brand.setText("Gabara z0 Node");
        brand.setTextColor(FG);
        brand.setTextSize(TypedValue.COMPLEX_UNIT_SP, 22);
        brand.setTypeface(brand.getTypeface(), android.graphics.Typeface.BOLD);
        brand.setGravity(Gravity.CENTER);
        ov.addView(brand);
        TextView t2 = new TextView(this);
        t2.setText("Dashboard locked");
        t2.setTextColor(FG2);
        t2.setTextSize(TypedValue.COMPLEX_UNIT_SP, 16);
        t2.setGravity(Gravity.CENTER);
        LinearLayout.LayoutParams lp = new LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT);
        lp.topMargin = (int) (10 * d);
        ov.addView(t2, lp);
        TextView t3 = new TextView(this);
        t3.setText("Unlock with your device PIN, password or biometric to view the dashboard.\nNode, staking, voting and mining keep running in the background.");
        t3.setTextColor(MUT);
        t3.setTextSize(TypedValue.COMPLEX_UNIT_SP, 13);
        t3.setGravity(Gravity.CENTER);
        LinearLayout.LayoutParams lp3 = new LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT);
        lp3.topMargin = (int) (8 * d);
        ov.addView(t3, lp3);
        Button unlock = new Button(this);
        unlock.setText("Unlock with device lock");
        unlock.setAllCaps(false);
        unlock.setOnClickListener(v -> requestUnlock());
        LinearLayout.LayoutParams lp4 = new LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT);
        lp4.topMargin = (int) (20 * d);
        ov.addView(unlock, lp4);
        lockMsg = new TextView(this);
        lockMsg.setTextColor(AMBER);
        lockMsg.setTextSize(TypedValue.COMPLEX_UNIT_SP, 12);
        lockMsg.setGravity(Gravity.CENTER);
        LinearLayout.LayoutParams lp5 = new LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT);
        lp5.topMargin = (int) (12 * d);
        ov.addView(lockMsg, lp5);
        return ov;
    }

    /** Poll for the per-device token file the node service/dashboard creates and open the UI. */
    private void pollToken() {
        if (destroyed || web != null) return;
        String token = readToken();
        if (!token.isEmpty()) {
            initWeb(token);
            return;
        }
        if (!NodeService.abiSupported()) {
            startText.setText("This device's CPU architecture is not supported.\n\nGabara Z0 Node needs an ARM64 (arm64-v8a) device. The node, voter, wallet and miner cannot run here.\n\nOpen the node screen for details.");
            if (content.findViewWithTag("nodeScreenBtn") == null) {
                Button b = new Button(this);
                b.setTag("nodeScreenBtn");
                b.setText("Open node screen");
                b.setAllCaps(false);
                b.setOnClickListener(v -> {
                    try {
                        startChild(new Intent(DashboardActivity.this, MainActivity.class));
                    } catch (Throwable ignored) {
                    }
                });
                float d = getResources().getDisplayMetrics().density;
                FrameLayout.LayoutParams lp = new FrameLayout.LayoutParams(FrameLayout.LayoutParams.WRAP_CONTENT, FrameLayout.LayoutParams.WRAP_CONTENT);
                lp.leftMargin = (int) (20 * d);
                lp.topMargin = (int) (140 * d);
                content.addView(b, lp);
            }
        } else {
            startText.setText("Starting Gabara Z0 Node…\n\nWaiting for the node service to create the dashboard access token.");
        }
        ui.postDelayed(this::pollToken, 500);
    }

    private void initWeb(String token) {
        content.removeAllViews();
        WebView.setWebContentsDebuggingEnabled(false);
        web = new WebView(this);
        WebSettings s = web.getSettings();
        s.setJavaScriptEnabled(true);
        s.setDomStorageEnabled(false);
        s.setAllowFileAccess(false);
        s.setAllowContentAccess(false);
        s.setAllowFileAccessFromFileURLs(false);
        s.setAllowUniversalAccessFromFileURLs(false);
        s.setMixedContentMode(WebSettings.MIXED_CONTENT_NEVER_ALLOW);
        s.setSupportZoom(true);
        s.setBuiltInZoomControls(false);
        s.setCacheMode(WebSettings.LOAD_NO_CACHE);
        web.setBackgroundColor(BG);
        setCookieToken(token);
        lastToken = token;
        web.addJavascriptInterface(new NativeBridge(), "Z0Native");
        web.setWebViewClient(new WebViewClient() {
            @Override
            public boolean shouldOverrideUrlLoading(WebView view, WebResourceRequest req) {
                return !isLoopback(String.valueOf(req.getUrl()));
            }

            @Override
            @SuppressWarnings("deprecation")
            public boolean shouldOverrideUrlLoading(WebView view, String url) {
                return !isLoopback(url);
            }

            @Override
            public void onPageFinished(WebView view, String url) {
                loadRetries = 0;
                // A reloaded page has no sensitive overlay on screen: drop the sensitive state.
                sensitiveScreen = false;
                applySecureFlag();
            }

            // On a cold start the app can ask for the page a moment before the dashboard
            // process has bound 127.0.0.1:8080. Retry the loopback page briefly instead of
            // leaving the WebView's error page on screen.
            @Override
            public void onReceivedError(WebView view, WebResourceRequest req, android.webkit.WebResourceError err) {
                if (req == null || !req.isForMainFrame()) return;
                if (!isLoopback(String.valueOf(req.getUrl()))) return;
                if (loadRetries >= 12) return;
                loadRetries++;
                ui.postDelayed(() -> {
                    if (!destroyed && !locked && web != null) web.loadUrl(ORIGIN + "/");
                }, 800);
            }
        });
        content.addView(web, new FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT));
        web.loadUrl(ORIGIN + "/");
        // F038/G2: the app was left (or the screen turned off / the device locked) while the
        // dashboard was waiting for the token / WebView — apply the pending lock now.
        if (lockWhenReady) lockNow();
    }

    private void setCookieToken(String token) {
        CookieManager cm = CookieManager.getInstance();
        cm.setAcceptCookie(true);
        cm.setCookie(ORIGIN + "/", "z0dash=" + token + "; Path=/");
        cm.flush();
    }

    /** Only the local dashboard origin is allowed inside the WebView. */
    private static boolean isLoopback(String url) {
        return url != null && (url.equals(ORIGIN) || url.startsWith(ORIGIN + "/") || url.startsWith(ORIGIN + "?") || url.startsWith(ORIGIN + "#"));
    }

    private String readToken() {
        File f = new File(new File(getFilesDir(), "z0/run"), "dashboard-token");
        try (FileInputStream in = new FileInputStream(f)) {
            ByteArrayOutputStream bo = new ByteArrayOutputStream();
            byte[] buf = new byte[256];
            int r;
            while ((r = in.read(buf)) > 0) bo.write(buf, 0, r);
            String t = new String(bo.toByteArray(), "UTF-8").trim();
            // tokens are hex; reject anything else so a corrupt file cannot inject cookie syntax
            if (t.length() < 32 || t.length() > 128) return "";
            for (int i = 0; i < t.length(); i++) {
                char c = t.charAt(i);
                if (!((c >= '0' && c <= '9') || (c >= 'a' && c <= 'f') || (c >= 'A' && c <= 'F'))) return "";
            }
            return t;
        } catch (Throwable t) {
            return "";
        }
    }

    // ---------------------------------------------------------------- device-lock protection

    /** run/app-lock.json {"lock_on_screen_off": true}; default enabled when absent/corrupt. */
    private boolean lockEnabled() {
        try {
            File f = new File(new File(getFilesDir(), "z0/run"), "app-lock.json");
            if (!f.isFile()) return true;
            try (FileInputStream in = new FileInputStream(f)) {
                ByteArrayOutputStream bo = new ByteArrayOutputStream();
                byte[] buf = new byte[512];
                int r;
                while ((r = in.read(buf)) > 0) bo.write(buf, 0, r);
                JSONObject j = new JSONObject(new String(bo.toByteArray(), "UTF-8"));
                return j.optBoolean("lock_on_screen_off", true);
            }
        } catch (Throwable t) {
            return true;
        }
    }

    private void pauseWeb() {
        if (web == null) return;
        try {
            web.onPause();
            web.pauseTimers();
        } catch (Throwable ignored) {
        }
    }

    private void resumeWeb() {
        if (web == null || locked) return;
        try {
            web.onResume();
            web.resumeTimers();
        } catch (Throwable ignored) {
        }
    }

    /**
     * F038/R5: FLAG_SECURE is scoped — set while the dashboard is locked, while a one-time
     * secret overlay is on screen, or whenever the app is in the background (backgroundSecure,
     * set before super.onPause()/super.onStop() so the system Recents snapshot is protected on
     * every supported Android version); cleared otherwise so an owner-controlled
     * recording/screenshot of the ordinary foreground dashboard still works.
     */
    private void applySecureFlag() {
        boolean want = locked || sensitiveScreen || backgroundSecure;
        if (want == secureFlagOn) return;
        try {
            if (want) getWindow().addFlags(WindowManager.LayoutParams.FLAG_SECURE);
            else getWindow().clearFlags(WindowManager.LayoutParams.FLAG_SECURE);
            secureFlagOn = want;
        } catch (Throwable ignored) {
        }
    }

    /** Called by MainActivity/QrScanActivity when they are backgrounded (not finishing/rotating). */
    static void noteAppBackgrounded() {
        pendingBgLock = true;
    }

    /** R1: called by MainActivity when its battery-exemption Settings prompt returns. */
    static void notePromptReauth() {
        pendingPromptReauth = true;
    }

    /** True when the intent targets an activity outside this app (a system prompt/picker/Settings). */
    private boolean isExternalIntent(Intent i) {
        android.content.ComponentName cn = i == null ? null : i.getComponent();
        return cn == null || !getPackageName().equals(cn.getPackageName());
    }

    /** Launch this activity's own child activity/prompt without triggering the background lock. */
    private void startChild(Intent i) {
        selfNav = true;
        boolean external = isExternalIntent(i);
        boolean prevExternal = externalPrompt;
        if (external) {
            externalPrompt = true;
            persistPromptPending(true);
        }
        try {
            startActivity(i);
        } catch (RuntimeException e) {
            selfNav = false;
            externalPrompt = prevExternal;
            persistPromptPending(prevExternal);
            throw e;
        } catch (Error e) {
            selfNav = false;
            externalPrompt = prevExternal;
            persistPromptPending(prevExternal);
            throw e;
        }
    }

    /** Like startChild() for a child that returns a result through onActivityResult(). */
    private void startChildForResult(Intent i, int req) {
        selfNav = true;
        boolean external = isExternalIntent(i);
        boolean prevExternal = externalPrompt;
        if (external) {
            externalPrompt = true;
            persistPromptPending(true);
        }
        try {
            startActivityForResult(i, req);
        } catch (RuntimeException e) {
            selfNav = false;
            externalPrompt = prevExternal;
            persistPromptPending(prevExternal);
            throw e;
        } catch (Error e) {
            selfNav = false;
            externalPrompt = prevExternal;
            persistPromptPending(prevExternal);
            throw e;
        }
    }

    /** F038/G3: persist the locked marker so a recreated activity / new process stays locked. */
    private void persistLocked(boolean on) {
        try {
            getSharedPreferences(LOCK_PREFS, MODE_PRIVATE).edit().putBoolean(LOCK_PREF_KEY, on).apply();
        } catch (Throwable ignored) {
        }
    }

    /** F038/G3: whether a previous instance / process left the dashboard locked. */
    private boolean persistedLocked() {
        try {
            return getSharedPreferences(LOCK_PREFS, MODE_PRIVATE).getBoolean(LOCK_PREF_KEY, false);
        } catch (Throwable t) {
            return false;
        }
    }

    /**
     * R1 follow-up: persist whether an external system prompt launched by the dashboard is on
     * top, so an activity relaunch (rotation / font / display / locale change) or process death
     * while the prompt is open still re-locks the dashboard on return.
     */
    private void persistPromptPending(boolean on) {
        try {
            getSharedPreferences(LOCK_PREFS, MODE_PRIVATE).edit().putBoolean(PROMPT_PENDING_PREF_KEY, on).apply();
        } catch (Throwable ignored) {
        }
    }

    /** R1 follow-up: read AND clear the persisted prompt marker in one step. */
    private boolean consumePersistedPromptPending() {
        try {
            SharedPreferences sp = getSharedPreferences(LOCK_PREFS, MODE_PRIVATE);
            boolean v = sp.getBoolean(PROMPT_PENDING_PREF_KEY, false);
            if (v) sp.edit().putBoolean(PROMPT_PENDING_PREF_KEY, false).apply();
            return v;
        } catch (Throwable t) {
            return false;
        }
    }

    private void lockNow() {
        // F038/G2/G3: record and persist the locked state FIRST, even before the WebView exists
        // (the app may be left during the token-wait startup window; initWeb() then applies it).
        locked = true;
        persistLocked(true);
        if (web == null) {
            lockWhenReady = true;
            if (lockMsg != null) lockMsg.setText("");
            if (lockOverlay != null) lockOverlay.setVisibility(View.VISIBLE);
            applySecureFlag();
            return;
        }
        lockWhenReady = false;
        pauseWeb();
        try {
            web.setVisibility(View.INVISIBLE);
        } catch (Throwable ignored) {
        }
        if (lockMsg != null) lockMsg.setText("");
        if (lockOverlay != null) lockOverlay.setVisibility(View.VISIBLE);
        applySecureFlag();
    }

    private void hideLock() {
        locked = false;
        lockWhenReady = false;
        persistLocked(false);
        if (lockOverlay != null) lockOverlay.setVisibility(View.GONE);
        if (web != null) {
            try {
                web.setVisibility(View.VISIBLE);
            } catch (Throwable ignored) {
            }
        }
        resumeWeb();
        applySecureFlag();
    }

    private void requestUnlock() {
        KeyguardManager km = (KeyguardManager) getSystemService(KEYGUARD_SERVICE);
        if (km == null || !km.isDeviceSecure()) {
            if (lockMsg != null) lockMsg.setText("Set a screen lock (PIN, pattern, password or biometric) in Android Settings first.");
            return;
        }
        try {
            Intent i = km.createConfirmDeviceCredentialIntent("Unlock Gabara z0 Node", "Confirm your screen lock to view the dashboard");
            if (i == null) {
                if (lockMsg != null) lockMsg.setText("Device lock confirmation is not available on this device.");
                return;
            }
            startChildForResult(i, REQ_UNLOCK);
        } catch (Throwable t) {
            if (lockMsg != null) lockMsg.setText(shortErr(t));
        }
    }

    /** singleTask activity: the native Node screen's "Reload control panel" brings it here. */
    @Override
    protected void onNewIntent(Intent intent) {
        super.onNewIntent(intent);
        setIntent(intent);
        if (intent != null && intent.getBooleanExtra(EXTRA_RELOAD, false) && web != null && !locked) {
            try {
                web.reload();
            } catch (Throwable ignored) {
            }
        }
    }

    @Override
    protected void onResume() {
        super.onResume();
        // R1: consume the prompt bookkeeping for this return. The persisted marker is read and
        // cleared in the same step: it covers an activity relaunch (rotation / font / display /
        // locale change) or process death while Settings / a SAF picker / Keyguard / the
        // permission dialog was on top (onActivityResult runs before onResume, so a Keyguard
        // RESULT_OK delivered to the recreated instance still sets authOk and is not
        // double-prompted; a cancelled Keyguard or a SAF/Settings return locks).
        boolean persistedPending = consumePersistedPromptPending();
        boolean wasExternal = externalPrompt || persistedPending;
        externalPrompt = false;
        boolean authOk = promptAuthOk;
        promptAuthOk = false;
        boolean promptReauth = pendingPromptReauth;
        pendingPromptReauth = false;
        selfNav = false;
        // R5: back in the foreground — the lock/sensitive flags decide FLAG_SECURE again.
        backgroundSecure = false;
        // F038/G2: returning after the app was backgrounded (Home/Recents/another app/screen off,
        // or the Node screen / QR scanner were on top) locks the dashboard again — also before
        // the WebView exists (lockNow() then records lockWhenReady for initWeb()).
        if (pendingBgLock) {
            pendingBgLock = false;
            if (!locked && lockEnabled() && WalletVault.deviceSecure(this)) lockNow();
        }
        // F038/G3: the locked state survives an activity relaunch (font scale / display size /
        // locale config change) or process death while the app was backgrounded: a recreated
        // activity or new process with the persisted marker comes back locked and needs the
        // device credential. Turning the lock off, or removing the screen lock, clears the marker.
        if (!lockEnabled() || !WalletVault.deviceSecure(this)) {
            if (persistedLocked()) persistLocked(false);
        } else if (!locked && persistedLocked()) {
            lockNow();
        }
        KeyguardManager km = (KeyguardManager) getSystemService(KEYGUARD_SERVICE);
        boolean keyguard = km != null && km.isKeyguardLocked();
        if (keyguard && !locked && lockEnabled() && WalletVault.deviceSecure(this)) lockNow();
        // R1: returning from any system prompt launched by the dashboard (picker, Keyguard
        // confirmation, Settings, permission dialog, Node screen battery prompt) requires the
        // device credential again, unless a Keyguard confirmation just returned RESULT_OK.
        if (RelockPolicy.shouldLockAfterPrompt(wasExternal || promptReauth, authOk, locked, lockEnabled(), WalletVault.deviceSecure(this))) lockNow();
        // R5: re-evaluate FLAG_SECURE after the lock decisions (clears it for an unlocked,
        // non-sensitive foreground dashboard; a locked/sensitive state keeps it).
        applySecureFlag();
        if (web == null) return;
        // Pick up a token replaced from another client (regenerate / restored backup): the
        // WebView cookie is refreshed from the app-private file, never from a URL.
        if (!locked) syncTokenFromFile();
        if (locked) {
            pauseWeb();
            if (lockOverlay != null) lockOverlay.setVisibility(View.VISIBLE);
        } else {
            resumeWeb();
            try {
                web.evaluateJavascript("window.z0PermRefresh&&window.z0PermRefresh()", null);
            } catch (Throwable ignored) {
            }
        }
    }

    private void syncTokenFromFile() {
        String t = readToken();
        if (!t.isEmpty() && !t.equals(lastToken)) {
            setCookieToken(t);
            lastToken = t;
            if (web != null) web.loadUrl(ORIGIN + "/");
        }
    }

    /**
     * Clear the clipboard when it still holds our sensitive output (never an unrelated copy).
     *
     * - readable and equals ours: clear it and drop the pending text + timer;
     * - readable and different: the secret is no longer on the clipboard; drop both;
     * - unreadable and onPause == false (the 45 s timer fired): clear it and drop both;
     * - unreadable and onPause == true: Android 10+ denies clipboard reads to a non-focused
     *   app, so keep the text and the 45 s timer armed — the timer clears it later even while
     *   the app is in the background (onDestroy calls this with onPause == false).
     */
    private void clearSensitiveClip(boolean onPause) {
        String mine = sensitiveClipText;
        if (mine == null) return;
        try {
            ClipboardManager cm = (ClipboardManager) getSystemService(CLIPBOARD_SERVICE);
            String first = null;
            boolean readable = false;
            try {
                if (cm != null && cm.hasPrimaryClip()) {
                    ClipData cur = cm.getPrimaryClip();
                    if (cur != null && cur.getItemCount() > 0 && cur.getItemAt(0) != null) {
                        CharSequence cs = cur.getItemAt(0).coerceToText(this);
                        if (cs != null) {
                            first = cs.toString();
                            readable = true;
                        }
                    }
                }
            } catch (Throwable ignored) {
            }
            if (readable) {
                if (mine.equals(first) && cm != null) cm.clearPrimaryClip();
                dropSensitiveClip();
            } else if (!onPause) {
                if (cm != null) cm.clearPrimaryClip();
                dropSensitiveClip();
            }
            // Unreadable while pausing: keep sensitiveClipText and the timer armed.
        } catch (Throwable ignored) {
        }
    }

    private void dropSensitiveClip() {
        sensitiveClipText = null;
        try {
            if (clipHandler != null) clipHandler.removeCallbacksAndMessages(null);
        } catch (Throwable ignored) {
        }
    }

    @Override
    protected void onPause() {
        clearSensitiveClip(true);
        pauseWeb();
        // R5: set FLAG_SECURE before super.onPause() so the system Recents snapshot (taken after
        // onPause) sees it on every supported Android version (API 33+ also has
        // setRecentsScreenshotEnabled(false) from onCreate).
        backgroundSecure = true;
        applySecureFlag();
        // F038: leaving the app (Home, Recents, another app, screen off / device lock) engages
        // the native lock screen so the dashboard is not visible on resume. This activity's own
        // child activities/prompts (selfNav: QR scanner, SAF pickers, Keyguard confirmations, the
        // Node screen, the permission dialog) do not lock here, so returning never double-prompts;
        // finishing or rotating does not lock either. R1: returning from a system prompt is
        // decided in onResume() by RelockPolicy (Keyguard RESULT_OK counts as authentication).
        // A screen lock set while a child prompt is open is still caught by screenRx and by
        // onStop on return. F038/G2: the lock is recorded even before the WebView exists
        // (lockNow() sets lockWhenReady; initWeb() applies it).
        if (!selfNav && !isFinishing() && !isChangingConfigurations() && lockEnabled() && WalletVault.deviceSecure(this)) lockNow();
        super.onPause();
    }

    @Override
    protected void onStop() {
        // R5: second FLAG_SECURE point before super.onStop() (Recents snapshot on returning home).
        backgroundSecure = true;
        applySecureFlag();
        // F038: a second lock point for flows where onPause ran while selfNav was still set.
        if (!selfNav && !isFinishing() && !isChangingConfigurations() && lockEnabled() && WalletVault.deviceSecure(this)) lockNow();
        super.onStop();
    }

    // ---------------------------------------------------------------- native bridge

    private final class NativeBridge {
        @JavascriptInterface
        public boolean secureStoreAvailable() {
            return WalletVault.deviceSecure(DashboardActivity.this) && WalletVault.has(WalletVault.file(DashboardActivity.this));
        }

        @JavascriptInterface
        public boolean hasSealed() {
            return WalletVault.has(WalletVault.file(DashboardActivity.this));
        }

        /**
         * R2 follow-up: "v1" | "v2" | "" for the saved sealed passphrase (VaultPolicy.formatOf).
         * Exposes only the format tag, never any of the sealed content.
         */
        @JavascriptInterface
        public String sealedFormat() {
            try {
                File f = WalletVault.file(DashboardActivity.this);
                if (!f.isFile()) return "";
                return VaultPolicy.formatOf(readSmallFile(f));
            } catch (Throwable t) {
                return "";
            }
        }

        @JavascriptInterface
        public boolean deviceSecure() {
            return WalletVault.deviceSecure(DashboardActivity.this);
        }

        @JavascriptInterface
        public boolean scannerAvailable() {
            return true;
        }

        @JavascriptInterface
        public void sealPassphrase(String pass) {
            final String p = pass == null ? "" : pass;
            if (p.isEmpty()) {
                cb("seal", false, "empty passphrase");
                return;
            }
            runOnUiThread(() -> {
                if (!WalletVault.deviceSecure(DashboardActivity.this)) {
                    cb("seal", false, "Set a device PIN, pattern, password or biometric in Android Settings first — the Keystore key is bound to the device lock.");
                    return;
                }
                // R2: sealing with the auth-bound Keystore key requires a fresh device-credential
                // confirmation; the seal runs only after REQ_SEAL returns RESULT_OK. R2 follow-up:
                // the Keyguard intent creation is inside the try/catch too, so a throwing OEM
                // implementation returns a clean error callback instead of crashing the app.
                pendingSealPass = p;
                try {
                    KeyguardManager km = (KeyguardManager) getSystemService(KEYGUARD_SERVICE);
                    Intent i = km == null ? null : km.createConfirmDeviceCredentialIntent("Save passphrase", "Confirm your screen lock to bind the saved passphrase to it");
                    if (i == null) {
                        pendingSealPass = null;
                        cb("seal", false, "Device lock confirmation is not available on this device.");
                        return;
                    }
                    startChildForResult(i, REQ_SEAL);
                } catch (Throwable t) {
                    pendingSealPass = null;
                    cb("seal", false, shortErr(t));
                }
            });
        }

        @JavascriptInterface
        public void unsealPassphrase() {
            runOnUiThread(DashboardActivity.this::requestUnseal);
        }

        @JavascriptInterface
        public void forgetPassphrase() {
            new Thread(() -> {
                WalletVault.forget(WalletVault.file(DashboardActivity.this));
                cb("forget", true, "");
            }, "z0-vault-forget").start();
        }

        @JavascriptInterface
        public void scanQr(String field) {
            runOnUiThread(() -> {
                pendingScanField = sanitizeField(field);
                try {
                    startChildForResult(new Intent(DashboardActivity.this, QrScanActivity.class), REQ_SCAN);
                } catch (Throwable t) {
                    pendingScanField = null;
                    cb("scan", false, "scanner unavailable: " + shortErr(t));
                }
            });
        }

        /** Sign-in page "Forgot access token?": device credential -> set cookie from file -> reload. */
        @JavascriptInterface
        public void recoverAccess() {
            runOnUiThread(() -> {
                KeyguardManager km = (KeyguardManager) getSystemService(KEYGUARD_SERVICE);
                if (km == null || !km.isDeviceSecure()) {
                    callJsRecoverFailed("Set a device PIN, pattern, password or biometric in Android Settings first, then try again.");
                    return;
                }
                try {
                    Intent i = km.createConfirmDeviceCredentialIntent("Recover dashboard access", "Confirm your screen lock to sign in to the dashboard on this device");
                    if (i == null) {
                        callJsRecoverFailed("Device lock confirmation is not available on this device.");
                        return;
                    }
                    startChildForResult(i, REQ_RECOVER);
                } catch (Throwable t) {
                    callJsRecoverFailed(shortErr(t));
                }
            });
        }

        /** Settings "Forgot access token? Recover with device lock": returns the token once. */
        @JavascriptInterface
        public void recoverToken() {
            runOnUiThread(() -> {
                KeyguardManager km = (KeyguardManager) getSystemService(KEYGUARD_SERVICE);
                if (km == null || !km.isDeviceSecure()) {
                    cb("token", false, "Set a device PIN, pattern, password or biometric in Android Settings first.");
                    return;
                }
                try {
                    Intent i = km.createConfirmDeviceCredentialIntent("Show access token", "Confirm your screen lock to reveal the dashboard access token");
                    if (i == null) {
                        cb("token", false, "Device lock confirmation is not available on this device.");
                        return;
                    }
                    startChildForResult(i, REQ_TOKEN);
                } catch (Throwable t) {
                    cb("token", false, shortErr(t));
                }
            });
        }

        @JavascriptInterface
        public String permissionStatus() {
            JSONObject o = new JSONObject();
            try {
                int sdk = Build.VERSION.SDK_INT;
                o.put("sdk", sdk);
                o.put("notification_required", sdk >= 33);
                boolean notif = sdk < 33 || checkSelfPermission("android.permission.POST_NOTIFICATIONS") == PackageManager.PERMISSION_GRANTED;
                o.put("notifications", notif);
                PowerManager pm = (PowerManager) getSystemService(POWER_SERVICE);
                o.put("battery_exempt", pm != null && pm.isIgnoringBatteryOptimizations(getPackageName()));
                o.put("device_secure", WalletVault.deviceSecure(DashboardActivity.this));
                o.put("abi_supported", NodeService.abiSupported());
                o.put("fresh_for_restore", BackupManager.isFresh(DashboardActivity.this));
                o.put("restore_pending", BackupZip.restorePending(BackupManager.base(DashboardActivity.this)));
                o.put("restore_previous_dir", BackupZip.restorePreviousDir(BackupManager.base(DashboardActivity.this)));
            } catch (Throwable t) {
                try {
                    o.put("error", shortErr(t));
                } catch (Throwable ignored) {
                }
            }
            return o.toString();
        }

        @JavascriptInterface
        public void requestNotifications() {
            runOnUiThread(() -> {
                try {
                    if (Build.VERSION.SDK_INT < 33) {
                        cb("perm", true, "Notifications are not required on this Android version");
                        return;
                    }
                    if (checkSelfPermission("android.permission.POST_NOTIFICATIONS") == PackageManager.PERMISSION_GRANTED) {
                        cb("perm", true, "Notifications are already allowed");
                        return;
                    }
                    // The system permission dialog pauses this activity: mark it as self-launched
                    // so the background lock does not fire while it is open; it is a system
                    // prompt (R1), so returning from it requires the device credential again.
                    // R1 follow-up: persist the pending marker for an activity relaunch / process
                    // death while the dialog is on top.
                    selfNav = true;
                    externalPrompt = true;
                    persistPromptPending(true);
                    requestPermissions(new String[]{"android.permission.POST_NOTIFICATIONS"}, REQ_NOTIF);
                } catch (Throwable t) {
                    selfNav = false;
                    externalPrompt = false;
                    persistPromptPending(false);
                    cb("perm", false, shortErr(t));
                }
            });
        }

        @JavascriptInterface
        public void requestBatteryExemption() {
            runOnUiThread(() -> {
                try {
                    PowerManager pm = (PowerManager) getSystemService(POWER_SERVICE);
                    if (pm != null && pm.isIgnoringBatteryOptimizations(getPackageName())) {
                        cb("perm", true, "Battery optimisation is already off for this app");
                        return;
                    }
                    Intent i = new Intent(Settings.ACTION_REQUEST_IGNORE_BATTERY_OPTIMIZATIONS, Uri.parse("package:" + getPackageName()));
                    startChild(i);
                } catch (Throwable t) {
                    try {
                        startChild(new Intent(Settings.ACTION_IGNORE_BATTERY_OPTIMIZATION_SETTINGS));
                    } catch (Throwable ignored) {
                    }
                }
            });
        }

        @JavascriptInterface
        public void openSecuritySettings() {
            runOnUiThread(() -> {
                try {
                    startChild(new Intent(Settings.ACTION_SECURITY_SETTINGS));
                } catch (Throwable t) {
                    try {
                        startChild(new Intent(Settings.ACTION_SETTINGS));
                    } catch (Throwable ignored) {
                    }
                }
            });
        }

        @JavascriptInterface
        public void stopAllServices() {
            runOnUiThread(() -> {
                try {
                    Intent svc = new Intent(DashboardActivity.this, NodeService.class);
                    svc.setAction(NodeService.ACTION_STOP);
                    startService(svc);
                } catch (Throwable ignored) {
                }
            });
        }

        @JavascriptInterface
        public boolean appUpdateSupported() {
            return true;
        }

        /** Sidebar "Node screen" entry: open the native status and service screen. */
        @JavascriptInterface
        public void openNodeScreen() {
            runOnUiThread(() -> {
                try {
                    startChild(new Intent(DashboardActivity.this, MainActivity.class));
                } catch (Throwable ignored) {
                }
            });
        }

        @JavascriptInterface
        public void downloadAppUpdate(final String apkUrl, final String shaUrl, final String apkName) {
            new Thread(() -> {
                JSONObject res = AppUpdateManager.downloadAndVerify(DashboardActivity.this, apkUrl, shaUrl, apkName, (pct, msg) -> {
                    try {
                        JSONObject o = new JSONObject();
                        o.put("stage", "downloading");
                        o.put("pct", pct);
                        o.put("msg", msg);
                        cb("appUpdate", true, o.toString());
                    } catch (Throwable ignored) {
                    }
                });
                cb("appUpdate", true, res.toString());
            }, "z0-app-update").start();
        }

        @JavascriptInterface
        public void installAppUpdate() {
            new Thread(() -> {
                JSONObject r = AppUpdateManager.install(DashboardActivity.this);
                boolean ok = r.optBoolean("ok", false);
                String msg = r.optString("msg", "");
                if (r.optBoolean("needs_permission", false)) {
                    runOnUiThread(() -> {
                        try {
                            startChild(new Intent(Settings.ACTION_MANAGE_UNKNOWN_APP_SOURCES, Uri.parse("package:" + getPackageName())));
                        } catch (Throwable t) {
                            try {
                                startChild(new Intent(Settings.ACTION_MANAGE_UNKNOWN_APP_SOURCES));
                            } catch (Throwable ignored) {
                            }
                        }
                    });
                }
                cb("appUpdateInstall", ok, msg);
            }, "z0-app-update-install").start();
        }

        @JavascriptInterface
        public boolean isFreshForRestore() {
            return BackupManager.isFresh(DashboardActivity.this);
        }

        @JavascriptInterface
        public void exportAppBackup(final String pass) {
            // Native gate (Java-side so page JS cannot skip it): passphrase length, then device
            // lock + wallet state (exportState reads the local dashboard over HTTP, so it runs
            // on a worker thread, never on the UI thread), then the system Keyguard prompt, then
            // a fresh re-check before the file picker opens.
            String p = BackupCrypto.passphraseProblem(pass);
            if (p != null) {
                cb("backup", false, p);
                return;
            }
            new Thread(() -> {
                final BackupManager.ExportState st = BackupManager.exportState(DashboardActivity.this);
                runOnUiThread(() -> {
                    String err = BackupPolicy.exportPrePromptError(WalletVault.deviceSecure(DashboardActivity.this), st.walletExists, st.known, st.mode, st.unlocked, st.freshSecsLeft);
                    if (err != null) {
                        cb("backup", false, err);
                        return;
                    }
                    pendingBackupPass = pass;
                    KeyguardManager km = (KeyguardManager) getSystemService(KEYGUARD_SERVICE);
                    Intent i = km == null ? null : km.createConfirmDeviceCredentialIntent("Export app backup", "Confirm your screen lock to export your voter key, wallet and backup");
                    if (i == null) {
                        pendingBackupPass = null;
                        cb("backup", false, "Device lock confirmation is not available on this device.");
                        return;
                    }
                    try {
                        startChildForResult(i, REQ_BACKUP_EXPORT_CRED);
                    } catch (Throwable t) {
                        pendingBackupPass = null;
                        cb("backup", false, shortErr(t));
                    }
                });
            }, "z0-backup-gate").start();
        }

        @JavascriptInterface
        public void importAppBackup(final String pass) {
            runOnUiThread(() -> {
                if (!BackupManager.isFresh(DashboardActivity.this)) {
                    cb("backupImport", false, BackupManager.RESTORE_UNAVAILABLE);
                    return;
                }
                pendingBackupPass = pass == null ? "" : pass;
                Intent i = new Intent(Intent.ACTION_OPEN_DOCUMENT);
                i.addCategory(Intent.CATEGORY_OPENABLE);
                i.setType("*/*");
                try {
                    startChildForResult(i, REQ_BACKUP_IMPORT);
                } catch (Throwable t) {
                    pendingBackupPass = null;
                    cb("backupImport", false, "File picker is not available: " + shortErr(t));
                }
            });
        }

        /** Owner confirmation that the previous device is retired: device credential -> activation. */
        @JavascriptInterface
        public void activateRestoredSigning() {
            runOnUiThread(() -> {
                // A second tap while the device-credential prompt / activation is in flight is
                // ignored (it could otherwise queue a second prompt and report a contradictory
                // failure after signing was enabled).
                if (restoreActivateInFlight) return;
                if (!BackupZip.restorePending(BackupManager.base(DashboardActivity.this))) {
                    cb("restoreActivate", false, "No restored installation is waiting for activation.");
                    return;
                }
                if (!WalletVault.deviceSecure(DashboardActivity.this)) {
                    cb("restoreActivate", false, "Set a device PIN, pattern, password or biometric in Android Settings first — activation enables signing with the restored keys.");
                    return;
                }
                KeyguardManager km = (KeyguardManager) getSystemService(KEYGUARD_SERVICE);
                Intent i = km == null ? null : km.createConfirmDeviceCredentialIntent("Enable signing after restore", "Confirm your screen lock to confirm the previous device is retired and enable signing on this device");
                if (i == null) {
                    cb("restoreActivate", false, "Device lock confirmation is not available on this device.");
                    return;
                }
                restoreActivateInFlight = true;
                try {
                    startChildForResult(i, REQ_RESTORE_ACTIVATE);
                } catch (Throwable t) {
                    restoreActivateInFlight = false;
                    cb("restoreActivate", false, shortErr(t));
                }
            });
        }

        /** Copy a one-time sensitive output with EXTRA_IS_SENSITIVE and a 45 s auto-clear. */
        @JavascriptInterface
        public void copySensitive(final String text, final String label) {
            runOnUiThread(() -> {
                try {
                    String t = text == null ? "" : text;
                    ClipboardManager cm = (ClipboardManager) getSystemService(CLIPBOARD_SERVICE);
                    if (cm == null) {
                        cb("clip", false, "Clipboard is not available on this device.");
                        return;
                    }
                    String lbl = label == null || label.isEmpty() ? "Z0 sensitive output" : label;
                    ClipData clip = ClipData.newPlainText(lbl, t);
                    if (Build.VERSION.SDK_INT >= 33) {
                        PersistableBundle ex = new PersistableBundle();
                        ex.putBoolean(ClipDescription.EXTRA_IS_SENSITIVE, true);
                        clip.getDescription().setExtras(ex);
                    }
                    cm.setPrimaryClip(clip);
                    sensitiveClipText = t;
                    clipHandler.removeCallbacksAndMessages(null);
                    clipHandler.postDelayed(() -> clearSensitiveClip(false), CLIP_CLEAR_MS);
                    cb("clip", true, "Copied — the clipboard will be cleared in 45 seconds (and when you leave the app).");
                } catch (Throwable t) {
                    cb("clip", false, shortErr(t));
                }
            });
        }

        /**
         * F038: the page reports whether a one-time secret overlay (recovery phrase, backup +
         * recovery key, view key, voter setup, pairing code) is on screen. FLAG_SECURE is set
         * while it is, and released when the overlay closes or the page reloads.
         */
        @JavascriptInterface
        public void setSensitiveScreen(final boolean on) {
            runOnUiThread(() -> {
                sensitiveScreen = on;
                applySecureFlag();
            });
        }
    }

    /** Launch the SAF "create document" picker for an export already cleared by the gate. */
    private void launchBackupCreateDocument() {
        String stamp = new SimpleDateFormat("yyyyMMdd-HHmm", Locale.US).format(new Date());
        Intent i = new Intent(Intent.ACTION_CREATE_DOCUMENT);
        i.addCategory(Intent.CATEGORY_OPENABLE);
        i.setType("application/octet-stream");
        i.putExtra(Intent.EXTRA_TITLE, "gabara-z0-node-backup-" + stamp + ".z0backup");
        try {
            startChildForResult(i, REQ_BACKUP_EXPORT);
        } catch (Throwable t) {
            pendingBackupPass = null;
            cb("backup", false, "File picker is not available: " + shortErr(t));
        }
    }

    private void requestUnseal() {
        File f = WalletVault.file(this);
        if (!WalletVault.has(f)) {
            cb("unseal", false, "no saved passphrase");
            return;
        }
        if (!WalletVault.deviceSecure(this)) {
            cb("unseal", false, "set a screen lock (PIN, pattern, password or biometric) on the device first");
            return;
        }
        try {
            KeyguardManager km = (KeyguardManager) getSystemService(KEYGUARD_SERVICE);
            Intent i = km.createConfirmDeviceCredentialIntent("Unlock Z0 wallet", "Confirm your screen lock to unlock the wallet");
            if (i == null) {
                cb("unseal", false, "device lock confirmation is not available");
                return;
            }
            pendingUnseal = true;
            startChildForResult(i, REQ_CRED);
        } catch (Throwable t) {
            pendingUnseal = false;
            cb("unseal", false, shortErr(t));
        }
    }

    @Override
    public void onRequestPermissionsResult(int requestCode, String[] permissions, int[] grantResults) {
        super.onRequestPermissionsResult(requestCode, permissions, grantResults);
        if (requestCode == REQ_NOTIF) {
            selfNav = false;
            boolean granted = grantResults != null && grantResults.length > 0 && grantResults[0] == PackageManager.PERMISSION_GRANTED;
            cb("perm", granted, granted ? "Notifications allowed" : "Notifications were not allowed — enable them in Android Settings → Apps → Gabara Z0 Node → Notifications.");
        }
    }

    @Override
    protected void onActivityResult(int requestCode, int resultCode, Intent data) {
        super.onActivityResult(requestCode, resultCode, data);
        // R1: a Keyguard device-credential confirmation that returned RESULT_OK just now counts
        // as the authentication for this return (onResume() then skips the prompt re-lock).
        // REQ_SCAN is the app's own QrScanActivity; REQ_BACKUP_EXPORT/IMPORT are SAF pickers.
        if (resultCode == RESULT_OK && (requestCode == REQ_UNLOCK || requestCode == REQ_CRED || requestCode == REQ_RECOVER
                || requestCode == REQ_TOKEN || requestCode == REQ_BACKUP_EXPORT_CRED || requestCode == REQ_RESTORE_ACTIVATE
                || requestCode == REQ_SEAL)) {
            promptAuthOk = true;
        }
        if (requestCode == REQ_SCAN) {
            pendingScanField = null;
            if (resultCode == RESULT_OK && data != null) {
                String text = data.getStringExtra(QrScanActivity.EXTRA_TEXT);
                cb("scan", text != null && !text.isEmpty(), text == null ? "empty QR code" : text);
            } else {
                cb("scan", false, "scan cancelled");
            }
        } else if (requestCode == REQ_CRED) {
            if (!pendingUnseal) return;
            pendingUnseal = false;
            if (resultCode != RESULT_OK) {
                cb("unseal", false, "device lock was not confirmed");
                return;
            }
            // F067/F096: the saved passphrase is unsealed only immediately after a verified
            // device-credential result. WalletVault.armUnseal() is single-use (consumed before
            // decryption) and is disarmed on every exit path; cancel/back never arms it.
            WalletVault.armUnseal();
            new Thread(() -> {
                try {
                    String pass = WalletVault.unseal(WalletVault.file(DashboardActivity.this));
                    cb("unseal", true, pass);
                } catch (Throwable t) {
                    cb("unseal", false, "could not unseal the saved passphrase: " + shortErr(t));
                } finally {
                    WalletVault.disarmUnseal();
                }
            }, "z0-vault-unseal").start();
        } else if (requestCode == REQ_UNLOCK) {
            if (resultCode == RESULT_OK) {
                hideLock();
            } else if (lockMsg != null) {
                lockMsg.setText("Device lock was not confirmed — tap Unlock to try again.");
            }
        } else if (requestCode == REQ_RECOVER) {
            if (resultCode == RESULT_OK) {
                String t = readToken();
                if (t.isEmpty()) {
                    callJsRecoverFailed("The dashboard token file is missing — open the node screen to check the service.");
                } else {
                    setCookieToken(t);
                    lastToken = t;
                    if (web != null) {
                        web.setVisibility(View.VISIBLE);
                        web.loadUrl(ORIGIN + "/");
                    }
                }
            } else {
                callJsRecoverFailed("Device lock was not confirmed.");
            }
        } else if (requestCode == REQ_TOKEN) {
            if (resultCode == RESULT_OK) {
                String t = readToken();
                cb("token", !t.isEmpty(), t.isEmpty() ? "The access token file is missing." : t);
            } else {
                cb("token", false, "Device lock was not confirmed");
            }
        } else if (requestCode == REQ_BACKUP_EXPORT_CRED) {
            if (resultCode != RESULT_OK) {
                pendingBackupPass = null;
                cb("backup", false, "Backup cancelled — device lock was not confirmed");
                return;
            }
            // Re-check the gate: the fresh passphrase window may have expired while the
            // Keyguard prompt was open. exportState reads the local dashboard over HTTP, so it
            // runs on a worker thread and the gate result is applied on the UI thread.
            new Thread(() -> {
                final BackupManager.ExportState st = BackupManager.exportState(DashboardActivity.this);
                runOnUiThread(() -> {
                    String err = BackupPolicy.exportGateError(WalletVault.deviceSecure(DashboardActivity.this), true, st.walletExists, st.known, st.mode, st.unlocked, st.freshSecsLeft);
                    if (err != null) {
                        pendingBackupPass = null;
                        cb("backup", false, err);
                        return;
                    }
                    launchBackupCreateDocument();
                });
            }, "z0-backup-gate").start();
        } else if (requestCode == REQ_RESTORE_ACTIVATE) {
            if (resultCode != RESULT_OK) {
                restoreActivateInFlight = false;
                cb("restoreActivate", false, "Device lock was not confirmed — signing stays locked");
                return;
            }
            new Thread(() -> {
                try {
                    String msg = BackupZip.activateRestore(BackupManager.base(DashboardActivity.this), System.currentTimeMillis() / 1000L);
                    NodeService.writeCtl("restart");
                    cb("restoreActivate", true, msg);
                } catch (Throwable t) {
                    cb("restoreActivate", false, shortErr(t));
                } finally {
                    runOnUiThread(() -> {
                        restoreActivateInFlight = false;
                    });
                }
            }, "z0-restore-activate").start();
        } else if (requestCode == REQ_SEAL) {
            // R2: the device credential was confirmed just now; seal with the auth-bound v2 key.
            final String p = pendingSealPass;
            pendingSealPass = null;
            if (resultCode != RESULT_OK) {
                cb("seal", false, "Device lock was not confirmed — the passphrase was not saved.");
                return;
            }
            if (p == null) {
                // R2 follow-up: the activity was recreated while the Keyguard prompt was open
                // (pendingSealPass is not persisted): report the interruption instead of
                // returning silently.
                cb("seal", false, "the save was interrupted — unlock the wallet and choose Remember passphrase again");
                return;
            }
            new Thread(() -> {
                try {
                    WalletVault.seal(WalletVault.file(DashboardActivity.this), p);
                    cb("seal", true, "");
                } catch (Throwable t) {
                    cb("seal", false, shortErr(t));
                }
            }, "z0-vault-seal").start();
        } else if (requestCode == REQ_BACKUP_EXPORT) {
            final String pass = pendingBackupPass;
            pendingBackupPass = null;
            if (resultCode == RESULT_OK && data != null && data.getData() != null && pass != null) {
                final Uri uri = data.getData();
                new Thread(() -> {
                    try {
                        String msg = BackupManager.exportTo(DashboardActivity.this, uri, pass);
                        cb("backup", true, msg);
                    } catch (Throwable t) {
                        cb("backup", false, shortErr(t));
                    }
                }, "z0-backup-export").start();
            } else {
                cb("backup", false, "Backup cancelled");
            }
        } else if (requestCode == REQ_BACKUP_IMPORT) {
            final String pass = pendingBackupPass;
            pendingBackupPass = null;
            if (resultCode == RESULT_OK && data != null && data.getData() != null && pass != null) {
                final Uri uri = data.getData();
                new Thread(() -> {
                    try {
                        String msg = BackupManager.importFrom(DashboardActivity.this, uri, pass);
                        // The tokens are not restored: the fresh installation keeps its own
                        // dashboard token. Make sure the node service runs (it may have been
                        // stopped by the user), wait for the dashboard, then reload the page
                        // with the local token.
                        try {
                            Intent svc = new Intent(DashboardActivity.this, NodeService.class);
                            svc.setAction(NodeService.ACTION_START);
                            startForegroundService(svc);
                        } catch (Throwable ignored) {
                        }
                        waitForDashboard(30000);
                        Thread.sleep(250);
                        String t = readToken();
                        if (!t.isEmpty()) {
                            setCookieToken(t);
                            lastToken = t;
                        }
                        runOnUiThread(() -> {
                            if (web != null) web.loadUrl(ORIGIN + "/");
                        });
                        cb("backupImport", true, msg);
                    } catch (Throwable t) {
                        cb("backupImport", false, shortErr(t));
                    }
                }, "z0-backup-import").start();
            } else {
                cb("backupImport", false, "Restore cancelled");
            }
        }
    }

    private void callJsRecoverFailed(final String msg) {
        final WebView w = web;
        if (w == null) return;
        runOnUiThread(() -> {
            try {
                w.evaluateJavascript("window.z0RecoverFailed&&window.z0RecoverFailed(" + JSONObject.quote(msg == null ? "" : msg) + ")", null);
            } catch (Throwable ignored) {
            }
        });
    }

    /** Wait until the loopback dashboard accepts a TCP connection (up to timeoutMs). */
    private static boolean waitForDashboard(long timeoutMs) {
        long end = System.currentTimeMillis() + timeoutMs;
        while (System.currentTimeMillis() < end) {
            try (java.net.Socket s = new java.net.Socket()) {
                s.connect(new java.net.InetSocketAddress("127.0.0.1", 8080), 400);
                return true;
            } catch (Throwable ignored) {
            }
            try {
                Thread.sleep(200);
            } catch (InterruptedException e) {
                return false;
            }
        }
        return false;
    }

    /** Call a JS callback (window.z0NativeCb) on the UI thread; data is JSON-quoted. */
    private void cb(String op, boolean ok, String data) {
        final WebView w = web;
        if (w == null) return;
        final String js = "window.z0NativeCb&&window.z0NativeCb(" + JSONObject.quote(op) + "," + (ok ? "true" : "false") + ","
                + JSONObject.quote(data == null ? "" : data) + ")";
        runOnUiThread(() -> {
            try {
                w.evaluateJavascript(js, null);
            } catch (Throwable ignored) {
            }
        });
    }

    private static String sanitizeField(String field) {
        if (field == null) return "";
        StringBuilder sb = new StringBuilder();
        for (int i = 0; i < field.length() && sb.length() < 40; i++) {
            char c = field.charAt(i);
            if ((c >= 'a' && c <= 'z') || (c >= 'A' && c <= 'Z') || (c >= '0' && c <= '9') || c == '.' || c == '_' || c == '-') sb.append(c);
        }
        return sb.toString();
    }

    private static String shortErr(Throwable t) {
        if (t == null) return "unknown error";
        String m = t.getMessage();
        String s = t.getClass().getSimpleName() + (m == null || m.isEmpty() ? "" : ": " + m);
        return s.length() > 300 ? s.substring(0, 300) + "…" : s;
    }

    /** Small bounded text read helper (same style as readToken); "" on any failure. */
    private static String readSmallFile(File f) {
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
            return "";
        }
    }

    @Override
    public void onBackPressed() {
        if (locked) {
            moveTaskToBack(true);
            return;
        }
        if (web != null && web.canGoBack()) web.goBack();
        else super.onBackPressed();
    }

    @Override
    protected void onDestroy() {
        destroyed = true;
        // F067/F096: never leave a stale unseal authorization behind.
        WalletVault.disarmUnseal();
        // R2: never keep a pending passphrase for a seal prompt that will not return.
        pendingSealPass = null;
        ui.removeCallbacksAndMessages(null);
        clearSensitiveClip(false);
        try {
            if (clipHandler != null) clipHandler.removeCallbacksAndMessages(null);
        } catch (Throwable ignored) {
        }
        sensitiveClipText = null;
        try {
            unregisterReceiver(screenRx);
        } catch (Throwable ignored) {
        }
        if (web != null) {
            try {
                web.stopLoading();
                web.destroy();
            } catch (Throwable ignored) {
            }
            web = null;
        }
        super.onDestroy();
    }
}
