#!/usr/bin/env bash
# Source-contract test for the Android-only parts of the WP1 security hardening cluster (F038
# scoped FLAG_SECURE + background re-lock, F092 loopback-only network security config + build
# guards, F067/F096 unseal-authorization guard, F066/F091 corrected documentation claims).
#
# This is a STATIC grep/awk contract test: it checks the shipped sources, manifest, resources
# and docs without building the APK or touching a device. It complements the real compile
# (scripts/build_apk.sh, aapt2 dump xmltree, javac/d8) and the WP5 device acceptance tests; it
# does not replace behavioural tests. No adb, device, network or keystore is touched.
# Usage: bash tests/host/test_android_hardening.sh
set -uo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
MAN="$ROOT/app/AndroidManifest.xml"
NSC="$ROOT/app/res/xml/network_security_config.xml"
DA="$ROOT/app/src/com/gabara/z0node/DashboardActivity.java"
MA="$ROOT/app/src/com/gabara/z0node/MainActivity.java"
QR="$ROOT/app/src/com/gabara/z0node/QrScanActivity.java"
WV="$ROOT/app/src/com/gabara/z0node/WalletVault.java"
SEC="$ROOT/docs/SECURITY.md"
UG="$ROOT/docs/USER_GUIDE.md"
TS="$ROOT/docs/TROUBLESHOOTING.md"
UI="$ROOT/dashboard/src/ui.js"
BA="$ROOT/scripts/build_apk.sh"
PASS=0; FAIL=0
ok() { PASS=$((PASS + 1)); echo "ok   - $1"; }
bad() { FAIL=$((FAIL + 1)); echo "FAIL - $1${2:+ :: $2}"; }
has() { # <file> <fixed string> <description>
  if [ -f "$1" ] && grep -Fq -- "$2" "$1"; then ok "$3"; else bad "$3" "missing [$2] in ${1#$ROOT/}"; fi
}
lacks() { # <file> <fixed string> <description>
  if [ -f "$1" ] && ! grep -Fq -- "$2" "$1"; then ok "$3"; else bad "$3" "unexpected [$2] in ${1#$ROOT/}"; fi
}
count_eq() { # <file> <fixed string> <expected count> <description>
  local n
  n="$(grep -Fc -- "$2" "$1" 2>/dev/null || true)"
  if [ "$n" = "$3" ]; then ok "$4"; else bad "$4" "expected $3 occurrence(s) of [$2] in ${1#$ROOT/}, found ${n:-0}"; fi
}
code_lines() { # only the non-comment lines of a script (a guard must be real code, not a comment)
  grep -v '^[[:space:]]*#' "$1" 2>/dev/null
}
has_code() { # <file> <fixed string> <description>: match in the non-comment lines only
  if [ -f "$1" ] && code_lines "$1" | grep -Fq -- "$2"; then ok "$3"; else bad "$3" "missing code [$2] in ${1#$ROOT/} (comments ignored)"; fi
}
code_line_has() { # <file> <fixed string A> <fixed string B> <description>: one non-comment line has both
  if [ -f "$1" ] && code_lines "$1" | grep -F -- "$2" | grep -Fq -- "$3"; then ok "$4"; else bad "$4" "no code line in ${1#$ROOT/} has both [$2] and [$3]"; fi
}
method_body() { # <file> <signature substring>: the method from its signature line to its matching closing brace (CRLF-safe, brace-depth based)
  awk -v sig="$2" '
    { sub(/\r$/, "") }
    !f && index($0, sig) { f = 1 }
    f {
      print
      o = gsub(/\{/, "&"); c = gsub(/\}/, "&")
      depth += o - c
      if (o > 0) opened = 1
      if (opened && depth <= 0) exit
    }
  ' "$1" 2>/dev/null
}
body_has() { # <file> <signature substring> <fixed string> <description>
  if method_body "$1" "$2" | grep -Fq -- "$3"; then ok "$4"; else bad "$4" "missing [$3] in the [$2] body of ${1#$ROOT/}"; fi
}
body_lacks() { # <file> <signature substring> <fixed string> <description>
  if method_body "$1" "$2" | grep -Fq -- "$3"; then bad "$4" "unexpected [$3] in the [$2] body of ${1#$ROOT/}"; else ok "$4"; fi
}
line_of() { # stdin -> 1-based line number of the first fixed-string match (empty when absent)
  grep -n -F -- "$1" | head -1 | cut -d: -f1
}

