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
import java.io.InputStream;
import java.io.OutputStream;
import java.net.HttpURLConnection;
import java.net.URL;
import java.nio.charset.StandardCharsets;
import java.security.SecureRandom;
import java.text.SimpleDateFormat;
import java.util.Arrays;
import java.util.Date;
import java.util.Locale;
import java.util.Map;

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
    /** v3.2.0: device-credential confirmation for the guided vote-journal recovery. */
    private static final int REQ_RECOVERY_CRED = 112;
    /** Intent extra: the native Node screen asks this activity to reload its WebView page. */
    public static final String EXTRA_RELOAD = "z0_reload";
    /**
     * v3.2.0 Phase 2 intent extra: a wallet-alert notification tap (WalletAlerts.post's
     * PendingIntent) asks the dashboard to open Settings -> Alerts. Applied only while unlocked
     * (the app lock overlay still applies first; never a lock bypass).
     */
    public static final String EXTRA_OPEN_ALERTS = "z0_open_alerts";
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
    // v3.2.0 guided vote-journal recovery: single-flight guard (pre-check -> Keyguard -> POST),
    // the kind and reviewed digest awaiting the REQ_RECOVERY_CRED result, and the lock that
    // makes the check-and-set of recoveryInFlight atomic across the bridge/UI/worker threads.
    // recoveryDone/recoveryResultJson hand the final result JSON back to the recoverVoteJournal
    // bridge call (which runs on the WebView's JavaBridge thread and returns it to the page),
    // so the page both receives it synchronously and through z0NativeCb("voteJournalRecover").
    private final Object recoveryLock = new Object();
    private volatile boolean recoveryInFlight = false;
    private String pendingRecoveryKind = null;
    private String pendingRecoveryDigest = null;
    private java.util.concurrent.CountDownLatch recoveryDone = null;
    private String recoveryResultJson = null;
    /** Upper bound for recoverVoteJournal() waiting on the Keyguard result + the recovery worker. */
    private static final long RECOVERY_WAIT_SECS = 240L;
    // v3.2.0 Phase 1 live balances: single-flight guard for watchEnrol() (the watch-wallet
    // passphrase itself is generated inside the call, sent only in the loopback POST body,
    // sealed in ViewVault and zeroized; it is never logged, returned or sent to the page).
    private final Object watchEnrollLock = new Object();
    private volatile boolean watchEnrollInFlight = false;
    private String pendingScanField = null;
    private String pendingBackupPass = null;
    private String pendingSealPass = null;
    private int loadRetries = 0;
    // WP2 C2 (F027/F032): native migration / unreachable panels (instead of the WebView error
    // page) and the open-app service restart.
    private boolean webLoadFailed = false, migPolling = false, migPanelShown = false, unreachableShown = false;
    // WP2 C2 review (G8): a reload owed to the dashboard once it is unlocked and foreground again
    // (the migration finished or the page failed while the activity was locked/backgrounded).
    private boolean pendingReload = false;
    // v3.2.0 Phase 2: a wallet-alert notification tap asked for Settings -> Alerts. Kept until
    // the WebView page is loaded AND the dashboard is unlocked, then applied once (openTab JS or
    // the #/settings/alerts hash route). Never applied while locked.
    private boolean pendingAlertsRoute = false;
    // WP2 C2 fix round 2: the last loopback page URL seen (with its #/<tab>/<sub> route), so
    // retries and reloadWebNow keep the route instead of dropping to the origin when a reload
    // fails (dashboard still starting after "Stop all services").
    private String lastLoopbackUrl = "";
    private LinearLayout migPanel, unreachablePanel;
    private TextView migTitle, migBody, unrTitle, unrBody;
    private Button migRetry;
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

        // v3.2.0 Phase 2: a cold start from a wallet-alert notification carries EXTRA_OPEN_ALERTS.
        // The route is remembered and applied only after the page is loaded and unlocked.
        try {
            if (getIntent() != null && getIntent().getBooleanExtra(EXTRA_OPEN_ALERTS, false)) {
                getIntent().removeExtra(EXTRA_OPEN_ALERTS);
                pendingAlertsRoute = true;
            }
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

    /** Lazily add the "Open node screen" button to the token-wait start screen (never a dead end). */
    private void ensureNodeScreenButton() {
        // WP2 C2 fix round 2: never while the migration panel is shown (it has its own button;
        // two buttons overlapped, or the hidden button stayed click-through under the panel).
        if (migPanelShown) return;
        if (content.findViewWithTag("nodeScreenBtn") != null) return;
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

    /** WP2 C2 fix round 2: drop the start-screen button while the migration panel is shown. */
    private void removeNodeScreenButton() {
        View b = content.findViewWithTag("nodeScreenBtn");
        if (b != null) content.removeView(b);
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
            ensureNodeScreenButton();
        } else {
            // WP2 C2 review (G8): a pending/blocked migration defers without a dashboard token
            // (the dashboard is not started until the migration finishes). Show the native
            // migration panel here instead of a dead-end "waiting for the dashboard access
            // token" screen; pollToken keeps polling so the WebView opens once the token exists.
            JSONObject mig = migrationStateFromFile();
            startText.setText("Starting Gabara Z0 Node…\n\nWaiting for the node service to create the dashboard access token.");
            if (mig != null) {
                // WP2 C2 fix round 2: showMigrationPanel removes the start-screen button (it
                // overlapped the panel; the panel has its own Open node screen button).
                showMigrationPanel(mig);
                startMigrationPoll();
            } else {
                if (migPanelShown) hideMigrationPanel();
                ensureNodeScreenButton();
            }
        }
        ui.postDelayed(this::pollToken, 500);
    }

    private void initWeb(String token) {
        content.removeAllViews();
        // the old start-screen views (start text, node screen button, migration panel) were
        // removed from content: rebuild them into the WebView layout if they are needed again.
        ui.removeCallbacks(migrationPoll);
        migPolling = false;
        migPanel = null;
        migPanelShown = false;
        unreachablePanel = null;
        unreachableShown = false;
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
                String url = String.valueOf(req.getUrl());
                if (!isLoopback(url)) return true;
                // WP3 F010: in the Android app /logout must never strand the WebView on the token
                // sign-in page: keep the device session and reload the dashboard instead.
                if (isLogoutUrl(url)) {
                    inAppLogoutBlocked();
                    return true;
                }
                return false;
            }

            @Override
            @SuppressWarnings("deprecation")
            public boolean shouldOverrideUrlLoading(WebView view, String url) {
                if (!isLoopback(url)) return true;
                if (isLogoutUrl(url)) {
                    inAppLogoutBlocked();
                    return true;
                }
                return false;
            }

            @Override
            public void onPageStarted(WebView view, String url, android.graphics.Bitmap favicon) {
                // WP2 C2 review (G8): a new main-frame load starts clean; only onReceivedError of
                // this load sets webLoadFailed again.
                webLoadFailed = false;
                rememberLoopbackUrl(url); // WP2 C2 fix round 2: keep the route
            }

            @Override
            public void onPageFinished(WebView view, String url) {
                // WP2 C2 review (G8/F052): Chromium may call onPageFinished for its own error page
                // after a failed main-frame load. Only a successful load clears the retry counter
                // and hides the native panels; the retry budget and panels stay otherwise.
                if (!webLoadFailed) {
                    loadRetries = 0;
                    unreachableShown = false;
                    hideMigrationPanel();
                    hideUnreachablePanel();
                }
                // A reloaded page has no sensitive overlay on screen: drop the sensitive state.
                sensitiveScreen = false;
                applySecureFlag();
                // v3.2.0 Phase 2: a successful loopback load applies a pending wallet-alert
                // notification route (Settings -> Alerts); skipped on Chromium's error page
                // (the retry's onPageFinished applies it once the dashboard really loaded).
                if (!webLoadFailed && isLoopback(url)) applyPendingAlertsRoute();
            }

            // On a cold start the app can ask for the page a moment before the dashboard
            // process has bound 127.0.0.1:8080. Retry the loopback page briefly instead of
            // leaving the WebView's error page on screen. WP2 C2 (F032): while the v3 migration
            // is pending/blocked the native migration panel is shown and polled (never the
            // browser error page); after 12 failed retries the native "Dashboard not reachable
            // yet" panel offers Retry and Open node screen.
            @Override
            public void onReceivedError(WebView view, WebResourceRequest req, android.webkit.WebResourceError err) {
                if (req == null || !req.isForMainFrame()) return;
                if (!isLoopback(String.valueOf(req.getUrl()))) return;
                webLoadFailed = true;
                JSONObject mig = migrationStateFromFile();
                if (mig != null) {
                    showMigrationPanel(mig);
                    startMigrationPoll();
                    return;
                }
                if (loadRetries >= 12) {
                    showUnreachablePanel();
                    return;
                }
                loadRetries++;
                ui.postDelayed(() -> {
                    // WP2 C2 fix round 2: retry the page that failed (route kept), not ORIGIN+"/".
                    if (!destroyed && !locked && web != null) reloadKeepingRoute();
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
        // WP2 C2 review (G8): after unlocking, hide a stale migration/unreachable panel and
        // reload the dashboard if the migration finished (or the page failed) while locked.
        recheckMigrationOnResume();
        // v3.2.0 Phase 2: refresh the permission / wallet-alert banner once the dashboard is
        // visible again (the notification permission may have changed while locked).
        if (web != null) {
            try {
                web.evaluateJavascript("window.z0PermRefresh&&window.z0PermRefresh()", null);
            } catch (Throwable ignored) {
            }
        }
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
        // WP2 C2 (F027): a launcher tap on the already-running task restarts a stopped/dead
        // service (idempotent) before any reload.
        maybeStartServiceOnOpen();
        // v3.2.0 Phase 2: a wallet-alert notification tap opens Settings -> Alerts. While locked
        // the flag is kept and applied on unlock (hideLock -> recheckMigrationOnResume) or after
        // the next page load (onPageFinished); the app lock is never bypassed.
        if (intent != null && intent.getBooleanExtra(EXTRA_OPEN_ALERTS, false)) {
            intent.removeExtra(EXTRA_OPEN_ALERTS);
            pendingAlertsRoute = true;
            applyPendingAlertsRoute();
        }
        if (intent != null && intent.getBooleanExtra(EXTRA_RELOAD, false) && web != null && !locked) {
            // WP2 C2 review (G8): "Reload control panel" is a browser-style refresh: reload the
            // current page so its #/<tab>/<sub> route is kept (fall back to the origin only
            // when nothing loopback is loaded). WP2 C2 fix round 2: the route is remembered so
            // the retries after a failed reload (dashboard still starting) keep it too.
            hideMigrationPanel();
            hideUnreachablePanel();
            pendingReload = false;
            webLoadFailed = false;
            loadRetries = 0;
            reloadKeepingRoute();
        }
    }

    /**
     * WP2 C2 (F027): opening the app restarts a service the owner stopped ("Stop all services")
     * or one whose keeper heartbeat is not fresh (idempotent), and retries the dashboard page
     * once the service has had time to bring the dashboard process back. Uses read-only
     * app-private files; no new permission.
     */
    private void maybeStartServiceOnOpen() {
        File run = new File(getFilesDir(), "z0/run");
        boolean userStopped = new File(run, "user-stopped").exists();
        KeeperHeartbeat.State ks = KeeperHeartbeat.parse(readSmallFile(new File(run, "keeper.heartbeat")), System.currentTimeMillis() / 1000);
        if (!KeeperHeartbeat.shouldStartOnOpen(userStopped, ks.alive == Boolean.TRUE)) return;
        try {
            Intent svc = new Intent(this, NodeService.class);
            svc.setAction(NodeService.ACTION_START);
            startForegroundService(svc);
        } catch (Throwable ignored) {
        }
        // WP2 C2 review (G8, draft F027): retry the page only when it was down/errored or the
        // migration panel was showing. A healthy dashboard is never reloaded just because a
        // slow RPC tick let the heartbeat age past 10 s.
        if (web != null && (userStopped || webLoadFailed || migPanelShown || unreachableShown)) {
            ui.postDelayed(this::reloadWebNow, 1500); // the dashboard was down / migration panel: try again once the service is up
        }
    }

    /** WP2 C2 (F027/F032): reload the loopback dashboard now, hiding the native panels first. */
    private void reloadWebNow() {
        if (destroyed || web == null) return;
        // WP2 C2 review (G8): while locked, drop the stale panels and keep the reload pending for
        // the next unlocked resume (the dashboard must not stay covered by an old panel).
        if (locked) {
            hideMigrationPanel();
            hideUnreachablePanel();
            pendingReload = true;
            return;
        }
        hideMigrationPanel();
        hideUnreachablePanel();
        unreachableShown = false;
        webLoadFailed = false;
        loadRetries = 0;
        pendingReload = false;
        reloadKeepingRoute();
    }

    /**
     * WP2 C2 fix round 2: load the dashboard again keeping its #/<tab>/<sub> route. Reloads the
     * page the WebView shows (or the last loopback URL seen, e.g. the route carried by
     * EXTRA_RELOAD before a failed load); ORIGIN + "/" only when nothing loopback was loaded.
     */
    private void reloadKeepingRoute() {
        if (destroyed || locked || web == null) return;
        try {
            String cur = web.getUrl();
            if (cur != null && isLoopback(cur)) {
                if (cur.indexOf('#') < 0 && lastLoopbackUrl.indexOf('#') >= 0
                        && lastLoopbackUrl.startsWith(cur + "#")) {
                    // the callback/getUrl URL lost the fragment: reload the remembered route
                    web.loadUrl(lastLoopbackUrl);
                    return;
                }
                rememberLoopbackUrl(cur);
                web.reload();
                return;
            }
            String last = lastLoopbackUrl;
            if (last != null && isLoopback(last)) {
                web.loadUrl(last);
                return;
            }
            web.loadUrl(ORIGIN + "/");
        } catch (Throwable ignored) {
        }
    }

    /** WP2 C2 fix round 2: remember a loopback URL without dropping a known #/route of the same page. */
    private void rememberLoopbackUrl(String url) {
        if (!isLoopback(url)) return;
        if (url.indexOf('#') >= 0 || lastLoopbackUrl.isEmpty() || lastLoopbackUrl.indexOf('#') < 0
                || !url.equals(lastLoopbackUrl.substring(0, lastLoopbackUrl.indexOf('#')))) {
            lastLoopbackUrl = url;
        }
    }

    /**
     * WP2 C2 review (G8): re-check the migration state when the dashboard becomes visible again
     * (resume / unlock). A pending migration shows the panel and restarts the poll; a stale panel
     * or an owed reload (migration finished, or the page failed while locked) reloads the page.
     */
    private void recheckMigrationOnResume() {
        if (destroyed || locked || web == null) return;
        JSONObject st = migrationStateFromFile();
        if (st != null) {
            showMigrationPanel(st);
            startMigrationPoll();
            return;
        }
        boolean wasPanel = migPanelShown;
        if (wasPanel) hideMigrationPanel();
        if (pendingReload || wasPanel || webLoadFailed || unreachableShown) {
            reloadWebNow();
            // The reloaded page's onPageFinished applies a pending wallet-alert route; applying
            // it now would target the page that is being replaced.
            return;
        }
        // v3.2.0 Phase 2: no reload in flight — open Settings -> Alerts for a pending
        // wallet-alert notification tap.
        applyPendingAlertsRoute();
    }

    /**
     * v3.2.0 Phase 2: apply a wallet-alert notification tap's route (Settings -> Alerts) once
     * the WebView page is loaded and the dashboard is unlocked. Uses the page's own
     * openTab('settings','alerts') when present and falls back to the #/settings/alerts hash
     * route (handled by parseHash in dashboard/src/ui.js). Never runs while locked or before the
     * WebView exists: the flag stays pending and is retried from hideLock()/onPageFinished().
     */
    private void applyPendingAlertsRoute() {
        if (!pendingAlertsRoute || locked || destroyed || web == null) return;
        pendingAlertsRoute = false;
        try {
            web.evaluateJavascript("(function(){try{if(typeof openTab==='function'){openTab('settings','alerts');}else{location.hash='#/settings/alerts';}}catch(e){location.hash='#/settings/alerts';}})()", null);
        } catch (Throwable t) {
            pendingAlertsRoute = true; // retried on the next page load / unlock
        }
    }

    /**
     * WP2 C2 (F032): the migration state from the app-private run/manager.state, only when it
     * reports a pending migration written within the last 30 s (stale/stopped states -> null).
     */
    private JSONObject migrationStateFromFile() {
        try {
            String raw = readBoundedFile(new File(getFilesDir(), "z0/run/manager.state"), 1 << 20);
            if (raw.trim().isEmpty()) return null;
            JSONObject st = new JSONObject(raw);
            if (!st.optBoolean("migration_pending", false)) return null;
            long updated = st.optLong("updated", 0);
            if (updated <= 0 || System.currentTimeMillis() / 1000 - updated > 30) return null;
            return st;
        } catch (Throwable t) {
            return null;
        }
    }

    /** Bounded text read (up to max bytes) for manager.state; "" on any failure. */
    private static String readBoundedFile(File f, int max) {
        try (FileInputStream in = new FileInputStream(f)) {
            ByteArrayOutputStream bo = new ByteArrayOutputStream();
            byte[] buf = new byte[4096];
            int r;
            while ((r = in.read(buf)) > 0) {
                bo.write(buf, 0, r);
                if (bo.size() > max) return "";
            }
            return new String(bo.toByteArray(), "UTF-8");
        } catch (Throwable t) {
            return "";
        }
    }

    /** WP2 C2 (F032): lazily build the native migration panel (added to content, under lockOverlay). */
    private void ensureMigPanel() {
        if (migPanel != null) return;
        float d = getResources().getDisplayMetrics().density;
        LinearLayout p = new LinearLayout(this);
        p.setOrientation(LinearLayout.VERTICAL);
        p.setBackgroundColor(BG);
        int pad = (int) (24 * d);
        p.setPadding(pad, pad, pad, pad);
        migTitle = new TextView(this);
        migTitle.setTextColor(FG);
        migTitle.setTextSize(TypedValue.COMPLEX_UNIT_SP, 22);
        migTitle.setTypeface(android.graphics.Typeface.DEFAULT_BOLD);
        p.addView(migTitle);
        migBody = new TextView(this);
        migBody.setTextColor(FG2);
        migBody.setTextSize(TypedValue.COMPLEX_UNIT_SP, 14);
        LinearLayout.LayoutParams blp = new LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT);
        blp.topMargin = (int) (10 * d);
        p.addView(migBody, blp);
        LinearLayout row = new LinearLayout(this);
        row.setOrientation(LinearLayout.HORIZONTAL);
        LinearLayout.LayoutParams rlp = new LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT);
        rlp.topMargin = (int) (16 * d);
        migRetry = new Button(this);
        migRetry.setText("Retry");
        migRetry.setAllCaps(false);
        migRetry.setOnClickListener(v -> retryMigration());
        row.addView(migRetry);
        Button openNode = new Button(this);
        openNode.setText("Open node screen");
        openNode.setAllCaps(false);
        openNode.setOnClickListener(v -> openNodeScreenFromPanel());
        row.addView(openNode);
        p.addView(row, rlp);
        p.setVisibility(View.GONE);
        content.addView(p, new FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT));
        migPanel = p;
    }

    private void openNodeScreenFromPanel() {
        try {
            startChild(new Intent(DashboardActivity.this, MainActivity.class));
        } catch (Throwable ignored) {
        }
    }

    /**
     * WP2 C2 fix round 2: the migration panel's Retry. With a WebView it reloads the dashboard
     * (route kept). On the token-wait start screen (web == null) reloadWebNow was a no-op: it
     * now refreshes the migration state at once and opens the dashboard as soon as a token
     * exists.
     */
    private void retryMigration() {
        if (destroyed) return;
        if (web == null) {
            String token = readToken();
            if (!token.isEmpty()) {
                initWeb(token);
                return;
            }
            JSONObject mig = migrationStateFromFile();
            if (mig != null) {
                showMigrationPanel(mig);
                startMigrationPoll();
            } else {
                hideMigrationPanel();
                ensureNodeScreenButton();
            }
            return;
        }
        reloadWebNow();
    }

    /** WP2 C2 (F032): show the migration (pending or blocked) state natively instead of an error page. */
    private void showMigrationPanel(JSONObject st) {
        if (destroyed) return;
        boolean blocked = st.optBoolean("migration_blocked", false);
        String reason = st.optString("migration_reason", "");
        String note = st.optString("migration_note", "");
        ensureMigPanel();
        migTitle.setText(blocked ? "Update blocked" : "Updating app files…");
        migBody.setText((blocked ? "The update did not run and nothing was changed.\n" : "The node is waiting before it can update its bundled files.\n")
                + (!reason.isEmpty() ? reason : !note.isEmpty() ? note : "The service is applying its bundled files.") + "\n\n"
                + (blocked ? "The node stays stopped until this is resolved. Open the Node screen for details (docs/MIGRATION_V3.md)." : "The node starts automatically when this finishes."));
        removeNodeScreenButton(); // WP2 C2 fix round 2: the panel brings its own Open node screen button
        migPanel.setVisibility(View.VISIBLE);
        migPanelShown = true;
    }

    private void hideMigrationPanel() {
        if (migPanel != null) migPanel.setVisibility(View.GONE);
        migPanelShown = false;
    }

    /** WP2 C2 (F032): while the migration is pending, refresh the panel every 1.5 s, then reload. */
    private final Runnable migrationPoll = new Runnable() {
        @Override
        public void run() {
            if (destroyed) {
                migPolling = false;
                return;
            }
            JSONObject st = migrationStateFromFile();
            if (st != null) {
                showMigrationPanel(st);
                ui.postDelayed(this, 1500);
                return;
            }
            migPolling = false;
            // WP2 C2 review (G8): the migration finished. Drop the panel even while the
            // activity is locked/backgrounded (the lock overlay is drawn above the content);
            // reloadWebNow() reloads when unlocked or marks the reload pending for the next
            // unlocked resume. (When no WebView exists yet - pollToken's migration screen -
            // pollToken keeps polling the token and hides the panel itself.)
            hideMigrationPanel();
            hideUnreachablePanel();
            if (web != null) {
                pendingReload = true;
                reloadWebNow(); // migration finished: the dashboard should answer now
            }
        }
    };

    private void startMigrationPoll() {
        if (!migPolling) {
            migPolling = true;
            ui.postDelayed(migrationPoll, 1500);
        }
    }

    /** WP2 C2 (F032): lazily build the native "Dashboard not reachable yet" panel. */
    private void ensureUnreachablePanel() {
        if (unreachablePanel != null) return;
        float d = getResources().getDisplayMetrics().density;
        LinearLayout p = new LinearLayout(this);
        p.setOrientation(LinearLayout.VERTICAL);
        p.setBackgroundColor(BG);
        int pad = (int) (24 * d);
        p.setPadding(pad, pad, pad, pad);
        unrTitle = new TextView(this);
        unrTitle.setText("Dashboard not reachable yet");
        unrTitle.setTextColor(FG);
        unrTitle.setTextSize(TypedValue.COMPLEX_UNIT_SP, 22);
        unrTitle.setTypeface(android.graphics.Typeface.DEFAULT_BOLD);
        p.addView(unrTitle);
        unrBody = new TextView(this);
        unrBody.setTextColor(FG2);
        unrBody.setTextSize(TypedValue.COMPLEX_UNIT_SP, 14);
        unrBody.setText("The local dashboard (127.0.0.1:8080) has not answered. The node service may still be starting, or it was stopped. Retry, or open the Node screen for the service state and the Start node service button.");
        LinearLayout.LayoutParams blp = new LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT);
        blp.topMargin = (int) (10 * d);
        p.addView(unrBody, blp);
        LinearLayout row = new LinearLayout(this);
        row.setOrientation(LinearLayout.HORIZONTAL);
        LinearLayout.LayoutParams rlp = new LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT);
        rlp.topMargin = (int) (16 * d);
        Button retry = new Button(this);
        retry.setText("Retry");
        retry.setAllCaps(false);
        retry.setOnClickListener(v -> reloadWebNow());
        row.addView(retry);
        Button openNode = new Button(this);
        openNode.setText("Open node screen");
        openNode.setAllCaps(false);
        openNode.setOnClickListener(v -> openNodeScreenFromPanel());
        row.addView(openNode);
        p.addView(row, rlp);
        p.setVisibility(View.GONE);
        content.addView(p, new FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT));
        unreachablePanel = p;
    }

    private void showUnreachablePanel() {
        if (destroyed) return;
        ensureUnreachablePanel();
        unreachablePanel.setVisibility(View.VISIBLE);
        unreachableShown = true;
    }

    private void hideUnreachablePanel() {
        if (unreachablePanel != null) unreachablePanel.setVisibility(View.GONE);
        unreachableShown = false;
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
        // WP2 C2 (F027/F032): opening the app restarts a user-stopped or dead service and
        // retries the dashboard page once it is back (before the web == null early return).
        maybeStartServiceOnOpen();
        // v3.2.0 Phase 2: wake the wallet-alert poller so a permission change made in Android
        // settings (or a pending delivery) is reported / posted right away.
        try {
            NodeService.alertsWake();
        } catch (Throwable ignored) {
        }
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
            // WP2 C2 review (G8): a migration may have finished (or a panel/reload be owed)
            // while the dashboard was backgrounded.
            recheckMigrationOnResume();
        }
    }

    private void syncTokenFromFile() {
        String t = readToken();
        if (t.isEmpty()) return;
        boolean changed = !t.equals(lastToken);
        if (changed) {
            setCookieToken(t);
            lastToken = t;
        }
        // WP3 F010: the in-app WebView must never be stranded on the token sign-in page. When
        // the z0dash cookie is missing (cleared, expired, or removed by a logout response seen
        // outside the /logout interceptor) the device token is re-applied from the app-private
        // file on resume and the page is reloaded to sign in again — reopening the app after a
        // logout, with or without a device screen lock, restores the session as designed.
        String cookie = null;
        try {
            cookie = CookieManager.getInstance().getCookie(ORIGIN + "/");
        } catch (Throwable ignored) {
        }
        boolean missing = cookie == null || !cookie.contains("z0dash=");
        if (missing && !changed) setCookieToken(t);
        if (changed) {
            if (web != null) web.loadUrl(ORIGIN + "/");
        } else if (missing && web != null) {
            reloadKeepingRoute();
        }
    }

    /** WP3 F010: true when a loopback URL targets the dashboard's /logout route. */
    static boolean isLogoutUrl(String url) {
        if (url == null) return false;
        String p = url;
        int q = p.indexOf('?');
        if (q >= 0) p = p.substring(0, q);
        int h = p.indexOf('#');
        if (h >= 0) p = p.substring(0, h);
        return p.equals(ORIGIN + "/logout");
    }

    /**
     * WP3 F010: the in-app page asked for /logout. Signing the WebView out would only show the
     * token sign-in page (the owner stays signed in on this device by design); re-apply the
     * device token from the app-private file and reload the dashboard, keeping its route.
     */
    private void inAppLogoutBlocked() {
        String t = readToken();
        if (!t.isEmpty()) {
            setCookieToken(t);
            lastToken = t;
        }
        reloadKeepingRoute();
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

        /**
         * WP4 F100: re-validate the verified update stored on disk after a page reload or app
         * restart ({"pending":true, version_code, version_name, apk_url, sha_url, apk_name} or
         * {"pending":false}); stale files are deleted. Re-hashes the ~48 MB file, so the page
         * calls it once per load while no download is active.
         */
        @JavascriptInterface
        public String appUpdatePending() {
            return AppUpdateManager.pendingUpdate(DashboardActivity.this).toString();
        }

        /** WP4 F100: delete a verified update that no longer matches the offered release/source. */
        @JavascriptInterface
        public boolean discardAppUpdate() {
            return AppUpdateManager.discardVerified(DashboardActivity.this);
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

        /**
         * v3.2.0 guided vote-journal recovery (RECOVERY_CONTRACT.md section 4). Runs the typed
         * pre-check (VoteJournalRecovery.prePromptError) on a fresh authenticated /api/status,
         * makes sure the expected digest is still the reviewed digest, then asks for the device
         * credential (Keyguard, REQ_RECOVERY_CRED). After RESULT_OK the post-prompt re-check and
         * the authenticated POST /api/wallet/vote-journal/recover run off the UI thread (voter
         * kind: around NodeService.quiesceForVoterRecovery with resumeAfterRestore(true) in a
         * finally block). The final JSON — the endpoint's reply, or a local
         * {"ok":false,"error":<short reason>,"code":<machine code>} when refused (nothing is
         * written) — is returned to the page, and the same JSON is also reported through
         * z0NativeCb("voteJournalRecover", ok, <json>). The caller is the WebView's JavaBridge
         * thread (never the UI thread), so waiting here for the Keyguard result does not block
         * the UI; the wait is bounded by RECOVERY_WAIT_SECS.
         */
        @JavascriptInterface
        public String recoverVoteJournal(String kind, String expectDigest) {
            final String k = kind == null ? "" : kind;
            final String d = expectDigest == null ? "" : expectDigest;
            if (!VoteJournalRecovery.isSingleKind(k)) {
                return VoteJournalRecovery.errorJson("invalid_kind", "Unknown recovery kind.");
            }
            if (!VoteJournalRecovery.isDigest(d)) {
                return VoteJournalRecovery.errorJson("invalid_digest", "The reviewed journal digest is missing or malformed — refresh the status and review again.");
            }
            final java.util.concurrent.CountDownLatch latch = new java.util.concurrent.CountDownLatch(1);
            synchronized (recoveryLock) {
                if (recoveryInFlight) {
                    return VoteJournalRecovery.errorJson("recovery_running", "A vote-journal recovery is already in progress.");
                }
                recoveryInFlight = true; // set before the status read so a second tap is ignored
                recoveryDone = latch;
                recoveryResultJson = null;
            }
            final String token = readToken();
            if (token.isEmpty()) {
                finishRecoveryLaunch(VoteJournalRecovery.errorJson("dashboard_unavailable", "The local dashboard is not reachable yet — wait a moment and try again."));
                return waitRecoveryResult(latch);
            }
            VoteJournalRecovery.Snapshot snap;
            try {
                snap = VoteJournalRecovery.snapshot(dashGet("/api/status", token, 1500, 15000));
            } catch (Throwable t) {
                snap = null;
            }
            String pre = VoteJournalRecovery.prePromptError(snap, k, WalletVault.deviceSecure(DashboardActivity.this));
            if (pre != null) {
                finishRecoveryLaunch(VoteJournalRecovery.errorJson("precondition", pre));
                return waitRecoveryResult(latch);
            }
            String reviewed = VoteJournalRecovery.reviewDigest(snap, k);
            if (reviewed == null || !reviewed.equals(d)) {
                finishRecoveryLaunch(VoteJournalRecovery.errorJson("state_changed", "The voting history changed since it was reviewed — refresh the status and review again."));
                return waitRecoveryResult(latch);
            }
            pendingRecoveryKind = k;
            pendingRecoveryDigest = d;
            runOnUiThread(() -> {
                try {
                    KeyguardManager km = (KeyguardManager) getSystemService(KEYGUARD_SERVICE);
                    Intent i = km == null ? null : km.createConfirmDeviceCredentialIntent("Recover voting history", "Confirm your screen lock to recover the voting history of this device");
                    if (i == null) {
                        finishRecoveryLaunch(VoteJournalRecovery.errorJson("unavailable", "Device lock confirmation is not available on this device."));
                        return;
                    }
                    startChildForResult(i, REQ_RECOVERY_CRED);
                } catch (Throwable t) {
                    finishRecoveryLaunch(VoteJournalRecovery.errorJson("unavailable", shortErr(t)));
                }
            });
            return waitRecoveryResult(latch);
        }

        /**
         * v3.2.0 read-only prepare preflight for one journal kind: authenticated POST
         * /api/wallet/vote-journal/prepare {"kind":kind} (device-token cookie + per-process CSRF
         * token). Returns the dashboard's JSON response synchronously to the page, or
         * {"ok":false,"error":<short reason>,"code":<machine code>} when the dashboard cannot be
         * reached. Touches no journal.
         */
        @JavascriptInterface
        public String preflightVoteJournal(String kind) {
            String k = kind == null ? "" : kind;
            if (!VoteJournalRecovery.isSingleKind(k)) {
                return VoteJournalRecovery.errorJson("invalid_kind", "Unknown recovery kind.");
            }
            String token = readToken();
            if (token.isEmpty()) {
                return VoteJournalRecovery.errorJson("dashboard_unavailable", "The local dashboard is not reachable yet — wait a moment and try again.");
            }
            String resp;
            try {
                resp = dashPost("/api/wallet/vote-journal/prepare", VoteJournalRecovery.prepareRequestBody(k), token, 2000, 60000);
            } catch (Throwable t) {
                resp = null;
            }
            if (resp == null) {
                return VoteJournalRecovery.errorJson("dashboard_unavailable", "The local dashboard did not answer the prepare check — wait a moment and try again.");
            }
            return resp;
        }

        /**
         * v3.2.0 Phase 1: enrol the read-only live-balance scanner. Runs on the WebView's
         * JavaBridge thread (synchronous String return, single-flight). Generates the NEW
         * watch-only wallet's passphrase in Java (32 SecureRandom bytes, 64 lowercase hex; never
         * the signing wallet's passphrase), POSTs {"passphrase","fallback_seconds"} to
         * /api/watch/enroll (cookie + X-Z0-CSRF; the response never contains the passphrase),
         * seals {"v":1,"kind":"watch-wallet-passphrase","pass","identity","fingerprint"} into
         * run/watch.sealed with ViewVault, POSTs /api/watch/enable, then wakes the WatchMonitor.
         * The passphrase never reaches the page, a log, a callback or the return value; buffers
         * are zeroized. Any failure after sealing wipes the seal and best-effort disables
         * watching. Returns the non-secret result JSON and also reports it through
         * z0NativeCb("watchEnrol", ok, json).
         */
        @JavascriptInterface
        public String watchEnrol(String fallbackSeconds) {
            int fallback = parseWatchFallback(fallbackSeconds);
            if (fallback < 0) return watchEnrolDone(watchErrorJson("invalid_fallback", "Fallback interval must be between 30 and 600 seconds."));
            final String token = readToken();
            if (token.isEmpty()) {
                return watchEnrolDone(watchErrorJson("dashboard_unavailable", "The local dashboard is not reachable yet — wait a moment and try again."));
            }
            synchronized (watchEnrollLock) {
                if (watchEnrollInFlight) return watchEnrolDone(watchErrorJson("enroll_running", "Live-balance enrolment is already in progress."));
                watchEnrollInFlight = true; // set before the first request so a second tap is ignored
            }
            byte[] rnd = new byte[32];
            byte[] passHex = null;
            byte[] reqBody = null;
            byte[] payload = null;
            boolean sealed = false;
            boolean enrollHeld = false;
            try {
                // Hold the watch monitor for the whole enrol -> seal -> enable sequence: without
                // this its ~1 s decision loop can see the freshly created watch wallet while
                // run/watch.json is still disabled and wipe it (review fix).
                NodeService.watchBeginEnroll();
                enrollHeld = true;
                new SecureRandom().nextBytes(rnd);
                passHex = hexAscii(rnd);
                Arrays.fill(rnd, (byte) 0);
                // Request body built directly from bytes: no extra String copies of the passphrase.
                byte[] pre = "{\"passphrase\":\"".getBytes(StandardCharsets.US_ASCII);
                byte[] post = ("\",\"fallback_seconds\":" + fallback + "}").getBytes(StandardCharsets.US_ASCII);
                reqBody = new byte[pre.length + passHex.length + post.length];
                System.arraycopy(pre, 0, reqBody, 0, pre.length);
                System.arraycopy(passHex, 0, reqBody, pre.length, passHex.length);
                System.arraycopy(post, 0, reqBody, pre.length + passHex.length, post.length);
                String resp = dashPostBytes("/api/watch/enroll", reqBody, token, 2000, 180000);
                Arrays.fill(reqBody, (byte) 0);
                reqBody = null;
                if (resp == null) {
                    return watchEnrolDone(watchErrorJson("dashboard_unavailable", "The local dashboard did not answer the enrolment request. Nothing was changed."));
                }
                String rerr = watchJsonError(resp);
                if (rerr != null) {
                    if (rerr.toLowerCase(Locale.US).contains("reauth required")) {
                        return watchEnrolDone(watchErrorJson("reauth_required", "Confirm your wallet passphrase again and retry."));
                    }
                    return watchEnrolDone(watchErrorJson("enroll_failed", watchPublicReason(rerr, "Live-balance enrolment was refused.")));
                }
                Object parsed = NodeRpcJson.parse(resp);
                Map<?, ?> r = parsed instanceof Map ? (Map<?, ?>) parsed : null;
                if (r == null || !Boolean.TRUE.equals(r.get("ok"))) {
                    return watchEnrolDone(watchErrorJson("enroll_failed", "The enrolment reply was not understood."));
                }
                Object idO = r.get("identity");
                String identity = idO instanceof String ? (String) idO : "";
                Object vlO = r.get("view_level");
                String viewLevel = vlO instanceof String ? (String) vlO : "";
                Object fpO = r.get("wallet_fingerprint");
                String fp = sanitizeWatchFingerprint(fpO instanceof String ? (String) fpO : "");
                if (!WatchPolicy.validIdentity(identity) || !"full".equals(viewLevel)) {
                    watchCleanupAfterFailure(token);
                    return watchEnrolDone(watchErrorJson("enroll_failed", "Live-balance enrolment returned incomplete scanner material."));
                }
                // Seal {"v":1,"kind":"watch-wallet-passphrase","pass":"<64 hex>","identity":"…","fingerprint":"…"}.
                ByteArrayOutputStream pb = new ByteArrayOutputStream();
                pb.write("{\"v\":1,\"kind\":\"watch-wallet-passphrase\",\"pass\":\"".getBytes(StandardCharsets.US_ASCII));
                pb.write(passHex);
                pb.write(("\",\"identity\":\"" + identity + "\",\"fingerprint\":\"" + fp + "\"}").getBytes(StandardCharsets.US_ASCII));
                payload = pb.toByteArray();
                Arrays.fill(passHex, (byte) 0);
                passHex = null;
                try {
                    ViewVault.seal(DashboardActivity.this, payload);
                    sealed = true;
                } catch (Throwable t) {
                    watchCleanupAfterFailure(token);
                    return watchEnrolDone(watchErrorJson("enroll_failed", "Could not seal the watch-wallet passphrase in the device Keystore."));
                } finally {
                    Arrays.fill(payload, (byte) 0);
                    payload = null;
                }
                // Enable monitoring (fresh window must still be open; watch_enrol is idempotent).
                String en = dashPost("/api/watch/enable", "{\"fallback_seconds\":" + fallback + "}", token, 2000, 30000);
                if (en == null) {
                    watchCleanupAfterFailure(token);
                    return watchEnrolDone(watchErrorJson("dashboard_unavailable", "The local dashboard did not answer the enable request. The enrolment was rolled back."));
                }
                String eerr = watchJsonError(en);
                if (eerr != null) {
                    watchCleanupAfterFailure(token);
                    if (eerr.toLowerCase(Locale.US).contains("reauth required")) {
                        return watchEnrolDone(watchErrorJson("reauth_required", "Confirm your wallet passphrase again and retry."));
                    }
                    return watchEnrolDone(watchErrorJson("enroll_failed", watchPublicReason(eerr, "Live balances could not be enabled.")));
                }
                Object pe = NodeRpcJson.parse(en);
                if (!(pe instanceof Map) || !Boolean.TRUE.equals(((Map<?, ?>) pe).get("ok"))) {
                    watchCleanupAfterFailure(token);
                    return watchEnrolDone(watchErrorJson("enroll_failed", "The enable reply was not understood. The enrolment was rolled back."));
                }
                try {
                    NodeService.watchWake();
                } catch (Throwable ignored) {
                }
                String out = "{\"ok\":true,\"watch\":true,\"scanner_ready\":true,\"fallback_seconds\":" + fallback
                        + ",\"wallet_fingerprint\":\"" + fp + "\"}";
                return watchEnrolDone(out);
            } catch (Throwable t) {
                if (sealed) watchCleanupAfterFailure(token);
                return watchEnrolDone(watchErrorJson("enroll_failed", "Live-balance enrolment failed in the app."));
            } finally {
                Arrays.fill(rnd, (byte) 0);
                if (passHex != null) Arrays.fill(passHex, (byte) 0);
                if (reqBody != null) Arrays.fill(reqBody, (byte) 0);
                if (payload != null) Arrays.fill(payload, (byte) 0);
                if (enrollHeld) {
                    try {
                        NodeService.watchEndEnroll();
                    } catch (Throwable ignored) {
                    }
                }
                watchEnrollInFlight = false;
            }
        }

        /**
         * v3.2.0 Phase 1: revoke live balances. POSTs /api/watch/disable (always allowed by the
         * dashboard), wipes the sealed watch-wallet passphrase (ViewVault.wipe + Keystore alias),
         * tells the WatchMonitor to stop the watch-only rpc and delete its material, then wakes
         * it so the status settles. The local wipe always happens, even when the dashboard is
         * unreachable. Returns {"ok":true,"watch":false,"scanner_ready":false} on success.
         */
        @JavascriptInterface
        public String watchRevoke() {
            synchronized (watchEnrollLock) {
                if (watchEnrollInFlight) return watchErrorJson("busy", "A live-balance enrolment is in progress — try again in a moment.");
            }
            String token = readToken();
            boolean dashOk = false;
            String dashErr = null;
            if (token.isEmpty()) {
                dashErr = "The local dashboard is not reachable yet.";
            } else {
                String resp = dashPost("/api/watch/disable", "{}", token, 2000, 15000);
                if (resp == null) {
                    dashErr = "The local dashboard did not answer the revoke request.";
                } else {
                    String e = watchJsonError(resp);
                    if (e != null) dashErr = watchPublicReason(e, "The dashboard refused the revoke request.");
                    else dashOk = true;
                }
            }
            // Local revocation always runs: the seal and every watch-only artefact are removed
            // from this device even if the loopback dashboard is down.
            try {
                ViewVault.wipe(DashboardActivity.this);
            } catch (Throwable ignored) {
            }
            try {
                NodeService.watchWipe();
            } catch (Throwable ignored) {
            }
            wipeWatchMaterialFiles();
            try {
                NodeService.watchWake();
            } catch (Throwable ignored) {
            }
            String out;
            if (dashOk) {
                out = "{\"ok\":true,\"watch\":false,\"scanner_ready\":false}";
            } else {
                out = watchErrorJson("revoke_partial", (dashErr == null ? "The local dashboard did not answer." : dashErr) + " The sealed watch material on this device was wiped.");
            }
            cb("watchRevoke", dashOk, out);
            return out;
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
                || requestCode == REQ_SEAL || requestCode == REQ_RECOVERY_CRED)) {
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
        } else if (requestCode == REQ_RECOVERY_CRED) {
            // v3.2.0 guided vote-journal recovery: the device credential result for
            // recoverVoteJournal(). Cancel/failure writes nothing (onResume's RelockPolicy lock
            // applies as for every other system prompt); RESULT_OK re-checks the post-prompt
            // preconditions and runs the authenticated recovery off the UI thread. The outcome
            // is handed to the waiting recoverVoteJournal() call via completeRecovery().
            final String kind = pendingRecoveryKind;
            final String expect = pendingRecoveryDigest;
            pendingRecoveryKind = null;
            pendingRecoveryDigest = null;
            if (resultCode != RESULT_OK) {
                finishRecoveryLaunch(VoteJournalRecovery.errorJson("cancelled", "Device lock was not confirmed — nothing was changed."));
                return;
            }
            if (kind == null || expect == null) {
                finishRecoveryLaunch(VoteJournalRecovery.errorJson("cancelled", "The recovery was interrupted — nothing was changed."));
                return;
            }
            new Thread(() -> {
                String out;
                try {
                    out = runVoteJournalRecovery(kind, expect);
                } catch (Throwable t) {
                    out = VoteJournalRecovery.errorJson("io", "The recovery could not be completed: " + shortErr(t));
                } finally {
                    runOnUiThread(() -> {
                        recoveryInFlight = false;
                    });
                }
                completeRecovery(out);
            }, "z0-vote-journal-recovery").start();
        }
    }

    /** Publish the final recovery JSON to the waiting recoverVoteJournal() bridge call. */
    private void completeRecovery(String json) {
        synchronized (recoveryLock) {
            recoveryResultJson = json;
            if (recoveryDone != null) recoveryDone.countDown();
        }
    }

    /** A recoverVoteJournal() refusal before any prompt: reset the in-flight state, publish it. */
    private void finishRecoveryLaunch(String json) {
        recoveryInFlight = false;
        pendingRecoveryKind = null;
        pendingRecoveryDigest = null;
        completeRecovery(json);
    }

    /**
     * Wait (bounded by RECOVERY_WAIT_SECS) for the Keyguard result and the recovery worker while
     * on the WebView's JavaBridge thread, then report the outcome to pages listening on
     * z0NativeCb("voteJournalRecover", ok, json) and return the same JSON to the caller.
     */
    private String waitRecoveryResult(java.util.concurrent.CountDownLatch latch) {
        String out;
        try {
            if (!latch.await(RECOVERY_WAIT_SECS, java.util.concurrent.TimeUnit.SECONDS)) {
                out = VoteJournalRecovery.errorJson("timeout", "The recovery did not finish in time — check the status before trying again.");
            } else {
                synchronized (recoveryLock) {
                    out = recoveryResultJson;
                }
            }
        } catch (InterruptedException e) {
            Thread.currentThread().interrupt();
            out = VoteJournalRecovery.errorJson("io", "The recovery was interrupted — check the status before trying again.");
        }
        if (out == null || out.isEmpty()) {
            out = VoteJournalRecovery.errorJson("io", "The recovery did not return a result — check the status before trying again.");
        }
        boolean ok = false;
        try {
            Object parsed = NodeRpcJson.parse(out);
            if (parsed instanceof java.util.Map) ok = Boolean.TRUE.equals(((java.util.Map<?, ?>) parsed).get("ok"));
        } catch (Throwable ignored) {
        }
        cb("voteJournalRecover", ok, out);
        return out;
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

    /**
     * Bounded UTF-8 body read of a loopback dashboard reply; null when it exceeds maxBytes.
     * The stream is always closed.
     */
    private static String readHttpText(HttpURLConnection c, int maxBytes) {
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
     * GET an authenticated dashboard path over loopback with the per-device token as the z0dash
     * cookie (the same cookie the WebView uses; the token never leaves the device). Returns the
     * body text for a 2xx reply, else null. Bounded to 4 MiB.
     */
    private static String dashGet(String path, String token, int connectMs, int readMs) {
        HttpURLConnection c = null;
        try {
            c = (HttpURLConnection) new URL(ORIGIN + path).openConnection();
            c.setConnectTimeout(connectMs);
            c.setReadTimeout(readMs);
            c.setRequestMethod("GET");
            c.setRequestProperty("Cookie", "z0dash=" + token);
            c.setRequestProperty("Accept", "application/json");
            c.setRequestProperty("User-Agent", "gabara-z0-node");
            if (c.getResponseCode() / 100 != 2) return null;
            return readHttpText(c, 4 * 1024 * 1024);
        } catch (Throwable t) {
            return null;
        } finally {
            if (c != null) c.disconnect();
        }
    }

    /**
     * POST an authenticated JSON request to the loopback dashboard: the device-token cookie plus
     * the per-process CSRF token (X-Z0-CSRF) read from the dashboard page's meta tag. When the
     * dashboard restarted between the CSRF read and the POST it answers 403 {"error":"csrf"}, so
     * the POST is retried once with a freshly read token. Returns the 2xx body text, else null;
     * the token and the CSRF value are never logged or returned.
     */
    private static String dashPost(String path, String body, String token, int connectMs, int readMs) {
        byte[] payload = (body == null ? "{}" : body).getBytes(StandardCharsets.UTF_8);
        for (int attempt = 0; attempt < 2; attempt++) {
            String csrf = VoteJournalRecovery.csrfTokenFromHtml(dashGet("/", token, 2000, 15000));
            if (csrf.isEmpty()) return null;
            HttpURLConnection c = null;
            try {
                c = (HttpURLConnection) new URL(ORIGIN + path).openConnection();
                c.setConnectTimeout(connectMs);
                c.setReadTimeout(readMs);
                c.setRequestMethod("POST");
                c.setDoOutput(true);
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
                if (code == 403 && attempt == 0) continue; // CSRF token rotated by a dashboard restart: retry once
                if (code / 100 != 2) return null;
                return readHttpText(c, 4 * 1024 * 1024);
            } catch (Throwable t) {
                return null;
            } finally {
                if (c != null) c.disconnect();
            }
        }
        return null;
    }

    /**
     * v3.2.0 Phase 1: POST an authenticated JSON request whose body is already serialized bytes
     * (the live-balance enrolment body carries the watch-wallet passphrase: no extra String or
     * char[] copies). Same cookie + per-process X-Z0-CSRF handling and single 403 retry as
     * dashPost; the bytes, token and CSRF value are never logged or returned.
     */
    private static String dashPostBytes(String path, byte[] payload, String token, int connectMs, int readMs) {
        byte[] body = payload == null ? "{}".getBytes(StandardCharsets.UTF_8) : payload;
        for (int attempt = 0; attempt < 2; attempt++) {
            String csrf = VoteJournalRecovery.csrfTokenFromHtml(dashGet("/", token, 2000, 15000));
            if (csrf.isEmpty()) return null;
            HttpURLConnection c = null;
            try {
                c = (HttpURLConnection) new URL(ORIGIN + path).openConnection();
                c.setConnectTimeout(connectMs);
                c.setReadTimeout(readMs);
                c.setRequestMethod("POST");
                c.setDoOutput(true);
                c.setRequestProperty("Cookie", "z0dash=" + token);
                c.setRequestProperty("X-Z0-CSRF", csrf);
                c.setRequestProperty("Content-Type", "application/json");
                c.setRequestProperty("Accept", "application/json");
                c.setRequestProperty("User-Agent", "gabara-z0-node");
                c.setFixedLengthStreamingMode(body.length);
                try (OutputStream os = c.getOutputStream()) {
                    os.write(body);
                    os.flush();
                }
                int code = c.getResponseCode();
                if (code == 403 && attempt == 0) continue; // CSRF token rotated by a dashboard restart: retry once
                if (code / 100 != 2) return null;
                return readHttpText(c, 4 * 1024 * 1024);
            } catch (Throwable t) {
                return null;
            } finally {
                if (c != null) c.disconnect();
            }
        }
        return null;
    }

    /** Fallback seconds for watchEnrol: absent/"" -> default 60; digits 30..600; else -1. */
    private static int parseWatchFallback(String raw) {
        String t = raw == null ? "" : raw.trim();
        if (t.isEmpty()) return 60;
        if (t.length() > 4) return -1;
        for (int i = 0; i < t.length(); i++) {
            char ch = t.charAt(i);
            if (ch < '0' || ch > '9') return -1;
        }
        int n = Integer.parseInt(t);
        return n >= 30 && n <= 600 ? n : -1;
    }

    /** Local non-secret error JSON for the watch bridge methods. */
    private static String watchErrorJson(String code, String msg) {
        JSONObject o = new JSONObject();
        try {
            o.put("ok", false);
            o.put("code", code == null ? "error" : code);
            if (msg != null && !msg.isEmpty()) o.put("error", msg);
        } catch (Throwable ignored) {
        }
        return o.toString();
    }

    /** Report a watchEnrol result through z0NativeCb("watchEnrol", ok, json) and return it. */
    private String watchEnrolDone(String out) {
        boolean ok = false;
        try {
            Object p = NodeRpcJson.parse(out);
            if (p instanceof Map) ok = Boolean.TRUE.equals(((Map<?, ?>) p).get("ok"));
        } catch (Throwable ignored) {
        }
        cb("watchEnrol", ok, out);
        return out;
    }

    /** Top-level {"error":"…"} text of a dashboard reply, or null when there is none. */
    private static String watchJsonError(String body) {
        try {
            Object p = NodeRpcJson.parse(body);
            if (!(p instanceof Map)) return "unexpected reply";
            Object e = ((Map<?, ?>) p).get("error");
            if (e instanceof String && !((String) e).trim().isEmpty()) return ((String) e).trim();
            return null;
        } catch (Throwable t) {
            return "unexpected reply";
        }
    }

    /** Short user-facing reason for a dashboard refusal (whitespace collapsed, capped, no path). */
    private static String watchPublicReason(String raw, String fallback) {
        if (raw == null) return fallback;
        String s = raw.replaceAll("[\\p{Cntrl}]+", " ").replaceAll("\\s+", " ").trim();
        if (s.isEmpty()) return fallback;
        if (s.length() > 160) s = s.substring(0, 160) + "…";
        return s;
    }

    /** Wallet fingerprint token from the enrolment reply: [A-Za-z0-9._:-], max 64 chars. */
    private static String sanitizeWatchFingerprint(String raw) {
        if (raw == null) return "";
        StringBuilder sb = new StringBuilder();
        for (int i = 0; i < raw.length() && sb.length() < 64; i++) {
            char ch = raw.charAt(i);
            boolean ok = (ch >= 'a' && ch <= 'z') || (ch >= 'A' && ch <= 'Z') || (ch >= '0' && ch <= '9') || ch == '.' || ch == '_' || ch == ':' || ch == '-';
            if (ok) sb.append(ch);
        }
        return sb.toString();
    }

    /** 32 random bytes as 64 lowercase hex ASCII bytes (the watch-wallet passphrase form). */
    private static byte[] hexAscii(byte[] b) {
        final byte[] digits = "0123456789abcdef".getBytes(StandardCharsets.US_ASCII);
        byte[] out = new byte[b.length * 2];
        for (int i = 0; i < b.length; i++) {
            int v = b[i] & 0xff;
            out[i * 2] = digits[v >>> 4];
            out[i * 2 + 1] = digits[v & 0x0f];
        }
        return out;
    }

    /**
     * Roll back a failed enrolment after the watch-only material was created: wipe the sealed
     * secret and best-effort POST /api/watch/disable (always allowed) so nothing stays enabled.
     */
    private void watchCleanupAfterFailure(String token) {
        try {
            ViewVault.wipe(DashboardActivity.this);
        } catch (Throwable ignored) {
        }
        if (token != null && !token.isEmpty()) {
            try {
                dashPost("/api/watch/disable", "{}", token, 2000, 10000);
            } catch (Throwable ignored) {
            }
        }
    }

    /**
     * Delete the watch-only scanner artefacts (never run/watch.json or the signing wallet):
     * data/watch/z0-wallet.json + tmp files, run/watch-rpc-token, run/watch.scan.json,
     * run/watch.snapshot.json and stale run/secrets/watchrpc-* temp files. Used by watchRevoke
     * so revocation takes effect even when NodeService is not running.
     */
    private void wipeWatchMaterialFiles() {
        try {
            File run = new File(new File(getFilesDir(), "z0"), "run");
            File dataWatch = new File(new File(getFilesDir(), "z0"), "data/watch");
            File[] wf = dataWatch.listFiles();
            if (wf != null) {
                for (File f : wf) {
                    if (f.getName().equals("z0-wallet.json") || f.getName().contains(".tmp")) f.delete();
                }
            }
            String[] runNames = {"watch-rpc-token", "watch.scan.json", "watch.scan.json.tmp", "watch.snapshot.json", "watch.snapshot.json.tmp"};
            for (String n : runNames) new File(run, n).delete();
            File[] sf = new File(run, "secrets").listFiles();
            if (sf != null) {
                for (File f : sf) {
                    if (f.getName().startsWith("watchrpc-")) f.delete();
                }
            }
        } catch (Throwable ignored) {
        }
    }

    /**
     * v3.2.0: the authenticated part of the guided vote-journal recovery, run off the UI thread
     * after the device credential was confirmed. Re-reads the fresh status and re-checks the
     * post-prompt preconditions (the fresh passphrase window may have expired during the system
     * prompt), verifies the reviewed digest still matches, then POSTs
     * /api/wallet/vote-journal/recover {"kind":…,"expect_digest":…,"confirm":true} with the CSRF
     * token and device cookie. For the voter journal the node service is quiesced first
     * (NodeService.quiesceForVoterRecovery stops z0d + z0-voter, the dashboard keeps serving) and
     * always resumed in a finally block (resumeAfterRestore(true), the restore pattern). Returns
     * the dashboard's JSON text, or a local {"ok":false,"error":…,"code":…} JSON.
     */
    private String runVoteJournalRecovery(String kind, String expect) {
        String token = readToken();
        if (token.isEmpty()) {
            return VoteJournalRecovery.errorJson("dashboard_unavailable", "The local dashboard is not reachable yet — wait a moment and try again.");
        }
        VoteJournalRecovery.Snapshot snap;
        try {
            snap = VoteJournalRecovery.snapshot(dashGet("/api/status", token, 1500, 15000));
        } catch (Throwable t) {
            snap = null;
        }
        String post = VoteJournalRecovery.postPromptError(snap, kind);
        if (post != null) return VoteJournalRecovery.errorJson("precondition", post);
        String reviewed = VoteJournalRecovery.reviewDigest(snap, kind);
        if (reviewed == null || !reviewed.equals(expect)) {
            return VoteJournalRecovery.errorJson("state_changed", "The voting history changed since it was reviewed — refresh the status and review again.");
        }
        String body = VoteJournalRecovery.recoverRequestBody(kind, expect);
        String resp;
        if (VoteJournalRecovery.KIND_VOTER.equals(kind)) {
            String q = NodeService.quiesceForVoterRecovery();
            if (q != null) return VoteJournalRecovery.errorJson("quiesce_failed", q);
            try {
                resp = dashPost("/api/wallet/vote-journal/recover", body, token, 2000, 90000);
            } finally {
                NodeService.resumeAfterRestore(true);
            }
        } else {
            resp = dashPost("/api/wallet/vote-journal/recover", body, token, 2000, 90000);
        }
        if (resp == null) {
            return VoteJournalRecovery.errorJson("dashboard_unavailable", "The local dashboard did not answer the recovery request — check the status before trying again.");
        }
        return resp;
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
        // WP3 F001: route Back through the page first. window.z0Back() closes an open dialog or
        // overlay, steps the setup wizard back, closes a menu or returns to the previous
        // tab/sub-page; it answers true when it consumed the press. Only when the page is at its
        // top level does Back fall back to WebView history and then the system behaviour.
        WebView w = web;
        if (w != null) {
            try {
                w.evaluateJavascript("(function(){try{return !!(window.z0Back&&window.z0Back());}catch(e){return false;}})()", value -> {
                    if ("true".equals(value)) return;
                    backFallback();
                });
                return;
            } catch (Throwable ignored) {
            }
        }
        backFallback();
    }

    /** WP3 F001: Back when the page did not consume it (WebView history, else leave). */
    private void backFallback() {
        if (destroyed) return;
        if (web != null && web.canGoBack()) web.goBack();
        else super.onBackPressed();
    }

    @Override
    protected void onDestroy() {
        destroyed = true;
        // WP2 C2 (F032): stop the migration panel poll (removeCallbacksAndMessages below clears it).
        ui.removeCallbacks(migrationPoll);
        migPolling = false;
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