echo "== manifest + network security config (F092)"
has "$MAN" 'android:targetSdkVersion="28"' "manifest keeps targetSdkVersion 28 (D3)"
has "$MAN" 'android:minSdkVersion="28"' "manifest keeps minSdkVersion 28"
has "$MAN" 'android:networkSecurityConfig="@xml/network_security_config"' "manifest references the loopback-only network security config"
lacks "$MAN" 'usesCleartextTraffic' "manifest no longer uses app-wide usesCleartextTraffic"
if [ -f "$NSC" ]; then ok "app/res/xml/network_security_config.xml exists"; else bad "app/res/xml/network_security_config.xml exists" "file missing"; fi
has "$NSC" '<base-config cleartextTrafficPermitted="false" />' "network security config denies cleartext by default"
has "$NSC" '<domain-config cleartextTrafficPermitted="true">' "network security config has a cleartext domain-config"
has "$NSC" '<domain includeSubdomains="false">127.0.0.1</domain>' "cleartext allowed to 127.0.0.1 (exact host)"
has "$NSC" '<domain includeSubdomains="false">localhost</domain>' "cleartext allowed to localhost (exact host)"
if [ -f "$NSC" ]; then
  extra="$(grep -o '<domain[^>]*>[^<]*</domain>' "$NSC" | grep -v '>127.0.0.1<' | grep -v '>localhost<' || true)"
  if [ -z "$extra" ]; then ok "the cleartext domain-config lists only loopback hosts"; else bad "the cleartext domain-config lists only loopback hosts" "$extra"; fi
fi

echo "== DashboardActivity: scoped FLAG_SECURE + sensitive screen bridge (F038)"
has "$DA" 'WindowManager.LayoutParams.FLAG_SECURE' "DashboardActivity applies FLAG_SECURE"
has "$DA" 'private boolean sensitiveScreen' "DashboardActivity tracks the sensitive-screen state"
has "$DA" 'private boolean secureFlagOn' "DashboardActivity tracks whether FLAG_SECURE is on"
has "$DA" 'private void applySecureFlag()' "DashboardActivity has applySecureFlag()"
has "$DA" 'boolean want = locked || sensitiveScreen;' "FLAG_SECURE is scoped to locked OR a sensitive overlay"
has "$DA" 'setRecentsScreenshotEnabled(false)' "DashboardActivity disables the Recents snapshot on API 33+"
if method_body "$DA" 'protected void onCreate(' | grep -Fq 'setRecentsScreenshotEnabled(false);' && method_body "$DA" 'protected void onCreate(' | grep -Fq 'Build.VERSION.SDK_INT >= 33'; then
  ok "setRecentsScreenshotEnabled is guarded for API 33+ in onCreate"
else
  bad "setRecentsScreenshotEnabled is guarded for API 33+ in onCreate" "missing the API 33+ guard around setRecentsScreenshotEnabled(false)"
fi
has "$DA" 'public void setSensitiveScreen(final boolean on)' "native bridge exposes setSensitiveScreen(boolean)"
method_body "$DA" 'public void setSensitiveScreen(' | grep -Fq 'applySecureFlag();' && ok "setSensitiveScreen updates FLAG_SECURE on the UI thread" || bad "setSensitiveScreen updates FLAG_SECURE on the UI thread"
method_body "$DA" 'private void lockNow()' | grep -Fq 'applySecureFlag();' && ok "lockNow() engages FLAG_SECURE" || bad "lockNow() engages FLAG_SECURE"
method_body "$DA" 'private void hideLock()' | grep -Fq 'applySecureFlag();' && ok "hideLock() re-evaluates FLAG_SECURE" || bad "hideLock() re-evaluates FLAG_SECURE"
method_body "$DA" 'public void onPageFinished(' | grep -Fq 'sensitiveScreen = false;' && method_body "$DA" 'public void onPageFinished(' | grep -Fq 'applySecureFlag();' && ok "a reloaded page resets sensitiveScreen and FLAG_SECURE" || bad "a reloaded page resets sensitiveScreen and FLAG_SECURE"

echo "== DashboardActivity: background re-lock with selfNav (F038)"
has "$DA" 'private boolean selfNav' "DashboardActivity tracks self-launched child activities (selfNav)"
has "$DA" 'private static volatile boolean pendingBgLock' "DashboardActivity has the pendingBgLock hook"
has "$DA" 'static void noteAppBackgrounded()' "DashboardActivity exposes noteAppBackgrounded()"
has "$DA" 'private void startChild(Intent' "DashboardActivity has startChild(Intent)"
has "$DA" 'private void startChildForResult(Intent' "DashboardActivity has startChildForResult(Intent, int)"
body_has "$DA" 'protected void onPause()' '!selfNav' "onPause background lock is skipped for self-launched children"
body_has "$DA" 'protected void onPause()' 'lockNow();' "onPause locks the dashboard when the app is backgrounded"
body_has "$DA" 'protected void onPause()' 'pauseWeb();' "onPause still pauses the WebView"
body_has "$DA" 'protected void onPause()' 'clearSensitiveClip(true);' "onPause keeps the backup cluster's sensitive-clipboard handling"
body_has "$DA" 'protected void onPause()' '!isFinishing() && !isChangingConfigurations()' "onPause does not lock while finishing or rotating"
body_has "$DA" 'protected void onStop()' '!selfNav' "onStop background lock is skipped for self-launched children"
body_has "$DA" 'protected void onStop()' 'lockNow();' "onStop locks the dashboard when the app is backgrounded"
body_has "$DA" 'protected void onResume()' 'selfNav = false;' "onResume always resets selfNav"
body_has "$DA" 'protected void onResume()' 'pendingBgLock' "onResume consumes pendingBgLock"
count_eq "$DA" 'startActivityForResult(' 1 "every self-launched result activity goes through startChildForResult"
count_eq "$DA" 'startActivity(' 1 "every self-launched activity goes through startChild"
method_body "$DA" 'public void requestNotifications()' | grep -Fq 'selfNav = true;' && ok "requestNotifications marks selfNav around the permission prompt" || bad "requestNotifications marks selfNav around the permission prompt"
body_has "$DA" 'public void onRequestPermissionsResult(' 'selfNav = false;' "onRequestPermissionsResult resets selfNav"
body_has "$DA" 'protected void onDestroy()' 'WalletVault.disarmUnseal();' "onDestroy disarms the unseal authorization"

echo "== DashboardActivity: lock before the WebView exists (F2/G2)"
has "$DA" 'private boolean lockWhenReady' "DashboardActivity has the lockWhenReady flag (lock recorded before the WebView exists)"
body_has "$DA" 'private void lockNow()' 'if (web == null)' "lockNow() handles the missing WebView instead of returning early"
body_has "$DA" 'private void lockNow()' 'lockWhenReady = true;' "lockNow() records lockWhenReady when there is no WebView yet"
body_has "$DA" 'private void initWeb(' 'if (lockWhenReady) lockNow();' "initWeb() applies the pending lock once the WebView exists"
body_has "$DA" 'protected void onResume()' 'pendingBgLock = false;' "onResume clears pendingBgLock"
resume_body="$(method_body "$DA" 'protected void onResume()')"
r_pend="$(printf '%s\n' "$resume_body" | line_of 'pendingBgLock = false;')"
r_webnull="$(printf '%s\n' "$resume_body" | line_of 'if (web == null) return;')"
if [ -n "$r_pend" ] && [ -n "$r_webnull" ] && [ "$r_pend" -lt "$r_webnull" ]; then ok "onResume consumes pendingBgLock before the web == null early return"; else bad "onResume consumes pendingBgLock before the web == null early return" "pendingBgLock line [$r_pend] must precede the web == null return [$r_webnull]"; fi
if method_body "$DA" 'protected void onPause()' | grep -F 'lockNow();' | grep -Fq 'web != null'; then bad "onPause does not gate the lock on web != null" "web != null still guards lockNow() in onPause"; else ok "onPause does not gate the lock on web != null"; fi
if method_body "$DA" 'protected void onStop()' | grep -F 'lockNow();' | grep -Fq 'web != null'; then bad "onStop does not gate the lock on web != null" "web != null still guards lockNow() in onStop"; else ok "onStop does not gate the lock on web != null"; fi
has "$DA" 'if (lockEnabled() && WalletVault.deviceSecure(DashboardActivity.this)) lockNow();' "the ACTION_SCREEN_OFF receiver locks without a WebView gate"
lacks "$DA" 'web != null && lockEnabled()' "no background-lock call is gated on the WebView existing"

echo "== DashboardActivity: persisted lock state (F3/G3)"
has "$DA" 'private void persistLocked(boolean' "DashboardActivity persists the locked marker (persistLocked)"
has "$DA" 'private boolean persistedLocked()' "DashboardActivity reads the persisted locked marker (persistedLocked)"
has "$DA" '"z0node_lock"' "the lock marker uses the z0node_lock SharedPreferences file"
has "$DA" '"dashboard_locked"' "the lock marker uses the dashboard_locked key"
body_has "$DA" 'private void lockNow()' 'persistLocked(true);' "lockNow() persists the locked state (also before the WebView exists)"
body_has "$DA" 'private void hideLock()' 'persistLocked(false);' "hideLock() clears the persisted locked state after the device-credential unlock"
body_has "$DA" 'private void hideLock()' 'lockWhenReady = false;' "hideLock() clears lockWhenReady"
body_has "$DA" 'protected void onResume()' 'if (!locked && persistedLocked()) {' "onResume re-locks a recreated activity / new process with the persisted marker"
body_has "$DA" 'protected void onResume()' 'if (persistedLocked()) persistLocked(false);' "onResume clears a stale persisted marker when locking is off or the device is not secure"
count_eq "$DA" 'persistLocked(true)' 1 "lockNow() is the only place that persists the locked marker"
count_eq "$DA" 'persistLocked(false)' 2 "only hideLock() and the stale-marker branch clear the persisted marker"
body_lacks "$DA" 'protected void onPause()' 'persistLocked(false)' "onPause does not clear the persisted lock marker"
body_lacks "$DA" 'protected void onDestroy()' 'persistLocked(false)' "onDestroy does not clear the persisted lock marker (process death keeps it)"

echo "== MainActivity / QrScanActivity background hooks (F038/F1)"
body_has "$MA" 'protected void onPause()' 'DashboardActivity.noteAppBackgrounded();' "MainActivity.onPause reports the app was backgrounded"
body_has "$QR" 'protected void onPause()' 'DashboardActivity.noteAppBackgrounded();' "QrScanActivity.onPause reports the app was backgrounded"
body_has "$MA" 'protected void onPause()' '!isFinishing() && !isChangingConfigurations()' "MainActivity does not flag finishing/rotating pauses"
body_has "$QR" 'protected void onPause()' '!isFinishing() && !isChangingConfigurations()' "QrScanActivity does not flag finishing/rotating pauses"
has "$QR" 'private boolean selfNav' "QrScanActivity tracks its own camera-permission prompt (selfNav)"
has "$MA" 'private boolean selfNav' "MainActivity tracks its own child launches/prompts (selfNav)"
qr_oncreate="$(method_body "$QR" 'protected void onCreate(')"
qr_set="$(printf '%s\n' "$qr_oncreate" | line_of 'selfNav = true;')"
qr_req="$(printf '%s\n' "$qr_oncreate" | line_of 'requestPermissions(')"
if [ -n "$qr_set" ] && [ -n "$qr_req" ] && [ "$qr_set" -lt "$qr_req" ]; then ok "QrScanActivity marks selfNav before the CAMERA permission request"; else bad "QrScanActivity marks selfNav before the CAMERA permission request" "selfNav line [$qr_set] must precede requestPermissions [$qr_req]"; fi
body_has "$QR" 'public void onRequestPermissionsResult(' 'selfNav = false;' "QrScanActivity resets selfNav for every permission result"
body_has "$QR" 'public void onRequestPermissionsResult(' 'promptPaused = false;' "QrScanActivity clears the prompt-pause flag on every permission result"
has "$QR" 'private boolean promptPaused' "QrScanActivity separates the permission-prompt pause from a real background pause (promptPaused)"
qr_resume="$(method_body "$QR" 'protected void onResume()')"
qr_r1="$(printf '%s\n' "$qr_resume" | line_of 'if (promptPaused)')"
qr_r2="$(printf '%s\n' "$qr_resume" | line_of 'selfNav = false;')"
if [ -n "$qr_r1" ] && [ -n "$qr_r2" ] && [ "$qr_r1" -lt "$qr_r2" ]; then ok "QrScanActivity.onResume clears selfNav only after a prompt-caused pause (not before the prompt's onPause)"; else bad "QrScanActivity.onResume clears selfNav only after a prompt-caused pause (not before the prompt's onPause)" "if (promptPaused) line [$qr_r1] must precede selfNav = false; [$qr_r2]"; fi
qr_pause="$(method_body "$QR" 'protected void onPause()')"
qr_p1="$(printf '%s\n' "$qr_pause" | line_of 'if (selfNav)')"
qr_p2="$(printf '%s\n' "$qr_pause" | line_of 'promptPaused = true;')"
qr_p3="$(printf '%s\n' "$qr_pause" | line_of 'DashboardActivity.noteAppBackgrounded();')"
if [ -n "$qr_p1" ] && [ -n "$qr_p2" ] && [ -n "$qr_p3" ] && [ "$qr_p1" -lt "$qr_p2" ] && [ "$qr_p2" -lt "$qr_p3" ] && printf '%s\n' "$qr_pause" | grep -Fq 'else if (!isFinishing() && !isChangingConfigurations())'; then ok "QrScanActivity.onPause marks a prompt-caused pause and reports only real background pauses"; else bad "QrScanActivity.onPause marks a prompt-caused pause and reports only real background pauses" "if(selfNav)=[$qr_p1] promptPaused=[$qr_p2] note=[$qr_p3]"; fi
if method_body "$MA" 'protected void onPause()' | grep -F 'DashboardActivity.noteAppBackgrounded();' | grep -Fq '!selfNav'; then ok "MainActivity.onPause skips noteAppBackgrounded while its own child/Settings prompt is open"; else bad "MainActivity.onPause skips noteAppBackgrounded while its own child/Settings prompt is open" "the noteAppBackgrounded() call is not guarded by !selfNav"; fi
body_has "$MA" 'protected void onResume()' 'selfNav = false;' "MainActivity.onResume resets selfNav"
count_eq "$MA" 'selfNav = true;' 3 "MainActivity marks selfNav before its three self-launched launches (control panel, reload, battery settings)"
ma_actions="$(method_body "$MA" 'private View buildActions()')"
set -- $(printf '%s\n' "$ma_actions" | grep -n -F 'selfNav = true;' | cut -d: -f1) $(printf '%s\n' "$ma_actions" | grep -n -F 'startActivity(' | cut -d: -f1)
if [ "$#" -eq 4 ] && [ "$1" -lt "$3" ] && [ "$3" -lt "$2" ] && [ "$2" -lt "$4" ]; then ok "buildActions marks selfNav before the control-panel and reload launches"; else bad "buildActions marks selfNav before the control-panel and reload launches" "selfNav lines ${1:-?},${2:-?}; startActivity lines ${3:-?},${4:-?}"; fi
ma_batt="$(method_body "$MA" 'private void requestBatteryExemption()')"
ma_set="$(printf '%s\n' "$ma_batt" | line_of 'selfNav = true;')"
ma_start="$(printf '%s\n' "$ma_batt" | line_of 'startActivity(')"
if [ -n "$ma_set" ] && [ -n "$ma_start" ] && [ "$ma_set" -lt "$ma_start" ]; then ok "requestBatteryExemption marks selfNav before the battery Settings launch"; else bad "requestBatteryExemption marks selfNav before the battery Settings launch" "selfNav line [$ma_set] must precede startActivity [$ma_start]"; fi

echo "== WalletVault unseal authorization guard (F067/F096)"
has "$WV" 'static synchronized void armUnseal()' "WalletVault has armUnseal()"
has "$WV" 'static synchronized void disarmUnseal()' "WalletVault has disarmUnseal()"
has "$WV" 'private static boolean unsealArmed = false;' "WalletVault has the single-use unseal armed flag"
has "$WV" 'if (!unsealArmed) throw new IllegalStateException("device lock confirmation required before unsealing");' "unseal() throws when not armed by a verified device-credential result"
body_has "$WV" 'static String unseal(File f)' 'unsealArmed = false;' "unseal() consumes the single-use arm before decrypting"
has "$WV" '.setUserAuthenticationRequired(false)' "Keystore key user-auth binding stays deferred (documented)"
has "$WV" 'not itself tied to user authentication' "WalletVault documents that the Keystore key is not user-auth-bound"
body_has "$DA" 'protected void onActivityResult(' 'WalletVault.armUnseal();' "DashboardActivity arms unseal only in the REQ_CRED result branch"
body_has "$DA" 'protected void onActivityResult(' 'WalletVault.disarmUnseal();' "DashboardActivity disarms unseal on every exit path"
ar_body="$(method_body "$DA" 'protected void onActivityResult(')"
cred_body="$(printf '%s\n' "$ar_body" | awk '/else if \(requestCode == REQ_CRED\)/ { f = 1 } f { print } f && /else if \(requestCode == REQ_UNLOCK\)/ { exit }')"
c_gate="$(printf '%s\n' "$cred_body" | line_of 'if (!pendingUnseal) return;')"
c_res="$(printf '%s\n' "$cred_body" | line_of 'if (resultCode != RESULT_OK) {')"
c_cb="$(printf '%s\n' "$cred_body" | line_of 'cb("unseal", false, "device lock was not confirmed");')"
c_ret=""
if [ -n "$c_res" ]; then c_ret="$(printf '%s\n' "$cred_body" | awk -v s="$c_res" 'NR > s && $0 ~ /^[[:space:]]*return;/ { print NR; exit }')"; fi
c_arm="$(printf '%s\n' "$cred_body" | line_of 'WalletVault.armUnseal();')"
c_unseal="$(printf '%s\n' "$cred_body" | line_of 'WalletVault.unseal(')"
if [ -n "$c_gate" ] && [ -n "$c_res" ] && [ -n "$c_cb" ] && [ -n "$c_ret" ] && [ -n "$c_arm" ] && [ -n "$c_unseal" ] \
   && [ "$c_gate" -lt "$c_res" ] && [ "$c_res" -lt "$c_cb" ] && [ "$c_cb" -lt "$c_ret" ] && [ "$c_ret" -lt "$c_arm" ] && [ "$c_arm" -lt "$c_unseal" ]; then
  ok "REQ_CRED branch order: pendingUnseal gate -> RESULT_OK check -> early return -> armUnseal() -> unseal()"
else
  bad "REQ_CRED branch order: pendingUnseal gate -> RESULT_OK check -> early return -> armUnseal() -> unseal()" "gate=[$c_gate] ok=[$c_res] cb=[$c_cb] return=[$c_ret] arm=[$c_arm] unseal=[$c_unseal]"
fi

echo "== build_apk.sh manifest + xmltree guards (F092)"
code_line_has "$BA" "grep -q 'android:networkSecurityConfig=\"@xml/network_security_config\"' \"\$MANIFEST\"" "exit 1" "build_apk.sh refuses a manifest without the loopback network security config (pre-link guard + exit)"
code_line_has "$BA" "if grep -q 'android:usesCleartextTraffic=\"true\"' \"\$MANIFEST\"; then" "exit 1" "build_apk.sh refuses a manifest that sets android:usesCleartextTraffic=\"true\" (pre-link guard + exit)"
has_code "$BA" 'manifest must not set android:usesCleartextTraffic="true"' "build_apk.sh cleartext refusal names the usesCleartextTraffic guard"
has_code "$BA" 'app/res/xml/network_security_config.xml is missing' "build_apk.sh refuses to build when the network security config resource is missing"
code_line_has "$BA" 'dump xmltree' 'AndroidManifest.xml' "build_apk.sh captures aapt2 dump xmltree of the compiled AndroidManifest.xml"
code_line_has "$BA" "printf '%s\\n' \"\$MAN\"" "grep -q 'networkSecurityConfig'" "build_apk.sh asserts networkSecurityConfig in the compiled manifest (post-sign guard)"
code_line_has "$BA" "printf '%s\\n' \"\$MAN\"" "grep -q 'usesCleartextTraffic'" "build_apk.sh asserts usesCleartextTraffic is absent from the compiled manifest (post-sign guard)"
has_code "$BA" 'compiled manifest has no networkSecurityConfig' "build_apk.sh exits when the compiled manifest lacks networkSecurityConfig"
has_code "$BA" 'compiled manifest still has usesCleartextTraffic' "build_apk.sh exits when the compiled manifest still has usesCleartextTraffic"

echo "== dashboard UI claims (F5 / F12)"
lacks "$UI" 'It is not logged.' "ui.js no longer claims the pairing code is not logged"
lacks "$UI" 'The token is not written to logs, URLs or release files' "ui.js no longer makes the absolute 'not written to logs' claim"
has "$UI" "not written to the dashboard's own logs; log text shown in the UI or APIs is redacted" "ui.js pairing-code modal states the accurate redacted-logs wording"
has "$UI" 'redacted from any log text the UI or APIs return' "ui.js wizard row uses the SECURITY.md redaction wording"
count_eq "$UI" 'Lock the dashboard when the device locks or the app is left' 2 "ui.js labels the device-lock switch as locking on device lock or leaving the app in both places"
has "$UI" 'do not trigger it' "ui.js says the app's own prompts do not trigger the lock"
has "$UI" 'disables all of this' "ui.js says turning the switch off disables all of the lock behaviour"

echo "== documentation claims (F038 / F067 / F091 / F092 / F2 / F3 / F15 / F19)"
lacks "$SEC" 'shown once during pairing' "SECURITY.md no longer claims the pairing output is shown once during pairing"
lacks "$SEC" 'unlocked by the device screen lock' "SECURITY.md no longer claims the Keystore key is unlocked by the device screen lock"
has "$SEC" 'redacted' "SECURITY.md states that tokens are redacted from log text"
has "$SEC" 'z0dash=' "SECURITY.md lists the session-cookie pattern that is redacted"
has "$SEC" 'FLAG_SECURE' "SECURITY.md documents the scoped FLAG_SECURE screen protection"
has "$SEC" 'setRecentsScreenshotEnabled(false)' "SECURITY.md documents Recents snapshot suppression on Android 13+"
has "$SEC" 'network security config' "SECURITY.md documents the loopback-only network security config"
has "$SEC" 'user-auth binding' "SECURITY.md records Keystore user-auth binding as a tracked follow-up"
has "$SEC" 'leaves the app' "SECURITY.md documents background locking when leaving the app"
has "$SEC" 'battery settings' "SECURITY.md lists the app's own system prompts that do not trigger the lock"
has "$SEC" 'while one of those system prompts is on top' "SECURITY.md documents the residual when leaving while a system prompt is on top (F15)"
has "$SEC" 're-locked on return only when the screen turned off or the device locked' "SECURITY.md narrows the lock-on-return claim precisely (F15)"
has "$SEC" 'survives an activity relaunch' "SECURITY.md states that the locked state survives an activity relaunch or process restart (F3)"
has "$SEC" 'Concurrent confirmations' "SECURITY.md states that concurrent passphrase confirmations are serialized (F7/F14)"
has "$UG" 'leaves the app' "USER_GUIDE.md documents background locking when leaving the app"
has "$UG" 'battery settings' "USER_GUIDE.md lists the app's own system prompts that do not trigger the lock"
has "$UG" 're-locked on return only when the screen turned off or the device locked' "USER_GUIDE.md narrows the lock-on-return claim precisely (F15)"
has "$UG" 'survives an activity relaunch' "USER_GUIDE.md states that the locked state survives an activity relaunch or process restart (F3)"
has "$UG" 'showing the voter pairing code' "USER_GUIDE.md lists showing the voter pairing code among the fresh-auth actions (F19)"
has "$UG" '5 free tries' "USER_GUIDE.md documents the confirmation throttle and lockout (F19)"
has "$TS" 'too many failed passphrase attempts; try again in N s' "TROUBLESHOOTING.md has a row for the confirmation lockout error (F19)"
has "$TS" 'run/wallet.authguard.json' "TROUBLESHOOTING.md explains where the throttle is persisted (F19)"

echo
echo "Android hardening contract: $PASS passed, $FAIL failed"
[ "$FAIL" -eq 0 ]
