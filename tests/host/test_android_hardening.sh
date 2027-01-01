#!/usr/bin/env bash
# Source-contract test for the Android-only parts of the WP1 security hardening cluster (F038
# scoped FLAG_SECURE + background re-lock, F092 loopback-only network security config + build
# guards, F067/F096 unseal-authorization guard, F066/F091 corrected documentation claims) and
# the WP1 safety follow-up: R1 re-lock after system prompts (RelockPolicy, persisted prompt
# markers across activity relaunch / process death), R2 auth-bound Keystore vault (VaultPolicy,
# v1/v2 WalletVault, REQ_SEAL, key recovery), R4 pairing-code log hook (Z0_NO_PAIRING_CODE_LOG,
# LogScrub of an existing z0d.log), R5 background FLAG_SECURE, R3 vote-journal carry-over on
# activation (including .old backup entries and retry-safe recovery.json), full-backup export
# refused while a restore is pending.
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
RP="$ROOT/app/src/com/gabara/z0node/RelockPolicy.java"
VP="$ROOT/app/src/com/gabara/z0node/VaultPolicy.java"
NS="$ROOT/app/src/com/gabara/z0node/NodeService.java"
BZ="$ROOT/app/src/com/gabara/z0node/BackupZip.java"
BP="$ROOT/app/src/com/gabara/z0node/BackupPolicy.java"
BM="$ROOT/app/src/com/gabara/z0node/BackupManager.java"
LS="$ROOT/app/src/com/gabara/z0node/LogScrub.java"
LP="$ROOT/patches/android-log-privacy.patch"
RN="$ROOT/tests/host/run_native_tests.sh"
SEC="$ROOT/docs/SECURITY.md"
UG="$ROOT/docs/USER_GUIDE.md"
TS="$ROOT/docs/TROUBLESHOOTING.md"
AR="$ROOT/docs/ARCHITECTURE.md"
RC="$ROOT/docs/RECOVERY.md"
UI="$ROOT/dashboard/src/ui.js"
BA="$ROOT/scripts/build_apk.sh"
PASS=0; FAIL=0
ok() { PASS=$((PASS + 1)); echo "ok   - $1"; }
bad() { FAIL=$((FAIL + 1)); echo "FAIL - $1${2:+ :: $2}"; }
has() { # <file> <fixed string> <description>
  if [ -f "$1" ] && match_f -- "$2" "$1"; then ok "$3"; else bad "$3" "missing [$2] in ${1#$ROOT/}"; fi
}
lacks() { # <file> <fixed string> <description>
  if [ -f "$1" ] && ! match_f -- "$2" "$1"; then ok "$3"; else bad "$3" "unexpected [$2] in ${1#$ROOT/}"; fi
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
  if [ -f "$1" ] && code_lines "$1" | match_f -- "$2"; then ok "$3"; else bad "$3" "missing code [$2] in ${1#$ROOT/} (comments ignored)"; fi
}
# SIGPIPE-safe matching (v3.2.0 CI fix, run 53064541189): `grep -q` exits on the first match and
# closes its input; when the producer is still writing (awk in method_body, a printf of a large
# stripped file, an earlier grep) it fails with SIGPIPE and `set -o pipefail` reports the whole
# pipeline as failed even though the text matched. On the GitHub Ubuntu runner (mawk) that
# produced dozens of false "missing code" failures for large method bodies while Windows Git
# Bash passed. `-c` reads to EOF before reporting; the exit status is still 0 only on a match.
match_f() { grep -F -c "$@" >/dev/null; }
match_e() { grep -E -c "$@" >/dev/null; }
match_g() { grep -c "$@" >/dev/null; }
code_line_has() { # <file> <fixed string A> <fixed string B> <description>: one non-comment line has both
  if [ -f "$1" ] && code_lines "$1" | grep -F -- "$2" | match_f -- "$3"; then ok "$4"; else bad "$4" "no code line in ${1#$ROOT/} has both [$2] and [$3]"; fi
}
# WP2 C1 review (G11): Java comment stripper. Removes // line comments and /* */ block comments
# (string and char literals are kept verbatim, CRLF-safe) so commented-out code can never
# satisfy a contract check. One output line per input line (line numbers are preserved).
STRIP_AWK='
  function strip_comment(line,    i, n, c, out) {
    out = ""
    n = length(line)
    for (i = 1; i <= n; i++) {
      c = substr(line, i, 1)
      if (in_block) {
        if (c == "*" && substr(line, i + 1, 1) == "/") { in_block = 0; i++ }
        continue
      }
      if (in_str) {
        out = out c
        if (esc) esc = 0
        else if (c == "\\") esc = 1
        else if (c == "\"") in_str = 0
        continue
      }
      if (in_chr) {
        out = out c
        if (esc) esc = 0
        else if (c == "\\") esc = 1
        else if (c == "\047") in_chr = 0
        continue
      }
      if (c == "\"") { in_str = 1; out = out c; continue }
      if (c == "\047" && (substr(line, i + 1, 1) == "\\" || substr(line, i + 2, 1) == "\047")) { in_chr = 1; out = out c; continue }
      if (c == "/" && substr(line, i + 1, 1) == "/") break
      if (c == "/" && substr(line, i + 1, 1) == "*") { in_block = 1; i++; continue }
      out = out c
    }
    return out
  }
'
strip_comments() { # <file>: every line with Java // and /* */ comment text removed (same line count)
  awk "$STRIP_AWK"'{ sub(/\r$/, ""); print strip_comment($0) }' "$1" 2>/dev/null
}
method_body() { # <file> <signature substring>: the method from its signature line to its matching closing brace (CRLF-safe, brace-depth based, comment-stripped)
  awk -v sig="$2" "$STRIP_AWK"'
    { sub(/\r$/, ""); code = strip_comment($0) }
    !f && index(code, sig) { f = 1 }
    f {
      print code
      o = gsub(/\{/, "&", code); c = gsub(/\}/, "&", code)
      depth += o - c
      if (o > 0) opened = 1
      if (opened && depth <= 0) exit
    }
  ' "$1" 2>/dev/null
}
body_has() { # <file> <signature substring> <fixed string> <description>: non-comment code only
  if method_body "$1" "$2" | match_f -- "$3"; then ok "$4"; else bad "$4" "missing code [$3] in the [$2] body of ${1#$ROOT/} (comments ignored)"; fi
}
body_lacks() { # <file> <signature substring> <fixed string> <description>: non-comment code only
  if method_body "$1" "$2" | match_f -- "$3"; then bad "$4" "unexpected code [$3] in the [$2] body of ${1#$ROOT/}"; else ok "$4"; fi
}
stripped_has() { # <file> <fixed string> <description>: fixed string in the comment-stripped file (never a comment)
  local code
  code="$(strip_comments "$1" 2>/dev/null)"
  if [ -f "$1" ] && match_f -- "$2" <<< "$code"; then ok "$3"; else bad "$3" "missing code [$2] in ${1#$ROOT/} (comments ignored)"; fi
}
line_of() { # stdin -> 1-based line number of the first fixed-string match (empty when absent); reads all input, so no SIGPIPE under pipefail
  local pat="$1" n=0 found="" line
  while IFS= read -r line || [ -n "$line" ]; do
    n=$((n + 1))
    if [ -z "$found" ] && [[ "$line" == *"$pat"* ]]; then found="$n"; fi
  done
  if [ -n "$found" ]; then printf '%s\n' "$found"; fi
  return 0
}
body_first_line() { # <file> <signature substring> <fixed string>: 1-based line of the first match in the comment-stripped method body
  method_body "$1" "$2" | line_of "$3"
}
body_before() { # <file> <signature substring> <fixed string A> <fixed string B> <description>: code A comes before code B in the stripped method body
  local a b
  a="$(body_first_line "$1" "$2" "$3")"
  b="$(body_first_line "$1" "$2" "$4")"
  if [ -n "$a" ] && [ -n "$b" ] && [ "$a" -lt "$b" ]; then ok "$5"; else bad "$5" "A[$3]=[$a] B[$4]=[$b] in the [$2] body of ${1#$ROOT/}"; fi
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
has "$DA" 'boolean want = locked || sensitiveScreen || backgroundSecure;' "FLAG_SECURE is scoped to locked OR a sensitive overlay OR the background (R5)"
has "$DA" 'setRecentsScreenshotEnabled(false)' "DashboardActivity disables the Recents snapshot on API 33+"
if method_body "$DA" 'protected void onCreate(' | match_f 'setRecentsScreenshotEnabled(false);' && method_body "$DA" 'protected void onCreate(' | match_f 'Build.VERSION.SDK_INT >= 33'; then
  ok "setRecentsScreenshotEnabled is guarded for API 33+ in onCreate"
else
  bad "setRecentsScreenshotEnabled is guarded for API 33+ in onCreate" "missing the API 33+ guard around setRecentsScreenshotEnabled(false)"
fi
has "$DA" 'public void setSensitiveScreen(final boolean on)' "native bridge exposes setSensitiveScreen(boolean)"
method_body "$DA" 'public void setSensitiveScreen(' | match_f 'applySecureFlag();' && ok "setSensitiveScreen updates FLAG_SECURE on the UI thread" || bad "setSensitiveScreen updates FLAG_SECURE on the UI thread"
method_body "$DA" 'private void lockNow()' | match_f 'applySecureFlag();' && ok "lockNow() engages FLAG_SECURE" || bad "lockNow() engages FLAG_SECURE"
method_body "$DA" 'private void hideLock()' | match_f 'applySecureFlag();' && ok "hideLock() re-evaluates FLAG_SECURE" || bad "hideLock() re-evaluates FLAG_SECURE"
method_body "$DA" 'public void onPageFinished(' | match_f 'sensitiveScreen = false;' && method_body "$DA" 'public void onPageFinished(' | match_f 'applySecureFlag();' && ok "a reloaded page resets sensitiveScreen and FLAG_SECURE" || bad "a reloaded page resets sensitiveScreen and FLAG_SECURE"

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
method_body "$DA" 'public void requestNotifications()' | match_f 'selfNav = true;' && ok "requestNotifications marks selfNav around the permission prompt" || bad "requestNotifications marks selfNav around the permission prompt"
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
if method_body "$DA" 'protected void onPause()' | grep -F 'lockNow();' | match_f 'web != null'; then bad "onPause does not gate the lock on web != null" "web != null still guards lockNow() in onPause"; else ok "onPause does not gate the lock on web != null"; fi
if method_body "$DA" 'protected void onStop()' | grep -F 'lockNow();' | match_f 'web != null'; then bad "onStop does not gate the lock on web != null" "web != null still guards lockNow() in onStop"; else ok "onStop does not gate the lock on web != null"; fi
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
if [ -n "$qr_p1" ] && [ -n "$qr_p2" ] && [ -n "$qr_p3" ] && [ "$qr_p1" -lt "$qr_p2" ] && [ "$qr_p2" -lt "$qr_p3" ] && printf '%s\n' "$qr_pause" | match_f 'else if (!isFinishing() && !isChangingConfigurations())'; then ok "QrScanActivity.onPause marks a prompt-caused pause and reports only real background pauses"; else bad "QrScanActivity.onPause marks a prompt-caused pause and reports only real background pauses" "if(selfNav)=[$qr_p1] promptPaused=[$qr_p2] note=[$qr_p3]"; fi
if method_body "$MA" 'protected void onPause()' | grep -F 'DashboardActivity.noteAppBackgrounded();' | match_f '!selfNav'; then ok "MainActivity.onPause skips noteAppBackgrounded while its own child/Settings prompt is open"; else bad "MainActivity.onPause skips noteAppBackgrounded while its own child/Settings prompt is open" "the noteAppBackgrounded() call is not guarded by !selfNav"; fi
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
has "$WV" '.setUserAuthenticationRequired(false)' "the legacy v1 Keystore key keeps its non-auth-bound generation parameters"
lacks "$WV" 'not itself tied to user authentication' "WalletVault no longer claims the Keystore key is not user-auth-bound (R2)"
body_has "$DA" 'protected void onActivityResult(' 'WalletVault.armUnseal();' "DashboardActivity arms unseal only in the REQ_CRED result branch"
body_has "$DA" 'protected void onActivityResult(' 'WalletVault.disarmUnseal();' "DashboardActivity disarms unseal on every exit path"
ar_body="$(method_body "$DA" 'protected void onActivityResult(')"
cred_body="$(printf '%s\n' "$ar_body" | awk '/else if \(requestCode == REQ_CRED\)/ { f = 1 } f && !stop { print } f && /else if \(requestCode == REQ_UNLOCK\)/ { stop = 1 }')"
c_gate="$(printf '%s\n' "$cred_body" | line_of 'if (!pendingUnseal) return;')"
c_res="$(printf '%s\n' "$cred_body" | line_of 'if (resultCode != RESULT_OK) {')"
c_cb="$(printf '%s\n' "$cred_body" | line_of 'cb("unseal", false, "device lock was not confirmed");')"
c_ret=""
if [ -n "$c_res" ]; then c_ret="$(printf '%s\n' "$cred_body" | awk -v s="$c_res" 'NR > s && !p && $0 ~ /^[[:space:]]*return;/ { print NR; p = 1 }')"; fi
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
lacks "$UI" 'do not trigger it' "ui.js no longer says system prompts do not trigger the lock (R1)"
count_eq "$UI" 'app-launched system prompt' 2 "ui.js says returning from an app-launched system prompt re-locks (both device-lock descriptions, R1)"
has "$UI" 'own screens (Node screen, QR scanner) return without an extra lock' "ui.js says the app's own screens return without an extra lock (R1)"
has "$UI" 'disables all of this' "ui.js says turning the switch off disables all of the lock behaviour"
lacks "$UI" 'not tied to the screen lock' "ui.js no longer claims the Keystore key is not tied to the screen lock (R2)"
lacks "$UI" 'not tied to the device lock' "ui.js no longer claims the Keystore key is not tied to the device lock (R2)"
has "$UI" 'bound to the device lock' "ui.js states the saved passphrase is sealed by a Keystore key bound to the device lock (R2)"
has "$UI" 'changing the screen lock invalidates the saved passphrase' "ui.js states that changing the screen lock invalidates the saved passphrase (R2)"
has "$UI" 'saving asks for the device lock once' "ui.js states that saving asks for the device lock once (R2)"
# R2 follow-up: format-aware vault wording (v1 never claims device-lock binding; v2 adds the
# exact lock-change recovery order; the post-unlock v1 dialog asks to save again).
has "$UI" 'Changing the screen lock invalidates the saved passphrase: tap Unlock with device lock once (it reports the change and removes the unusable save) or Forget saved passphrase, then enter the passphrase and save it again — the wallet file is unaffected.' "ui.js gives the exact v2 lock-change recovery order"
has "$UI" 'The saved passphrase was sealed by an older version without device-lock binding. It is upgraded to a device-lock-bound key the next time you unlock with the device lock (or save it again). Changing the screen lock does not invalidate the old save.' "ui.js gives the v1 old-format wording (no binding claim)"
has "$UI" 'saved (old format — not yet bound to the device lock)' "ui.js labels a v1 saved passphrase as old format (not yet bound)"
has "$UI" 'Your saved passphrase uses the older format without device-lock binding. Save it again to bind it to the device lock?' "ui.js asks to save a v1 passphrase again after unlocking"
has "$UI" 'function nativeSealedFormat()' "ui.js has nativeSealedFormat()"
has "$UI" 'Z0Native.sealedFormat()' "ui.js reads the sealed format through Z0Native.sealedFormat()"
if grep -B1 -F 'public String sealedFormat()' "$DA" | match_f '@JavascriptInterface'; then ok "sealedFormat() is exposed as a @JavascriptInterface"; else bad "sealedFormat() is exposed as a @JavascriptInterface" "@JavascriptInterface not found above sealedFormat()"; fi

echo "== documentation claims (F038 / F067 / F091 / F092 / F2 / F3 / F15 / F19)"
lacks "$SEC" 'shown once during pairing' "SECURITY.md no longer claims the pairing output is shown once during pairing"
lacks "$SEC" 'unlocked by the device screen lock' "SECURITY.md no longer claims the Keystore key is unlocked by the device screen lock"
lacks "$SEC" 'not itself tied to user authentication' "SECURITY.md no longer claims the Keystore key is not user-auth-bound (R2)"
has "$SEC" 'redacted' "SECURITY.md states that tokens are redacted from log text"
has "$SEC" 'z0dash=' "SECURITY.md lists the session-cookie pattern that is redacted"
has "$SEC" 'FLAG_SECURE' "SECURITY.md documents the scoped FLAG_SECURE screen protection"
has "$SEC" 'setRecentsScreenshotEnabled(false)' "SECURITY.md documents Recents snapshot suppression on Android 13+"
has "$SEC" 'network security config' "SECURITY.md documents the loopback-only network security config"
has "$SEC" 'user-auth binding' "SECURITY.md documents Keystore user-auth binding for new seals"
has "$SEC" 'auth-bound' "SECURITY.md documents the auth-bound v2 Keystore key (R2)"
has "$SEC" 'setUserAuthenticationParameters(30' "SECURITY.md documents the API 30+ auth-bound key parameters (R2)"
has "$SEC" 'setUserAuthenticationValidityDurationSeconds(30)' "SECURITY.md documents the API 28-29 auth-bound validity duration (R2)"
has "$SEC" 'Legacy non-auth-bound v1 seals still open' "SECURITY.md states legacy v1 seals still open and migrate (R2)"
has "$SEC" 'within the 30-second validity window' "SECURITY.md records the 30 s window residual risk honestly (R2)"
has "$SEC" 'leaves the app' "SECURITY.md documents background locking when leaving the app"
has "$SEC" 'app-launched' "SECURITY.md documents the R1 re-lock after app-launched system prompts"
has "$SEC" 'SAF file picker, screen-lock confirmation, Settings or permission dialog' "SECURITY.md lists the system prompts that trigger the R1 re-lock"
has "$SEC" 'battery-optimisation prompt' "SECURITY.md includes the Node screen battery-optimisation Settings prompt (R1)"
has "$SEC" 'successful screen-lock confirmation' "SECURITY.md states a successful Keyguard confirmation counts as the authentication (R1)"
has "$SEC" 'cancelled or failed confirmation locks the dashboard' "SECURITY.md states a cancelled/failed confirmation locks the dashboard (R1)"
has "$SEC" 'own screens (the' "SECURITY.md states the app's own screens return without an extra lock (R1)"
has "$SEC" 'disables all of this when turned off' "SECURITY.md states the switch disables the lock behaviour (R1)"
has "$SEC" 'no secure lock screen, nothing can be required' "SECURITY.md states nothing can be required without a secure lock screen (R1)"
lacks "$SEC" 're-locked on return only when the screen turned off or the device locked' "SECURITY.md no longer carries the old F15 lock-on-return residual (R1)"
lacks "$SEC" 'do not trigger the background lock' "SECURITY.md no longer says system prompts do not trigger the lock (R1)"
has "$SEC" 'in `onPause()` and' "SECURITY.md documents FLAG_SECURE in onPause/onStop for Recents (R5)"
has "$SEC" 'best-effort timing on API 28–32' "SECURITY.md states the API 28-32 Recents timing honestly (R5)"
lacks "$SEC" 'it is set only while the dashboard is locked or' "SECURITY.md no longer says FLAG_SECURE is set only while locked or sensitive (R5)"
has "$SEC" 'survives an activity relaunch' "SECURITY.md states that the locked state survives an activity relaunch or process restart (F3)"
has "$SEC" 'Concurrent confirmations' "SECURITY.md states that concurrent passphrase confirmations are serialized (F7/F14)"
has "$SEC" 'Z0_NO_PAIRING_CODE_LOG' "SECURITY.md documents the Z0_NO_PAIRING_CODE_LOG hook (R4)"
has "$SEC" 'logs/z0d.log' "SECURITY.md says the pairing code is no longer written to logs/z0d.log (R4)"
has "$SEC" 'Show pairing code' "SECURITY.md names the legitimate fresh-auth Show pairing code workflow (R4)"
has "$SEC" 'vote_history_imported' "SECURITY.md documents the activation vote-history carry-over (R3)"
has "$SEC" 'votes.old' "SECURITY.md documents the .old vote journal carry-over (R3)"
has "$UG" 'leaves the app' "USER_GUIDE.md documents background locking when leaving the app"
has "$UG" 'app-launched system prompt' "USER_GUIDE.md documents the R1 re-lock after app-launched system prompts"
has "$UG" 'battery-optimisation Settings prompt' "USER_GUIDE.md includes the Node screen battery-optimisation Settings prompt (R1)"
has "$UG" 'successful screen-lock confirmation' "USER_GUIDE.md states a successful Keyguard confirmation counts as the authentication (R1)"
has "$UG" 'own screens (the Node screen and the' "USER_GUIDE.md states the app's own screens return without an extra lock (R1)"
has "$UG" 'all of this; if the device has no secure lock screen, nothing can be required' "USER_GUIDE.md states the switch disables all of the lock behaviour (R1)"
has "$UG" 'nothing can be required' "USER_GUIDE.md states nothing can be required without a secure lock screen (R1)"
lacks "$UG" 're-locked on return only when the screen turned off or the device locked' "USER_GUIDE.md no longer carries the old F15 lock-on-return residual (R1)"
lacks "$UG" 'do not trigger the lock' "USER_GUIDE.md no longer says system prompts do not trigger the lock (R1)"
has "$UG" 'protected on' "USER_GUIDE.md documents the background Recents protection (R5)"
has "$UG" '`onPause`/`onStop`' "USER_GUIDE.md names onPause/onStop for FLAG_SECURE (R5)"
has "$UG" 'bound to the device lock' "USER_GUIDE.md says the Keystore key is bound to the device lock (R2)"
has "$UG" 'lock invalidates the saved passphrase' "USER_GUIDE.md says changing the screen lock invalidates the saved passphrase (R2)"
lacks "$UG" 'not tied to the screen lock' "USER_GUIDE.md no longer says the Keystore key is not tied to the screen lock (R2)"
has "$UG" 'survives an activity relaunch' "USER_GUIDE.md states that the locked state survives an activity relaunch or process restart (F3)"
has "$UG" 'showing the voter pairing code' "USER_GUIDE.md lists showing the voter pairing code among the fresh-auth actions (F19)"
has "$UG" '5 free tries' "USER_GUIDE.md documents the confirmation throttle and lockout (F19)"
has "$UG" 'votes.old' "USER_GUIDE.md documents the vote-journal .old carry-over (R3)"
has "$TS" 'too many failed passphrase attempts; try again in N s' "TROUBLESHOOTING.md has a row for the confirmation lockout error (F19)"
has "$TS" 'run/wallet.authguard.json' "TROUBLESHOOTING.md explains where the throttle is persisted (F19)"
has "$TS" 'screen lock changed since the passphrase was saved' "TROUBLESHOOTING.md has a row for the saved passphrase invalidated by a screen-lock change (R2)"
has "$TS" 'Z0_NO_PAIRING_CODE_LOG' "TROUBLESHOOTING.md documents the pairing-code log hook (R4)"
has "$AR" 'RelockPolicy' "ARCHITECTURE.md documents RelockPolicy in the DashboardActivity row (R1)"
has "$AR" 'z0-wallet-unlock-v2' "ARCHITECTURE.md documents the auth-bound v2 alias in the WalletVault row (R2)"
has "$AR" 'backgroundSecure' "ARCHITECTURE.md documents backgroundSecure FLAG_SECURE (R5)"
has "$RC" 'Z0_NO_PAIRING_CODE_LOG' "RECOVERY.md documents the pairing-code log hook (R4)"
has "$RC" 'vote_history_imported' "RECOVERY.md documents the activation vote-history carry-over (R3)"
has "$RC" 'imports' "RECOVERY.md explains what the new journal imports from votes.old (R3)"

echo "== R1: re-lock after system prompts (RelockPolicy)"
if [ -f "$RP" ]; then ok "app/src/com/gabara/z0node/RelockPolicy.java exists"; else bad "app/src/com/gabara/z0node/RelockPolicy.java exists" "file missing"; fi
has "$RP" 'static boolean shouldLockAfterPrompt(boolean externalPrompt, boolean credentialJustConfirmed, boolean locked, boolean lockEnabled, boolean deviceSecure)' "RelockPolicy exposes shouldLockAfterPrompt(5 booleans)"
has "$RP" 'return externalPrompt && !credentialJustConfirmed && !locked && lockEnabled && deviceSecure;' "RelockPolicy locks unless a Keyguard confirmation just succeeded (and only when unlocked/enabled/secure)"
if [ -f "$RP" ] && match_e '^import android\.' "$RP"; then bad "RelockPolicy has no Android imports (host-testable)" "android import found"; else ok "RelockPolicy has no Android imports (host-testable)"; fi
has "$DA" 'private boolean externalPrompt = false;' "DashboardActivity tracks externalPrompt"
has "$DA" 'private boolean promptAuthOk = false;' "DashboardActivity tracks promptAuthOk"
has "$DA" 'private static volatile boolean pendingPromptReauth = false;' "DashboardActivity has the pendingPromptReauth hook"
has "$DA" 'static void notePromptReauth()' "DashboardActivity exposes notePromptReauth()"
body_has "$DA" 'static void notePromptReauth()' 'pendingPromptReauth = true;' "notePromptReauth() sets pendingPromptReauth"
has "$DA" 'private boolean isExternalIntent(Intent i)' "DashboardActivity classifies external intents"
body_has "$DA" 'private boolean isExternalIntent(Intent i)' 'cn == null || !getPackageName().equals(cn.getPackageName())' "isExternalIntent treats only explicit same-package components as in-app"
body_has "$DA" 'private void startChildForResult(Intent' 'externalPrompt = true;' "startChildForResult marks an external system prompt"
body_has "$DA" 'private void startChildForResult(Intent' 'if (external) {' "startChildForResult only marks external intents as prompts"
body_has "$DA" 'private void startChildForResult(Intent' 'externalPrompt = prevExternal;' "startChildForResult restores externalPrompt when the launch fails"
body_has "$DA" 'private void startChildForResult(Intent' 'persistPromptPending(true);' "startChildForResult persists the pending prompt marker for an external prompt"
body_has "$DA" 'private void startChildForResult(Intent' 'persistPromptPending(prevExternal);' "startChildForResult restores the persisted prompt marker when the launch fails"
body_has "$DA" 'private void startChild(Intent' 'externalPrompt = true;' "startChild marks external Settings intents as prompts (MainActivity stays in-app)"
body_has "$DA" 'private void startChild(Intent' 'if (external) {' "startChild only marks external intents as prompts"
body_has "$DA" 'private void startChild(Intent' 'externalPrompt = prevExternal;' "startChild restores externalPrompt when the launch fails"
body_has "$DA" 'private void startChild(Intent' 'persistPromptPending(true);' "startChild persists the pending prompt marker for an external prompt"
body_has "$DA" 'private void startChild(Intent' 'persistPromptPending(prevExternal);' "startChild restores the persisted prompt marker when the launch fails"
rn_body="$(method_body "$DA" 'public void requestNotifications()')"
rn_ext="$(printf '%s\n' "$rn_body" | line_of 'externalPrompt = true;')"
rn_p1="$(printf '%s\n' "$rn_body" | line_of 'persistPromptPending(true);')"
rn_req="$(printf '%s\n' "$rn_body" | line_of 'requestPermissions(')"
rn_clr="$(printf '%s\n' "$rn_body" | line_of 'externalPrompt = false;')"
rn_p0="$(printf '%s\n' "$rn_body" | line_of 'persistPromptPending(false);')"
if [ -n "$rn_ext" ] && [ -n "$rn_p1" ] && [ -n "$rn_req" ] && [ -n "$rn_clr" ] && [ -n "$rn_p0" ] && [ "$rn_ext" -lt "$rn_p1" ] && [ "$rn_p1" -lt "$rn_req" ] && [ "$rn_req" -lt "$rn_clr" ] && [ "$rn_clr" -lt "$rn_p0" ]; then ok "requestNotifications marks externalPrompt + persists the prompt pending before requestPermissions and resets both in the catch"; else bad "requestNotifications marks externalPrompt + persists the prompt pending before requestPermissions and resets both in the catch" "ext=[$rn_ext] persist=[$rn_p1] req=[$rn_req] clr=[$rn_clr] clear-flag=[$rn_p0]"; fi
# R1 follow-up: prompt_pending persistence helpers (same z0node_lock file).
has "$DA" 'private static final String PROMPT_PENDING_PREF_KEY = "prompt_pending";' "DashboardActivity persists the prompt marker under the prompt_pending key"
has "$DA" 'private void persistPromptPending(boolean on)' "DashboardActivity has persistPromptPending(boolean)"
has "$DA" 'private boolean consumePersistedPromptPending()' "DashboardActivity has consumePersistedPromptPending()"
body_has "$DA" 'private boolean consumePersistedPromptPending()' 'getBoolean(PROMPT_PENDING_PREF_KEY, false)' "consumePersistedPromptPending reads the persisted marker"
body_has "$DA" 'private boolean consumePersistedPromptPending()' 'putBoolean(PROMPT_PENDING_PREF_KEY, false)' "consumePersistedPromptPending clears the persisted marker in the same step"
body_has "$DA" 'private void persistPromptPending(boolean on)' 'getSharedPreferences(LOCK_PREFS, MODE_PRIVATE)' "the prompt marker lives in the z0node_lock SharedPreferences file"
ar_body="$(method_body "$DA" 'protected void onActivityResult(')"
# R1/RESULT code list: the promptAuthOk condition must equal EXACTLY the eight Keyguard codes —
# extract every REQ_ token from the condition and compare the sorted list (a regression adding
# "|| requestCode == REQ_BACKUP_EXPORT" or any other code fails).
cond_src="$(printf '%s\n' "$ar_body" | awk '/if \(resultCode == RESULT_OK/ { f = 1 } f && !stop { print } f && /\)\)[[:space:]]*\{/ { stop = 1 }')"
cond_got="$(printf '%s\n' "$cond_src" | grep -oE 'REQ_[A-Z_]+' | sort -u | tr '\n' ' ' | sed 's/ $//')"
cond_want="REQ_BACKUP_EXPORT_CRED REQ_CRED REQ_RECOVER REQ_RECOVERY_CRED REQ_RESTORE_ACTIVATE REQ_SEAL REQ_TOKEN REQ_UNLOCK"
cond_next="$(printf '%s\n' "$ar_body" | awk '/if \(resultCode == RESULT_OK/ { f = 1 } f && !stop && /\)\)[[:space:]]*\{/ { getline; print; stop = 1 }')"
if [ -n "$cond_src" ] && printf '%s\n' "$cond_src" | match_f 'resultCode == RESULT_OK' && printf '%s\n' "$cond_src" | match_f 'requestCode == REQ_' && [ "$cond_got" = "$cond_want" ] && printf '%s\n' "$cond_next" | match_f 'promptAuthOk = true;'; then ok "onActivityResult marks promptAuthOk on RESULT_OK for exactly the eight Keyguard codes (condition token set equals the expected eight; not scan/SAF pickers, no extra REQ_ code)"; else bad "onActivityResult marks promptAuthOk on RESULT_OK for exactly the eight Keyguard codes (condition token set equals the expected eight; not scan/SAF pickers, no extra REQ_ code)" "got=[$cond_got] want=[$cond_want] next=[$cond_next]"; fi
resume_body="$(method_body "$DA" 'protected void onResume()')"
r_pers="$(printf '%s\n' "$resume_body" | line_of 'boolean persistedPending = consumePersistedPromptPending();')"
r_ext="$(printf '%s\n' "$resume_body" | line_of 'boolean wasExternal = externalPrompt || persistedPending;')"
r_extclr="$(printf '%s\n' "$resume_body" | line_of 'externalPrompt = false;')"
r_auth="$(printf '%s\n' "$resume_body" | line_of 'boolean authOk = promptAuthOk;')"
r_authclr="$(printf '%s\n' "$resume_body" | line_of 'promptAuthOk = false;')"
r_pre="$(printf '%s\n' "$resume_body" | line_of 'boolean promptReauth = pendingPromptReauth;')"
r_preclr="$(printf '%s\n' "$resume_body" | line_of 'pendingPromptReauth = false;')"
r_pol="$(printf '%s\n' "$resume_body" | line_of 'if (RelockPolicy.shouldLockAfterPrompt(wasExternal || promptReauth, authOk, locked, lockEnabled(), WalletVault.deviceSecure(this))) lockNow();')"
r_webnull="$(printf '%s\n' "$resume_body" | line_of 'if (web == null) return;')"
r_bg="$(printf '%s\n' "$resume_body" | line_of 'backgroundSecure = false;')"
r_flag="$(printf '%s\n' "$resume_body" | line_of 'applySecureFlag();')"
if [ -n "$r_pers" ] && [ -n "$r_ext" ] && [ -n "$r_extclr" ] && [ -n "$r_auth" ] && [ -n "$r_authclr" ] && [ -n "$r_pre" ] && [ -n "$r_preclr" ] && [ -n "$r_pol" ] && [ -n "$r_webnull" ] \
   && [ "$r_pers" -lt "$r_ext" ] && [ "$r_ext" -lt "$r_extclr" ] && [ "$r_auth" -lt "$r_authclr" ] && [ "$r_pre" -lt "$r_preclr" ] && [ "$r_pol" -lt "$r_webnull" ] \
   && [ "$r_bg" -lt "$r_webnull" ]; then
  ok "onResume reads+clears the persisted prompt marker, ORs it into wasExternal, consumes promptAuthOk/pendingPromptReauth and applies RelockPolicy before the web == null return"
else
  bad "onResume reads+clears the persisted prompt marker, ORs it into wasExternal, consumes promptAuthOk/pendingPromptReauth and applies RelockPolicy before the web == null return" "pers=[$r_pers] ext=[$r_ext/$r_extclr] auth=[$r_auth/$r_authclr] pre=[$r_pre/$r_preclr] policy=[$r_pol] webnull=[$r_webnull] bg=[$r_bg]"
fi
if [ -n "$r_pol" ] && [ -n "$r_flag" ] && [ "$r_pol" -lt "$r_flag" ]; then ok "onResume re-evaluates FLAG_SECURE after the lock decisions (R5)"; else bad "onResume re-evaluates FLAG_SECURE after the lock decisions (R5)" "policy=[$r_pol] applySecureFlag=[$r_flag]"; fi
# R1 follow-up: MainActivity persists battery_prompt_pending (same z0node_lock file) across
# activity relaunch / process death while the battery-optimisation Settings prompt is open.
has "$MA" 'private static final String BATTERY_PROMPT_PREF_KEY = "battery_prompt_pending";' "MainActivity persists the battery prompt marker under battery_prompt_pending"
has "$MA" '"z0node_lock"' "MainActivity uses the z0node_lock SharedPreferences file"
has "$MA" 'private void persistBatteryPrompt(boolean on)' "MainActivity has persistBatteryPrompt(boolean)"
has "$MA" 'private boolean consumeBatteryPrompt()' "MainActivity has consumeBatteryPrompt()"
body_has "$MA" 'private boolean consumeBatteryPrompt()' 'getBoolean(BATTERY_PROMPT_PREF_KEY, false)' "consumeBatteryPrompt reads the persisted marker"
body_has "$MA" 'private boolean consumeBatteryPrompt()' 'putBoolean(BATTERY_PROMPT_PREF_KEY, false)' "consumeBatteryPrompt clears the persisted marker in the same step"
body_has "$MA" 'protected void onResume()' 'if (consumeBatteryPrompt()) DashboardActivity.notePromptReauth();' "MainActivity.onResume reports the battery-exemption prompt return to the dashboard"
ma_batt="$(method_body "$MA" 'private void requestBatteryExemption()')"
mb_set1="$(printf '%s\n' "$ma_batt" | line_of 'persistBatteryPrompt(true);')"
mb_start1="$(printf '%s\n' "$ma_batt" | line_of 'startActivity(')"
mb_clears="$(printf '%s\n' "$ma_batt" | grep -Fc 'persistBatteryPrompt(false);' || true)"
if [ -n "$mb_set1" ] && [ -n "$mb_start1" ] && [ "$mb_set1" -lt "$mb_start1" ] && [ "$(printf '%s\n' "$ma_batt" | grep -Fc 'persistBatteryPrompt(true);' || true)" = "2" ] && [ "$mb_clears" = "1" ]; then
  # both the primary and the fallback launch mark the persisted prompt before startActivity
  ml="$(printf '%s\n' "$ma_batt" | grep -n -F 'persistBatteryPrompt(true);' | cut -d: -f1 | tr '\n' ' ')"
  sl="$(printf '%s\n' "$ma_batt" | grep -n -F 'startActivity(' | cut -d: -f1 | tr '\n' ' ')"
  set -- $ml $sl
  if [ "$#" -eq 4 ] && [ "$1" -lt "$3" ] && [ "$3" -lt "$2" ] && [ "$2" -lt "$4" ]; then ok "requestBatteryExemption persists the prompt marker before both the primary and the fallback Settings launch and clears it on failure"; else bad "requestBatteryExemption persists the prompt marker before both the primary and the fallback Settings launch and clears it on failure" "persist lines [$ml] start lines [$sl]"; fi
else
  bad "requestBatteryExemption persists the prompt marker before both the primary and the fallback Settings launch and clears it on failure" "persist=[$(printf '%s\n' "$ma_batt" | grep -n -F 'persistBatteryPrompt' | tr '\n' ' ')] start=[$mb_start1]"
fi
ma_actions="$(method_body "$MA" 'private View buildActions()')"
if printf '%s\n' "$ma_actions" | match_f 'persistBatteryPrompt'; then bad "control panel / reload launches do not mark the battery prompt pending" "persistBatteryPrompt found in buildActions"; else ok "control panel / reload launches do not mark the battery prompt pending"; fi
count_eq "$MA" 'persistBatteryPrompt(true);' 2 "only the two battery Settings launches persist battery_prompt_pending=true"
lacks "$MA" 'promptReauthPending' "MainActivity has no in-memory promptReauthPending left (replaced by the persisted marker)"
ma_res="$(method_body "$MA" 'protected void onResume()')"
mr_a="$(printf '%s\n' "$ma_res" | line_of 'if (consumeBatteryPrompt()) DashboardActivity.notePromptReauth();')"
mr_b="$(printf '%s\n' "$ma_res" | line_of 'super.onResume();')"
if [ -n "$mr_a" ] && [ -n "$mr_b" ] && [ "$mr_b" -lt "$mr_a" ]; then ok "MainActivity.onResume notes the re-auth only when the persisted battery prompt marker was set (returning from the Node screen normally never sets it)"; else bad "MainActivity.onResume notes the re-auth only when the persisted battery prompt marker was set (returning from the Node screen normally never sets it)" "super=[$mr_b] note=[$mr_a]"; fi
# R1 follow-up (finding 5): the QR scanner's CAMERA permission dialog reports a prompt return.
qr_res="$(method_body "$QR" 'public void onRequestPermissionsResult(')"
qr_note="$(printf '%s\n' "$qr_res" | line_of 'if (promptPaused) DashboardActivity.notePromptReauth();')"
qr_sn="$(printf '%s\n' "$qr_res" | line_of 'selfNav = false;')"
qr_pp="$(printf '%s\n' "$qr_res" | line_of 'promptPaused = false;')"
if [ -n "$qr_note" ] && [ -n "$qr_sn" ] && [ -n "$qr_pp" ] && [ "$qr_note" -lt "$qr_sn" ] && [ "$qr_note" -lt "$qr_pp" ]; then ok "QrScanActivity reports the CAMERA permission prompt return (only when promptPaused) before clearing the flags"; else bad "QrScanActivity reports the CAMERA permission prompt return (only when promptPaused) before clearing the flags" "note=[$qr_note] selfNav=[$qr_sn] promptPaused=[$qr_pp]"; fi
if [ -f "$DA" ] && match_e 'startActivity\(' "$DA" && [ "$(grep -c 'startActivity(' "$DA")" = 1 ]; then ok "startActivity( still appears only inside startChild"; else bad "startActivity( still appears only inside startChild" "count=$(grep -c 'startActivity(' "$DA" 2>/dev/null)"; fi

echo "== R2: auth-bound Keystore vault (VaultPolicy, WalletVault v2, REQ_SEAL)"
if [ -f "$VP" ]; then ok "app/src/com/gabara/z0node/VaultPolicy.java exists"; else bad "app/src/com/gabara/z0node/VaultPolicy.java exists" "file missing"; fi
if [ -f "$VP" ] && match_e '^import android\.' "$VP"; then bad "VaultPolicy has no Android imports (host-testable)" "android import found"; else ok "VaultPolicy has no Android imports (host-testable)"; fi
has "$VP" 'static final String PREFIX_V1 = "v1:";' "VaultPolicy defines PREFIX_V1 v1:"
has "$VP" 'static final String PREFIX_V2 = "v2:";' "VaultPolicy defines PREFIX_V2 v2:"
has "$VP" 'static final String ALIAS_V1 = "z0-wallet-unlock-v1";' "VaultPolicy defines the legacy alias z0-wallet-unlock-v1"
has "$VP" 'static final String ALIAS_V2 = "z0-wallet-unlock-v2";' "VaultPolicy defines the auth-bound alias z0-wallet-unlock-v2"
has "$VP" 'static String formatOf(String content)' "VaultPolicy has formatOf"
has "$VP" 'static String aliasFor(String format)' "VaultPolicy has aliasFor"
body_has "$VP" 'static boolean isAuthBound(String format)' 'return "v2".equals(format);' "isAuthBound is true only for v2"
has "$VP" 'static boolean looksComplete(String content)' "VaultPolicy has looksComplete"
has "$WV" 'private static final String ALIAS_V1 = VaultPolicy.ALIAS_V1;' "WalletVault uses VaultPolicy.ALIAS_V1"
has "$WV" 'private static final String ALIAS_V2 = VaultPolicy.ALIAS_V2;' "WalletVault uses VaultPolicy.ALIAS_V2"
has "$WV" 'private static final String PREFIX_V2 = VaultPolicy.PREFIX_V2;' "WalletVault uses VaultPolicy.PREFIX_V2"
has "$WV" 'private static final int AUTH_VALIDITY_SECONDS = 30;' "WalletVault sets the auth validity to 30 s"
has "$WV" 'static final class AuthRequiredException extends Exception' "WalletVault has a distinct AuthRequiredException"
has "$WV" '"device lock confirmation required before saving the passphrase"' "seal maps UserNotAuthenticatedException to the AuthRequiredException message"
has "$WV" 'private static final String INVALIDATED_MSG = "the screen lock changed since the passphrase was saved — enter the passphrase and save it again";' "WalletVault gives the short invalidated-key guidance message"
has "$WV" 'private static final String NOT_ACCEPTED_MSG = "the device lock was not accepted for the saved passphrase — try again or enter the passphrase";' "WalletVault gives the short not-accepted guidance message"
has "$WV" 'private static final String RETRY_MSG = "the saved passphrase could not be opened by the device lock right now — try again, or enter the passphrase";' "WalletVault gives the retry guidance message (generic Keystore failure keeps the file)"
has "$WV" 'private static final String KEY_UNUSABLE_MSG = "the device-lock key is unusable — clear the saved passphrase and save it again";' "WalletVault gives the short key-unusable guidance message"
# R2 follow-up: the VaultPolicy helpers are used in production (not dead code).
has "$WV" 'String format = VaultPolicy.formatOf(s);' "WalletVault uses VaultPolicy.formatOf"
has "$WV" 'if (format.isEmpty()) throw new IllegalStateException("unrecognised sealed passphrase file");' "WalletVault keeps the unrecognised-file message when formatOf is empty"
has "$WV" 'if (!VaultPolicy.looksComplete(s)) throw new IllegalStateException("damaged sealed passphrase file");' "WalletVault uses VaultPolicy.looksComplete as the unseal pre-check with the damaged-file message"
has "$WV" 'if (VaultPolicy.isAuthBound(format)) return decryptV2(f, iv, ct);' "WalletVault chooses the v2 decrypt branch through VaultPolicy.isAuthBound"
has "$WV" 'deleteAlias(VaultPolicy.aliasFor("v2"));' "WalletVault deletes the v2 alias through VaultPolicy.aliasFor"
has "$WV" 'deleteAlias(VaultPolicy.aliasFor("v1"));' "WalletVault deletes the v1 alias through VaultPolicy.aliasFor"
body_has "$WV" 'static SecretKey keyV1(boolean create)' 'new KeyGenParameterSpec.Builder(ALIAS_V1' "keyV1 uses the legacy alias"
body_has "$WV" 'static SecretKey keyV1(boolean create)' '.setUserAuthenticationRequired(false)' "keyV1 keeps the legacy non-auth-bound generation parameters"
k2="$(method_body "$WV" 'static SecretKey keyV2(boolean create)')"
# R2 key-parameter contract for BOTH key builders.
key_params_ok() { printf '%s\n' "$1" | match_f '.setBlockModes(KeyProperties.BLOCK_MODE_GCM)' && printf '%s\n' "$1" | match_f '.setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)' && printf '%s\n' "$1" | match_f '.setKeySize(256)' && printf '%s\n' "$1" | match_f '.setRandomizedEncryptionRequired(true)'; }
k1_body="$(method_body "$WV" 'static SecretKey keyV1(boolean create)')"
if key_params_ok "$k1_body"; then ok "keyV1 builder sets GCM, no padding, 256-bit key and randomized encryption required"; else bad "keyV1 builder sets GCM, no padding, 256-bit key and randomized encryption required" "keyV1 missing a KeyGen parameter"; fi
if key_params_ok "$k2"; then ok "keyV2 builder sets GCM, no padding, 256-bit key and randomized encryption required"; else bad "keyV2 builder sets GCM, no padding, 256-bit key and randomized encryption required" "keyV2 missing a KeyGen parameter"; fi
if printf '%s\n' "$k2" | match_f 'new KeyGenParameterSpec.Builder(ALIAS_V2' && printf '%s\n' "$k2" | match_f '.setUserAuthenticationRequired(true)' && printf '%s\n' "$k2" | match_f 'if (Build.VERSION.SDK_INT >= 30) {' && printf '%s\n' "$k2" | match_f 'b.setUserAuthenticationParameters(AUTH_VALIDITY_SECONDS, KeyProperties.AUTH_DEVICE_CREDENTIAL | KeyProperties.AUTH_BIOMETRIC_STRONG);' && printf '%s\n' "$k2" | match_f '} else {' && printf '%s\n' "$k2" | match_f 'b.setUserAuthenticationValidityDurationSeconds(AUTH_VALIDITY_SECONDS);'; then ok "keyV2 is auth-bound: setUserAuthenticationRequired(true), API 30+ setUserAuthenticationParameters(30, DEVICE_CREDENTIAL|BIOMETRIC_STRONG), API 28-29 validity 30 s"; else bad "keyV2 is auth-bound: setUserAuthenticationRequired(true), API 30+ setUserAuthenticationParameters(30, DEVICE_CREDENTIAL|BIOMETRIC_STRONG), API 28-29 validity 30 s" "keyV2 body missing a piece"; fi
k2_api30="$(printf '%s\n' "$k2" | line_of 'if (Build.VERSION.SDK_INT >= 30) {')"
k2_params="$(printf '%s\n' "$k2" | line_of 'b.setUserAuthenticationParameters(AUTH_VALIDITY_SECONDS, KeyProperties.AUTH_DEVICE_CREDENTIAL')"
k2_else="$(printf '%s\n' "$k2" | line_of '} else {')"
k2_dur="$(printf '%s\n' "$k2" | line_of 'b.setUserAuthenticationValidityDurationSeconds(AUTH_VALIDITY_SECONDS);')"
if [ -n "$k2_api30" ] && [ -n "$k2_params" ] && [ -n "$k2_else" ] && [ -n "$k2_dur" ] && [ "$k2_api30" -lt "$k2_params" ] && [ "$k2_params" -lt "$k2_else" ] && [ "$k2_else" -lt "$k2_dur" ]; then ok "keyV2 guards setUserAuthenticationParameters inside the API 30+ branch and the validity duration inside the else branch"; else bad "keyV2 guards setUserAuthenticationParameters inside the API 30+ branch and the validity duration inside the else branch" "api30=[$k2_api30] params=[$k2_params] else=[$k2_else] dur=[$k2_dur]"; fi
k2_get="$(printf '%s\n' "$k2" | line_of 'ks.getKey(ALIAS_V2, null)')"
k2_catch="$(printf '%s\n' "$k2" | line_of 'catch (Exception e)')"
k2_del="$(printf '%s\n' "$k2" | line_of 'deleteAlias(ALIAS_V2);')"
k2_gen="$(printf '%s\n' "$k2" | line_of 'new KeyGenParameterSpec.Builder(ALIAS_V2')"
if [ -n "$k2_get" ] && [ -n "$k2_catch" ] && [ -n "$k2_del" ] && [ -n "$k2_gen" ] && [ "$k2_get" -lt "$k2_catch" ] && [ "$k2_catch" -lt "$k2_del" ] && [ "$k2_del" -lt "$k2_gen" ] && printf '%s\n' "$k2" | match_f 'if (!create) throw e;' && printf '%s\n' "$k2" | match_f 'if (!create) return null;'; then ok "keyV2 recovers from an unusable existing alias: getKey is wrapped, create=true deletes the alias and generates a new key, create=false propagates the Keystore error"; else bad "keyV2 recovers from an unusable existing alias: getKey is wrapped, create=true deletes the alias and generates a new key, create=false propagates the Keystore error" "get=[$k2_get] catch=[$k2_catch] del=[$k2_del] gen=[$k2_gen]"; fi
seal_b="$(method_body "$WV" 'static void seal(File f, String passphrase)')"
if printf '%s\n' "$seal_b" | match_f 'SecretKey k = keyV2(true);' && printf '%s\n' "$seal_b" | match_f 'catch (UserNotAuthenticatedException e)' && printf '%s\n' "$seal_b" | match_f 'throw new AuthRequiredException("device lock confirmation required before saving the passphrase", e);' && printf '%s\n' "$seal_b" | match_f 'catch (KeyPermanentlyInvalidatedException e)' && printf '%s\n' "$seal_b" | match_f 'c = reinitEncryptAfterKeyReset();' && printf '%s\n' "$seal_b" | match_f 'throw new IllegalStateException(KEY_UNUSABLE_MSG, e);' && printf '%s\n' "$seal_b" | match_f 'writeAtomic(f, PREFIX_V2 +' && printf '%s\n' "$seal_b" | match_f 'deleteAlias(ALIAS_V1);'; then ok "seal encrypts with the v2 key, maps UserNotAuthenticatedException to AuthRequiredException, retries once after a key reset, maps other failures to KeyUnusable, writes v2:<iv>:<ct> and deletes the legacy v1 alias"; else bad "seal encrypts with the v2 key, maps UserNotAuthenticatedException to AuthRequiredException, retries once after a key reset, maps other failures to KeyUnusable, writes v2:<iv>:<ct> and deletes the legacy v1 alias" "seal body missing a piece"; fi
seal_auth_line="$(printf '%s\n' "$seal_b" | line_of 'throw new AuthRequiredException(')"
seal_write_line="$(printf '%s\n' "$seal_b" | line_of 'writeAtomic(f, PREFIX_V2 +')"
seal_v1del_line="$(printf '%s\n' "$seal_b" | line_of 'deleteAlias(ALIAS_V1);')"
if [ -n "$seal_auth_line" ] && [ -n "$seal_write_line" ] && [ "$seal_auth_line" -lt "$seal_write_line" ]; then ok "seal refuses before writing anything when the Keystore requires authentication"; else bad "seal refuses before writing anything when the Keystore requires authentication" "auth=[$seal_auth_line] write=[$seal_write_line]"; fi
if [ -n "$seal_write_line" ] && [ -n "$seal_v1del_line" ] && [ "$seal_write_line" -lt "$seal_v1del_line" ]; then ok "seal deletes the legacy v1 alias only AFTER writeAtomic succeeds"; else bad "seal deletes the legacy v1 alias only AFTER writeAtomic succeeds" "write=[$seal_write_line] deletev1=[$seal_v1del_line]"; fi
if [ "$(printf '%s\n' "$seal_b" | grep -Fc 'reinitEncryptAfterKeyReset();' || true)" = "2" ]; then ok "seal retries the encrypt init once per failure path (invalidated-key catch and generic invalidated/unloadable catch)"; else bad "seal retries the encrypt init once per failure path (invalidated-key catch and generic invalidated/unloadable catch)" "reinit calls=$(printf '%s\n' "$seal_b" | grep -Fc 'reinitEncryptAfterKeyReset();' || true)"; fi
re_body="$(method_body "$WV" 'private static Cipher reinitEncryptAfterKeyReset()')"
re_del="$(printf '%s\n' "$re_body" | line_of 'deleteAlias(ALIAS_V2);')"
re_key="$(printf '%s\n' "$re_body" | line_of 'SecretKey k = keyV2(true);')"
if [ -n "$re_del" ] && [ -n "$re_key" ] && [ "$re_del" -lt "$re_key" ] && printf '%s\n' "$re_body" | match_f 'retry.init(Cipher.ENCRYPT_MODE, k);' && printf '%s\n' "$re_body" | match_f 'throw new AuthRequiredException("device lock confirmation required before saving the passphrase", e);' && printf '%s\n' "$re_body" | match_f 'throw new IllegalStateException(KEY_UNUSABLE_MSG, e);'; then ok "reinitEncryptAfterKeyReset deletes the v2 alias, regenerates the key and retries init once; UserNotAuthenticated -> AuthRequired, anything else -> KEY_UNUSABLE_MSG"; else bad "reinitEncryptAfterKeyReset deletes the v2 alias, regenerates the key and retries init once; UserNotAuthenticated -> AuthRequired, anything else -> KEY_UNUSABLE_MSG" "del=[$re_del] key=[$re_key]"; fi
un_body="$(method_body "$WV" 'static String unseal(File f)')"
u_arm="$(printf '%s\n' "$un_body" | line_of 'unsealArmed = false;')"
u_read="$(printf '%s\n' "$un_body" | line_of 'String s = read(f);')"
u_dec="$(printf '%s\n' "$un_body" | line_of 'c.init(Cipher.DECRYPT_MODE')"
if [ -n "$u_arm" ] && [ -n "$u_read" ] && [ -n "$u_dec" ] && [ "$u_arm" -lt "$u_read" ] && [ "$u_arm" -lt "$u_dec" ]; then ok "unseal consumes the single-use arm before reading or decrypting"; else bad "unseal consumes the single-use arm before reading or decrypting" "arm=[$u_arm] read=[$u_read] dec=[$u_dec]"; fi
u_try="$(printf '%s\n' "$un_body" | line_of 'try {')"
u_mig="$(printf '%s\n' "$un_body" | line_of 'seal(f, pass);')"
u_catch="$(printf '%s\n' "$un_body" | line_of 'catch (Throwable ignored)')"
if printf '%s\n' "$un_body" | match_f 'String format = VaultPolicy.formatOf(s);' && printf '%s\n' "$un_body" | match_f 'if (format.isEmpty()) throw new IllegalStateException("unrecognised sealed passphrase file");' && printf '%s\n' "$un_body" | match_f 'if (!VaultPolicy.looksComplete(s)) throw new IllegalStateException("damaged sealed passphrase file");' && printf '%s\n' "$un_body" | match_f 'if (VaultPolicy.isAuthBound(format)) return decryptV2(f, iv, ct);' && printf '%s\n' "$un_body" | match_f 'c.init(Cipher.DECRYPT_MODE, keyV1(false), new GCMParameterSpec(128, iv));' && printf '%s\n' "$un_body" | match_f 'seal(f, pass);' && [ -n "$u_try" ] && [ -n "$u_mig" ] && [ -n "$u_catch" ] && [ "$u_try" -lt "$u_mig" ] && [ "$u_mig" -lt "$u_catch" ] && [ "$((u_catch - u_mig))" -le 3 ]; then ok "unseal keeps the legacy v1 path and migrates to v2 inside a try whose catch (Throwable ignored) follows it"; else bad "unseal keeps the legacy v1 path and migrates to v2 inside a try whose catch (Throwable ignored) follows it" "try=[$u_try] seal=[$u_mig] catch=[$u_catch]"; fi
v2_body="$(method_body "$WV" 'private static String decryptV2(File f, byte[] iv, byte[] ct)')"
una_blk="$(printf '%s\n' "$v2_body" | awk '/catch \(UserNotAuthenticatedException/ { f = 1 } f && !stop { print } f && /NOT_ACCEPTED_MSG/ { stop = 1 }')"
if printf '%s\n' "$una_blk" | match_f 'throw new IllegalStateException(NOT_ACCEPTED_MSG, e);' && ! printf '%s\n' "$una_blk" | match_f 'dropUnusableV2'; then ok "v2 UserNotAuthenticatedException keeps the sealed file and throws the not-accepted guidance"; else bad "v2 UserNotAuthenticatedException keeps the sealed file and throws the not-accepted guidance" "block=[$una_blk]"; fi
kp_blk="$(printf '%s\n' "$v2_body" | awk '/catch \(KeyPermanentlyInvalidatedException e\)/ { f = 1 } f && !stop { print } f && /INVALIDATED_MSG/ { stop = 1 }')"
if printf '%s\n' "$kp_blk" | match_f 'dropUnusableV2(f);' && printf '%s\n' "$kp_blk" | match_f 'throw new IllegalStateException(INVALIDATED_MSG, e);'; then ok "v2 init/doFinal KeyPermanentlyInvalidatedException drops the unusable vault with the invalidated guidance"; else bad "v2 init/doFinal KeyPermanentlyInvalidatedException drops the unusable vault with the invalidated guidance" "block=[$kp_blk]"; fi
key_blk="$(printf '%s\n' "$v2_body" | awk '/k = keyV2\(false\);/ { f = 1 } f && !stop { print } f && /if \(k == null\)/ { stop = 1 }')"
kb_if="$(printf '%s\n' "$key_blk" | line_of 'if (isPermanentInvalidation(e)) {')"
kb_inv="$(printf '%s\n' "$key_blk" | line_of 'throw new IllegalStateException(INVALIDATED_MSG, e);')"
kb_retry="$(printf '%s\n' "$key_blk" | line_of 'throw new IllegalStateException(RETRY_MSG, e);')"
if [ -n "$kb_if" ] && [ -n "$kb_inv" ] && [ -n "$kb_retry" ] && [ "$kb_if" -lt "$kb_inv" ] && [ "$kb_inv" -lt "$kb_retry" ] && printf '%s\n' "$key_blk" | match_f 'catch (Exception e)' && printf '%s\n' "$key_blk" | match_f 'dropUnusableV2(f);'; then ok "decryptV2 keeps the saved passphrase on a generic Keystore failure (RETRY_MSG) and drops it only on a permanent invalidation (INVALIDATED_MSG)"; else bad "decryptV2 keeps the saved passphrase on a generic Keystore failure (RETRY_MSG) and drops it only on a permanent invalidation (INVALIDATED_MSG)" "if=[$kb_if] inv=[$kb_inv] retry=[$kb_retry]"; fi
kn_blk="$(printf '%s\n' "$v2_body" | awk '/if \(k == null\)/ { f = 1 } f && !stop { print } f && /INVALIDATED_MSG/ { stop = 1 }')"
if printf '%s\n' "$kn_blk" | match_f 'dropUnusableV2(f);' && printf '%s\n' "$kn_blk" | match_f 'throw new IllegalStateException(INVALIDATED_MSG);'; then ok "v2 missing alias (k == null) drops the unusable vault with the invalidated guidance"; else bad "v2 missing alias (k == null) drops the unusable vault with the invalidated guidance" "block=[$kn_blk]"; fi
if printf '%s\n' "$v2_body" | match_f 'catch (KeyPermanentlyInvalidatedException e)' && printf '%s\n' "$v2_body" | match_f 'k = keyV2(false);' && [ "$(printf '%s\n' "$v2_body" | grep -Fc 'dropUnusableV2(f);' || true)" -ge 3 ]; then ok "v2 permanent invalidation/removed key (KeyPermanentlyInvalidatedException, permanent invalidation from keyV2, missing key) drops the unusable vault"; else bad "v2 permanent invalidation/removed key (KeyPermanentlyInvalidatedException, permanent invalidation from keyV2, missing key) drops the unusable vault" "v2 body missing a piece"; fi
perm_b="$(method_body "$WV" 'private static boolean isPermanentInvalidation(Throwable t)')"
if printf '%s\n' "$perm_b" | match_f 'c instanceof KeyPermanentlyInvalidatedException' && printf '%s\n' "$perm_b" | match_f '.contains("invalidated")'; then ok "isPermanentInvalidation checks KeyPermanentlyInvalidatedException in the cause chain and an 'invalidated' message"; else bad "isPermanentInvalidation checks KeyPermanentlyInvalidatedException in the cause chain and an 'invalidated' message" "helper body missing a piece"; fi
drop_b="$(method_body "$WV" 'private static void dropUnusableV2(File f)')"
if printf '%s\n' "$drop_b" | match_f 'f.delete();' && printf '%s\n' "$drop_b" | match_f 'deleteAlias(VaultPolicy.aliasFor("v2"));' && ! printf '%s\n' "$drop_b" | match_f 'aliasFor("v1")' && ! printf '%s\n' "$drop_b" | match_f 'z0-wallet'; then ok "dropUnusableV2 deletes only the sealed file and the v2 alias (VaultPolicy.aliasFor) — never the wallet file or the legacy alias"; else bad "dropUnusableV2 deletes only the sealed file and the v2 alias (VaultPolicy.aliasFor) — never the wallet file or the legacy alias" "drop body=[$drop_b]"; fi
forget_b="$(method_body "$WV" 'static void forget(File f)')"
if printf '%s\n' "$forget_b" | match_f 'deleteAlias(VaultPolicy.aliasFor("v1"));' && printf '%s\n' "$forget_b" | match_f 'deleteAlias(VaultPolicy.aliasFor("v2"));'; then ok "forget deletes the file and both Keystore aliases through VaultPolicy.aliasFor (v1 and v2)"; else bad "forget deletes the file and both Keystore aliases through VaultPolicy.aliasFor (v1 and v2)" "forget body missing an alias"; fi
has "$DA" 'private static final int REQ_SEAL = 111;' "DashboardActivity defines REQ_SEAL = 111"
has "$DA" 'private String pendingSealPass = null;' "DashboardActivity keeps pendingSealPass"
sp_body="$(method_body "$DA" 'public void sealPassphrase(String pass)')"
sp_try="$(printf '%s\n' "$sp_body" | line_of 'try {')"
sp_kg="$(printf '%s\n' "$sp_body" | line_of 'km.createConfirmDeviceCredentialIntent("Save passphrase", "Confirm your screen lock to bind the saved passphrase to it")')"
sp_start="$(printf '%s\n' "$sp_body" | line_of 'startChildForResult(i, REQ_SEAL);')"
sp_catch="$(printf '%s\n' "$sp_body" | line_of '} catch (Throwable t) {')"
if [ -n "$sp_try" ] && [ -n "$sp_kg" ] && [ -n "$sp_start" ] && [ -n "$sp_catch" ] && [ "$sp_try" -lt "$sp_kg" ] && [ "$sp_kg" -lt "$sp_start" ] && [ "$sp_start" -lt "$sp_catch" ] && printf '%s\n' "$sp_body" | match_f 'WalletVault.deviceSecure(DashboardActivity.this)' && printf '%s\n' "$sp_body" | match_f 'pendingSealPass = p;'; then ok "sealPassphrase creates the Keyguard intent inside the try/catch and prompts Keyguard (Save passphrase) before the REQ_SEAL seal worker"; else bad "sealPassphrase creates the Keyguard intent inside the try/catch and prompts Keyguard (Save passphrase) before the REQ_SEAL seal worker" "try=[$sp_try] kg=[$sp_kg] start=[$sp_start] catch=[$sp_catch]"; fi
if [ -n "$sp_try" ] && [ -n "$sp_catch" ] && [ -n "$sp_kg" ] && printf '%s\n' "$sp_body" | awk -v a="$sp_try" -v b="$sp_catch" 'NR > a && NR < b && /if \(i == null\) \{/ { f = 1 } f && !p && /"Device lock confirmation is not available on this device\."/ { print "ok"; p = 1 }' | match_f ok; then ok "the null-Keyguard-intent branch is inside the sealPassphrase try/catch (clean error callback, no crash)"; else bad "the null-Keyguard-intent branch is inside the sealPassphrase try/catch (clean error callback, no crash)" "null branch not inside the try"; fi
body_lacks "$DA" 'public void sealPassphrase(String pass)' 'WalletVault.seal(' "sealPassphrase never seals without the Keyguard confirmation"
seal_br="$(printf '%s\n' "$ar_body" | awk '/else if \(requestCode == REQ_SEAL\)/ { f = 1 } f && !stop { print } f && /else if \(requestCode == REQ_BACKUP_EXPORT\)/ { stop = 1 }')"
sb_pend="$(printf '%s\n' "$seal_br" | line_of 'final String p = pendingSealPass;')"
sb_ok="$(printf '%s\n' "$seal_br" | line_of 'if (resultCode != RESULT_OK) {')"
sb_cb="$(printf '%s\n' "$seal_br" | line_of 'cb("seal", false, "Device lock was not confirmed — the passphrase was not saved.");')"
sb_p="$(printf '%s\n' "$seal_br" | line_of 'if (p == null) {')"
sb_pcb="$(printf '%s\n' "$seal_br" | line_of 'cb("seal", false, "the save was interrupted — unlock the wallet and choose Remember passphrase again");')"
sb_seal="$(printf '%s\n' "$seal_br" | line_of 'WalletVault.seal(WalletVault.file(DashboardActivity.this), p);')"
sb_okcb="$(printf '%s\n' "$seal_br" | line_of 'cb("seal", true, "");')"
sb_ret_cancel=""
if [ -n "$sb_cb" ]; then sb_ret_cancel="$(printf '%s\n' "$seal_br" | awk -v a="$sb_cb" 'NR > a && !p && /^[[:space:]]*return;/ { print NR; p = 1 }')"; fi
sb_ret_null=""
if [ -n "$sb_pcb" ] && [ -n "$sb_seal" ]; then sb_ret_null="$(printf '%s\n' "$seal_br" | awk -v a="$sb_pcb" -v b="$sb_seal" 'NR > a && NR < b && !p && /^[[:space:]]*return;/ { print NR; p = 1 }')"; fi
if [ -n "$sb_pend" ] && [ -n "$sb_ok" ] && [ -n "$sb_cb" ] && [ -n "$sb_ret_cancel" ] && [ -n "$sb_p" ] && [ -n "$sb_pcb" ] && [ -n "$sb_ret_null" ] && [ -n "$sb_seal" ] && [ -n "$sb_okcb" ] && [ "$sb_pend" -lt "$sb_ok" ] && [ "$sb_ok" -lt "$sb_cb" ] && [ "$sb_cb" -lt "$sb_ret_cancel" ] && [ "$sb_ret_cancel" -lt "$sb_p" ] && [ "$sb_p" -lt "$sb_pcb" ] && [ "$sb_pcb" -lt "$sb_ret_null" ] && [ "$sb_ret_null" -lt "$sb_seal" ] && [ "$sb_seal" -lt "$sb_okcb" ] && printf '%s\n' "$seal_br" | match_f '"z0-vault-seal"'; then ok "REQ_SEAL branch order: take pendingSealPass -> RESULT_OK check -> cancel message + return -> p == null interrupted message + return -> v2 seal worker -> ok callback"; else bad "REQ_SEAL branch order: take pendingSealPass -> RESULT_OK check -> cancel message + return -> p == null interrupted message + return -> v2 seal worker -> ok callback" "pend=[$sb_pend] ok=[$sb_ok] cb=[$sb_cb/$sb_ret_cancel] p=[$sb_p/$sb_pcb/$sb_ret_null] seal=[$sb_seal] okcb=[$sb_okcb]"; fi
body_has "$DA" 'private static String shortErr(Throwable t)' 's.length() > 300' "shortErr caps error text at 300 characters so the vault guidance fits"
body_has "$DA" 'private static String shortErr(Throwable t)' 'substring(0, 300)' "shortErr truncates at 300 characters"
lacks "$DA" 's.length() > 180' "shortErr no longer caps at 180 characters"
has "$DA" 'public String sealedFormat()' "native bridge exposes sealedFormat()"
body_has "$DA" 'public String sealedFormat()' 'VaultPolicy.formatOf(' "sealedFormat returns VaultPolicy.formatOf(...)"
body_has "$DA" 'public String sealedFormat()' 'WalletVault.file(DashboardActivity.this)' "sealedFormat reads the sealed passphrase file"
body_lacks "$DA" 'public String sealedFormat()' 'WalletVault.unseal' "sealedFormat never unseals or exposes the sealed content"
body_lacks "$DA" 'public String sealedFormat()' 'readSmallFile(f) +' "sealedFormat never concatenates or returns the sealed content"
body_has "$DA" 'public String sealedFormat()' 'catch (Throwable t)' "sealedFormat returns an empty string on any error"
body_has "$DA" 'protected void onDestroy()' 'pendingSealPass = null;' "onDestroy clears a pending seal passphrase"
body_has "$DA" 'protected void onActivityResult(' 'WalletVault.armUnseal();' "REQ_CRED flow unchanged: armUnseal only in the REQ_CRED result branch"
body_has "$DA" 'protected void onActivityResult(' 'WalletVault.disarmUnseal();' "REQ_CRED flow unchanged: disarmUnseal on every exit path"

echo "== R4 hook: pairing code hidden from z0d.log"
has "$NS" 'pb.environment().put("Z0_NO_PAIRING_CODE_LOG", "1");' "NodeService sets Z0_NO_PAIRING_CODE_LOG=1 for its child processes"
body_has "$NS" 'private Process spawn(' 'pb.environment().put("Z0_NO_PAIRING_CODE_LOG", "1");' "the Z0_NO_PAIRING_CODE_LOG hook is in spawn() next to Z0_MACHINE_ID"
body_has "$NS" 'private Process spawn(' 'pb.environment().put("Z0_MACHINE_ID", machineId);' "Z0_MACHINE_ID is still passed to the child processes"
# R4 follow-up (finding 18): pure-Java LogScrub + scrubbing an existing z0d.log before spawn.
if [ -f "$LS" ]; then ok "app/src/com/gabara/z0node/LogScrub.java exists"; else bad "app/src/com/gabara/z0node/LogScrub.java exists" "file missing"; fi
if [ -f "$LS" ] && match_e '^import android\.' "$LS"; then bad "LogScrub has no Android imports (host-testable)" "android import found"; else ok "LogScrub has no Android imports (host-testable)"; fi
has "$LS" 'static final String PREFIX = "z0v1:";' "LogScrub masks the z0v1: pairing prefix"
has "$LS" 'static final String REDACTED = PREFIX + "[redacted]";' "LogScrub replaces a pairing token with z0v1:[redacted]"
has "$LS" 'static String maskPairingCodes(String text)' "LogScrub has maskPairingCodes(String)"
has "$LS" 'static int countPairingCodes(String text)' "LogScrub has countPairingCodes(String)"
body_has "$NS" 'private static int scrubZ0dLog(File f)' 'LogScrub.maskPairingCodes(' "NodeService scrubs a z0d.log with LogScrub.maskPairingCodes"
body_has "$NS" 'private static int scrubZ0dLog(File f)' 'LogScrub.countPairingCodes(' "NodeService counts the masked codes with LogScrub.countPairingCodes"
body_has "$NS" 'private static int scrubZ0dLog(File f)' 'new FileOutputStream(f, false)' "the scrub rewrites the log IN PLACE (FileOutputStream overwrite)"
rl_rot="$(line_of 'rotateIfBig(new File(logs, "z0d.log"), 4L * 1024 * 1024);' < "$NS")"
rl_scrub="$(line_of 'scrubZ0dLog(new File(logs, "z0d.log"))' < "$NS")"
rl_spawn="$(line_of 'spawn("z0d", a.toArray(new String[0]), new File(logs, "z0d.log"));' < "$NS")"
if [ -n "$rl_rot" ] && [ -n "$rl_scrub" ] && [ -n "$rl_spawn" ] && [ "$rl_rot" -lt "$rl_scrub" ] && [ "$rl_scrub" -lt "$rl_spawn" ]; then ok "the z0d spawn branch scrubs logs/z0d.log after rotateIfBig(4 MB) and before spawn(z0d)"; else bad "the z0d spawn branch scrubs logs/z0d.log after rotateIfBig(4 MB) and before spawn(z0d)" "rotate=[$rl_rot] scrub=[$rl_scrub] spawn=[$rl_spawn]"; fi
has "$NS" 'z0d.log: masked " + masked + " pairing code(s) written by an earlier version' "NodeService logs the masked pairing-code count"
if [ -n "$rl_scrub" ] && sed -n "$((rl_scrub - 1)),$((rl_scrub + 6))p" "$NS" | match_f 'catch (Throwable t)'; then ok "the z0d.log scrub is wrapped in a try/catch (logged once on failure)"; else bad "the z0d.log scrub is wrapped in a try/catch (logged once on failure)" "no catch near the scrub call"; fi
has "$LP" 'std::env::var("Z0_NO_PAIRING_CODE_LOG")' "patches/android-log-privacy.patch reads Z0_NO_PAIRING_CODE_LOG in z0d"
has "$LP" 'in full wallet mode: Staking & Voting -> Voting -> Show pairing code' "patches/android-log-privacy.patch's hidden note points to the fresh-auth Show pairing code flow"
has "$RN" '-p z0-node --bin z0d' "tests/host/run_native_tests.sh runs the z0-node z0d bin tests"

echo "== R5: background-aware FLAG_SECURE for Recents"
has "$DA" 'private boolean backgroundSecure = false;' "DashboardActivity has backgroundSecure"
body_has "$DA" 'private void applySecureFlag()' 'boolean want = locked || sensitiveScreen || backgroundSecure;' "applySecureFlag reads locked, sensitiveScreen and backgroundSecure"
pause_body="$(method_body "$DA" 'protected void onPause()')"
p_bg="$(printf '%s\n' "$pause_body" | line_of 'backgroundSecure = true;')"
p_flag="$(printf '%s\n' "$pause_body" | line_of 'applySecureFlag();')"
p_sup="$(printf '%s\n' "$pause_body" | line_of 'super.onPause();')"
if [ -n "$p_bg" ] && [ -n "$p_flag" ] && [ -n "$p_sup" ] && [ "$p_bg" -lt "$p_flag" ] && [ "$p_flag" -lt "$p_sup" ]; then ok "onPause sets backgroundSecure and FLAG_SECURE before super.onPause() (Recents snapshot)"; else bad "onPause sets backgroundSecure and FLAG_SECURE before super.onPause() (Recents snapshot)" "bg=[$p_bg] flag=[$p_flag] super=[$p_sup]"; fi
stop_body="$(method_body "$DA" 'protected void onStop()')"
s_bg="$(printf '%s\n' "$stop_body" | line_of 'backgroundSecure = true;')"
s_flag="$(printf '%s\n' "$stop_body" | line_of 'applySecureFlag();')"
s_sup="$(printf '%s\n' "$stop_body" | line_of 'super.onStop();')"
if [ -n "$s_bg" ] && [ -n "$s_flag" ] && [ -n "$s_sup" ] && [ "$s_bg" -lt "$s_flag" ] && [ "$s_flag" -lt "$s_sup" ]; then ok "onStop sets backgroundSecure and FLAG_SECURE before super.onStop()"; else bad "onStop sets backgroundSecure and FLAG_SECURE before super.onStop()" "bg=[$s_bg] flag=[$s_flag] super=[$s_sup]"; fi
if [ -n "$r_bg" ] && printf '%s\n' "$resume_body" | match_f 'backgroundSecure = false;' && printf '%s\n' "$resume_body" | match_f 'applySecureFlag();'; then ok "onResume clears backgroundSecure and re-evaluates FLAG_SECURE (cleared for the unlocked foreground dashboard)"; else bad "onResume clears backgroundSecure and re-evaluates FLAG_SECURE (cleared for the unlocked foreground dashboard)" "bg=[$r_bg] flag=[$r_flag]"; fi

echo "== R3: vote-journal history carry-over on restore activation"
has "$BZ" 'static final long MAX_CARRIED_VOTE_JOURNAL = 8L * 1024L * 1024L;' "BackupZip caps the carried vote journal at 8 MiB"
act_body="$(method_body "$BZ" 'static String activateRestore(File z0Base, long nowSecs)')"
a_cv="$(printf '%s\n' "$act_body" | line_of 'carryVoteHistory(')"
a_pend="$(printf '%s\n' "$act_body" | line_of 'if (!pending.delete())')"
if [ -n "$a_cv" ] && [ -n "$a_pend" ] && [ "$a_cv" -lt "$a_pend" ]; then ok "activateRestore carries the vote history before deleting the pending marker (failure keeps it locked)"; else bad "activateRestore carries the vote history before deleting the pending marker (failure keeps it locked)" "carry=[$a_cv] delete=[$a_pend]"; fi
if printf '%s\n' "$act_body" | match_f 'carryVoteHistory(backupJournalSource(prevDir, BackupPolicy.VOTE_JOURNAL), new File(z0Base, BackupPolicy.VOTE_JOURNAL))' && printf '%s\n' "$act_body" | match_f 'carryVoteHistory(backupJournalSource(prevDir, BackupPolicy.WALLET_VOTE_JOURNAL), new File(z0Base, BackupPolicy.WALLET_VOTE_JOURNAL))'; then ok "activateRestore carries data/voter/votes and data/wallet/z0-wallet.votes from previous-device/backup to the live .old siblings"; else bad "activateRestore carries data/voter/votes and data/wallet/z0-wallet.votes from previous-device/backup to the live .old siblings" "journal pairs missing"; fi
has "$BZ" 'carried.add(BackupPolicy.VOTE_JOURNAL + ".old");' "the carried voter journal is data/voter/votes.old"
has "$BZ" 'carried.add(BackupPolicy.WALLET_VOTE_JOURNAL + ".old");' "the carried wallet journal is data/wallet/z0-wallet.votes.old"
# R3 follow-up: .old backup entries are collected/allowed/quarantined journals; activation falls
# back to backup/<live>.old; recovery.json reports the .old files actually present.
has "$BP" 'if (name.equals(VOTE_JOURNAL) || name.equals(VOTE_JOURNAL + ".old")) return true;' "BackupPolicy.isJournal treats data/voter/votes.old as a journal"
count_eq "$BZ" '"data/voter/votes.old"' 2 "BackupZip allows and collects data/voter/votes.old (VOTER_FILES + collect list)"
src_body="$(method_body "$BZ" 'private static File backupJournalSource(File prevDir, String live)')"
if printf '%s\n' "$src_body" | match_f 'new File(prevDir, "backup/" + live)' && printf '%s\n' "$src_body" | match_f 'if (liveCopy.isFile()) return liveCopy;' && printf '%s\n' "$src_body" | match_f 'return new File(prevDir, "backup/" + live + ".old");'; then ok "backupJournalSource prefers backup/<live> and falls back to backup/<live>.old"; else bad "backupJournalSource prefers backup/<live> and falls back to backup/<live>.old" "source helper missing a piece"; fi
if printf '%s\n' "$act_body" | match_f 'new File(z0Base, BackupPolicy.VOTE_JOURNAL + ".old").isFile()' && printf '%s\n' "$act_body" | match_f 'new File(z0Base, BackupPolicy.WALLET_VOTE_JOURNAL + ".old").isFile()' && printf '%s\n' "$act_body" | match_f 'rj.append(",\"vote_history_imported\":").append(!present.isEmpty());' && printf '%s\n' "$act_body" | match_f 'rj.append(",\"vote_history_files\":").append(jsonList(present));'; then ok "recovery.json records vote_history_imported and vote_history_files from the .old files actually present at the destination (retry-safe)"; else bad "recovery.json records vote_history_imported and vote_history_files from the .old files actually present at the destination (retry-safe)" "recovery.json fields missing"; fi
if printf '%s\n' "$act_body" | match_f 'if (present.isEmpty()) {' && printf '%s\n' "$act_body" | match_f 'fresh journals are created on the next start and import the vote history from the carried .old journal' && printf '%s\n' "$act_body" | match_f 'rj.append("fresh journals are created on the next start");'; then ok "the recovery.json note mentions importing the carried .old history only when an .old file is present"; else bad "the recovery.json note mentions importing the carried .old history only when an .old file is present" "note conditional missing"; fi
cv_body="$(method_body "$BZ" 'private static boolean carryVoteHistory(File src, File liveJournal)')"
if printf '%s\n' "$cv_body" | match_f 'if (!src.isFile()) return false;' && printf '%s\n' "$cv_body" | match_f 'if (len <= 0 || len > MAX_CARRIED_VOTE_JOURNAL) return false;' && printf '%s\n' "$cv_body" | match_f 'if (liveJournal.exists() || old.exists()) return false;' && printf '%s\n' "$cv_body" | match_f 'writePrivate(old, buf);' && printf '%s\n' "$cv_body" | match_f 'return true;'; then ok "carryVoteHistory copies only a regular 1 B-8 MiB backup journal and never overwrites a live journal or an existing .old"; else bad "carryVoteHistory copies only a regular 1 B-8 MiB backup journal and never overwrites a live journal or an existing .old" "carryVoteHistory body missing a piece"; fi
# R3 follow-up: BackupManager.exportTo fails closed while a restore is pending.
body_has "$BM" 'static String exportTo(Context ctx, Uri uri, String passphrase)' 'if (BackupZip.restorePending(base(ctx))) {' "BackupManager.exportTo refuses while a restore is pending"
has "$BM" 'Signing is not activated yet — activate the restored signing (Settings → Backup & recovery) or reset before exporting a backup.' "BackupManager.exportTo uses the restore-pending refusal message"
has "$UI" 'Activate the restored signing (or reset) before exporting a backup — the restored vote journals are still quarantined.' "ui.js shows the restore-pending note next to the disabled backup export button"
has "$UI" 'inApp && !ws.restorePending' "ui.js disables the full-app backup export button while a restore is pending"
has "$RC" 'data/wallet/z0-wallet.votes.old' "RECOVERY.md names the carried wallet vote journal path"
has "$RC" 'fail closed' "RECOVERY.md states a damaged or other-chain votes.old fails closed"
has "$RC" 'mv files/z0/data/voter/votes files/z0/data/voter/votes.old' "RECOVERY.md keeps the mv votes votes.old instruction"
lacks "$RC" 'rm files/z0/data/voter/votes' "RECOVERY.md never tells the owner to delete a vote journal"

echo "== C1 synchronisation truth and reporting (WP2)"
SP="$ROOT/app/src/com/gabara/z0node/SyncPolicy.java"
NRJ="$ROOT/app/src/com/gabara/z0node/NodeRpcJson.java"
MN="$ROOT/dashboard/src/main.rs"
SELF="$ROOT/tests/ui/selftest.js"
MG="$ROOT/docs/MIGRATION_V3.md"
INS="$ROOT/docs/INSTALLATION.md"
PR="$ROOT/docs/PRUNING.md"
if [ -f "$SP" ]; then ok "app/src/com/gabara/z0node/SyncPolicy.java exists"; else bad "app/src/com/gabara/z0node/SyncPolicy.java exists" "file missing"; fi
if [ -f "$SP" ] && match_e '^import android\.' "$SP"; then bad "SyncPolicy has no Android imports (host-testable)" "android import found"; else ok "SyncPolicy has no Android imports (host-testable)"; fi
if [ -f "$NRJ" ]; then ok "app/src/com/gabara/z0node/NodeRpcJson.java exists"; else bad "app/src/com/gabara/z0node/NodeRpcJson.java exists" "file missing"; fi
if [ -f "$NRJ" ] && match_e '^import (android\.|org\.json)' "$NRJ"; then bad "NodeRpcJson has no Android/org.json imports (host-testable)" "android or org.json import found"; else ok "NodeRpcJson has no Android/org.json imports (host-testable)"; fi
has "$SP" 'static String evaluate(boolean running, boolean rpcOk, long height, boolean replayActive, boolean lowStorageStop,' "SyncPolicy.evaluate has the D1 inputs"
has "$SP" 'static final long TIP_MAX_AGE_SECS = 600L;' "SyncPolicy uses the 600 s tip-age rule"
has "$SP" 'static final long PROGRESS_STALL_SECS = 900L;' "SyncPolicy uses the 900 s progress-stall rule"
has "$SP" 'static final long STATE_MAX_AGE_SECS = 45L;' "SyncPolicy uses the 45 s state liveness window"
has "$NRJ" 'static Object parse(String text)' "NodeRpcJson has a strict parse(String)"
has "$NRJ" 'static Map<String, Object> result(String body)' "NodeRpcJson.result rejects top-level errors structurally"
has "$NRJ" 'static Info parseInfo(String body)' "NodeRpcJson has parseInfo"
has "$NRJ" 'static Stall parseStall(String body)' "NodeRpcJson has parseStall"
has "$NS" 'NodeRpcJson.parseInfo(' "NodeService parses getinfo structurally (NodeRpcJson.parseInfo)"
has "$NS" 'NodeRpcJson.parseStall(' "NodeService parses getstallreport structurally (NodeRpcJson.parseStall)"
has "$NS" 'SyncPolicy.evaluate(' "NodeService computes sync_state with SyncPolicy.evaluate"
has "$NS" 'SyncPolicy.progressStalled(' "NodeService computes the progress stall with SyncPolicy.progressStalled"
has "$NS" 'rpc_sample_at' "NodeService reports rpc_sample_at"
has "$NS" 'REPLAY_PENDING_FILE' "NodeService uses the run/replay-pending.json replay marker"
has "$NS" 'writeReplayPending(' "NodeService writes the replay marker when a new core is applied"
has "$NS" 'consumeReplayPendingIfOpen();' "NodeService consumes the replay marker once the store opens"
lacks "$NS" 'private static int intField(' "NodeService no longer has the substring intField() parser (F017)"
lacks "$NS" 'private static String strField(' "NodeService no longer has the substring strField() parser (F017)"
lacks "$NS" 's.contains("\"error\":\"")' "NodeService rpc() no longer rejects on a substring error (structural NodeRpcJson.result)"
# WP2 C1 review (G5): ACTION_STOP no longer holds the main thread behind SUPERVISE_LOCK. The
# stop flag, user-stopped marker and alarm cancel are synchronous; the stop work runs on the
# z0-stop-all worker: lock -> killAll -> writeFinalStoppedState -> deleteKeeperFiles, then
# stopForeground/stopSelf in finally. All checks below see comment-stripped code only (G11).
body_has "$NS" 'if (ACTION_STOP.equals(action))' 'writeText(new File(run, "user-stopped"), "1\n")' "ACTION_STOP writes run/user-stopped synchronously"
body_has "$NS" 'if (ACTION_STOP.equals(action))' 'cancelWatchdogAlarm();' "ACTION_STOP cancels the watchdog alarm synchronously"
body_has "$NS" 'if (ACTION_STOP.equals(action))' 'new Thread(' "ACTION_STOP runs the stop work on a worker thread, not the main thread"
body_has "$NS" 'if (ACTION_STOP.equals(action))' '"z0-stop-all"' "ACTION_STOP starts the z0-stop-all worker"
body_has "$NS" 'if (ACTION_STOP.equals(action))' 'stopper.start();' "ACTION_STOP starts the worker before returning"
body_has "$NS" 'if (ACTION_STOP.equals(action))' 'return START_NOT_STICKY;' "ACTION_STOP returns START_NOT_STICKY immediately"
body_has "$NS" 'if (ACTION_STOP.equals(action))' 'synchronized (SUPERVISE_LOCK)' "the ACTION_STOP worker acquires SUPERVISE_LOCK"
body_has "$NS" 'if (ACTION_STOP.equals(action))' 'killAll();' "the ACTION_STOP worker kills every process"
body_has "$NS" 'if (ACTION_STOP.equals(action))' 'writeFinalStoppedState();' "ACTION_STOP writes the terminal stopped manager.state"
body_has "$NS" 'if (ACTION_STOP.equals(action))' 'deleteKeeperFiles();' "ACTION_STOP deletes the keeper files"
body_has "$NS" 'if (ACTION_STOP.equals(action))' 'stopForeground(true);' "the ACTION_STOP worker stops the foreground notification"
body_has "$NS" 'if (ACTION_STOP.equals(action))' 'stopSelf(stopStartId);' "the ACTION_STOP worker stops the service with stopSelf(startId) only for its own start"
body_has "$NS" 'if (ACTION_STOP.equals(action))' 'finally {' "stopForeground/stopSelf run in a finally block so stopSelf always runs"
as_body="$(method_body "$NS" 'if (ACTION_STOP.equals(action))')"
as_thread="$(printf '%s\n' "$as_body" | line_of 'new Thread(')"
as_kill="$(printf '%s\n' "$as_body" | line_of 'killAll();')"
as_stop="$(printf '%s\n' "$as_body" | line_of 'writeFinalStoppedState();')"
as_keep="$(printf '%s\n' "$as_body" | line_of 'deleteKeeperFiles();')"
as_fg="$(printf '%s\n' "$as_body" | line_of 'stopForeground(true);')"
as_self="$(printf '%s\n' "$as_body" | line_of 'stopSelf(stopStartId);')"
if [ -n "$as_thread" ] && [ -n "$as_kill" ] && [ -n "$as_stop" ] && [ -n "$as_keep" ] && [ -n "$as_fg" ] && [ -n "$as_self" ] && [ "$as_thread" -lt "$as_kill" ] && [ "$as_kill" -lt "$as_stop" ] && [ "$as_stop" -lt "$as_keep" ] && [ "$as_keep" -lt "$as_fg" ] && [ "$as_fg" -lt "$as_self" ]; then ok "ACTION_STOP worker order: thread -> killAll -> writeFinalStoppedState -> deleteKeeperFiles -> stopForeground -> stopSelf"; else bad "ACTION_STOP worker order: thread -> killAll -> writeFinalStoppedState -> deleteKeeperFiles -> stopForeground -> stopSelf" "thread=[$as_thread] kill=[$as_kill] stop=[$as_stop] keep=[$as_keep] fg=[$as_fg] self=[$as_self]"; fi
# ctl stop-all line order, on comment-stripped code only (G11: a commented-out call cannot pass).
ns_code="$(strip_comments "$NS")"
sa_line="$(printf '%s\n' "$ns_code" | line_of 'if (cmd.equals("stop-all"))')"
sa_stop="$(printf '%s\n' "$ns_code" | awk -v s="$sa_line" 'NR > s && !p && /writeFinalStoppedState\(\);/ { print NR; p = 1 }')"
sa_keep="$(printf '%s\n' "$ns_code" | awk -v s="$sa_line" 'NR > s && !p && /deleteKeeperFiles\(\);/ { print NR; p = 1 }')"
sa_ret="$(printf '%s\n' "$ns_code" | awk -v s="$sa_line" 'NR > s && !p && /^[[:space:]]*return;/ { print NR; p = 1 }')"
if [ -n "$sa_line" ] && [ -n "$sa_stop" ] && [ -n "$sa_keep" ] && [ -n "$sa_ret" ] && [ "$sa_stop" -lt "$sa_ret" ] && [ "$sa_keep" -lt "$sa_ret" ]; then ok "ctl stop-all writes the terminal stopped state and deletes the keeper files before returning"; else bad "ctl stop-all writes the terminal stopped state and deletes the keeper files before returning" "line=[$sa_line] stop=[$sa_stop] keep=[$sa_keep] return=[$sa_ret]"; fi
body_has "$NS" 'public void onDestroy()' 'deleteKeeperFiles();' "onDestroy deletes the keeper files"
body_has "$NS" 'private void writeState(boolean rpcOk, int height, int thermal, float batTemp, long freeMb, boolean terminal)' 'o.put("sync_state", syncState)' "writeState writes sync_state"
body_has "$NS" 'private void writeState(boolean rpcOk, int height, int thermal, float batTemp, long freeMb, boolean terminal)' 'SyncPolicy.evaluate(' "writeState derives sync_state from SyncPolicy.evaluate"
body_has "$NS" 'private void writeState(boolean rpcOk, int height, int thermal, float batTemp, long freeMb, boolean terminal)' 'writeManagerState(o)' "writeState writes manager.state through the atomic writeManagerState() helper (D4, WP2 C2)"
body_has "$NS" 'private void writeManagerState(JSONObject o)' 'writeTextAtomic(new File(run, "manager.state"), o.toString())' "writeManagerState writes manager.state atomically (D4)"
body_has "$NS" 'private void writeState(boolean rpcOk, int height, int thermal, float batTemp, long freeMb, boolean terminal)' 'JSONObject.NULL' "writeState writes explicit null for missing samples, never a stale value"
body_has "$NS" 'private void writeState(boolean rpcOk, int height, int thermal, float batTemp, long freeMb, boolean terminal)' 'synchronized (SUPERVISE_LOCK)' "writeState serializes every manager.state write under SUPERVISE_LOCK"
body_has "$NS" 'private boolean updateReplay(' 'REPLAY_PENDING_FILE' "updateReplay classifies first_after_update vs restart from the replay marker"
body_has "$NS" 'private void tick(' 'if (quiescing || stopped) return;' "tick() checks stopped inside SUPERVISE_LOCK and spawns nothing after a stop"
body_has "$NS" 'private void writeFinalStoppedState()' 'writeState(false, -1, stateThermal, stateBatTemp, stateFreeMb, true)' "writeFinalStoppedState writes the terminal stopped state"
body_has "$NS" 'private void deleteKeeperFiles()' 'keeper.heartbeat' "deleteKeeperFiles removes run/keeper.heartbeat"
body_has "$NS" 'private void deleteKeeperFiles()' 'keeper.pid' "deleteKeeperFiles removes run/keeper.pid"
# WP2 C1 review (G5): migration/stop races and temp-file safety.
body_has "$NS" 'private void writeMigrationState()' 'synchronized (SUPERVISE_LOCK)' "writeMigrationState writes under SUPERVISE_LOCK"
body_has "$NS" 'private void writeMigrationState()' 'if (stopped) return;' "writeMigrationState skips once the service is stopped (never overwrites the terminal state)"
rl_body="$(method_body "$NS" 'private void runLoop()')"
rl_breaks="$(printf '%s\n' "$rl_body" | grep -Fc 'if (stopped) break;' || true)"
if [ "$rl_breaks" = "2" ]; then ok "runLoop checks stopped before and after ensureMigratedV3"; else bad "runLoop checks stopped before and after ensureMigratedV3" "found $rl_breaks 'if (stopped) break;' in runLoop"; fi
body_has "$NS" 'private void writeUnsupportedArchState(String msg)' 'if (stopped) return;' "the unsupported-arch state write is skipped once stopped"
body_has "$NS" 'private void writeUnsupportedArchState(String msg)' 'synchronized (SUPERVISE_LOCK)' "the unsupported-arch state write is serialized under SUPERVISE_LOCK"
# WP2 C2 review (G1): the unsupported-arch branch of runLoop is terminal (parked, no hot restart).
body_has "$NS" 'private void runLoop()' 'loopTerminal = true;' "the unsupported-arch branch marks the loop terminal"
body_has "$NS" 'private void runLoop()' 'writeUnsupportedArchState(msg);' "the parked unsupported-arch loop keeps the unsupported-arch manager.state fresh"
body_has "$NS" 'private void runLoopEntry()' '!loopTerminal' "runLoopEntry never restarts a loop parked on an unsupported architecture"
body_has "$NS" 'public int onStartCommand(Intent intent, int flags, int startId)' 'loopTerminal = false;' "a later ACTION_START starts a fresh loop (clears loopTerminal)"
# WP2 C2 review (G2): start generation protects an ACTION_START racing the ACTION_STOP worker.
body_has "$NS" 'public int onStartCommand(Intent intent, int flags, int startId)' 'startGen++;' "every ACTION_START bumps the start generation under loopLock"
body_has "$NS" 'if (ACTION_STOP.equals(action))' 'gen = startGen;' "ACTION_STOP captures the start generation synchronously"
body_has "$NS" 'if (ACTION_STOP.equals(action))' 'proceed = stopped && gen == startGen;' "the ACTION_STOP worker re-checks stopped + generation once it holds SUPERVISE_LOCK"
body_has "$NS" 'if (ACTION_STOP.equals(action))' 'stopNow = stopped && gen == startGen;' "the ACTION_STOP worker stops the service only while still stopped with the same generation"
body_has "$NS" 'private boolean handleCtl(int z0d, long z0dTicks, long now)' 'gen = startGen;' "ctl stop-all captures the start generation"
body_has "$NS" 'private boolean handleCtl(int z0d, long z0dTicks, long now)' 'stopNow = stopped && gen == startGen;' "ctl stop-all stops the service only while still stopped with the same generation"
body_has "$NS" 'private void writeKeeperHeartbeat()' 'if (stopped) return;' "writeKeeperHeartbeat checks stopped under loopLock (no heartbeat after the keeper files are deleted)"
body_has "$NS" 'private void writeKeeperHeartbeat()' 'synchronized (loopLock)' "writeKeeperHeartbeat takes loopLock"
body_has "$NS" 'private void deleteKeeperFiles()' 'synchronized (loopLock)' "deleteKeeperFiles is serialized with the heartbeat writer under loopLock"
body_has "$NS" 'private boolean writeTextAtomic(File f, String s)' 'System.nanoTime()' "writeTextAtomic uses a temp name unique per call"
body_has "$NS" 'private boolean writeTextAtomic(File f, String s)' '".v3tmp"' "the unique writeTextAtomic temp still ends in .v3tmp so cleanupStaleTmps removes leftovers"
body_has "$NS" 'private void consumeReplayPendingIfOpen()' 'first replay finished before the first RPC sample' "a first replay finishing before the first RPC sample is recorded in service.log"
has "$MA" 'SyncPolicy.evaluate(' "MainActivity falls back to SyncPolicy.evaluate for old manager.state files"
has "$MA" 'SyncPolicy.stateLive(' "MainActivity ignores manager.state older than 45 s or stopped (SyncPolicy.stateLive)"
has "$MA" 'SyncPolicy.label(' "MainActivity renders the native D1 label (SyncPolicy.label)"
has "$MA" 'SyncPolicy.sampleFresh(' "MainActivity ignores stale RPC samples (SyncPolicy.sampleFresh)"
has "$MA" 'keeper.heartbeat' "MainActivity reads the keeper heartbeat file"
has "$MA" 'run/keeper.heartbeat' "MainActivity documents the keeper heartbeat path run/keeper.heartbeat"
lacks "$MA" 'validating stored blocks' "MainActivity no longer says the replay validates stored blocks (F107)"
lacks "$MA" '"/proc/" + kp' "MainActivity no longer probes /proc/<keeper pid>"
lacks "$MA" 'First replay of the stored chain after the core update — z0d is validating' "MainActivity replay wording is marker-gated, not unconditional"
has "$UI" 'function syncLabel(' "ui.js has the one syncLabel helper (D1)"
has "$UI" 'function nodeSyncState(' "ui.js has nodeSyncState (reported state or syncEvaluate fallback)"
has "$UI" 'function syncEvaluate(' "ui.js has the syncEvaluate mirror of the D1 rule"
has "$UI" 'function numOrNull(' "ui.js has numOrNull so a missing age is never 0s"
has "$UI" 'data-sync="catching-up"' "ui.js wallet banner reports the chain catch-up state"
has "$UI" 'No-progress stall samples' "ui.js Reliability card counts progress stalls (never a late tip)"
lacks "$UI" 'Catching up / stalled' "ui.js no longer shows the ambiguous Catching up / stalled chip"
lacks "$UI" 'Node verified height' "ui.js voting-only hero no longer claims Node verified height"
lacks "$UI" 'n.rpc_ok ? "Synchronized"' "ui.js no longer derives Synchronized from rpc_ok alone"
lacks "$UI" 'age < 120' "ui.js has no 120 s tip-age rule left"
lacks "$UI" 'z0 3.0.0 core' "ui.js replay banner no longer hard-codes the 3.0.0 core version"
lacks "$UI" 'after the upgrade' "ui.js replay banner no longer says once after the upgrade"
has "$UG" 'Sync state unknown' "USER_GUIDE.md documents the Sync state unknown state"
has "$UG" 'Stalled — no progress' "USER_GUIDE.md documents the Stalled — no progress state"
has "$UG" 'First replay after the core update' "USER_GUIDE.md documents the marker-backed first replay after a core update"
has "$TS" 'Tip older than expected' "TROUBLESHOOTING.md has a row for Tip older than expected"
has "$TS" 'Sync state unknown' "TROUBLESHOOTING.md has a row for Sync state unknown"
has "$AR" 'sync_state' "ARCHITECTURE.md documents the sync_state field and rule"
has "$AR" 'replay-pending.json' "ARCHITECTURE.md documents the run/replay-pending.json replay marker"
has "$SEC" 'never gates signing, voting or funds' "SECURITY.md states the sync state is diagnostic only"
has "$ROOT/tests/host/run_java_tests.sh" 'SyncPolicyTest.java' "run_java_tests.sh compiles SyncPolicyTest"
has "$ROOT/tests/host/run_java_tests.sh" 'NodeRpcJsonTest.java' "run_java_tests.sh compiles NodeRpcJsonTest"
has "$ROOT/tests/host/run_java_tests.sh" 'com.gabara.z0node.SyncPolicyTest' "run_java_tests.sh runs SyncPolicyTest"
has "$ROOT/tests/host/run_java_tests.sh" 'com.gabara.z0node.NodeRpcJsonTest' "run_java_tests.sh runs NodeRpcJsonTest"
if [ -f "$ROOT/tests/host/com/gabara/z0node/SyncPolicyTest.java" ] && [ -f "$ROOT/tests/host/com/gabara/z0node/NodeRpcJsonTest.java" ]; then ok "the WP2 C1 Java host tests exist"; else bad "the WP2 C1 Java host tests exist" "SyncPolicyTest.java or NodeRpcJsonTest.java missing"; fi

echo "== C1 review fixes (G1-G11)"
# G1: the heartbeat doc must not claim the dashboard reads run/keeper.heartbeat yet (that is C2).
# WP2 C2 landed the writer and the dashboard reader; the C2 contract section below pins them.
has "$AR" 'WP2 C2' "ARCHITECTURE.md documents the WP2 C2 heartbeat writer and reader"
lacks "$AR" 'read by the dashboard and the native screen' "ARCHITECTURE.md no longer uses the pre-C2 heartbeat wording"
has "$AR" '10 s freshness' "ARCHITECTURE.md states the native heartbeat freshness (10 s)"
# G2: /classic uses the 600 s tip_age rule and shows the D1 state; no 120 s rule anywhere there.
lacks "$MN" 'tip_lane_age_secs<120' "the /classic page no longer has the 120 s tip-age rule"
has "$MN" 'n.tip_age_secs!=null?n.tip_age_secs:n.tip_lane_age_secs' "/classic uses tip_age_secs with the lane age only as old-payload fallback"
has "$MN" "ta!=null?(ta<=600?'ok':'warn'):''" "/classic colours Last block age with the 600 s threshold"
has "$MN" "row('Sync state'" "/classic shows the D1 sync_state row"
# G3: the JS mirror is exercised by the selftest truth table against literal labels.
has "$SELF" 'syncEvaluate(' "the UI selftest calls syncEvaluate() directly"
has "$SELF" 'Paused — low storage' "the UI selftest asserts the literal 'Paused — low storage' label"
has "$SELF" '31-row truth table' "the UI selftest feeds the 31-row D1 truth table to the JS mirror"
has "$SELF" 'nodeSyncState(' "the UI selftest covers the nodeSyncState() fallback"
# G4: paused before offline in all three mirrors.
body_before "$SP" 'static String evaluate(' 'if (lowStorageStop) return PAUSED;' 'if (!running) return OFFLINE;' "SyncPolicy.evaluate checks lowStorageStop (paused) before !running (offline)"
body_before "$UI" 'function syncEvaluate(' 'if (i.low_storage_stop === true) return "paused";' 'if (i.running !== true) return "offline";' "ui.js syncEvaluate checks low_storage_stop (paused) before running (offline)"
body_before "$MN" 'fn sync_state(i: &SyncInputs)' 'if i.low_storage_stop {' 'if !i.running {' "main.rs sync_state checks low_storage_stop (paused) before running (offline)"
has "$UI" 'Number.isFinite(i.tip_age)' "ui.js syncEvaluate rejects non-finite tip ages (same as Rust)"
has "$MA" 'First replay after the core update' "MainActivity shows the First replay after the core update headline"
body_has "$MA" 'private void refresh()' 'First replay after the core update' "the native sync card headline is marker-gated in refresh()"
body_has "$MA" 'private void refresh()' 'Paused — low storage' "the native node card shows 'Paused — low storage' when the low-storage hold is active"
body_has "$MA" 'private void refresh()' 'Low-storage stop is active: the node paused to protect your data.' "the native node card explains the low-storage hold instead of 'z0d is not running'"
# G5: hardening helper self-check: method_body only sees code, never comments.
mb_probe="$(method_body "$NS" 'public void onDestroy()' | grep -Fc 'deleteKeeperFiles();' || true)"
if [ "$mb_probe" = "1" ]; then ok "method_body() returns comment-stripped method code"; else bad "method_body() returns comment-stripped method code" "expected 1 code match, got $mb_probe"; fi
# G6: replay wording and doc claims.
has "$NS" 'first replay finished before the first RPC sample — run/replay-pending.json consumed' "NodeService records a first replay that finished before the first RPC sample"
lacks "$MG" 'validating the stored chain once' "MIGRATION_V3.md no longer says the replay validates the stored chain once"
lacks "$INS" 'replays the stored chain once' "INSTALLATION.md no longer says the replay validates the stored chain once"
lacks "$TS" 'after a normal restart' "TROUBLESHOOTING.md no longer attributes a replay to a normal restart"
lacks "$TS" 'after an unclean stop or restart' "TROUBLESHOOTING.md says unclean stop (a graceful restart opens from its checkpoint)"
lacks "$UG" 'after an unclean stop or restart' "USER_GUIDE.md says unclean stop (not restart) for the Replaying saved blocks replay"
lacks "$PR" 'after an unclean stop or restart' "PRUNING.md says unclean stop (not restart) for the Replaying saved blocks replay"
lacks "$MG" 'after an unclean stop or a' "MIGRATION_V3.md says unclean stop (not restart) for the Replaying saved blocks replay"
has "$MG" 'First replay after the core update — N%' "MIGRATION_V3.md describes the dashboard first-replay banner"
has "$UG" 'held stopped until free space recovers' "USER_GUIDE.md explains paused (low-storage hold wins over offline)"
has "$AR" '31-row' "ARCHITECTURE.md describes the 31-row truth table and its JS selftest coverage"
# G7/G8: state-specific wallet banner tails and state-neutral Height progress.
has "$UI" 'waiting for peers — the wallet scan may lag behind the chain tip.' "ui.js wallet banner no_peers tail"
has "$UI" 'the node is offline — the wallet scan may lag behind the chain tip.' "ui.js wallet banner offline tail"
has "$UI" 'low-storage stop active — the wallet scan may lag behind the chain tip.' "ui.js wallet banner paused tail"
has "$UI" 'no new block height for 15 minutes — the wallet scan may lag behind the chain tip.' "ui.js wallet banner stalled tail"
has "$UI" 'chain state unknown — the wallet scan may lag behind the chain tip.' "ui.js wallet banner unknown tail"
has "$UI" 'the node is replaying its stored chain — new blocks resume when it finishes.' "ui.js wallet banner replaying tail"
has "$UI" 'walletChainTail(y.nodeSyncState)' "ui.js wallet banner uses the state-specific tail helper"
lacks "$UI" 'moving (last change' "ui.js Height progress no longer says moving"
has "$UI" 'last change ${fmtDur(hu)} ago (no-progress stall at 15m)' "ui.js Height progress is state-neutral with the 15-minute threshold"
has "$UI" 'hu >= 600 ? "warn" : "ok"' "ui.js Height progress warns from 10 minutes and is ok/neutral before"
# G9/G10: fixtures stay consistent with the D1 rule; Reliability progress-stall fixture exists.
has "$ROOT/tests/ui/fixture_server.rs" 'histprogress' "fixture_server supports the &histprogress=1 Reliability fixture"
has "$ROOT/tests/ui/fixture_server.rs" '\"low_storage_stop\":true,\"warn_tier\":' "fixture_server paused variant sets storage_est.low_storage_stop true"
has "$SELF" 'replaying: "replaying"' "the UI selftest checks the standalone &sync=replaying payload evaluates to replaying"
has "$SELF" 'histprogress=1' "the UI selftest exercises the Reliability no-progress stall fixture"

echo "== C2 watchdog, keeper heartbeat, migration, miner guard contract (WP2 C2)"
KH="$ROOT/app/src/com/gabara/z0node/KeeperHeartbeat.java"
WP="$ROOT/app/src/com/gabara/z0node/WatchdogPolicy.java"
MW="$ROOT/app/src/com/gabara/z0node/MinerGuard.java"
WR="$ROOT/app/src/com/gabara/z0node/WatchdogReceiver.java"
C2T="$ROOT/tests/host/com/gabara/z0node/C2HelpersTest.java"
INSR="$ROOT/dashboard/src/insights.rs"
if [ -f "$KH" ]; then ok "app/src/com/gabara/z0node/KeeperHeartbeat.java exists"; else bad "app/src/com/gabara/z0node/KeeperHeartbeat.java exists" "file missing"; fi
if [ -f "$WP" ]; then ok "app/src/com/gabara/z0node/WatchdogPolicy.java exists"; else bad "app/src/com/gabara/z0node/WatchdogPolicy.java exists" "file missing"; fi
if [ -f "$MW" ]; then ok "app/src/com/gabara/z0node/MinerGuard.java exists"; else bad "app/src/com/gabara/z0node/MinerGuard.java exists" "file missing"; fi
if [ -f "$C2T" ]; then ok "tests/host/com/gabara/z0node/C2HelpersTest.java exists"; else bad "tests/host/com/gabara/z0node/C2HelpersTest.java exists" "file missing"; fi
if [ -f "$KH" ] && match_e '^import android\.' "$KH"; then bad "KeeperHeartbeat has no Android imports (host-testable)" "android import found"; else ok "KeeperHeartbeat has no Android imports (host-testable)"; fi
if [ -f "$WP" ] && match_e '^import android\.' "$WP"; then bad "WatchdogPolicy has no Android imports (host-testable)" "android import found"; else ok "WatchdogPolicy has no Android imports (host-testable)"; fi
if [ -f "$MW" ] && match_e '^import android\.' "$MW"; then bad "MinerGuard has no Android imports (host-testable)" "android import found"; else ok "MinerGuard has no Android imports (host-testable)"; fi
has "$KH" 'static final long MAX_AGE_SECS = 10L;' "KeeperHeartbeat.MAX_AGE_SECS is 10 s (equals the dashboard KEEPER_HEARTBEAT_MAX_AGE_SECS)"
has "$KH" 'static boolean shouldStartOnOpen(boolean userStoppedMarker, boolean heartbeatFresh)' "KeeperHeartbeat has the documented open-app start rule"
has "$WP" 'static final int Z0D_MAX_AUTO = 5;' "WatchdogPolicy allows 5 automatic z0d restarts per window"
has "$WP" 'static final long Z0D_WINDOW_MS = 10L * 60 * 1000;' "WatchdogPolicy window is 10 minutes"
has "$WP" 'enum StartKind { INITIAL, MANUAL, AUTO, RESUME }' "WatchdogPolicy distinguishes INITIAL, MANUAL, AUTO and RESUME starts"
has "$WP" 'boolean requestStop(long pid, long startTicks, long now, String reason)' "WatchdogPolicy has the single-SIGTERM requestStop(pid, startTicks)"
has "$MW" 'static final long RESUME_COOLDOWN_MS = 10_000L;' "MinerGuard has the 10 s guard-resume cooldown"
has "$MW" 'static final int CRASH_MAX = 5;' "MinerGuard has the 5 crashes per 10 min crash budget"
has "$MW" '"rate_limited"' "MinerGuard reports the rate_limited pause reason"
has "$MW" '"not charging (charging-only mining)"' "MinerGuard reports the charging-only guard detail"
has "$MW" '"waiting for the first battery/thermal sample"' "MinerGuard waits for the first battery/thermal sample (never stops an adopted miner)"
has "$ROOT/tests/host/run_java_tests.sh" 'KeeperHeartbeat.java' "run_java_tests.sh compiles KeeperHeartbeat"
has "$ROOT/tests/host/run_java_tests.sh" 'WatchdogPolicy.java' "run_java_tests.sh compiles WatchdogPolicy"
has "$ROOT/tests/host/run_java_tests.sh" 'MinerGuard.java' "run_java_tests.sh compiles MinerGuard"
has "$ROOT/tests/host/run_java_tests.sh" 'C2HelpersTest.java' "run_java_tests.sh compiles C2HelpersTest"
has "$ROOT/tests/host/run_java_tests.sh" 'com.gabara.z0node.C2HelpersTest' "run_java_tests.sh runs C2HelpersTest"
# --- NodeService: heartbeat, restart budget, single SIGTERM, peer-gated stall, miner guard, atomic state
has "$NS" 'private void writeKeeperHeartbeat()' "NodeService has writeKeeperHeartbeat"
body_has "$NS" 'private void writeKeeperHeartbeat()' 'keeper.heartbeat' "writeKeeperHeartbeat writes run/keeper.heartbeat"
body_has "$NS" 'private void writeKeeperHeartbeat()' 'android.os.Process.myPid()' "the heartbeat carries the service pid"
body_has "$NS" 'private void writeKeeperHeartbeat()' 'System.currentTimeMillis() / 1000' "the heartbeat carries the epoch seconds"
body_has "$NS" 'private void writeKeeperHeartbeat()' 'writeTextAtomic(' "the heartbeat is written atomically"
body_has "$NS" 'private void runLoop()' 'writeKeeperHeartbeat();' "runLoop writes the keeper heartbeat every iteration"
body_lacks "$NS" 'private void writeKeeperHeartbeat()' 'keeper.pid' "the heartbeat writer never touches keeper.pid (diagnostics only)"
lacks "$NS" 'private void clearKeeperFiles' "C2 reuses deleteKeeperFiles (no second keeper deletion helper)"
count_eq "$NS" 'private void deleteKeeperFiles()' 1 "there is exactly one keeper-file deletion helper (deleteKeeperFiles)"
has "$NS" 'watchdog.restartsZ0d()' "NodeService writes restarts_z0d from the monotonic WatchdogPolicy counter"
body_has "$NS" 'private void writeState(boolean rpcOk, int height, int thermal, float batTemp, long freeMb, boolean terminal)' 'watchdog.restartsZ0d()' "writeState writes restarts_z0d from watchdog.restartsZ0d()"
body_has "$NS" 'private void writeState(boolean rpcOk, int height, int thermal, float batTemp, long freeMb, boolean terminal)' 'if (terminal) ms.put("running", false);' "the terminal stopped state never reports a running miner (G7)"
# WP2 C2 review (G4): the 5-min 'still stopping' wait log fires for every stop initiator from tick().
body_has "$NS" 'private void tick(int n)' 'watchdog.takeWaitLog(z0d, zTicks, now)' "tick() services the stopping wait log every 5 min for every stop initiator"
body_has "$NS" 'private void tick(int n)' 'still stopping' "tick() logs the documented still-stopping wait line"
# WP2 C2 review (G3): every intentional z0-miner SIGTERM tells MinerGuard the exit is expected.
body_has "$NS" 'private static void killMinerExpected(int pid)' 'noteExpectedStop(pid)' "killMinerExpected tells MinerGuard the miner exit is expected before signalling"
body_has "$NS" 'private void stopMinerExpected(int pid, long now)' 'noteExpectedStop(pid)' "stopMinerExpected tells MinerGuard the miner exit is expected before signalling"
body_has "$NS" 'private boolean stopForMigration()' 'killMinerExpected(p)' "the migration stop of z0-miner is an expected stop"
body_has "$NS" 'private void killAll()' 'killMinerExpected(p)' "killAll routes the z0-miner SIGTERM through killMinerExpected"
body_has "$NS" 'public void onDestroy()' 'killMinerExpected(p)' "onDestroy routes the z0-miner SIGTERM through killMinerExpected"
body_has "$NS" 'static String quiesceForRestore()' 'killMinerExpected(p)' "restore quiesce routes the z0-miner SIGTERM through killMinerExpected"
body_has "$NS" 'private void tick(int n)' 'killMinerExpected(p)' "duplicate z0-miner cleanup routes the SIGTERM through killMinerExpected"
# WP2 C2 review (G6): migration lifecycle heartbeat/state and gating.
body_has "$NS" 'private boolean stopForMigration()' 'writeKeeperHeartbeat();' "the migration stop wait refreshes the keeper heartbeat"
body_has "$NS" 'private boolean stopForMigration()' 'writeMigrationState();' "the migration stop wait refreshes the pending migration state"
body_has "$NS" 'private boolean ensureMigratedV3()' 'writeMigrationState();' "ensureMigratedV3 writes the pending migration state before the slow part"
body_has "$NS" 'private boolean deferMigration(File marker, String reason)' 'migrationBlocked = false;' "a deferral clears any earlier blocked flag"
body_has "$NS" 'private boolean deferMigration(File marker, String reason)' 'migrationBlockedReason = "";' "a deferral clears any earlier blocked reason"
body_has "$NS" 'private boolean blockMigration(File marker, String reason)' 'migrationNoteLogged = "";' "a block clears any earlier deferral note"
body_has "$NS" 'private void writeMigrationState()' 'if (migrationBlocked && !migrationBlockedReason.isEmpty())' "writeMigrationState emits migration_reason only when blocked"
body_has "$NS" 'private void writeMigrationState()' 'if (!migrationBlocked && !migrationNoteLogged.isEmpty())' "writeMigrationState emits migration_note only when not blocked"
rl_body2="$(method_body "$NS" 'private void runLoop()')"
rl_ninc_n="$(printf '%s\n' "$rl_body2" | grep -Fc 'n++;' || true)"
if [ "$rl_ninc_n" = "1" ]; then ok "runLoop advances the tick counter only in the main loop, never in the migration wait (G6)"; else bad "runLoop advances the tick counter only in the main loop, never in the migration wait (G6)" "found $rl_ninc_n 'n++;' in runLoop"; fi
body_has "$NS" 'private void runLoop()' 'writeState(false, -1, stateThermal, stateBatTemp, stateFreeMb);' "runLoop flips manager.state at once after a successful migration (G6)"
has "$NS" 'private boolean gracefulStopZ0d(int pid, long startTicks, String reason)' "NodeService has the single-SIGTERM gracefulStopZ0d helper"
body_has "$NS" 'private boolean gracefulStopZ0d(int pid, long startTicks, String reason)' 'watchdog.requestStop(' "gracefulStopZ0d sends one SIGTERM through WatchdogPolicy.requestStop"
body_has "$NS" 'private boolean gracefulStopZ0d(int pid, long startTicks, String reason)' 'no second signal' "gracefulStopZ0d logs the wait without a second signal"
body_has "$NS" 'private void checkStorageTiers(long freeMb)' 'gracefulStopZ0d(' "the low-storage stop uses gracefulStopZ0d"
body_has "$NS" 'private boolean lowStorageHold()' 'watchdog.onLowStorageCleared();' "a cleared low-storage hold becomes a RESUME start"
has "$NS" 'STALL: height ' "the stall log prefix is kept (grep/docs continuity)"
body_has "$NS" 'private void tick(int n)' 'outbound' "the stall restart log includes the outbound peer count (F057)"
body_has "$NS" 'private void tick(int n)' 'waiting for peers' "a 15-min stall with zero peers is logged and not restarted"
body_has "$NS" 'private void tick(int n)' 'gracefulStopZ0d(' "stall restart and RPC-unreachable restart use gracefulStopZ0d"
body_lacks "$NS" 'private void tick(int n)' 'kill(z0d)' "tick never sends a raw signal to z0d (single-SIGTERM rule)"
body_has "$NS" 'private void tick(int n)' 'watchdog.autoAllowed(now)' "the automatic z0d restart is budgeted (autoAllowed)"
body_has "$NS" 'private void tick(int n)' 'watchdog.nextStartKind()' "the z0d start kind comes from WatchdogPolicy.nextStartKind"
body_has "$NS" 'private void tick(int n)' 'started z0d (' "the z0d start log keeps the 'started z0d' substring (update_android.sh)"
lacks "$NS" 'n % 30 == 0' "the 1-minute rate-limit clear shortcut is gone (F058/F081)"
lacks "$NS" 'canRestart(z0dRestarts' "z0d no longer uses the old canRestart list"
body_has "$NS" 'private void writeManagerState(JSONObject o)' 'manager.state write failed' "a failed manager.state write is logged (throttled)"
body_has "$NS" 'private void writeMigrationState()' 'writeManagerState(o)' "writeMigrationState writes through writeManagerState"
body_has "$NS" 'private void writeMigrationState()' 'migration_retry_in_secs' "writeMigrationState reports the retry countdown"
body_has "$NS" 'private void writeMigrationState()' 'restarts_z0d' "writeMigrationState reports restarts_z0d"
body_has "$NS" 'private boolean serviceWhileMigrationPending()' 'handleCtl(0, -1, now)' "the migration wait answers run/ctl (F032)"
body_has "$NS" 'private boolean serviceWhileMigrationPending()' 'Update blocked' "the migration wait notification says Update blocked when blocked"
body_has "$NS" 'private boolean serviceWhileMigrationPending()' 'writeMigrationState();' "the migration wait keeps manager.state fresh"
body_has "$NS" 'private boolean handleCtl(int z0d, long z0dTicks, long now)' 'ctl: stop-all' "handleCtl owns the shared run/ctl stop-all"
body_has "$NS" 'private boolean handleCtl(int z0d, long z0dTicks, long now)' 'synchronized (loopLock)' "ctl stop-all sets stopped under loopLock"
body_has "$NS" 'private boolean handleCtl(int z0d, long z0dTicks, long now)' 'watchdog.onManualRestart()' "ctl start/restart is a manual start (no budget, no count)"
body_has "$NS" 'private boolean handleCtl(int z0d, long z0dTicks, long now)' 'minerGuard.onManualStart(now)' "ctl miner-start/miner-restart clears the miner guard budget"
body_has "$NS" 'public int onStartCommand(Intent intent, int flags, int startId)' 'synchronized (loopLock)' "onStartCommand writes stopped under loopLock"
body_has "$NS" 'public int onStartCommand(Intent intent, int flags, int startId)' 'stopped = false;' "onStartCommand clears stopped when it starts the loop"
body_has "$NS" 'public int onStartCommand(Intent intent, int flags, int startId)' 'EXTRA_ALARM' "onStartCommand handles the watchdog alarm start (F085)"
body_has "$NS" 'public int onStartCommand(Intent intent, int flags, int startId)' 'user-stopped' "onStartCommand checks the user-stopped marker atomically"
body_has "$NS" 'public int onStartCommand(Intent intent, int flags, int startId)' 'runLoopEntry' "onStartCommand runs the loop through runLoopEntry"
body_has "$NS" 'public int onStartCommand(Intent intent, int flags, int startId)' 'deleteKeeperFiles();' "ACTION_STOP still deletes the keeper files through the worker"
body_has "$NS" 'private void runLoopEntry()' 'loop = null;' "runLoopEntry clears the loop reference"
body_has "$NS" 'private void runLoopEntry()' 'loop.start()' "runLoopEntry restarts the loop while !stopped (finally-restart, F085)"
body_has "$NS" 'private void runLoopEntry()' 'synchronized (loopLock)' "runLoopEntry publishes the loop under loopLock"
body_has "$NS" 'public void onDestroy()' 'z0-miner' "onDestroy stops z0-miner (F090)"
body_has "$NS" 'public void onDestroy()' 'miner stopped: service destroyed' "onDestroy logs the miner stop"
has "$NS" 'private void tickMiner(int n, long now)' "NodeService has the tickMiner adapter"
body_has "$NS" 'private void tickMiner(int n, long now)' 'MinerGuard' "tickMiner delegates to MinerGuard"
body_has "$NS" 'private void tickMiner(int n, long now)' 'minerGuard.decide(in)' "tickMiner applies the MinerGuard decision"
body_lacks "$NS" 'private void tickMiner(int n, long now)' 'canRestart(' "tickMiner no longer uses the old canRestart miner list"
body_has "$NS" 'private void startMiner(JSONObject cfg, long now)' 'minerGuard.onStartFailed(now)' "a failed miner spawn counts against the crash budget"
body_has "$NS" 'private void writeState(boolean rpcOk, int height, int thermal, float batTemp, long freeMb, boolean terminal)' 'JSONObject ms = minerStateJson();' "writeState reports miner_state"
has "$NS" '"paused_since"' "miner_state reports paused_since"
has "$NS" 'voter_uptime_at' "writeState reports voter_uptime_at"
has "$NS" 'z0d_uptime_at' "writeState reports z0d_uptime_at"
has "$NS" 'dash_uptime_at' "writeState reports dash_uptime_at"
has "$NS" 'miner_uptime_at' "writeState reports miner_uptime_at"
has "$NS" 'stateVoterPid' "writeState pairs voter_uptime_s with the sampled voter pid"
body_has "$NS" 'private void batterySample(int z0dPid)' 'stateCpuPct = -1;' "batterySample clears the z0d CPU when z0d is absent (A4)"
body_has "$NS" 'private JSONObject storageEstimate(long freeMb)' 'if (!histContent.equals(prevHist)) writeTextAtomic(hf, histContent);' "storage.history is rewritten atomically only when its content changed (F084)"
body_has "$NS" 'private void sampleStorage(long simFreeMb)' 'writeTextAtomic(hf, content)' "storage.alloc.history is written atomically"
# WP2 C2 review (G5/F084): stale-temp cleanup matches the unique per-call run/*.v3tmp names.
body_has "$NS" 'public void onCreate()' 'cleanupRunTmps();' "onCreate removes stale run/*.v3tmp temp files through cleanupRunTmps"
body_has "$NS" 'private void cleanupRunTmps()' '.v3tmp' "cleanupRunTmps matches the unique per-call *.v3tmp temp names"
body_has "$NS" 'private void cleanupRunTmps()' 'listFiles()' "cleanupRunTmps scans the single run/ directory (bounded)"
body_has "$NS" 'private void cleanupRunTmps()' '60_000L' "cleanupRunTmps only removes temps older than 60 s (never one being written now)"
has "$WR" 'EXTRA_ALARM' "WatchdogReceiver tags the alarm start with EXTRA_ALARM"
has "$WR" 'user-stopped' "WatchdogReceiver still skips while run/user-stopped exists"
# --- MainActivity
lacks "$MA" '/proc/' "MainActivity has no /proc check any more (F082)"
has "$MA" 'KeeperHeartbeat.parse(' "MainActivity parses run/keeper.heartbeat through KeeperHeartbeat.parse"
body_has "$MA" 'private void refresh()' 'KeeperHeartbeat.parse(' "refresh() uses KeeperHeartbeat.parse for the Background card"
body_has "$MA" 'private void refresh()' 'Foreground service is running (watchdog heartbeat' "the Background card shows the running heartbeat age"
body_has "$MA" 'private void refresh()' 'Foreground service watchdog is stopped' "the Background card shows a stopped watchdog"
body_has "$MA" 'private void refresh()' 'Foreground service not detected yet.' "the Background card shows not detected yet without a heartbeat"
body_has "$MA" 'private void refresh()' 'migration_pending' "refresh() reads migration_pending"
body_has "$MA" 'private void refresh()' 'migration_blocked' "refresh() reads migration_blocked"
body_has "$MA" 'private void refresh()' 'migration_reason' "refresh() reads migration_reason"
body_has "$MA" 'private void refresh()' 'migration_note' "refresh() reads migration_note"
body_has "$MA" 'private void refresh()' 'Updating app files' "refresh() shows the updating card during a pending migration"
body_has "$MA" 'private void refresh()' 'Update blocked' "refresh() shows Update blocked for a blocked migration"
body_has "$MA" 'private void refresh()' 'since service start' "refresh() labels the watchdog restart count since service start"
body_has "$MA" 'private void maybeStartServiceOnOpen()' 'KeeperHeartbeat.shouldStartOnOpen' "maybeStartServiceOnOpen uses the KeeperHeartbeat open-app rule"
body_has "$MA" 'protected void onResume()' 'maybeStartServiceOnOpen();' "MainActivity.onResume restarts a stopped/dead service on open (F027)"
has "$MA" 'protected void onNewIntent(Intent intent)' "MainActivity has onNewIntent for singleTop launcher taps"
body_has "$MA" 'protected void onNewIntent(Intent intent)' 'maybeStartServiceOnOpen();' "MainActivity.onNewIntent restarts a stopped/dead service on open"
body_has "$MA" 'private void setAdvanced(' 'miner_state' "MainActivity Advanced shows the miner_state"
# --- DashboardActivity
has "$DA" 'KeeperHeartbeat.parse(' "DashboardActivity reads run/keeper.heartbeat through KeeperHeartbeat.parse"
has "$DA" 'private void maybeStartServiceOnOpen()' "DashboardActivity has maybeStartServiceOnOpen"
body_has "$DA" 'protected void onResume()' 'maybeStartServiceOnOpen();' "DashboardActivity.onResume restarts a stopped/dead service on open (F027)"
body_has "$DA" 'protected void onNewIntent(Intent intent)' 'maybeStartServiceOnOpen();' "DashboardActivity.onNewIntent restarts a stopped/dead service on open"
has "$DA" 'private JSONObject migrationStateFromFile()' "DashboardActivity has migrationStateFromFile"
body_has "$DA" 'private JSONObject migrationStateFromFile()' 'migration_pending' "migrationStateFromFile reads migration_pending"
body_has "$DA" 'private JSONObject migrationStateFromFile()' '> 30' "migrationStateFromFile ignores a manager.state older than 30 s"
has "$DA" 'private void showMigrationPanel(JSONObject st)' "DashboardActivity has showMigrationPanel"
body_has "$DA" 'private void showMigrationPanel(JSONObject st)' 'migration_reason' "showMigrationPanel shows the migration reason"
body_has "$DA" 'private void showMigrationPanel(JSONObject st)' 'Update blocked' "showMigrationPanel shows Update blocked"
body_has "$DA" 'private void ensureMigPanel()' '"Retry"' "the migration panel has a Retry button"
body_has "$DA" 'public void onReceivedError(WebView view, WebResourceRequest req, android.webkit.WebResourceError err)' 'migrationStateFromFile()' "onReceivedError shows the migration panel instead of the browser error page"
body_has "$DA" 'public void onReceivedError(WebView view, WebResourceRequest req, android.webkit.WebResourceError err)' 'showUnreachablePanel()' "onReceivedError shows the native unreachable panel after the retries"
body_has "$DA" 'public void onPageFinished(WebView view, String url)' 'hideMigrationPanel();' "onPageFinished hides the migration panel"
# WP2 C2 review (G8): only a successful main-frame load hides the panels / resets the retries.
body_has "$DA" 'public void onPageFinished(WebView view, String url)' 'if (!webLoadFailed)' "onPageFinished only resets retries and hides the panels after a successful load (G8)"
body_has "$DA" 'public void onPageStarted(WebView view, String url, android.graphics.Bitmap favicon)' 'webLoadFailed = false;' "onPageStarted clears the failed-load flag for the new main-frame load (G8)"
body_has "$DA" 'private final Runnable migrationPoll' 'hideMigrationPanel();' "the migration poll hides the panel when the migration finished (G8)"
body_has "$DA" 'private void reloadWebNow()' 'pendingReload = true;' "reloadWebNow hides the panels and keeps the reload pending while locked (G8)"
body_has "$DA" 'private void hideLock()' 'recheckMigrationOnResume();' "hideLock re-checks the migration state on unlock (G8)"
body_has "$DA" 'protected void onResume()' 'recheckMigrationOnResume();' "onResume re-checks the migration state (G8)"
body_has "$DA" 'private void pollToken()' 'migrationStateFromFile()' "pollToken checks the migration state without a token (G8)"
body_has "$DA" 'private void pollToken()' 'showMigrationPanel(mig)' "pollToken shows the migration panel while the token is missing (G8)"
body_has "$DA" 'private void pollToken()' 'ensureNodeScreenButton();' "the normal start screen offers Open node screen (G8)"
body_has "$DA" 'protected void onNewIntent(Intent intent)' 'reloadKeepingRoute();' "EXTRA_RELOAD reloads the current page and keeps the dashboard hash route (G8)"
body_has "$DA" 'private void maybeStartServiceOnOpen()' 'webLoadFailed || migPanelShown || unreachableShown' "maybeStartServiceOnOpen reloads only when the page was down or the migration panel was showing (G8)"
has "$DA" 'migrationPoll' "DashboardActivity polls the migration state while the panel is shown"
# WP2 C2 review (G7): MainActivity text fixes.
body_has "$MA" 'private void refresh()' 'last heartbeat unreadable' "the Background card never prints a null heartbeat age (G7)"
body_has "$MA" 'private void refresh()' 'Updating app files — estimates appear after the update.' "the storage card follows the migration card instead of claiming an initial sync (G7)"
body_has "$MA" 'private void setAdvanced(' 'if (live && mj != null && mj.length() > 0)' "Advanced shows the miner state only from a live manager.state (G7)"
# --- ui.js (comment-stripped function bodies: WP2 C2 review G10 - a comment cannot satisfy these)
has "$UI" 'function keeperStateHtml(a)' "ui.js has keeperStateHtml (tri-state keeper)"
body_has "$UI" 'function keeperStateHtml(a)' 'unknown (not reported)' "ui.js renders unknown (not reported) for an unreported keeper (code, not comment)"
body_has "$UI" 'function keeperTone(a)' 'return a === true ? "ok" : a === false ? "bad" : "mut";' "ui.js has keeperTone"
body_has "$UI" 'function systemResources()' 'if (p.keeper_alive === false) keeperDown++;' "ui.js keeper-down counts only keeper_alive === false (code, not comment)"
body_has "$UI" 'function systemResources()' 'z0d CPU (one core = 100 %)' "ui.js labels the z0d CPU honestly (one core = 100 %)"
body_has "$UI" 'function systemResources()' 'z0d CPU % (one core = 100 %)' "ui.js chart unit label names the z0d CPU scale"
body_has "$UI" 'function viewOverview()' 'z0d CPU % (one core = 100 %)' "ui.js Overview chart unit label names the z0d CPU scale"
body_has "$UI" 'function systemResources()' 'const cpuMax = Math.max(100, Math.ceil(Math.max(0, ...cpuPts.map((p) => p[1])) / 100) * 100);' "ui.js syCpu axis scales from the history values (never clipped) (G9)"
body_has "$UI" 'function viewOverview()' 'const ovCpuMax = Math.max(100, Math.ceil(Math.max(0, ...cpuPts.map((p) => p[1])) / 100) * 100);' "ui.js ovHealth axis scales from the history values (never clipped) (G9)"
body_has "$UI" 'function nodePanel()' 's.keeper_heartbeat_age_secs' "ui.js renders the keeper heartbeat age (positive replacement for the C1 placeholder)"
body_has "$UI" 'function nodePanel()' 'since service start' "ui.js labels the restart counter since service start"
has "$UI" 'function migrationBannerHtml(s)' "ui.js has migrationBannerHtml"
body_has "$UI" 'function migrationBannerHtml(s)' 'Updating app files' "ui.js migration banner says Updating app files"
body_has "$UI" 'function migrationBannerHtml(s)' 'Update blocked' "ui.js migration banner says Update blocked"
stripped_has "$UI" 'Mining is enabled — paused (' "ui.js shows the enabled — paused (<reason>) miner banner (code, not comment)"
stripped_has "$UI" 'automatic restarts are rate-limited' "ui.js shows the miner rate-limit note in the enabled/paused banner (code, not comment)"
stripped_has "$UI" 'watchdog restart(s) since service start' "ui.js Node Uptime card counts watchdog restarts since service start (code, not comment)"
body_has "$UI" 'function nodePanel()' 'Watchdog restarts (z0d, since service start)' "ui.js labels the watchdog restart row"
body_has "$UI" 'function nodePanel()' 'stopping — the node is down' "ui.js shows the stopping voter state"
lacks "$UI" 'restart(s) by the watchdog' "ui.js no longer says restart(s) by the watchdog"
has "$UI" 'bring it back to the screen' "ui.js stop-all wording says to bring the app back to the screen"
# --- dashboard Rust
has "$MN" 'keeper_heartbeat_age_secs' "main.rs reports keeper_heartbeat_age_secs (D3)"
has "$MN" 'fn keeper_state(root: &Path, now: u64)' "main.rs has keeper_state()"
body_has "$MN" 'fn keeper_state(root: &Path, now: u64)' 'KEEPER_HEARTBEAT_MAX_AGE_SECS' "keeper_state uses the 10 s heartbeat freshness"
body_has "$MN" 'fn keeper_state(root: &Path, now: u64)' 'target_os = "android"' "keeper_state never probes /proc on Android"
has "$MN" 'const KEEPER_HEARTBEAT_MAX_AGE_SECS: u64 = 10;' "KEEPER_HEARTBEAT_MAX_AGE_SECS is 10 s"
has "$MN" 'fn mstate_uptime(' "main.rs has mstate_uptime() (F108)"
has "$MN" 'const MSTATE_UPTIME_MAX_AGE_SECS: u64 = 45;' "MSTATE_UPTIME_MAX_AGE_SECS is 45 s"
has "$MN" 'fn cpu_with_source(' "main.rs has cpu_with_source() (F083)"
has "$MN" 'fn voter_stopping(' "main.rs has voter_stopping() (F108)"
has "$MN" 'fn miner_guard_view(' "main.rs has miner_guard_view() (F034)"
has "$MN" '"cpu_source"' "main.rs status reports system.cpu_source"
has "$MN" '"keeper_heartbeat_age_secs".into()' "main.rs status reports keeper_heartbeat_age_secs"
has "$MN" '"migration_pending".into()' "main.rs status reports migration_pending"
has "$MN" 'fn migration_view(' "main.rs gates the migration fields in migration_view() (G6)"
body_has "$MN" 'fn migration_view(' 'z0d_running' "migration_view ignores a leftover payload while z0d is running (G6)"
has "$MN" '"stopping".into()' "main.rs status reports voter.stopping"
has "$MN" '"paused_reason".into()' "main.rs status reports miner.paused_reason"
has "$MN" 'kvRow(s.keeper_alive)' "the /classic page renders the tri-state keeper (kvRow)"
has "$MN" 'unknown (not reported)' "main.rs /classic renders unknown (not reported) for an unreported keeper"
has "$MN" "y.cpu_source==='z0d'?'z0d CPU (one core = 100 %)':'CPU'" "the /classic page labels the z0d CPU"
has "$INSR" 'cpu_source' "insights.rs history records cpu_source"
# --- NodeService draft-F assertions (WP2 C2 review G10)
has "$NS" 'restart rate limit' "NodeService logs the restart rate limit text (update_android.sh greps it)"
lacks "$NS" 'writeText(new File(run, "manager.state")' "no non-atomic manager.state write remains (every writer uses writeManagerState)"
# --- docs
has "$AR" 'keeper.heartbeat' "ARCHITECTURE.md documents run/keeper.heartbeat"
has "$AR" '5 automatic restarts' "ARCHITECTURE.md documents the 5 automatic restarts per 10 min budget"
has "$AR" 'single SIGTERM' "ARCHITECTURE.md documents the single SIGTERM rule"
has "$AR" 'keeper_heartbeat_age_secs' "ARCHITECTURE.md documents keeper_heartbeat_age_secs"
has "$TS" 'not charging (charging-only mining)' "TROUBLESHOOTING.md documents the charging-only miner pause"
has "$TS" 'still stopping' "TROUBLESHOOTING.md documents the z0d still stopping (no second signal) log"
has "$TS" 'Update blocked' "TROUBLESHOOTING.md documents Update blocked"
has "$MG" 'Update blocked' "MIGRATION_V3.md documents Update blocked"
has "$UG" 'force-stop' "USER_GUIDE.md documents force-stop as the miner hard stop"
has "$UG" 'bring the app back to the screen' "USER_GUIDE.md documents the open-app stop-all semantics"
has "$UG" 'one core = 100 %' "USER_GUIDE.md documents the z0d CPU scale"
# WP2 C2 review (G11): docs match the implemented rules.
has "$AR" 'outbound unknown and at least one peer in total' "ARCHITECTURE.md states the exact peer-gated STALL rule (G11)"
has "$AR" 'single-SIGTERM stop (peer-gated stall restart)' "ARCHITECTURE.md diagram shows the single-SIGTERM peer-gated restart (G11)"
has "$TS" 'peer-gated' "TROUBLESHOOTING.md says the stalled restart is peer-gated (G11)"
has "$TS" 'counted from the clear' "TROUBLESHOOTING.md states the guard-resume cooldown runs after the condition clears (G11)"
has "$ROOT/docs/BUILD_GUIDE.md" 'KeeperHeartbeat, WatchdogPolicy, MinerGuard' "BUILD_GUIDE.md lists the C2 pure-Java helpers (G11)"
lacks "$SEC" 'heartbeat/heartbeat' "SECURITY.md has no duplicated heartbeat phrase (G11)"
# --- fixtures + selftest (code-bearing checks: WP2 C2 review G10)
body_has "$ROOT/tests/ui/fixture_server.rs" 'if let Some(k) = q.get("keeper")' '"unknown" => 1' "fixture_server parses &keeper=unknown|false in code"
body_has "$ROOT/tests/ui/fixture_server.rs" 'if let Some(mp) = q.get("minerpaused")' '"rate_limited" => Some("rate_limited"),' "fixture_server supports &minerpaused= in code"
body_has "$ROOT/tests/ui/fixture_server.rs" 'if let Some(kh) = q.get("keeperhist")' '"down" => "down"' "fixture_server supports &keeperhist= in code"
body_has "$ROOT/tests/ui/fixture_server.rs" 'if let Some(mg) = q.get("migration")' '"blocked" => Some("blocked"),' "fixture_server supports &migration=pending|blocked in code"
body_has "$ROOT/tests/ui/fixture_server.rs" 'if let Some(c) = q.get("cpu")' '"none" => "null"' "fixture_server supports &cpu=none (unreported live source, G9)"
has "$SELF" 'keeper=unknown' "the UI selftest exercises the keeper unknown fixture"
has "$SELF" 'minerpaused=charging' "the UI selftest exercises the paused miner fixture"
has "$SELF" 'migration=blocked' "the UI selftest exercises the blocked migration fixture"
has "$SELF" 'histcpu=180' "the UI selftest exercises the z0d CPU > 100 % chart axis fixture"
has "$SELF" 'histcpu=180&cpu=none' "the UI selftest exercises the > 100 % axis with an unreported live CPU source (G9)"
has "$ROOT/tests/ui/api_smoke.sh" 'keeper_heartbeat_age_secs' "api_smoke checks the keeper heartbeat age"
has "$ROOT/tests/ui/api_smoke.sh" '"cpu_source":"z0d"' "api_smoke checks the z0d CPU source on hosts without /proc"

echo "== C2 verification fix round 2 (16 findings)"
# 1. ctl stop-all: snapshot gen/stopped first, side effects only while still stopped, main-looper undo.
body_has "$NS" 'private boolean handleCtl(int z0d, long z0dTicks, long now)' 'final boolean[] sideEffects = {false};' "ctl stop-all tracks whether its side effects were applied"
body_before "$NS" 'private boolean handleCtl(int z0d, long z0dTicks, long now)' 'gen = startGen;' 'writeText(new File(run, "user-stopped"), "1\n");' "ctl stop-all snapshots the generation/stopped before writing run/user-stopped"
body_before "$NS" 'private boolean handleCtl(int z0d, long z0dTicks, long now)' 'gen = startGen;' 'cancelWatchdogAlarm();' "ctl stop-all snapshots the generation/stopped before cancelling the watchdog alarm"
body_has "$NS" 'private boolean handleCtl(int z0d, long z0dTicks, long now)' 'undo = !stopped && gen != startGen;' "ctl stop-all undoes only when a newer start superseded the stop"
body_has "$NS" 'private boolean handleCtl(int z0d, long z0dTicks, long now)' 'else if (undo && sideEffects[0])' "ctl stop-all undoes the marker/alarm on the main looper when a newer ACTION_START won"
body_has "$NS" 'private boolean handleCtl(int z0d, long z0dTicks, long now)' 'new File(run, "user-stopped").delete();' "ctl stop-all's abort path removes the user-stopped marker it wrote"
body_has "$NS" 'private boolean handleCtl(int z0d, long z0dTicks, long now)' 'scheduleWatchdogAlarm();' "ctl stop-all's abort path re-arms the watchdog alarm it cancelled"
# 2. loopTerminal cleared unconditionally under loopLock in ACTION_START.
body_before "$NS" 'public int onStartCommand(Intent intent, int flags, int startId)' 'loopTerminal = false;' 'if (cur == null || !cur.isAlive())' "ACTION_START clears loopTerminal unconditionally before the loop-liveness branch"
# 3. ACTION_STOP worker final check + stopSelf(startId) on the main looper.
body_has "$NS" 'if (ACTION_STOP.equals(action))' 'final int stopStartId = startId;' "the ACTION_STOP worker captures its startId for stopSelf(startId)"
body_has "$NS" 'if (ACTION_STOP.equals(action))' 'getMainLooper()' "the ACTION_STOP worker's final stop check runs on the main looper"
# 4. miner spawn path stopped re-checks.
body_has "$NS" 'private void tickMiner(int n, long now)' 'if (stopped) return;' "tickMiner never decides or starts the miner after a stop landed mid-tick"
body_has "$NS" 'private void startMiner(JSONObject cfg, long now)' 'if (stopped) return;' "startMiner never spawns z0-miner after a stop landed mid-tick"
body_before "$NS" 'private void startMiner(JSONObject cfg, long now)' 'if (stopped) return;' 'spawn("z0-miner"' "startMiner re-checks stopped before spawning z0-miner"
# 5/6. MinerGuard multi-pid expected-stop set surviving a manual Start.
has "$MW" 'expectedStopPids' "MinerGuard tracks expected-stop pids in a set"
has "$MW" 'static final int MAX_EXPECTED_STOP_PIDS = 16;' "MinerGuard bounds the expected-stop pid set"
body_has "$MW" 'void onManualStart(long now)' 'if (expectedStopPids.isEmpty()) expectedStop = false;' "onManualStart keeps the specific expected-stop pids and drops only the manual-stop wildcard"
body_lacks "$MW" 'void onManualStart(long now)' 'expectedStopPids.clear();' "onManualStart never clears the specific expected-stop pids"
body_has "$MW" 'void noteExpectedStop(int pid)' 'markStopSignalled(pid);' "noteExpectedStop adds the pid to the expected-stop set"
lacks "$MW" 'stopPid' "MinerGuard no longer uses the single stopPid slot"
has "$C2T" 'guard STOP -> manual Start -> pid exits -> START, no crash restart' "C2HelpersTest covers guard STOP -> manual Start -> exit without a crash"
has "$C2T" 'two expected-stop pids, tracked pid gone -> START with no crash' "C2HelpersTest covers the multi-pid expected-stop set"
# 7. migration retry starts with a clean pending state; log dedup in separate fields.
body_has "$NS" 'private boolean ensureMigratedV3()' 'migrationBlocked = false;' "ensureMigratedV3 clears the previous blocked flag on a retry"
body_has "$NS" 'private boolean ensureMigratedV3()' 'migrationBlockedReason = "";' "ensureMigratedV3 clears the previous blocked reason on a retry"
body_has "$NS" 'private boolean ensureMigratedV3()' 'migrationNoteLogged = "";' "ensureMigratedV3 clears the previous deferral note on a retry"
body_before "$NS" 'private boolean ensureMigratedV3()' 'migrationNoteLogged = "";' 'writeMigrationState();' "ensureMigratedV3 clears the stale migration state before writing the pending state"
body_has "$NS" 'private boolean blockMigration(File marker, String reason)' 'migrationLastBlockLogged' "blockMigration dedups the MIGRATION BLOCKED log on a separate last-logged field"
body_has "$NS" 'private boolean deferMigration(File marker, String reason)' 'migrationLastDeferLogged' "deferMigration dedups the deferred log on a separate last-logged field"
body_has "$NS" 'private void finalizeMigration(' 'migrationLastBlockLogged = "";' "finalizeMigration resets the block log dedup"
# 8. non-terminal writeState never overwrites the terminal stopped state.
body_has "$NS" 'private void writeState(boolean rpcOk, int height, int thermal, float batTemp, long freeMb, boolean terminal)' 'if (!terminal && stopped) return;' "a non-terminal writeState never overwrites the terminal stopped state"
# 9. heartbeat + pending state refreshed through staging/renames/verification.
has "$NS" 'private void refreshMigrationProgress()' "NodeService has refreshMigrationProgress()"
body_has "$NS" 'private void refreshMigrationProgress()' 'writeKeeperHeartbeat();' "refreshMigrationProgress refreshes the keeper heartbeat"
body_has "$NS" 'private void refreshMigrationProgress()' 'writeMigrationState();' "refreshMigrationProgress refreshes the pending migration state"
body_has "$NS" 'private String hashMigrationFile(File f)' 'refreshMigrationProgress();' "hashMigrationFile refreshes heartbeat/state inside its read loop"
body_has "$NS" 'private boolean stageAsset(String assetPath, File tmp, String wantSha256)' 'refreshMigrationProgress();' "stageAsset refreshes heartbeat/state while copying a large asset"
body_has "$NS" 'private String verifyBundled(' 'hashOrEmptyProgress(' "verifyBundled refreshes heartbeat/state while re-hashing"
body_has "$NS" 'private boolean runMigrationV3(' 'refreshMigrationProgress();' "runMigrationV3 refreshes heartbeat/state through staging and renames"
# 10. MainActivity migration card is not suppressed by run/stopped.
body_has "$MA" 'private void refresh()' 'boolean migPending = stateFresh && !st.optBoolean("stopped", false) && st.optBoolean("migration_pending", false);' "MainActivity shows the migration card from state freshness even when run/stopped exists"
# 11. failed reloads keep the hash route.
has "$DA" 'private void reloadKeepingRoute()' "DashboardActivity has reloadKeepingRoute"
has "$DA" 'private void rememberLoopbackUrl(String url)' "DashboardActivity remembers the loopback URL across retries (route kept)"
body_has "$DA" 'private void rememberLoopbackUrl(String url)' 'lastLoopbackUrl = url;' "rememberLoopbackUrl stores the loopback URL"
body_has "$DA" 'private void reloadKeepingRoute()' 'rememberLoopbackUrl(cur);' "reloadKeepingRoute remembers the current loopback URL before reloading"
body_has "$DA" 'protected void onNewIntent(Intent intent)' 'reloadKeepingRoute();' "EXTRA_RELOAD reloads the current page through reloadKeepingRoute (route kept)"
body_has "$DA" 'private void reloadKeepingRoute()' 'web.reload()' "reloadKeepingRoute reloads the current loopback page"
body_has "$DA" 'private void reloadKeepingRoute()' 'web.loadUrl(last)' "reloadKeepingRoute falls back to the last loopback URL (route kept)"
body_has "$DA" 'private void reloadWebNow()' 'reloadKeepingRoute();' "reloadWebNow keeps the route"
body_has "$DA" 'public void onReceivedError(WebView view, WebResourceRequest req, android.webkit.WebResourceError err)' 'reloadKeepingRoute();' "the failed-load retry keeps the route"
# 12. start-screen Open node screen button removed while the migration panel is shown.
body_has "$DA" 'private void showMigrationPanel(JSONObject st)' 'removeNodeScreenButton();' "showMigrationPanel removes the start-screen Open node screen button"
body_has "$DA" 'private void ensureNodeScreenButton()' 'if (migPanelShown) return;' "the start-screen button is never added while the migration panel is shown"
# 13. migration panel Retry works on the token-wait screen (web == null).
body_has "$DA" 'private void ensureMigPanel()' 'retryMigration()' "the migration panel's Retry calls retryMigration()"
body_has "$DA" 'private void retryMigration()' 'migrationStateFromFile()' "retryMigration refreshes the migration state on the token-wait screen"
body_has "$DA" 'private void retryMigration()' 'readToken()' "retryMigration opens the dashboard when a token exists"
body_has "$DA" 'private void retryMigration()' 'initWeb(token)' "retryMigration opens the WebView with the token"
# 14-16. docs wording.
has "$AR" 'after 12 failed retries (the 13th failed load)' "ARCHITECTURE.md states the unreachable panel appears after 12 failed retries (13 failed loads)"
has "$AR" 'stopSelf(startId)' "ARCHITECTURE.md documents the main-looper stopSelf(startId) final stop"
has "$AR" 'removes the marker' "ARCHITECTURE.md documents ctl stop-all's undo of the marker/alarm"
has "$TS" 'each retry starts with a clean pending state' "TROUBLESHOOTING.md documents the clean retry state"
has "$MG" 'clean pending state' "MIGRATION_V3.md documents the clean retry state"
has "$ROOT/tests/ui/README.md" 'reported and labelled `z0d` on hosts without `/proc`' "tests/ui/README.md states the 6e CPU assertion correctly"

echo "== WP2 C3 (Storage Saver reliability, database integrity and recovery)"
AS="$ROOT/app/src/com/gabara/z0node/AssetSync.java"
BPG="$ROOT/docs/BUILD_GUIDE.md"
FX="$ROOT/tests/ui/fixture_server.rs"
API="$ROOT/tests/ui/api_smoke.sh"
PSC="$ROOT/patches/android-statements-cache.patch"
PSM="$ROOT/patches/android-statements-cache.md"
PV3="$ROOT/patches/android-v3-storage.patch"
PT="$ROOT/patches/android-v3-storage-tests.patch"
# F025 dashboard: z0d.log replay detector, startup-banner freshness, running_known, unconfirmed view.
has "$MN" 'fn log_shows_replay(' "main.rs has the z0d.log replay detector log_shows_replay"
has "$MN" 'fn banner_is_current(' "main.rs has the startup-banner freshness rule banner_is_current"
has "$MN" 'log_shows_replay(&tail_file(&log_path, 256_000))' "status() detects a replay from the z0d.log tail"
# WP2 C3 review (F025): the banner freshness uses the z0d start time from /proc or the app's
# pid-matched uptime sample (Android) and falls back to the dashboard's first-seen time; a
# pre-existing banner is never current, and a full replay's "checkpoint not used" line counts
# as the start of a replay before the first loading percent.
has "$MN" 'banner_is_current(z0d_uptime, log_mtime, now_unix(), z0d_first_seen)' "status() compares the banner mtime with the z0d start time (app uptime sample) or first-seen"
has "$MN" 'g.observe(z0d_pids.first().copied(), Instant::now(), now_unix())' "status() tracks the first time the running z0d pid was observed"
body_has "$MN" 'fn banner_is_current(age: Option<f64>, log_mtime: Option<u64>, now: u64, first_seen: Option<u64>) -> bool' 'first_seen.map_or(false, |fs| mt.saturating_add(2) >= fs)' "an unreadable process start never accepts a pre-existing banner"
has "$MN" 'struct FirstSeen' "main.rs has the FirstSeen tracker"
has "$MN" 'l.starts_with("z0d: checkpoint not used (") && l.contains("replaying the block store")' "log_shows_replay treats a checkpoint-not-used line as the start of a replay"
has "$MN" '!banner_is_current(None, Some(now - 9_999), now, Some(now))' "the banner freshness test pins that an old banner is not current without a start time"
has "$MN" 'let running_known = !z0d_pids.is_empty() && running.known && banner_current && !log_replaying;' "running_known requires a current banner and no replay"
has "$MN" 'if o.running_known && running_is_profile(&o.running, target) {' "saver_tick adopts the running profile only with running_known"
has "$MN" '} else if o.node_running && o.running_known && !o.node_user_stopped && !o.low_storage_stop {' "the ON restart branch requires running_known"
has "$MN" '"pending-unconfirmed"' "saver_view reports pending-unconfirmed for an unconfirmed running node"
has "$MN" 'let run = if o.running_known { &o.running } else { &no_run };' "saver_view never reads running_* claims from a stale banner"
# F025 NodeService: a ctl restart during a healthy replay is deferred once and applied when it ends.
has "$NS" 'private boolean pendingCtlRestart = false;' "NodeService has pendingCtlRestart"
# WP2 C3 review (F025): the replay / store-open state is refreshed from the current z0d's own
# log output BEFORE handleCtl (it used to be sampled only every 5th tick, after handleCtl), and
# a restart is deferred while z0d replays OR has not yet confirmed its store is open (the
# first ~1% of a replay prints no loading line).
body_has "$NS" 'private void tick(int n)' 'replayHealthyNow = updateReplay(readReplayState(), now);' "tick() refreshes the replay state before handleCtl"
body_has "$NS" 'private void tick(int n)' 'z0dSpawnLogFrom = spawnLogFrom;' "tick() records where logs/z0d.log ended when it spawned z0d"
body_has "$NS" 'private void tick(int n)' 'boolean replayHealthy = replayHealthyNow;' "the RPC block uses the same replay sample as the top of the tick"
body_has "$NS" 'private ReplayLog.State readReplayState()' 'from = Math.max(from, replayLogFrom);' "readReplayState reads only the current z0d process's own log output"
body_has "$NS" 'private boolean updateReplay(ReplayLog.State rp, long now)' 'if (rp.opened || rp.ready) z0dOpenConfirmed = true;' "the current process's own height/RPC line confirms its store is open"
body_has "$NS" 'private boolean handleCtl(int z0d, long z0dTicks, long now)' 'if (z0d != 0 && (replayActive || !z0dOpenConfirmed)) {' "ctl restart defers while z0d is replaying or has not confirmed its store is open"
body_has "$NS" 'private boolean handleCtl(int z0d, long z0dTicks, long now)' 'pendingCtlRestart = true;' "ctl restart is deferred while z0d replays saved blocks"
body_has "$NS" 'private boolean handleCtl(int z0d, long z0dTicks, long now)' 'gracefulStopZ0d(z0d, z0dTicks, "ctl restart");' "ctl restart uses the single-SIGTERM graceful stop"
body_has "$NS" 'private void tick(int n)' 'log("ctl: restart (deferred during the replay)");' "tick() applies a deferred ctl restart once the replay ends"
body_has "$NS" 'private void tick(int n)' 'if (!replayActive && z0dOpenConfirmed && pendingCtlRestart) {' "tick() applies a deferred restart only once the store is confirmed open"
body_has "$NS" 'private void tick(int n)' 'gracefulStopZ0d(z0d, zTicks, "ctl restart");' "the deferred ctl restart uses the single-SIGTERM graceful stop"
body_has "$NS" 'private void tick(int n)' 'pendingCtlRestart = false;' "pendingCtlRestart is cleared when z0d is gone"
# F026: the latest prune-related line decides last_prune_error. WP2 C3 review: the startup
# statements fill line is not a proof-pruning success and never clears a standing prune error.
has "$MN" 'fn prune_line_is_error(' "main.rs classifies prune error lines"
has "$MN" 'fn prune_line_is_success(' "main.rs classifies prune success lines"
body_has "$MN" 'fn prune_log_summary(redacted_z0d_tail: &str)' 'prune_line_is_success(l)' "prune_log_summary lets the latest success line clear last_prune_error"
body_lacks "$MN" 'fn prune_line_is_success(l: &str) -> bool' 'statements index' "prune_line_is_success ignores the startup statements fill line"
has "$MN" 'assert!(!prune_line_is_success(fill)' "a test pins that the statements fill line is not a prune success"
lacks "$MN" 'l.contains("released no space") || l.contains("proof pruning skipped")' "the old any-error-in-tail filter is gone"
# F076: fractional measured physical values only for the estimate state; honest tiny labels.
has "$MA" 'Below 1 MB/day' "MainActivity labels a tiny measured rate 'Below 1 MB/day'"
has "$MA" 'Less than a day' "MainActivity labels a lifespan under a day 'Less than a day'"
body_has "$NS" 'private JSONObject storageEstimate(long freeMb)' 'StoragePolicy.STATE_ESTIMATE.equals(fc.state)' "storageEstimate emits physical fields only in the estimate state"
body_lacks "$NS" 'private JSONObject storageEstimate(long freeMb)' 'Math.round(fc.physicalBytesPerDay' "storageEstimate keeps the fractional physical rate (no whole-MiB rounding)"
body_lacks "$NS" 'private JSONObject storageEstimate(long freeMb)' 'Math.round(fc.daysToStop * 10.0)' "storageEstimate keeps the fractional days-to-stop"
has "$NS" 'storage estimate error' "storageEstimate logs an internal error once instead of returning an empty object silently"
has "$MN" 'fn measured_physical_growth(' "main.rs has the measured_physical_growth helper"
has "$MN" 'fn measured_physical_lifespan(' "main.rs has the measured_physical_lifespan helper"
has "$UI" 'Below 1 MB/day' "ui.js labels a tiny measured rate 'Below 1 MB/day'"
has "$UI" 'Less than a day' "ui.js labels a lifespan under a day 'Less than a day'"
# F077: tri-state hole-punch probe.
has "$MN" 'fn classify_punch(rc: i32, errno: i32, before: u64, after: u64) -> Option<bool>' "main.rs classifies the fallocate probe result tri-state"
has "$MN" 'fn probe_punch(dir: &Path) -> Option<bool>' "probe_punch returns Option<bool> (unknown is not unsupported)"
has "$MN" 'fn punch_cached(c: &mut PunchProbe, now: u64, probe: impl FnOnce() -> Option<bool>) -> Option<bool>' "punch_cached never caches an unknown probe answer"
has "$MN" '"punch_supported_unknown".into()' "storage reports punch_supported_unknown"
has "$MN" '("punch_supported".into(), match punch_supported { Some(v) => J::Bool(v), None => J::Null })' "storage.punch_supported is a bool or null"
body_lacks "$MN" 'fn saver_view(a: &SaverAuto, o: &SaverObs, last_prune_error: &str, punch_supported: Option<bool>) -> J' '!punch_supported' "saver_view errors only on a definite Some(false) punch answer"
has "$UI" 'function punchText(v)' "ui.js has the tri-state punchText helper"
has "$UI" 'unknown (checking)' "ui.js shows 'unknown (checking)' for an unanswered punch probe"
stripped_has "$UI" 'punchText(st.punch_supported)' "ui.js uses punchText for the saver details hole-punch row"
lacks "$UI" 'st.punch_supported ?' "ui.js no longer treats a null/unknown punch answer as supported"
# F078/F135: statements-cache restructure, background compaction, non-fatal startup, degraded view.
has "$PSM" '09a50e83cb7b2b455ad0712afbd3c3b8fdc1899c34da3fd507a171d34f69324e' "android-statements-cache.md carries the current patch sha256"
has "$PSM" 'statements-compact' "android-statements-cache.md documents the background statements-compact thread"
has "$PSM" 'continuing with the unbounded index' "android-statements-cache.md documents the non-fatal startup fallback"
has "$PSC" 'statements-compact' "the statements-cache patch adds the background statements-compact thread"
has "$PSC" 'continuing with the unbounded index' "a startup compaction failure is non-fatal and logs the unbounded-index line"
has "$PSC" 'pub fn compact_now(&self) -> io::Result<usize>' "StatementsIndex has compact_now"
# WP2 C3 review (F078): the build AND its bulk sync run off the file lock; the lock is held only
# for the delta merge + its sync + the rename/reopen/swap; a stale temp file is removed on open;
# the concurrency test normalises with compact_now() before asserting the cap.
has "$PSC" 'new file AND the sync of its bulk hold no lock (they read through a descriptor of the old' "the compaction rewrite and its bulk sync are built without holding the file lock"
has "$PSC" '// 2b. Sync the freshly built file (up to the target size) BEFORE taking the file lock:' "compact() syncs the built file before taking the file lock"
has "$PSC" 'never for the rewrite' "put() waits only for the small delta + rename, never for the whole-index rewrite"
has "$PSC" 'let _ = std::fs::remove_file(dir.join(COMPACT_TMP));' "open removes a stale compaction temp file"
has "$PSC" 'fn a_stale_compaction_temp_file_is_removed_when_the_index_is_opened()' "a unit test covers stale temp-file cleanup on open"
has "$PSC" 'fn readers_see_valid_entries_while_writers_append_and_the_background_compacts()' "the statements concurrency test runs a compaction thread"
has "$MN" 'if l.starts_with("z0d: statements cache compaction failed (") && l.contains("continuing with the unbounded index")' "main.rs parses the startup cache failure as a confirmed fallback"
has "$MN" 'r.cache_failed && r.cache_mb.is_none() && c.cache_mb.is_some()' "prune_policy_matches accepts a confirmed cache fallback"
has "$MN" 'Statements cache is unbounded: compaction failed at startup' "saver_view names the unbounded statements cache in the active detail"
has "$MN" 'it retries at the next node start' "saver_view says the cache compaction retries at the next node start"
lacks "$MN" 'continues with the stock index (it retries later)' "saver_view no longer claims a background retry"
has "$MN" 'if cache_failed_now { "" } else { " Statements cache bounded to 256 MiB." }' "the one-day active detail omits the bounded-cache sentence while the fallback is active"
# WP2 C3 review (F025/F135/F076/F146 UI): real status payloads keep a null running cache; the
# fallback explains itself; pending-unconfirmed never echoes the saved profile as running; the
# migration banner does not duplicate the recovery wording; tiny device-sizing rates use fmtBytes.
has "$UI" 'cacheMb: numOrNull(st.statements_cache_running_mb)' "ui.js keeps a null running cache as null (F135 fallback)"
has "$UI" 'statements cache could not be compacted at startup, so the node runs the unbounded statements index until the next node start' "saverExplanation explains the confirmed cache fallback"
has "$UI" '"not confirmed yet (no current startup banner / replaying)"' "pending-unconfirmed never shows the saved profile as the running policy"
has "$UI" 'const tail = /Recovery:/i.test(note)' "the migration banner does not duplicate the recovery wording"
has "$UI" 'fmtBytes(sizing.growthB) + "/day (measured physical)"' "device sizing formats 1-5 MB/day with fmtBytes"
# F134: --epoch-roots requires archive mode; produce_final names a pruned block.
has "$PV3" 'if net_args.epoch_roots && !archive_mode {' "z0d refuses --epoch-roots unless the effective policy is archive mode"
has "$PV3" 'is held without its proofs (pruned); an epoch root needs an archive node' "epochs::produce_final names the first pruned payment height"
lacks "$PV3" 'if legacy_without_finality && net_args.epoch_roots {' "the legacy-only epoch-roots check is replaced"
# F133: pruning + staking integration test in android-v3-storage-tests.patch.
has "$PT" 'crates/z0-node/tests/pruning_staking.rs' "android-v3-storage-tests.patch adds tests/pruning_staking.rs"
has "$PT" 'fn pruning_bond_attestation_witness_replay()' "pruning_staking has the witness/replay test"
has "$PT" '#[ignore = "mines ~66k blocks' "the 66k-block exit test is #[ignore]d"
has "$PT" 'fn z0d_refuses_epoch_roots_without_archive()' "pruning_staking checks z0d's epoch-roots refusal"
# F024/F055/F146: persisted install origin, onboarding seed, leftover-wallet stop, migration action.
has "$AS" 'static boolean freshV3Origin(String installJson, String migrationJson)' "AssetSync has the persisted freshV3Origin rule"
has "$AS" 'static String onboardingSeed(String installJson, boolean onboardingExists, boolean identityPresent)' "AssetSync has the onboardingSeed rule"
has "$NS" 'AssetSync.freshV3Origin(' "NodeService decides the install origin from persisted files"
lacks "$NS" 'configAction(freshInstall' "NodeService no longer passes the in-memory freshInstall flag to configAction"
body_has "$NS" 'private void finalizeMigration(File marker, int code, String bundledCore, AssetSync.ConfigAction action, AssetSync.Plan plan)' 'o.put("fresh", migrationFreshOrigin);' "finalizeMigration records the persisted origin"
body_has "$NS" 'private void writeMigrationMarker(File marker, boolean complete, String note)' 'o.put("fresh", migrationFreshOrigin);' "writeMigrationMarker records the persisted origin"
body_has "$NS" 'private void runLoop()' 'ensureOnboardingSeed();' "runLoop seeds run/onboarding.json for an existing installation"
body_has "$NS" 'private void ensureOnboardingSeed()' 'AssetSync.onboardingSeed(' "ensureOnboardingSeed uses AssetSync.onboardingSeed"
body_has "$NS" 'private void ensureOnboardingSeed()' 'writeTextAtomic(onb, seed' "ensureOnboardingSeed writes run/onboarding.json atomically"
body_has "$NS" 'private void writeMigrationState()' 'o.put("migration_action", migrationBlocked ? "stop-all-or-reboot" : "wait");' "writeMigrationState reports the migration_action recovery step"
has "$NS" 'walletStopSignalled' "NodeService tracks the leftover-wallet SIGTERM once"
# WP2 C3 review (F146): per-attempt wallet state reset; supervisors (old z0-dashboard) stopped
# before the wallet/prover pass; leftovers rescanned inside the bounded wait; recovery wording
# valid in the native app and in the web dashboard.
body_has "$NS" 'private boolean stopForMigration()' 'walletStopSignalledAt + 15_000L' "stopForMigration bounds the leftover wallet/prover wait to 15 s"
body_has "$NS" 'private boolean stopForMigration()' 'refreshMigrationProgress();' "stopForMigration keeps the heartbeat/state fresh during the bounded wait"
body_has "$NS" 'private boolean stopForMigration()' 'blockMigration(new File(run, MIGRATION_FILE),' "a leftover wallet/prover process blocks the migration with a visible reason"
body_has "$NS" 'private boolean stopForMigration()' 'Recovery: tap Stop all services in the Gabara Z0 Node app (web dashboard: System -> Services -> Stop all services)' "the block reason carries a recovery action valid in the native app and the web dashboard"
body_has "$NS" 'private boolean stopForMigration()' 'walletStopPids.clear();' "stopForMigration resets the per-attempt wallet stop state"
body_has "$NS" 'private boolean stopForMigration()' 'for (int p : d) kill(p);' "stopForMigration stops the old z0-dashboard (supervisors first)"
if awk '/private boolean stopForMigration\(\)/{f=1} f&&/for \(int p : d\) kill\(p\);/{d=NR} f&&/walletStopPids\.add\(p\)/{if(!w)w=NR} f&&/services still stopping/&&!p{print (d>0&&w>d)?"ok":"bad"; p=1}' "$NS" | match_g ok; then ok "stopForMigration stops z0-dashboard before the wallet/prover pass (no finalizer respawn)"; else bad "stopForMigration stops z0-dashboard before the wallet/prover pass (no finalizer respawn)"; fi
count_eq "$NS" 'for (String w : new String[]{"z0-wallet-rpc", "z0-wallet", "pa2-prover", "sa2-prover"})' 3 "stopForMigration re-scans wallet/prover leftovers (wait loop + service shutdown)"
body_has "$NS" 'private boolean runMigrationV3(File marker, int code)' 'if (migrationBlocked) return false;' "a blocked stopForMigration is never overwritten by a silent deferral"
body_has "$NS" 'private boolean runMigrationV3(File marker, int code)' 'if (!coreApplied && !freshInstall && ((inBin && "z0d".equals(n)) || "core-version".equals(n))) {' "the replay-pending marker is gated on the pre-existing installation flag, not the persisted origin"
has "$BP" ',\"origin\":\"' "BackupPolicy.installJsonForStart records the origin in run/install.json"
has "$BP" 'else if (oldOrigin == null && appMajor(oldVer) == 3) origin = "fresh";' "an in-place update carries the fresh origin only for a proven fresh v3 origin (3.x version or explicit origin)"
has "$BP" 'static int appMajor(String version)' "BackupPolicy.appMajor reads the recorded app version's major number"
has "$BZ" '"run/migration-v3.json"' "BackupZip allowlists run/migration-v3.json"
has "$BZ" '"migration-v3.json"};' "BackupZip.collect includes run/migration-v3.json"
has "$AS" 'static boolean restoredBackupOrigin(boolean carriedInstall, String installJson, boolean carriedMarker, String migrationJson)' "AssetSync has the pure restored-backup origin rule"
has "$BM" 'AssetSync.restoredBackupOrigin(carriedInstall, oldInstall, carriedMarker, oldMigration)' "BackupManager derives the restored origin only from files the backup carried"
has "$BM" 'boolean carriedInstall = plan.has("run/install.json");' "BackupManager knows whether the backup carried run/install.json"
has "$BM" 'boolean carriedMarker = plan.has("run/migration-v3.json");' "BackupManager knows whether the backup carried run/migration-v3.json"
has "$BM" 'applyLegacyConfigRules(b, v3Origin)' "restore applies the legacy rules with the restored origin"
has "$BM" 'applyLegacyConfigRules(File b, boolean v3Origin)' "applyLegacyConfigRules takes the origin"
has "$BM" 'AssetSync.configAction(v3Origin,' "applyLegacyConfigRules passes the origin to configAction"
has "$MA" 'Update migration waiting: ' "MainActivity shows a migration waiting reason in the sync card"
# F050/F060: compiled checkpoint 53,000 tied to the bundled checkpoint file.
has "$MN" 'const MAIN_COMPILED_CHECKPOINT: u64 = 56_400;' "MAIN_COMPILED_CHECKPOINT is 56,400 (z0 3.0.2)"
lacks "$MN" 'const MAIN_COMPILED_CHECKPOINT: u64 = 46_500;' "the stale 46,500 constant is gone"
has "$MN" 'include_bytes!("../../native/z0/crates/z0-node/checkpoints/main.bin")' "a unit test ties the constant to the bundled checkpoint file"
has "$MN" 'fn eligible_height_for(tip_h: u64, archive: bool, checkpoint_only: bool, depth: Option<u64>) -> Option<u64>' "main.rs has the pure eligible_height_for helper"
has "$MN" 'let eligible = eligible_height_for(tip_h, archive, checkpoint_only, prune_depth);' "status() uses eligible_height_for"
# A1: no duplicate JSON keys for the checkpoint-only fields.
count_eq "$MN" '("prune_running_checkpoint_only".into(),' 1 "prune_running_checkpoint_only is emitted once (no duplicate JSON key)"
count_eq "$MN" '("prune_configured_checkpoint_only".into(),' 1 "prune_configured_checkpoint_only is emitted once (no duplicate JSON key)"
# F131/F146 UI wording.
has "$UI" 'Equivocation evidence:' "ui.js 'How pruning affects recovery' explains equivocation evidence"
has "$UI" 'Update migration:' "ui.js renders the update-migration marker banner"
# Docs.
has "$PR" 'Slashing evidence and watchtowers' "PRUNING.md documents slashing evidence and watchtowers"
has "$PR" 'compiled checkpoint: block 53,000 in z0 core v3.0.1; 46,500 in v3.0.0' "PRUNING.md states the bundled 53,000 checkpoint and keeps 46,500 only as history"
lacks "$PR" 'compiled checkpoint: block 46,500' "PRUNING.md never presents 46,500 as the current compiled checkpoint"
has "$PR" '20,520 to 23,040 blocks on main' "PRUNING.md states the submitvoteevidence window arithmetic correctly"
has "$PR" '`submitevidence` (kind 4: a double attestation) has **no epoch or height limit**' "PRUNING.md does not attribute the 7-epoch window to submitevidence"
has "$RC" '20,520 to' "RECOVERY.md states the evidence window arithmetic correctly"
has "$PR" 'pending-unconfirmed' "PRUNING.md documents the unconfirmed running-policy state"
has "$PR" 'background `statements-compact` thread' "PRUNING.md documents the background statements compaction"
has "$PR" 'requires archive mode' "PRUNING.md documents the epoch-roots archive requirement"
has "$RC" '53,000 on main' "RECOVERY.md states the 53,000 checkpoint"
has "$RC" 'Slashing evidence and watchtowers' "RECOVERY.md documents slashing evidence and watchtowers"
has "$AR" 'statements-compact' "ARCHITECTURE.md documents the background statements-compact thread"
has "$AR" '--epoch-roots' "ARCHITECTURE.md documents the epoch-roots archive requirement"
has "$AR" 'migration-v3.json' "ARCHITECTURE.md documents run/migration-v3.json in backups"
has "$AR" 'ensureOnboardingSeed' "ARCHITECTURE.md documents the onboarding seed"
has "$UG" 'Below 1 MB/day' "USER_GUIDE.md documents the 'Below 1 MB/day' label"
has "$UG" 'Less than a day' "USER_GUIDE.md documents the 'Less than a day' label"
has "$UG" 'unknown (checking)' "USER_GUIDE.md documents the 'unknown (checking)' hole-punch state"
has "$UG" 'archive node' "USER_GUIDE.md documents slashing evidence needing an archive node"
has "$UG" 'onboarding.json' "USER_GUIDE.md documents the seeded run/onboarding.json"
has "$TS" 'continuing with the unbounded index' "TROUBLESHOOTING.md documents the statements-cache startup fallback line"
has "$TS" '--epoch-roots requires archive mode' "TROUBLESHOOTING.md documents the epoch-roots refusal"
has "$TS" 'leftover wallet' "TROUBLESHOOTING.md documents the leftover wallet/prover migration block"
has "$MG" 'SIGTERM' "MIGRATION_V3.md documents the leftover wallet SIGTERM"
has "$MG" '15 s' "MIGRATION_V3.md documents the 15 s bounded wait"
lacks "$BPG" 'unchanged since v3.0.0' "BUILD_GUIDE.md no longer says the storage patches are unchanged since v3.0.0"
has "$BPG" 'android-statements-cache.md' "BUILD_GUIDE.md mentions the statements-cache companion md"
# Fixtures, selftest and API smoke.
body_has "$FX" 'if let Some(p) = q.get("phys")' '"tiny" => "tiny"' "fixture_server parses &phys=tiny|flat in code"
body_has "$FX" 'if let Some(p) = q.get("punch")' '"unknown" => 1' "fixture_server parses &punch=unknown|false in code"
body_has "$FX" 'if let Some(mg) = q.get("migration")' '"note" => Some("note"),' "fixture_server supports &migration=note in code"
has "$SELF" 'phys=tiny' "the UI selftest exercises the &phys=tiny fixture"
has "$SELF" 'phys=flat' "the UI selftest exercises the &phys=flat fixture"
has "$SELF" 'punch=unknown' "the UI selftest exercises the &punch=unknown fixture"
has "$SELF" 'migration=note' "the UI selftest exercises the &migration=note fixture"
has "$FX" '"small" => "small"' "fixture_server parses &phys=small in code"
has "$FX" '"cachefail" => ("active", "Active", "active"' "fixture_server has the Active cache-failed one-day saver variant"
has "$FX" '"pending-unconfirmed" => ("pending", "Activation pending", "pending-unconfirmed"' "fixture_server has the pending-unconfirmed saver variant"
has "$SELF" 'saver=cachefail' "the UI selftest exercises the cache-failed Active fixture"
has "$SELF" 'saver=pending-unconfirmed' "the UI selftest exercises the pending-unconfirmed fixture"
has "$SELF" 'phys=small' "the UI selftest exercises the &phys=small fixture"
has "$SELF" 'cardRow("Database & Filesystem", "Filesystem")' "the selftest scopes the Database & Filesystem punch assertions to that card's row"
# WP2 C3 review (CI/scripts): the new z0-node tests run in CI via --node-tests, and the
# run_native_tests.sh --help range covers the whole header.
has "$ROOT/.github/workflows/ci.yml" 'bash tests/host/run_native_tests.sh --node-tests' "CI runs the z0-node storage tests via --node-tests"
has "$ROOT/.github/workflows/ci.yml" 'timeout-minutes: 60' "the wallet-lock-tests CI job timeout covers the node tests"
has "$RN" 'sed -n '"'"'2,27p'"'"'' "run_native_tests.sh --help prints the whole header"
has "$RN" '--test epoch_roots produce_final_names_a_pruned_block' "run_native_tests.sh --node-tests runs the produce_final pruned-block test"
has "$BPG" '--node-tests' "BUILD_GUIDE.md documents the run_native_tests.sh --node-tests flag"
has "$ROOT/CONTRIBUTING.md" 'pruning_staking' "CONTRIBUTING.md names the pruning_staking node test"
has "$ROOT/CONTRIBUTING.md" '--node-tests' "CONTRIBUTING.md documents run_native_tests.sh --node-tests"
lacks "$ROOT/CHANGELOG.md" 'API smoke 313 → TBD' "CHANGELOG.md has no unresolved API smoke placeholder"
has "$ROOT/CHANGELOG.md" '125** on Windows (130 unix expected' "CHANGELOG.md qualifies the un-run unix dashboard test count"
has "$ROOT/README.md" '135 on Linux incl. the 4 unix-only tests; Linux run verified 2027-01-01' "README.md states the Linux-verified unix dashboard test count"
has "$ROOT/CONTRIBUTING.md" '135 on Linux incl. the 4 unix-only tests; Linux run verified 2027-01-01' "CONTRIBUTING.md states the Linux-verified unix dashboard test count"
has "$ROOT/tests/ui/README.md" '392 checks' "tests/ui/README.md states the current API smoke count"
has "$API" 'C3: prune error followed by a successful pass clears last_prune_error' "api_smoke checks the latest prune line classification"
has "$API" 'C3: storage.punch_supported is a boolean or null' "api_smoke checks the tri-state punch field type"

# -------------------------------------------------------------------------------------------------
# WP3 (application functionality): F001 Back bridge, F004/F005/F033/F035/F036/F086-F089 mining UX,
# F010 in-app sign-out, F011 More menu, F012 wizard step 4, F013 wizard copy, F015 a11y targets,
# F021 bond statuses, F022 claim-binding pairing (native patch), F051 contrast, F052 residual,
# F053 circle icon, F054 version strings, F074 empty bond list.
MA_H="$ROOT/app/src/com/gabara/z0node/MinerActive.java"
EV="$ROOT/dashboard/src/ui_icons.svg"
CSSC="$ROOT/dashboard/src/ui.css"
FXS="$ROOT/tests/ui/fixture_server.rs"
IN="$ROOT/dashboard/src/insights.rs"
# F001: the Back bridge in the page + DashboardActivity routing Back through it.
body_has "$UI" 'window.z0Back = function ()' 'closeMenus();' "ui.js z0Back closes an open menu first"
body_has "$UI" 'window.z0Back = function ()' 'closeOverlay();' "ui.js z0Back closes an open dialog (closeOverlay)"
body_has "$UI" 'window.z0Back = function ()' 'if (S.wizard.step > 0) wizBack();' "ui.js z0Back steps the wizard back"
body_before "$UI" 'window.z0Back = function ()' 'if (S.wizard.step > 0) wizBack();' 'if (overlayKind === "dialog" ||' "ui.js z0Back handles the wizard (step back / stays open) before dialogs"
body_has "$UI" 'window.z0Back = function ()' 'S.navStack.pop()' "ui.js z0Back restores the previous tab/sub-page"
body_has "$UI" 'window.z0Back = function ()' 'navGo("overview", null, { fromBack: true });' "ui.js z0Back returns to Overview and only then returns false"
body_has "$DA" 'public void onBackPressed()' 'window.z0Back' "DashboardActivity.onBackPressed asks the page (window.z0Back) first"
body_has "$DA" 'private void backFallback()' 'web.canGoBack()' "DashboardActivity falls back to WebView history after the page declines Back"
body_has "$DA" 'private void backFallback()' 'super.onBackPressed();' "DashboardActivity.backFallback leaves the app only when the page declined Back and there is no WebView history"
# F004: one-shot want semantics (NodeService clears run/miner.want on stop-all/ACTION_STOP/onDestroy).
body_has "$NS" 'private void killAll()' 'new File(run, "miner.want").delete()' "NodeService.killAll (ctl stop-all + ACTION_STOP) deletes run/miner.want (one-shot mining)"
body_has "$NS" 'public void onDestroy()' 'new File(run, "miner.want").delete()' "NodeService.onDestroy deletes run/miner.want (a destroyed service is a stop)"
has "$MN" 'fn miner_state_fields(mstate: &J, want: bool)' "main.rs has miner_state_fields() for the one-shot want flag (F004)"
has "$MN" 'let miner_want = root.join("run/miner.want").exists();' "main.rs status reads run/miner.want directly"
has "$MN" '"miner_config_pending_restart".into()' "main.rs status exposes miner_config_pending_restart (F005)"
has "$MN" '("active".into(), miner_active.clone().unwrap_or(J::Null))' "main.rs status miner exposes the active spawn args (F005)"
has "$MN" 'fn miner_restart_pending(saved: &J, active: &J) -> bool' "main.rs has the pure miner_restart_pending helper"
# WP3 review fix: the unused Java duplicate of the pending rule was removed (the shipped rule
# is miner_restart_pending in main.rs, Rust-tested); MinerActive keeps the spawn-args helpers.
lacks "$MA_H" 'restartPending' "the dead Java restartPending duplicate is removed from MinerActive (F005 review)"
has "$MA_H" 'static int effectiveWorkers(int configured, int perfCap)' "MinerActive has the effective CPU workers cap (F088)"
has "$MA_H" 'static int appliedCap(int configured, int perfCap)' "MinerActive records a profile cap only when it reduced the configured workers (F088 review)"
body_has "$NS" 'private void startMiner(JSONObject cfg, long now)' 'MinerActive.appliedCap(' "startMiner passes only the applied profile cap to run/miner.active.json (F088 review)"
# WP3 review fix (F005): no 10 s config cache — startMiner always spawns with the saved config.
lacks "$NS" 'minerCfgCache' "NodeService.minerConfig() has no stale 10 s cache (F005 review)"
body_has "$NS" 'private JSONObject minerConfig()' 'new JSONObject(readText(f))' "minerConfig() reads run/miner.json fresh from disk (F005 review)"
body_has "$NS" 'private void startMiner(JSONObject cfg, long now)' 'JSONObject fresh = minerConfig();' "startMiner re-reads run/miner.json as of the spawn, never an earlier captured config (F005 review)"
# WP3 review fix (F035): missing telemetry is JSON null, never -1; the dashboard filters negatives.
body_has "$NS" 'private void writeState(boolean rpcOk, int height, int thermal, float batTemp, long freeMb, boolean terminal)' 'thermal >= 0 ? thermal : JSONObject.NULL' "writeState writes null for a missing thermal reading (F035 review)"
body_has "$NS" 'private void writeState(boolean rpcOk, int height, int thermal, float batTemp, long freeMb, boolean terminal)' 'batTemp >= 0 ? batTemp : JSONObject.NULL' "writeState writes null for a missing battery temperature (F035 review)"
body_has "$NS" 'private void writeState(boolean rpcOk, int height, int thermal, float batTemp, long freeMb, boolean terminal)' 'freeMb >= 0 ? freeMb : JSONObject.NULL' "writeState writes null for a missing free-space reading (F035 review)"
has "$MN" 'fn mstate_reading(mstate: &J, k: &str) -> Option<f64>' "main.rs has mstate_reading (negative manager.state readings are unknown, F035 review)"
body_has "$MN" 'fn status(b: &Arc<Base>)' 'mstate_reading(&mstate, "battery_temp")' "status ignores a negative manager.state battery temperature (F035 review)"
body_has "$MN" 'fn status(b: &Arc<Base>)' 'mstate_reading(&mstate, "thermal")' "status ignores a negative manager.state thermal status (F035 review)"
# WP3 review fix (F088): the running miner's cap is reported only when it reduced the workers.
has "$MN" 'fn active_miner_workers(a: &J) -> (u32, Option<u32>, Option<String>)' "main.rs has active_miner_workers (cap only when effective < configured, F088 review)"
body_has "$MN" 'fn status(b: &Arc<Base>)' 'active_miner_workers(a)' "status uses active_miner_workers for the running miner (F088 review)"
# WP3 review fix (F033): the stored reward address is the canonical lower case z0-miner needs.
body_has "$MN" 'fn write_miner_config(root: &Path, j: &J)' 'let address = address.to_ascii_lowercase();' "write_miner_config stores the reward address in canonical lower case (F033 review)"
has "$FXS" 'let addr_lc = addr.to_ascii_lowercase();' "the fixture mirrors the lower-case address storage (F033 review)"
body_has "$NS" 'private void startMiner(JSONObject cfg, long now)' 'MinerActive.json(' "NodeService writes run/miner.active.json at spawn (F005)"
body_has "$NS" 'private void startMiner(JSONObject cfg, long now)' 'mp.pid()' "NodeService records the miner pid in the active args (F005)"
has "$NS" 'MinerActive.FILE_NAME' "NodeService removes run/miner.active.json on stop paths (F005)"
has "$ROOT/tests/host/run_java_tests.sh" 'MinerActive.java' "run_java_tests.sh compiles MinerActive for the host tests"
has "$ROOT/tests/host/run_java_tests.sh" 'WP3HelpersTest' "run_java_tests.sh runs WP3HelpersTest"
stripped_has "$UI" 'Mining is enabled — paused (' "ui.js shows the enabled — paused (<reason>) banner (F004)"
stripped_has "$UI" 'automatic restarts are rate-limited' "ui.js shows the rate-limit note in the enabled/paused banner"
stripped_has "$UI" 'Mining is enabled — waiting to start.' "ui.js shows the enabled — waiting to start banner"
stripped_has "$UI" 'a stopped miner stays stopped across charger changes' "ui.js states a stopped miner stays stopped across charger changes / reboots / updates (F004)"
lacks "$UI" 'always take priority' "ui.js no longer claims mining yields CPU priority (F086)"
stripped_has "$UI" "Mining shares the tablet's CPU with the node, voter and dashboard" "ui.js states mining shares the tablet CPU (F086)"
stripped_has "$UI" 'sampled every 30 s' "ui.js states the 30 s guard telemetry sampling (F086)"
stripped_has "$UI" '${!(enabled || m.running) ? "disabled" : ""}' "ui.js Stop miner is enabled whenever want or running (F004)"
stripped_has "$UI" 'data-miner-pending' "ui.js shows the pending-restart banner (F005)"
body_has "$UI" 'async function saveMinerCfg()' 'press Restart on the Mining page to apply' "the miner save toast says when a Restart is needed (F005)"
# F033 / F087 / F035 in write_miner_config.
body_has "$MN" 'fn write_miner_config(root: &Path, j: &J)' 'validate_z0_mainnet_address(&address)?' "write_miner_config validates the reward address (F033)"
body_has "$MN" 'fn validate_z0_mainnet_address(address: &str)' 'bech32_polymod(&input) != 0x2bc8_30a3' "the address validator checks the Bech32m checksum (F033)"
body_has "$MN" 'fn write_miner_config(root: &Path, j: &J)' 'if !pool_site.starts_with("https://")' "write_miner_config accepts only https:// pool sites (F087)"
body_has "$MN" 'fn write_miner_config(root: &Path, j: &J)' '.clamp(30, 45)' "write_miner_config clamps the temperature limit to the 45 °C hard ceiling (F035)"
body_has "$UI" 'function minerGuardSummary(m)' 'effective limit' "ui.js renders the effective guard limit (F035)"
body_has "$UI" 'function minerGuardSummary(m)' '"Not mining"' "ui.js Thermal Protection says Not mining when nothing is enabled (F035)"
body_has "$UI" 'function minerGuardSummary(m)' 'numOrNull(y.thermal_status)' "ui.js treats missing telemetry as unknown, not 0 °C (F035)"
# F036 hashrate freshness.
body_has "$MN" 'fn parse_miner_log_status(mlog: &str, now: i64, mtime: Option<i64>)' 'MINER_LOG_FRESH_SECS' "main.rs freshness-bounds the miner hashrate (F036)"
body_has "$MN" 'fn parse_miner_log_status(' 'parse_log_utc(line)' "the hashrate freshness uses the status line timestamp (F036)"
has "$MN" 'let hashrate_mh = if miner_running && m_fresh {' "status reports hashrate only while the miner runs and the log is fresh (F036)"
body_has "$IN" 'fn history_point' 'matches!(sel(m, "running"), Some(J::Bool(true)))' "history_point never records a hashrate while the miner is stopped (F036)"
stripped_has "$UI" 'p.miner === true' "ui.js Hashrate History plots only running samples (F036)"
stripped_has "$UI" 'leftFmt: (v) => fmtHashrate(v)' "ui.js hashrate chart axis uses the adaptive formatter (F036)"
# F010: in-app sign-out hidden + cookie re-applied.
body_has "$UI" 'function settingsAccess()' 'data-inapp-session' "ui.js hides Log out/classic inside the app and explains the kept session (F010)"
body_has "$DA" 'private void syncTokenFromFile()' 'getCookie(ORIGIN + "/")' "DashboardActivity re-checks the z0dash cookie on resume (F010)"
body_has "$DA" 'private void syncTokenFromFile()' 'missing' "DashboardActivity re-applies the device cookie when it is missing (F010)"
body_has "$DA" 'public boolean shouldOverrideUrlLoading(WebView view, WebResourceRequest req)' 'isLogoutUrl(url)' "DashboardActivity intercepts the in-app /logout navigation (F010)"
body_has "$DA" 'private void inAppLogoutBlocked()' 'setCookieToken(t)' "in-app /logout re-applies the device token and reloads (F010)"
has "$DA" 'static boolean isLogoutUrl(String url)' "DashboardActivity has the pure isLogoutUrl helper (F010)"
# F011 More menu unclipped.
has "$CSSC" '.hero{position:relative;overflow:visible;' "ui.css hero no longer clips its children (F011)"
lacks "$CSSC" '.hero::after{' "ui.css hero glow is a background layer, not an overflowing ::after (F011)"
body_has "$CSSC" '.qa-grid .dropdown .menu' 'top:calc(100% + 6px)' "ui.css More menu opens downward inside the viewport (F011)"
lacks "$UI" 'id="moreMenu" style=' "ui.js no longer pins the More menu inline bottom-up (F011)"
# F012/F013.
body_has "$UI" 'async function toggleTokenShow()' 'refreshAccessSurfaces()' "ui.js Show token refreshes the wizard overlay (F012)"
body_has "$UI" 'function refreshAccessSurfaces()' 'rerenderLive(["access"])' "refreshAccessSurfaces routes to the open wizard (F012)"
body_has "$UI" 'async function toggleAppLock()' 'const cur = S.appLock' "the lock switch computes its target from the current state (F012)"
count_eq "$UI" 'onclick="toggleAppLock()"' 2 "both device-lock switches (Settings and wizard step 4) use toggleAppLock"
lacks "$UI" 'onclick="saveAppLock(' "no switch captures saveAppLock(!lock) at render time (F012)"
stripped_has "$UI" 'one-day profile (2,880 blocks, about one day' "the wizard step 1 fresh-install copy names the one-day 2,880-block profile (F013)"
stripped_has "$UI" 'seven-day profile (20,160 blocks)' "the wizard step 1 copy offers the seven-day 20,160-block opt-in (F013)"
lacks "$UI" 'older proofs beyond 20,160 blocks may be pruned; no network finality needed' "the old seven-day-by-default wizard sentence is gone (F013)"
# WP3 review fix (F013 leftover): System -> Device carried the same stale seven-day default.
lacks "$UI" 'older proofs beyond 20,160 blocks may be pruned' "no UI copy claims fresh installs prune at 20,160 blocks (F013 review)"
stripped_has "$UI" 'ARM64 binaries bundled. On a fresh installation Gabara Storage Saver is enabled by default and activates automatically after the first full sync with the one-day profile (2,880 blocks, about one day; older proofs beyond that may be pruned).' "System -> Device states the one-day 2,880-block fresh-install profile (F013 review)"
# F015 a11y / touch targets.
count_eq "$UI" 'role="radio" aria-checked=' 7 "the .opt cards (wallet mode, performance, wizard wallet choice) are semantic radio buttons (F015)"
lacks "$UI" '<div class="opt ' "no .opt card is a plain div any more (F015)"
has "$CSSC" '.icon-mini{width:40px;height:40px;' "icon-mini buttons are 40 px (F015)"
has "$CSSC" '.btn-sm{min-height:40px;' "small buttons are at least 40 px (F015)"
has "$CSSC" 'min-height:40px;padding:8px 16px;' "sub-tabs are at least 40 px (F015)"
has "$CSSC" '.switch::before{content:"";position:absolute;inset:-8px;' "switches have an enlarged hit area (F015)"
has "$CSSC" '.topbar .icon-btn{width:40px;height:40px}' "the topbar icon button is 40 px (F015)"
# WP3 review fix (F015): status-chip buttons and checkbox labels are 40 px touch targets too.
has "$CSSC" '.status-chip{display:inline-flex;align-items:center;gap:8px;min-height:40px;' "status-chip buttons are at least 40 px (F015 review)"
has "$CSSC" '.check{display:inline-flex;align-items:center;gap:9px;min-height:40px;' "checkbox labels (.check) are at least 40 px (F015 review)"
has "$UI" 'aria-current="${S.tab === n.id ? "page" : "false"}"' "the active bottom-nav item carries aria-current=page (F015)"
n_im=$(grep -o 'class="icon-mini"[^>]*>' "$UI" | wc -l | tr -d ' ')
n_im_a=$(grep -o 'class="icon-mini"[^>]*aria-label="[^"]*"' "$UI" | wc -l | tr -d ' ')
if [ "$n_im" -ge 10 ] && [ "$n_im" = "$n_im_a" ]; then ok "every icon-mini button carries an aria-label ($n_im buttons, F015)"; else bad "icon-mini aria-labels" "$n_im_a of $n_im"; fi
# F051 contrast tokens.
has "$CSSC" '--dim:#8b9ab5;' "dark --dim is the AA-contrast value (F051)"
has "$CSSC" '--dim:#5d6c86;' "light --dim is the AA-contrast value (F051)"
has "$CSSC" '[data-theme="light"] .ok{color:var(--emerald-deep)!important}' "light-theme .ok uses the deep emerald (F051)"
# WP3 review fix (F051): every status text colour meets AA in light mode (deep variants).
has "$CSSC" '[data-theme="light"] .bad{color:var(--red-deep)!important}' "light-theme .bad uses the deep red (F051 review)"
has "$CSSC" '[data-theme="light"] .warn{color:var(--amber-deep)!important}' "light-theme .warn uses the deep amber (F051 review)"
has "$CSSC" '[data-theme="light"] .blue{color:var(--blue-deep)!important}' "light-theme .blue uses the deep blue (F051 review)"
has "$CSSC" '[data-theme="light"] .op-stage.done{color:var(--emerald-deep)}' "light-theme op-stage done uses the deep emerald (F051 review)"
has "$CSSC" '[data-theme="light"] .op-stage.bad{color:var(--red-deep)}' "light-theme op-stage bad uses the deep red (F051 review)"
has "$CSSC" '[data-theme="light"] .saver-metric.ok .sv{color:var(--emerald-deep)}' "light-theme saver metric ok uses the deep emerald (F051 review)"
has "$CSSC" '[data-theme="light"] .status-chip.warn{color:var(--amber-deep)}' "light-theme status chip warn uses the deep amber (F051 review)"
has "$CSSC" '[data-theme="light"] .status-chip.bad{color:var(--red-deep)}' "light-theme status chip bad uses the deep red (F051 review)"
has "$CSSC" '[data-theme="light"] .status-chip.blue{color:var(--blue-deep)}' "light-theme status chip blue uses the deep blue (F051 review)"
has "$CSSC" '[data-theme="light"] .chip.on{color:var(--emerald-deep)}' "light-theme chip on uses the deep emerald (F051 review)"
# F053 circle icon.
has "$EV" '<symbol id="i-circle" viewBox="0 0 24 24"><circle cx="12" cy="12" r="4"/></symbol>' "ui_icons.svg defines i-circle (F053)"
# F054 stale versions.
lacks "$UI" 'v2.2.0 APK' "ui.js no longer calls the release APK the v2.2.0 APK (F054)"
stripped_has "$UI" 'the official release APK (app ' "ui.js names the official release APK with the current app version (F054)"
lacks "$UI" 'The z0 3.0.0 core is opening' "ui.js no longer hard-codes z0 3.0.0 in the replay banner (F054)"
# F021 / F074 bonds.
body_has "$UI" 'function classifyBondStatus(state)' 'if (/^exited\b/.test(s)) return "exited";' "classifyBondStatus checks exited (word boundary) before exitable (F021)"
body_has "$UI" 'function classifyBondStatus(state)' 'if (/^exitable\b/.test(s)) return "exitable";' "classifyBondStatus recognises exitable (F021)"
body_has "$UI" 'function classifyBondStatus(state)' 'if (/^unstake requested\b/.test(s)) return "unstake_requested";' "classifyBondStatus recognises unstake requested (F021)"
body_has "$UI" 'function classifyBondStatus(state)' 'if (/^ejected\b/.test(s)) return "ejected";' "classifyBondStatus recognises ejected (F021)"
lacks "$UI" 'st.includes("exit")) status = "unbonding"' "the old substring unbonding test is gone (F021)"
stripped_has "$UI" 'Exitable — ready to withdraw' "ui.js labels exitable bonds as ready to withdraw (F021)"
stripped_has "$UI" 'Unbond request submitted' "ui.js labels an unmined unbond request as its own state (F021)"
body_has "$UI" 'function parseBonds(text)' 'out.empty = !!(out.valid && out.count === 0);' "parseBonds flags a valid empty list (F074)"
# F022 native patch.
has "$ROOT/patches/upstream-wallet-claim-binding-pairing.patch" 'let pairing = crate::voter::Pairing::load(wallet_path, &key)?;' "the F022 patch loads the pairing at daemon start"
has "$ROOT/patches/upstream-wallet-claim-binding-pairing.patch" 'self.pairing = crate::voter::Pairing::load(&self.wallet_path, &self.key)?;' "the F022 patch refreshes the pairing in step_until"
# WP3 review fix: the same load line also exists in the claim_binding lazy-load hunk, so pin
# the step_until hunk by its own comment, and pin the rotation sub-case that exercises it.
has "$ROOT/patches/upstream-wallet-claim-binding-pairing.patch" 'F022: refresh the paired voter' "the F022 refresh hunk is the one at the top of step_until (F022 review)"
has "$ROOT/patches/upstream-wallet-claim-binding-pairing.patch" 'd.step_until(&mut node, &AtomicBool::new(false))' "the F022 unit test drives a real step_until (F022 review)"
has "$ROOT/patches/upstream-wallet-claim-binding-pairing.patch" '"pairing-stale"' "the F022 unit test covers a key rotation between daemon start and a later step (F022 review)"
has "$ROOT/patches/upstream-wallet-claim-binding-pairing.patch" 'if self.pairing.is_none() {' "the F022 patch lazily loads a missing pairing in claim_binding"
has "$ROOT/patches/upstream-wallet-claim-binding-pairing.patch" 'fn the_first_step_binds_the_claim_to_the_paired_voters_weekly_key()' "the F022 patch adds its unit test"
has "$RN" 'upstream-wallet-claim-binding-pairing' "run_native_tests.sh applies the F022 patch"
has "$ROOT/scripts/build_android.sh" 'patches/upstream-wallet-claim-binding-pairing.patch' "build_android.sh applies the F022 patch"
has "$ROOT/.github/workflows/ci.yml" 'upstream-wallet-claim-binding-pairing' "ci.yml applies the F022 patch in order"
# F052 (fixed in WP2 C2; pinned here as well).
body_has "$DA" 'public void onReceivedError(WebView view, WebResourceRequest req' 'if (loadRetries >= 12)' "F052: the retry budget is bounded and falls through to the native panel"
body_has "$DA" 'private void pollToken()' 'ensureNodeScreenButton();' "F052: the start screen always offers Open node screen (token never appears)"
body_has "$DA" 'public void onReceivedError(WebView view, WebResourceRequest req' 'showUnreachablePanel();' "F052: exhausted retries show the native unreachable panel with Retry"
# Tests/fixtures.
has "$FXS" 'if let Some(v) = q.get("minerpending")' "fixture_server supports &minerpending=1"
has "$FXS" 'if let Some(v) = q.get("minerwaiting")' "fixture_server supports &minerwaiting=1"
has "$FXS" 'if let Some(v) = q.get("minerlastrun")' "fixture_server supports &minerlastrun=1"
has "$FXS" 'if let Some(v) = q.get("minerlow")' "fixture_server supports &minerlow=1"
has "$FXS" 'if let Some(v) = q.get("minerhist")' "fixture_server supports &minerhist=mixed"
has "$FXS" 'if let Some(v) = q.get("bonds")' "fixture_server supports &bonds=empty"
has "$FXS" 'if let Some(v) = q.get("notel")' "fixture_server supports &notel=1"
has "$FXS" 'miner_config:rejected' "fixture_server mirrors the miner config validation (rejected saves)"
has "$SELF" 'WP3 F001 back' "the UI selftest covers the Back bridge via window.z0Back"
has "$SELF" 'minerpending=1' "the UI selftest exercises the pending-restart miner fixture"
has "$SELF" 'minerwaiting=1' "the UI selftest exercises the enabled-waiting miner fixture"
has "$SELF" 'minerlastrun=1' "the UI selftest exercises the stopped last-run miner fixture"
has "$SELF" 'minerlow=1&minerhist=mixed' "the UI selftest exercises the low-rate and mixed-history hashrate fixture"
has "$SELF" 'bonds=empty' "the UI selftest exercises the empty bond list fixture"
has "$SELF" 'notel=1' "the UI selftest exercises the missing-telemetry fixture"
has "$SELF" 'classifyBondStatus' "the UI selftest checks the bond status classifier"
has "$SELF" 'WP3 F051' "the UI selftest checks the WCAG AA contrast tokens"
has "$SELF" 'WP3 F011' "the UI selftest checks the unclipped More menu"
has "$API" 'F033: POST /api/miner/config rejects' "api_smoke checks the reward-address validation (F033)"
has "$API" 'F087: an http:// pool site is refused' "api_smoke checks the https-only pool site (F087)"
has "$API" 'F036: a stopped miner never reports the old hashrate' "api_smoke checks the hashrate freshness (F036)"
has "$API" 'F089: classic Configured row names run/miner.json' "api_smoke checks the classic page labels (F089)"
# Docs (WP3): the owner-facing records state the new behaviour.
has "$UG" 'enabled — paused' "USER_GUIDE.md documents the enabled — paused miner state (F004)"
has "$UG" '2,880' "USER_GUIDE.md documents the one-day fresh-install Storage Saver profile (F013)"
has "$UG" 'https only' "USER_GUIDE.md documents the https-only pool site (F087)"
has "$UG" 'claim binding' "USER_GUIDE.md documents the paired-voter claim binding (F022)"
has "$TS" 'https-only pool site' "TROUBLESHOOTING.md documents the https-only pool site refusal (F087)"
has "$AR" 'upstream-wallet-claim-binding-pairing.patch' "ARCHITECTURE.md lists the F022 claim-binding patch"
has "$BPG" 'ten-patch stack' "BUILD_GUIDE.md states the ten-patch stack"
# WP3 review fix: the ten-patch stack, NOTICE attribution and the final test counts are consistent.
lacks "$BPG" '9-patch' "BUILD_GUIDE.md has no stale 9-patch wording (review)"
has "$BPG" 'four `upstream-wallet-*` patches' "BUILD_GUIDE.md names the four upstream-wallet-* patches (review)"
lacks "$BPG" 'is applied last;' "BUILD_GUIDE.md no longer says android-log-privacy is applied last (review)"
has "$BPG" 'MinerActive' "BUILD_GUIDE.md lists MinerActive among the pure-Java helpers (review)"
has "$ROOT/NOTICE" 'upstream-wallet-claim-binding-pairing' "NOTICE lists the tenth patch for the bundled z0 binaries (review)"
has "$ROOT/scripts/build_android.sh" 'patches/upstream-wallet-claim-binding-pairing.patch' "build_android.sh header/body names the claim-binding patch (review)"
has "$ROOT/tests/ui/README.md" '367 + 63 + 126 + 102 + 97 + 204 + 30 + 41 + 45 checks' "tests/ui/README.md states the final Java check count (review)"
has "$ROOT/README.md" '367 + 63 + 126 + 102 + 97 + 204 + 30 + 41 + 45 checks' "README.md states the final Java check count (review)"
has "$ROOT/CONTRIBUTING.md" '367 + 63 + 126 + 102 + 97 + 204 + 30 + 41 + 45 checks' "CONTRIBUTING.md states the final Java check count (review)"
has "$ROOT/docs/BUILD_GUIDE.md" '367 + 63 + 126 + 102 + 97 + 204 + 30 + 41 + 45 checks' "BUILD_GUIDE.md states the final Java check count (review)"
has "$ROOT/CHANGELOG.md" 'WP3' "CHANGELOG.md has the WP3 entry"
lacks "$UG" 'Applies to **`v2.2.0`** (versionCode 29)' "USER_GUIDE.md no longer says the guide applies to v2.2.0 (F054)"
has "$ROOT/docs/FEATURE_INVENTORY.md" 'WP3' "FEATURE_INVENTORY.md records the WP3 corrections (F054)"

# -------------------------------------------------------------------------------------------------
# WP4 (update tooling, documentation, release hygiene): F028 F029 F040 F041 F042 F047 F048 F049
# F061 F068 F079 F099 F100 F101 F102 F103 F111 F112 F113 F115 F116 F117 F118 F140 F141 F142 F144
# F145 F147 F148.
UPS="$ROOT/scripts/update_android.sh"
WRS="$ROOT/dashboard/src/wallet.rs"
UPR="$ROOT/dashboard/updater/src/main.rs"
AUS="$ROOT/app/src/com/gabara/z0node/AppUpdate.java"
AUM="$ROOT/app/src/com/gabara/z0node/AppUpdateManager.java"
UIR="$ROOT/app/src/com/gabara/z0node/UpdateInstallReceiver.java"
APIMD="$ROOT/docs/API.md"
CIT="$ROOT/.github/workflows/ci.yml"
ABW="$ROOT/.github/workflows/android-build.yml"
JSH="$ROOT/tests/host/test_update_android.sh"
V220="$ROOT/tests/host/test_v220_updater_compat.sh"
# --- update_android.sh (F028 F029 F040 F041 F042 F099)
has_code "$UPS" 'apk_is_debuggable "$apk"' "update_android.sh: F029 refuses a non-debuggable candidate"
has_code "$UPS" 'run_as_available' "update_android.sh: F029 checks adb shell run-as up front"
has_code "$UPS" 'needs a debuggable test-signed build' "update_android.sh: F029 refusal names the debuggable-build requirement"
has_code "$UPS" 'wallet_guard "pre-install"' "update_android.sh: F042 wallet-busy guard before the install steps"
has_code "$UPS" 'wallet_guard "install"' "update_android.sh: F042 wallet-busy guard re-checked right before pm install"
has_code "$UPS" 'ps -A' "update_android.sh: F042 reads the process list (ps -A)"
has_code "$UPS" '/api/wallet/busy' "update_android.sh: F042 uses the tiny /api/wallet/busy probe"
has_code "$UPS" 'WALLET_BUSY_WHY' "update_android.sh: F042 busy-guard reasons are reported"
has_code "$UPS" '--force' "update_android.sh: F042 --force option (overrides only an unreadable busy state)"
has_code "$UPS" '--apk' "update_android.sh: F040 --apk override"
has_code "$UPS" 'rm -f "$BUILT" "$BUILT.sha256" "$BUILT.idsig"' "update_android.sh: F040 removes stale build output first"
has_code "$UPS" 'apk_mtime' "update_android.sh: F040 verifies the candidate was produced by this build"
has_code "$UPS" 'Z0_RELEASE="$REL" bash "$ROOT/scripts/build_apk.sh"' "update_android.sh: F040 propagates Z0_RELEASE to build_apk.sh"
has_code "$UPS" 'build_apk_path' "update_android.sh: F040 build_apk_path selects the release/debug output"
has_code "$UPS" 'wait_healthy_stopped' "update_android.sh: F041 stopped/low-storage/user-stopped verification without RPC"
has_code "$UPS" 'run/low_storage.flag' "update_android.sh: F041 detects the low-storage hold flag"
has_code "$UPS" 'run/user-stopped' "update_android.sh: F041 detects the user-stopped marker"
has_code "$UPS" 'replaying_now' "update_android.sh: F028 replay-aware health wait"
has_code "$UPS" 'z0d is replaying its saved block store' "update_android.sh: F028 replay progress extends the deadline"
has_code "$UPS" 'check failed for' "update_android.sh: F099 failed feed message"
has_code "$UPS" 'latest_tag z0-Network/z0' "update_android.sh: F099 captures every feed result"
has "$JSH" 'F028' "tests/host/test_update_android.sh covers F028"
has "$JSH" 'F042' "tests/host/test_update_android.sh covers F042"
has "$ROOT/scripts/build_apk.sh" 'targetSdkVersion' "build_apk.sh records the badging SDK levels (F117)"
# --- wallet.rs / main.rs (F068 F147 F148 F145 F144)
has "$WRS" 'fn sweep_stale_wallet_temps(root: &Path) -> usize' "wallet.rs has the F068 stale-temp sweep"
has "$WRS" 'let swept = sweep_stale_wallet_temps(root);' "WalletMon::new runs the F068 sweep"
has "$WRS" 'secret_file(&self.root, "viewkey", "txt")' "F068: view keys are written into run/secrets/"
has "$WRS" 'write_secret_file(&b, bk.as_bytes())' "F068: restore backup is a 0600 secret file"
has "$WRS" 'secret_file(&self.root, "voter-answer", "txt")' "F068: voter answer is a 0600 secret file"
has "$WRS" 'from_mode(0o600)' "F068: secret files are 0600 on unix"
has "$WRS" 'from_mode(0o700)' "F068: run/secrets is 0700 on unix"
has "$WRS" 'const STALE_WALLET_TEMP_SECS: u64 = 24 * 60 * 60;' "F068: legacy untagged temp files age out after 24 h"
has "$WRS" 'job-p{}-{id}.out' "F068: job progress files carry the owning dashboard pid"
has "$WRS" 'const UPDATE_PENDING_FILE: &str = "run/update.pending";' "F147: install-pending marker file"
has "$WRS" 'pub fn busy_json(&self) -> String' "F148: tiny wallet-busy probe (busy_json)"
body_has "$WRS" 'pub fn cmd(self: &Arc<Self>, req: &J)' 'if update_pending(&self.root)' "F147: wallet commands are refused while an update is pending"
body_has "$WRS" 'pub fn rpc(&self, req: &J)' 'if update_pending(&self.root) && (FRESH_RPC_METHODS.contains' "F147: signing wallet RPC transfers are refused while an update is pending"
body_has "$WRS" 'pub fn daemon_action(self: &Arc<Self>, req: &J)' 'if update_pending(&self.root)' "F147: staking-daemon start is refused while an update is pending"
has "$MN" '("GET", "/api/wallet/busy")' "main.rs serves GET /api/wallet/busy (F148)"
body_has "$MN" 'fn app_update_state(root: &Path) -> String' 'if source.is_empty() || rep_source != source' "F145: app_update_state drops reports whose source differs from the current source"
body_has "$MN" 'fn app_update_state(root: &Path) -> String' '("install".into(), install)' "F144: app_update_state exposes the install outcome"
body_has "$MN" 'fn app_update_check(root: &Path)' 'remove_file(root.join("run/app-update-install.json"))' "F144: a new check clears the previous install outcome"
body_has "$UPR" 'fn write_report(path: &str, report: &Value)' '.tmp-{}-{seq}' "F145: updater writes a per-process, per-write temp report"
lacks "$UPR" 'let tmp = format!("{path}.tmp");' "F145: the shared fixed .tmp report name is gone"
# --- Java (F100 F140 F141 F144 F147 F148)
has "$AUS" 'static int deleteUpdateFiles(File updatesDir)' "F100: AppUpdate.deleteUpdateFiles"
has "$AUS" 'static int cleanupInstalledUpdateFiles(File updatesDir, long installedVersionCode)' "F100: installed-version cleanup helper"
has "$AUS" 'static Verified parseVerified(String text)' "F100: verified update manifest parser"
has "$AUS" 'static String installOutcomeJson(int status, String message, long atSecs)' "F144: install outcome JSON helper"
has "$AUS" 'static boolean busyJsonUpdatePending(String busyJson)' "F147: probe update_pending parsing"
has "$AUS" 'INSTALL_STATUS_FAILURE_ABORTED' "F144: PackageInstaller status constants are mapped"
has "$AUM" '"/api/wallet/busy", 4000' "F148: native guard uses the tiny busy probe with a short read timeout"
has "$AUM" 'for (int attempt = 0; attempt < 2; attempt++)' "F148: busy probe retried once before failing closed"
has "$AUM" 'if (r == PROBE_MISSING)' "F148: falls back to /api/status on an older dashboard (404)"
has "$AUM" 'Could not verify that no wallet operation is running' "F148: explicit 'could not verify' wording (not a false busy block)"
has "$AUM" 'setUpdatePending(ctx, true, nonce)' "F147: install-pending marker (with the guard's own nonce) written before the PackageInstaller session"
body_has "$AUM" 'static JSONObject install(Context ctx)' 'int wstate2 = walletOperationState(ctx, nonce);' "F147: busy state re-checked immediately before the commit (ignoring only the guard's own marker nonce)"
body_has "$AUM" 'static JSONObject install(Context ctx)' 'AppUpdate.deleteUpdateFiles(dir);' "F100: verified APK deleted after a successful install commit"
body_has "$AUM" 'static JSONObject install(Context ctx)' 'new File(new File(z0, "run"), "app-update-install.json").delete();' "F144: a new install clears the old install outcome"
has "$AUM" 'static JSONObject pendingUpdate(Context ctx)' "F100: pendingUpdate re-validates the stored verified update"
has "$AUM" 'static boolean discardVerified(Context ctx)' "F100: discardVerified deletes a stale verified update"
has "$AUM" 'res.put("busy", false);' "F140: native download results carry busy:false"
has "$UIR" 'AppUpdate.installOutcomeJson(status, msg, nowSecs)' "F144: UpdateInstallReceiver writes the outcome JSON"
has "$UIR" '"app-update-install.json"' "F144: outcome file name run/app-update-install.json"
has "$UIR" 'new File(run, "update.pending").delete();' "F147: a final install result clears the pending marker"
has "$UIR" 'AppUpdate.deleteUpdateFiles(new File(z0, "updates"));' "F100: a final install result deletes the verified update files"
body_has "$NS" 'public void onCreate()' 'new File(run, "update.pending").delete();' "F147: NodeService.onCreate clears the install-pending marker"
body_has "$NS" 'public void onCreate()' 'AppUpdate.cleanupInstalledUpdateFiles(new File(base, "updates"), appVersionCode());' "F100: NodeService.onCreate cleans verified update files of an installed version"
has "$DA" 'public String appUpdatePending()' "F100: native bridge appUpdatePending()"
has "$DA" 'public boolean discardAppUpdate()' "F100: native bridge discardAppUpdate()"
# --- ui.js (F140 F141 F142 F144 F100 F079)
stripped_has "$UI" 'const busyNow = !(info.stage === "done" || info.stage === "error");' "F140: the appUpdate callback clears busy on done/error"
stripped_has "$UI" 'S.appUpdateDl = Object.assign({ kind: "update" }, prev, info, { busy: busyNow });' "F140: appUpdateDl.busy is derived from the native stage"
has "$UI" 'function updateDaemonNotice()' "F142: running/starting staking daemon notice helper"
stripped_has "$UI" 'installing stops automatic attestations, and they must be started again after unlocking the wallet.' "F142: explicit automatic-attestations stop sentence"
stripped_has "$UI" '${daemonNote ? " <b>" + esc(daemonNote) + "</b>" : ""}' "F142: the install confirmation dialog carries the sentence"
stripped_has "$UI" 'id="appUpdateDaemonNotice"' "F142: the Updates card shows the attestations warning banner"
stripped_has "$UI" 'id="appUpdateInstallOutcome"' "F144: the Updates card shows the install outcome banner"
stripped_has "$UI" 'const inst = au.install && typeof au.install === "object" ? au.install : null;' "F144: the card reads the server-provided install outcome"
stripped_has "$UI" 'async function restoreVerifiedUpdateState()' "F100: verified update state is restored after a reload"
stripped_has "$UI" 'if (!nativeHas("appUpdatePending")) return;' "F100: restore uses the native re-validation"
has "$UI" 'Z0Native.appUpdatePending()' "F100: ui.js calls appUpdatePending"
has "$UI" 'Z0Native.discardAppUpdate()' "F100: ui.js discards stale verified updates"
has "$UI" 'function saverProfileRowHtml(info)' "F079: Storage Saver profile row rendered from the profile"
body_has "$UI" 'function settingsStorage()' 'saverProfileRowHtml(info)' "F079: Settings -> Storage uses saverProfileRowHtml"
lacks "$UI" '<code>prune_depth 20160</code> · <code>prune_without_finality true</code> · <code>statements_cache_mb 256</code> — applied when the switch is ON' "F079: the hardcoded 20,160 Storage Saver profile row is gone"
has "$UI" 'appUpdateInstallOutcome' "F144: install outcome banner markup present"
# --- fixture + selftest + api_smoke
has "$FXS" 'if let Some(ins) = q.get("install")' "fixture_server supports &install="
has "$FXS" 'fn fixture_install_outcome(mode: &str) -> String' "fixture_server has the install outcome fixtures"
has "$FXS" '\"install\":{}' "fixture_server app-update state carries install"
has "$SELF" 'WP4 F140' "selftest covers F140"
has "$SELF" 'WP4 F141' "selftest covers F141"
has "$SELF" 'WP4 F142' "selftest covers F142"
has "$SELF" 'WP4 F144' "selftest covers F144"
has "$SELF" 'WP4 F100' "selftest covers F100"
has "$SELF" 'WP4 F079' "selftest covers F079"
has "$SELF" 'saver=cachefail' "selftest exercises the one-day profile fixture row"
has "$API" 'WP4 F148' "api_smoke checks the busy probe (F148)"
has "$API" 'WP4 F147' "api_smoke checks the update-pending marker (F147)"
has "$API" 'WP4 F145' "api_smoke checks stale-source report handling (F145)"
has "$API" 'WP4 F144' "api_smoke checks the install outcome field (F144)"
has "$ROOT/tests/ui/update_sim_test.sh" 'F145' "update_sim_test covers F145 concurrency/source change"
has "$ROOT/tests/ui/update_mock_server.rs" 'delay_ms' "update_mock_server supports the slow-response delay"
has "$ROOT/tests/host/run_java_tests.sh" 'WP4HelpersTest' "run_java_tests.sh runs WP4HelpersTest"
has "$ROOT/tests/host/run_java_tests.sh" 'JavaHelpersTest (367 checks)' "run_java_tests.sh header states the real JavaHelpersTest count (F102)"
has "$ROOT/tests/host/run_java_tests.sh" 'WP4HelpersTest (41 checks' "run_java_tests.sh header states the WP4HelpersTest count"
# --- docs reconciliation (F047 F048 F049 F061 F079 F101 F102 F103 F111 F112 F113 F115 F116 F117 F118)
has "$AR" 'android-v3-storage-tests.patch' "ARCHITECTURE top note lists android-v3-storage-tests.patch (F115)"
has "$AR" 'z0-Wallet `v3.0.1`' "ARCHITECTURE names the z0-Wallet v3.0.1 snapshot (F047/F061)"
lacks "$AR" 'z0-Wallet `v2.1.0`' "ARCHITECTURE no longer lists z0-Wallet v2.1.0 (F047)"
has "$AR" 'migration-v3.json' "ARCHITECTURE data layout lists run/migration-v3.json (F115)"
has "$AR" 'core-version' "ARCHITECTURE data layout lists run/core-version (F115)"
has "$AR" 'z0d.json.before-v3' "ARCHITECTURE data layout lists run/z0d.json.before-v3 (F115)"
has "$AR" 'network-superseded-v2' "ARCHITECTURE data layout lists data/network-superseded-v2 (F115)"
has "$AR" 'POST /api/storage/profile' "ARCHITECTURE documents POST /api/storage/profile (F048/F115)"
has "$AR" '"app_version":"3.2.0 (36)"' "ARCHITECTURE sample status is the current app version (F103/F115)"
lacks "$AR" '"app_version":"2.2.0 (29)"' "ARCHITECTURE sample status no longer shows 2.2.0 (29)"
has "$AR" 'writes this stock retention profile' "ARCHITECTURE documents the v3 stock-profile OFF behaviour (F048)"
lacks "$AR" 'switch OFF removes the three keys' "ARCHITECTURE no longer says OFF removes the three prune keys (F048)"
has "$AR" 'docs/API.md' "ARCHITECTURE links the API/bridge reference (F118)"
has "$AR" 'targetSdk 28' "ARCHITECTURE documents targetSdk 28 (F117)"
has "$AR" 'appUpdatePending' "ARCHITECTURE bridge list includes appUpdatePending (F118)"
has "$AR" 'secureStoreAvailable' "ARCHITECTURE names the uncalled bridge methods (F118)"
has "$INS" '"prune_depth":2880' "INSTALLATION fresh-install profile is the one-day 2,880 profile (F049)"
lacks "$INS" '"prune_depth":20160' "INSTALLATION no longer says a fresh install writes prune_depth 20160 (F049)"
lacks "$INS" 'GabaraZ0Node-v2.2.0-release.apk' "INSTALLATION no longer names the v2.2.0 APK as current (F049)"
has "$INS" 'GabaraZ0Node-v3.1.0-release.apk' "INSTALLATION names the v3.1.0 release candidate APK name (F049)"
has "$INS" 'needs a debuggable test-signed build' "INSTALLATION states the update_android.sh debuggable-build requirement (F029)"
has "$ROOT/docs/ROADMAP.md" 'Status: **v3.1.0** (versionCode 34' "ROADMAP status names v3.1.0 (release candidate) (F101/F111)"
lacks "$ROOT/docs/ROADMAP.md" 'Future releases follow the version progression `2.2.1`' "ROADMAP no longer states the 2.2.1/2.2.2/2.3.0 progression (F101/F111)"
lacks "$SEC" 'Future releases follow `2.2.1`' "docs/SECURITY.md no longer states the 2.2.1 progression (F101/F111)"
has "$SEC" 'v3.1.0' "docs/SECURITY.md names the v3.1.0 release candidate (F111)"
lacks "$ROOT/CHANGELOG.md" '`2.2.0` → `2.2.1` → `2.2.2` → `2.3.0`' "CHANGELOG intro no longer states the 2.2.x progression (F101)"
has "$ROOT/CHANGELOG.md" 'v3.0.3' "CHANGELOG records the v3.0.3 line"
has "$ROOT/CHANGELOG.md" 'WP4' "CHANGELOG has the WP4 entry"
lacks "$TS" 'current in v2.2.0' "TROUBLESHOOTING no longer calls v2.2.0 current (F111)"
lacks "$BPG" 'on pristine v3.0.0 too' "BUILD_GUIDE no longer says pristine v3.0.0 (F103)"
has "$BPG" 'targetSdkVersion="28"' "BUILD_GUIDE documents targetSdkVersion 28 (F117)"
has "$ROOT/docs/COMPATIBILITY_MATRIX.md" 'targetSdkVersion 28' "COMPATIBILITY_MATRIX documents targetSdk 28 (F117)"
has "$ROOT/docs/FEATURE_INVENTORY.md" 'New subaddress' "FEATURE_INVENTORY uses the UI name New subaddress (F116)"
lacks "$ROOT/docs/FEATURE_INVENTORY.md" 'New address flow' "FEATURE_INVENTORY no longer says New address flow (F116)"
has "$ROOT/docs/FEATURE_INVENTORY.md" 'Node screen' "FEATURE_INVENTORY has the Node screen entry (F116)"
has "$ROOT/docs/FEATURE_INVENTORY.md" 'POST /api/storage/profile' "FEATURE_INVENTORY lists the retention profiles endpoint (F116)"
has "$ROOT/docs/FEATURE_INVENTORY.md" '666 steps' "FEATURE_INVENTORY states the current selftest step count (F102/F112)"
has "$ROOT/README.md" 'ci.yml' "README states the CI status accurately (F113)"
lacks "$ROOT/README.md" 'not yet executed' "README no longer says the workflows were never executed (F113)"
has "$CIT" 'test_update_android.sh' "ci.yml runs tests/host/test_update_android.sh (F113)"
has "$CIT" 'bash tests/ui/api_smoke.sh' "ci.yml runs the API smoke test (F113)"
has "$CIT" 'bash tests/ui/update_sim_test.sh' "ci.yml runs the update simulation (F113)"
has "$CIT" 'test_v220_updater_compat.sh' "ci.yml runs the v2.2.0 compatibility test (F113)"
has "$CIT" 'ui-selftest:' "ci.yml has the ui-selftest job (F113)"
has "$CIT" 'actions/setup-java@v4' "ci.yml sets up JDK 17 (F113)"
has "$CIT" 'NOT yet been executed on a GitHub runner' "ci.yml header states honestly that the new steps have not run on a GitHub runner (F113)"
has "$ABW" 'bash scripts/secret_scan.sh' "android-build.yml runs the privacy scan over the built binaries/APK (F113)"
has "$ABW" 'NOT yet executed on a CI runner' "android-build.yml status stays honest (F113)"
has "$ROOT/tests/ui/README.md" 'POST /api/storage/profile' "tests/ui/README fixture row names POST /api/storage/profile (F112)"
has "$ROOT/tests/ui/README.md" 'replay=' "tests/ui/README fixture row names the &replay=N progress fixture (F112)"
has "$ROOT/tests/ui/README.md" 'ok:true, total:666, passed:666, failed:0' "tests/ui/README reports the current selftest result row (F102/F112)"
lacks "$ROOT/tests/ui/README.md" 'total:301' "tests/ui/README no longer reports the 301-step v2.2.0 result as latest (F112)"
has "$APIMD" '# Dashboard HTTP routes and native bridge reference' "docs/API.md exists with the route/bridge reference (F118)"
has "$APIMD" 'secureStoreAvailable()` | no (uncalled)' "docs/API.md marks the uncalled bridge helpers (F118)"
n_api_routes="$(grep -cE '^\| (GET|POST) \| `' "$APIMD")"
if [ "$n_api_routes" -eq 62 ]; then ok "docs/API.md lists all 60 route arms + login/logout ($n_api_routes rows, F118; v3.2.0 added 15 release-checks routes)"; else bad "docs/API.md route row count" "expected 62 rows, found $n_api_routes"; fi
n_mn_routes="$(grep -E '\("(GET|POST)", "/' "$MN" | grep -v assert_eq | wc -l | tr -d ' ')"
if [ "$n_mn_routes" -eq 60 ]; then ok "main.rs has 60 (method, path) route arms (F118; v3.2.0 release-checks routes)"; else bad "main.rs route arm count" "expected 60, found $n_mn_routes"; fi
missing_routes=""
for p in $(grep -oE '\("(GET|POST)", "/[^"]*"' "$MN" | sed -E 's/.*"(\/[^"]*)"/\1/' | sort -u); do
  match_f "\`$p\`" "$APIMD" || missing_routes="$missing_routes $p"
done
if [ -z "$missing_routes" ]; then ok "every main.rs route path appears in docs/API.md (F118)"; else bad "docs/API.md is missing routes" "$missing_routes"; fi
n_bridge="$(awk '/@JavascriptInterface/{getline; if (match($0, /(public|void|boolean|String)[^(]*\(/)) { s=substr($0,RSTART,RLENGTH); sub(/.* /,"",s); sub(/\(.*/,"",s); print s } }' "$DA" | sort -u | wc -l | tr -d ' ')"
if [ "$n_bridge" -eq 30 ]; then ok "DashboardActivity exposes 30 @JavascriptInterface bridge methods (F118)"; else bad "bridge method count" "expected 30, found $n_bridge"; fi
missing_bridge=""
for m in $(awk '/@JavascriptInterface/{getline; if (match($0, /(public|void|boolean|String)[^(]*\(/)) { s=substr($0,RSTART,RLENGTH); sub(/.* /,"",s); sub(/\(.*/,"",s); print s } }' "$DA" | sort -u); do
  match_f "\`$m(" "$APIMD" || missing_bridge="$missing_bridge $m"
done
if [ -z "$missing_bridge" ]; then ok "every Z0Native bridge method appears in docs/API.md (F118)"; else bad "docs/API.md is missing bridge methods" "$missing_bridge"; fi

# -------------------------------------------------------------------------------------------------
# WP4 review fixes (2027-01-01 adversarial review; every confirmed finding addressed at root cause)
# --- update_android.sh
has_code "$UPS" '/proc/$pid/cmdline' "review #1: wallet_procs identifies the staking daemon from /proc/<pid>/cmdline"
has_code "$UPS" 'NR > 1 && $0 == "staking-daemon"' "review #1: only an exact staking-daemon argument is excluded from wallet jobs"
has_code "$UPS" 'the node stopped by --graceful before the install was started again' "review #2: an install-stage guard refusal restarts a --graceful-stopped node"
has_code "$UPS" 'log() { echo "[$(date +%H:%M:%S)] $*" >&2; }' "review #5: replay progress is logged to stderr"
has_code "$UPS" 'if ! "$ADB" forward "tcp:$port" tcp:8080' "review #6: a failed adb forward is unknown (fail closed)"
has_code "$UPS" '52|56) return 0' "review #6: curl 52/56 through a working forward means the dashboard is not listening (idle)"
has_code "$UPS" 'curl exit 7 through a working adb forward' "review #6: curl 7 with a working forward is unknown"
has_code "$UPS" 'dashboard token file is empty or unreadable' "review #6: an empty/unreadable token is unknown"
has_code "$UPS" 'port/api/status' "review #7: HTTP 404 falls back to /api/status wallet.busy_job"
has_code "$UPS" '--build with Z0_RELEASE=1 builds the non-debuggable release APK' "review #8: --build with Z0_RELEASE=1 is refused before building"
has "$JSH" 'fake clock' "tests/host/test_update_android.sh uses the deterministic fake clock (review #3)"
has "$JSH" 'review #1' "tests/host/test_update_android.sh covers the staking-daemon exclusion"
has "$JSH" 'review #2' "tests/host/test_update_android.sh covers the --graceful restore on a guard refusal"
has "$JSH" 'review #5' "tests/host/test_update_android.sh covers stderr progress"
has "$JSH" 'review #6' "tests/host/test_update_android.sh covers the forward/52/56/7/token probe model"
has "$JSH" 'review #7' "tests/host/test_update_android.sh covers the /api/status fallback"
has "$JSH" 'review #8' "tests/host/test_update_android.sh covers the --build Z0_RELEASE=1 refusal"
has "$JSH" 'review #9' "tests/host/test_update_android.sh covers the --help range"
# --- wallet.rs / AppUpdate / AppUpdateManager (F147 review: own marker nonce)
has "$WRS" 'fn update_pending_id(root: &Path) -> Option<String>' "F147 review: wallet.rs reads the pending marker nonce"
has "$WRS" '("update_pending_id".into(), pending_id.map(J::Str).unwrap_or(J::Null))' "F147 review: /api/wallet/busy echoes update_pending_id"
has "$AUS" 'static String busyJsonUpdatePendingId(String busyJson)' "F147 review: AppUpdate parses update_pending_id"
has "$AUM" 'static String probeBase = "http://127.0.0.1:8080";' "F147 review: loopback probe base (only reassigned by the host install-guard test)"
has "$AUM" 'setUpdatePending(ctx, true, nonce)' "F147 review: the marker carries this install call's random nonce"
has "$AUM" 'marker.createNewFile()' "F147 review: the marker is created with an atomic exclusive create (concurrent install refused)"
has "$AUM" 'if (AppUpdate.busyJsonUpdatePending(body)) {' "F147 review: the probe reads update_pending separately from busy/busy_job"
has "$AUM" 'ownPendingId != null && !ownPendingId.isEmpty() && ownPendingId.equals(id)' "F147 review: only the guard's own nonce is ignored"
has "$AUM" 'walletOperationState(ctx, nonce)' "F147 review: post-marker and pre-commit re-checks pass the guard's own nonce"
has "$AUM" 'new File(run, "update.pending").exists()' "F147 review: a pre-existing pending marker is refused up front"
has "$AUM" 'markerOwned(ctx, nonce)' "F147 review: the marker must still hold the guard's nonce"
has "$ROOT/tests/host/run_java_tests.sh" 'WP4InstallGuardTest (45 checks' "run_java_tests.sh header states the WP4InstallGuardTest count"
has "$ROOT/tests/host/run_java_tests.sh" 'WP4InstallGuardTest' "run_java_tests.sh runs WP4InstallGuardTest on the Android stubs"
has "$ROOT/tests/host/com/gabara/z0node/WP4InstallGuardTest.java" 'AppUpdateManager.install(ctx)' "WP4InstallGuardTest drives the real install() against a loopback busy mock"
has "$API" '"update_pending_id"' "api_smoke checks the echoed update_pending_id"
# --- ui.js (F100 review / F029 wording)
has "$UI" 'function appUpdateVerifiedBlock(dl, wBlock)' "F100 review: verified-download block rendered without a current report"
has "$UI" 'const repOk = !!rep && rep.ok !== false;' "F100 review: discard only on an authoritative successful report"
has "$UI" 'S.appUpdate.report = prevReport;' "F100 review: saving the unchanged source keeps the previous report"
stripped_has "$UI" 'if (!(rep && rep.ok === false)) {' "F100 review: checkAppUpdate skips restore on a failed report"
stripped_has "$UI" 'deploys only debuggable test-signed builds' "F029 review: upstream banner says the verified PC flow deploys debuggable test-signed builds only"
stripped_has "$UI" 'is for debuggable test-signed builds only' "F029 review: update-policy row qualifies the PC verified deploy"
lacks "$UI" 'installed through the verified flow (checksum, signature, health checks, automatic rollback).' "F029 review: the old release-through-verified-flow banner claim is gone"
has "$SELF" 'WP4 F100 review' "selftest covers the F100 regression (a failed check keeps the verified download)"
has "$SELF" 'WP4 F029 review' "selftest covers the F029 banner wording"
# --- CI / docs / privacy scan
ui_job="$(sed -n '/^  ui-selftest:/,/^  wallet-lock-tests:/p' "$CIT")"
if printf '%s\n' "$ui_job" | match_f -- 'runs-on: windows-latest'; then ok "review #12/#15: ci.yml ui-selftest runs on windows-latest"; else bad "review #12/#15: ci.yml ui-selftest runs on windows-latest" "not found in the ui-selftest job"; fi
if printf '%s\n' "$ui_job" | match_f -- 'shell: bash'; then ok "review #12/#15: ci.yml ui-selftest uses Git Bash steps"; else bad "review #12/#15: ci.yml ui-selftest uses Git Bash steps"; fi
if printf '%s\n' "$ui_job" | match_f -- 'ubuntu-latest'; then bad "review #12/#15: ci.yml ui-selftest no longer targets ubuntu-latest" "ubuntu-latest still in the job"; else ok "review #12/#15: ci.yml ui-selftest no longer targets ubuntu-latest"; fi
if printf '%s\n' "$ui_job" | match_f -- '/tmp/fixture_server.log'; then bad "review #12/#15: no Linux-only /tmp log path in the ui-selftest steps"; else ok "review #12/#15: no Linux-only /tmp log path in the ui-selftest steps"; fi
has "$ROOT/scripts/secret_scan.sh" 'long_addr_reviewed_vector()' "review #14: secret_scan.sh has the reviewed synthetic-vector allowlist"
has "$ROOT/scripts/secret_scan.sh" 'LONG_ADDR_SHA_VALID="e5e34a006615cd0bd4326b73a28439fb012c347190b1bba0dd62e5cc8c93d80b"' "review #14: address-valid.txt is pinned by sha256"
has "$ROOT/scripts/secret_scan.sh" 'long_addr_file_flagged()' "review #14: the hit message lists only non-excluded files"
has "$SEC" 'content-pinned allowlist' "review #14: docs/SECURITY.md documents the synthetic-vector allowlist"
has "$AR" 'minSdkVersion` / `targetSdkVersion`' "review #13/#22: ARCHITECTURE names the minSdkVersion/targetSdkVersion badging lines"
lacks "$AR" '`sdkVersion` / `targetSdkVersion`' "review #13/#22: ARCHITECTURE no longer says sdkVersion"
has "$BPG" 'minSdkVersion` / `targetSdkVersion`' "review #13/#22: BUILD_GUIDE names the minSdkVersion/targetSdkVersion badging lines"
lacks "$BPG" '`sdkVersion` / `targetSdkVersion`' "review #13/#22: BUILD_GUIDE no longer says sdkVersion"
has "$ROOT/docs/ROADMAP.md" 'Z0 core v3.0.1 in app 3.0.3 (Z0 core v3.0.0 in app 3.0.0–3.0.2' "review #17: ROADMAP states v3.0.1 only in app 3.0.3"
lacks "$ROOT/docs/ROADMAP.md" 'v3.0.1 in app 3.0.0–3.0.3' "review #17: the old 3.0.0–3.0.3 claim is gone"
has "$AR" 'listed in the CI / test order' "review #18: ARCHITECTURE distinguishes the CI order from the build_android.sh order"
lacks "$AR" 'ten patches applied in' "review #18: ARCHITECTURE no longer attributes the CI order to build_android.sh"
has "$APIMD" 'Cache-Control: public, max-age=86400' "review #19: API.md documents the logo.jpg Cache-Control exception"
has "$APIMD" 'return their value synchronously to the page' "review #20: API.md states which bridge methods return synchronously"
has "$AR" 'return their value synchronously to the page' "review #20: ARCHITECTURE states which bridge methods return synchronously"
has "$SEC" 'PC-side deployment** (`scripts/update_android.sh --deploy`): a verified flow for **debuggable' "review #21: docs/SECURITY.md reconciles the PC-side deployment bullet with WP4"
has "$UG" 'New subaddress' "review #23: USER_GUIDE names the wallet control New subaddress"
lacks "$UG" 'Import; New address' "review #23: USER_GUIDE no longer says New address"
has "$TS" 'staking-daemon' "review #1: TROUBLESHOOTING explains the staking daemon does not block"
has "$INS" '`--build` with `Z0_RELEASE=1` is refused before building' "review #8: INSTALLATION documents the --build release refusal"
has "$UG" '`--build` with `Z0_RELEASE=1` is refused before' "review #8: USER_GUIDE documents the --build release refusal"

# -------------------------------------------------------------------------------------------------
# Phase 1 remediation (2027-01-01): F090 miner parent-process watch (patches/miner-parent-watch.patch,
# NodeService env var, build wiring, docs) and the F024 reassessment (persisted origin proof, docs).
PMW="$ROOT/patches/miner-parent-watch.patch"
PMD="$ROOT/patches/miner-parent-watch.md"
echo "== Phase 1: F090 miner parent-process watch + F024 reassessment (WP2 follow-up)"
if [ -f "$PMW" ]; then ok "patches/miner-parent-watch.patch exists"; else bad "patches/miner-parent-watch.patch exists" "file missing"; fi
if [ -f "$PMD" ]; then ok "patches/miner-parent-watch.md exists"; else bad "patches/miner-parent-watch.md exists" "file missing"; fi
has "$PMW" 'Z0_MINER_PARENT_WATCH' "miner parent-watch patch reads Z0_MINER_PARENT_WATCH"
has "$PMW" 'parent process exited; miner stopping' "miner parent-watch patch logs the stop line"
has "$PMW" 'std::process::exit(0)' "miner parent-watch patch exits the whole process with code 0"
has "$PMW" 'std::os::unix::process::parent_id()' "miner parent-watch patch reads getppid()"
has "$PMW" 'fn parent_gone(enabled: bool, recorded_ppid: u32, current_ppid: u32) -> bool' "miner parent-watch patch has the pure stop predicate"
has "$PMW" 'fn enabled_for(value: Option<&str>) -> bool' "miner parent-watch patch has the pure env predicate"
has "$PMW" 'fn poll_parent(' "miner parent-watch patch has the testable poll loop"
has "$PMW" 'fn orphaned_at_start(recorded_ppid: u32) -> bool' "miner parent-watch patch stops an already re-parented miner at startup"
has "$PMW" 'POLL_INTERVAL: Duration = Duration::from_secs(1);' "miner parent-watch poll interval is 1 s"
has "$PMW" 'super::parent_watch::spawn_from_env();' "miner main() starts the watch from the environment"
has "$PMW" 'src/miner/parent_watch.rs' "miner parent-watch patch adds the watch module"
has "$PMW" 'tests/parent_watch.rs' "miner parent-watch patch adds the integration test"
lacks "$PMW" 'crates/z0-node' "miner parent-watch patch does not touch the z0 node consensus tree"
has "$PMW" 'mod windows_parent' "miner parent-watch patch has the Windows host parent watch (Phase 1 extension)"
has "$PMW" 'CreateToolhelp32Snapshot' "the Windows watch reads the parent pid from a Toolhelp32 snapshot"
has "$PMW" 'OpenProcess(SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION, 0, pid)' "the Windows watch opens the parent with OpenProcess(SYNCHRONIZE)"
has "$PMW" 'WaitForSingleObject(handle, 0) != WAIT_TIMEOUT' "the Windows watch polls the parent handle with WaitForSingleObject(0)"
has "$PMW" '#[cfg(not(any(unix, windows)))]' "only Unix and Windows implement the watch"
has "$PMW" 'fn miner_stops_itself_when_its_supervisor_is_force_killed' "miner parent-watch patch has the force-killed-supervisor runtime test"
has "$PMW" 'fn miner_keeps_running_without_the_watch_after_the_supervisor_is_force_killed' "miner parent-watch patch has the watch-disabled runtime negative control"
has "$PMW" 'fn supervisor_process_body' "miner parent-watch patch has the helper supervisor process"
has "$PMW" 'TerminateProcess' "the runtime tests force-kill the supervisor (TerminateProcess on Windows, SIGKILL on Unix)"
if [ "$(wc -l < "$PMW" | tr -d ' ')" = "763" ]; then ok "miner parent-watch patch is 763 lines (companion md agrees)"; else bad "miner parent-watch patch is 763 lines (companion md agrees)" "lines $(wc -l < "$PMW")"; fi
has "$PMD" '763 lines' "miner-parent-watch.md states the patch line count"
has "$PMD" '61663f19dd98ddd4d9b2951dca737bab2bdaa82347aef856b8608b3c44def80f' "miner-parent-watch.md states the current patch sha256"
has "$PMD" 'parent process exited; miner stopping' "miner-parent-watch.md documents the stop line"
has "$PMD" 'miner_stops_itself_when_its_supervisor_is_force_killed' "miner-parent-watch.md documents the force-kill runtime tests"
has "$BPG" 'force-kill a helper supervisor process' "BUILD_GUIDE.md documents the miner force-kill runtime tests"
has "$ROOT/scripts/build_android.sh" 'patches/miner-parent-watch.patch' "build_android.sh names the miner patch in its header"
has "$ROOT/scripts/build_android.sh" 'apply_patch "$ROOT/native/z0-Miner" "$ROOT/patches/miner-parent-watch.patch"' "build_android.sh applies the miner parent-watch patch to native/z0-Miner"
code_line_has "$NS" 'if ("z0-miner".equals(name))' 'pb.environment().put("Z0_MINER_PARENT_WATCH", "1");' "NodeService.spawn sets Z0_MINER_PARENT_WATCH=1 only for z0-miner"
body_has "$NS" 'private Process spawn(String name, String[] args, File logFile)' 'Z0_MINER_PARENT_WATCH' "the miner env var is set in NodeService.spawn"
body_lacks "$NS" 'private void startMiner(JSONObject cfg, long now)' 'PARENT_WATCH' "startMiner passes the watch through the environment, not argv"
body_has "$NS" 'private void startMiner(JSONObject cfg, long now)' 'a.add("--address"); a.add(addr);' "startMiner keeps the documented argv (--address ...)"
body_has "$NS" 'private void tickMiner(int n, long now)' 'in.haveSample = stateUptime > 0;' "tickMiner derives haveSample from stateUptime"
body_has "$NS" 'private void batterySample(int z0dPid)' 'stateUptime = nowMs / 1000;' "batterySample always records stateUptime (the no-telemetry wait is bounded)"
body_has "$NS" 'private void tick(int n)' 'batterySample(z0d);' "tick samples telemetry every 15th tick"
body_before "$NS" 'private void tick(int n)' 'batterySample(z0d);' 'tickMiner(n, now);' "tick evaluates the miner guard after the telemetry block"
has "$ROOT/NOTICE" 'miner-parent-watch' "NOTICE lists the miner parent-watch patch for the bundled z0-miner"
has "$BPG" 'patches/miner-parent-watch.patch' "BUILD_GUIDE.md lists the miner parent-watch patch"
has "$BPG" 'miner-parent-watch.md' "BUILD_GUIDE.md names the miner patch companion md"
has "$AR" 'patches/miner-parent-watch.patch' "ARCHITECTURE.md lists the miner parent-watch patch"
has "$AR" 'Z0_MINER_PARENT_WATCH' "ARCHITECTURE.md documents the miner parent-watch variable"
has "$TS" 'parent process exited; miner stopping' "TROUBLESHOOTING.md documents the miner parent-watch stop line"
has "$TS" 'Z0_MINER_PARENT_WATCH' "TROUBLESHOOTING.md documents the miner parent-watch variable"
lacks "$TS" 'the miner may keep hashing until Android restarts' "TROUBLESHOOTING.md no longer says an orphaned miner keeps hashing"
has "$UG" 'Z0_MINER_PARENT_WATCH' "USER_GUIDE.md documents the miner parent-watch behaviour"
lacks "$UG" 'the miner can keep hashing until' "USER_GUIDE.md no longer says an orphaned miner can keep hashing"
has "$ROOT/CHANGELOG.md" 'miner-parent-watch' "CHANGELOG.md records the miner parent-watch patch"
has "$MG" 'miner-parent-watch.patch' "MIGRATION_V3.md lists the miner parent-watch patch"
has "$PR" '**Installs already hit by the older' "PRUNING.md states the F024 reassessment (hit installs keep a fresh:true 3.0.x install.json)"
lacks "$PR" 'cannot be proven fresh from disk' "PRUNING.md no longer claims F024-hit installs cannot be proven fresh"
has "$MG" '**Installs already hit by' "MIGRATION_V3.md states the F024 reassessment"
lacks "$MG" 'cannot be proven fresh from disk' "MIGRATION_V3.md no longer claims F024-hit installs cannot be proven fresh"
has "$ROOT/tests/host/com/gabara/z0node/AssetSyncTest.java" 'testF024HitInstallReassessment' "AssetSyncTest carries the F024 reassessment cases"
has "$ROOT/tests/host/run_java_tests.sh" 'AssetSyncTest/ReplayLog (126 checks' "run_java_tests.sh header states the AssetSyncTest count (126)"

# -------------------------------------------------------------------------------------------------
# Phase 1 extension (2027-01-01): Phase 1B reconciliation remediation (G1-G11 gap pins, the
# Windows-runnable F073/F128 + F130 tests, the tests/ui/README checked-in 593-step v3.2.0 report row).
echo "== Phase 1 extension: Phase 1B reconciliation pins (G1-G11, F073/F128, F130, G9)"
# G1: USER_GUIDE 45 C clamp wording (WP3 review #9).
has "$UG" 'saving clamps it to the 45 °C hard ceiling, so the saved value is the effective one' "G1: USER_GUIDE says saving clamps the battery temperature limit to the 45 °C hard ceiling"
has "$UG" 'still shown as 45 °C effective' "G1: USER_GUIDE says a stored value above 45 °C is shown as 45 °C effective"
lacks "$UG" 'saved as 60' "G1: the old 'saved as 60' wording is gone"
# G2: exportState (loopback HTTP) runs on a worker thread, never on the UI thread (WP1 backup review F9).
g2="$(awk "$STRIP_AWK"'{ sub(/\r$/, ""); l = strip_comment($0); if (l ~ /BackupManager\.exportState\(DashboardActivity\.this\)/) { total++; if (p1 ~ /new Thread\(\(\) -> \{/) onthread++ } p1 = l } END { print total + 0 " " onthread + 0 }' "$DA" 2>/dev/null)"
if [ "$g2" = "2 2" ]; then ok "G2: both BackupManager.exportState calls run inside new Thread(() -> { (worker thread, never the UI thread)"; else bad "G2: both BackupManager.exportState calls run inside new Thread(() -> { (worker thread, never the UI thread)" "total/on-thread = $g2"; fi
body_has "$DA" 'public void exportAppBackup(final String pass)' 'new Thread(() -> {' "G2: exportAppBackup runs the export gate on a worker thread"
body_has "$DA" 'protected void onActivityResult(int requestCode, int resultCode, Intent data)' 'final BackupManager.ExportState st = BackupManager.exportState(DashboardActivity.this);' "G2: the Keyguard-result re-check calls exportState"
# G3: double-tap activation guard (WP1 backup review F18).
has "$DA" 'private boolean restoreActivateInFlight = false;' "G3: DashboardActivity has the restoreActivateInFlight guard flag"
body_has "$DA" 'public void activateRestoredSigning()' 'if (restoreActivateInFlight) return;' "G3: a second activation tap while a prompt/activation is in flight is ignored"
body_before "$DA" 'public void activateRestoredSigning()' 'if (restoreActivateInFlight) return;' 'startChildForResult(i, REQ_RESTORE_ACTIVATE)' "G3: the guard runs before the Keyguard prompt is launched"
body_has "$DA" 'public void activateRestoredSigning()' 'restoreActivateInFlight = true;' "G3: the in-flight flag is set before the prompt"
# G4: USER_GUIDE machine-id wording (WP1 backup review F12/F22).
has "$UG" 'the existing vote journal is then refused as made on another machine' "G4: USER_GUIDE says a deleted machine-id makes the existing journal refused as made on another machine"
lacks "$UG" 'starts a new journal host binding' "G4: the old machine-id 'starts a new journal host binding' wording is gone"
# G5: hostless (pre-update) journal wording (WP1 backup review F23).
has "$RC" 'has no `host` field: the first open binds it' "G5: RECOVERY says a journal from v3.0.3 or older has no host field and the first open binds it"
# G6: F130 native flush-save target is run by the default native test run; the stop_rpc test is cross-platform.
has "$RN" '--test rpc_refresh_save' "G6: run_native_tests.sh runs the rpc_refresh_save target of upstream-wallet-rpc-flush-save.patch"
has "$ROOT/patches/upstream-wallet-rpc-flush-save.patch" 'fn explicit_refresh_saves_within_the_sync_save_interval' "G6: the flush-save patch carries the explicit refresh test"
if [ -f "$WRS" ] && grep -B2 '^    fn stop_rpc_waits_for_refresh_answer_before_sigterm' "$WRS" | grep -qx '    #\[cfg(unix)\]'; then bad "G6: the stop_rpc refresh-answer test is not cfg(unix) (runs on Windows too)" "cfg(unix) still gates it"; else ok "G6: the stop_rpc refresh-answer test is not cfg(unix) (runs on Windows too)"; fi
# G7: F073/F128 Windows-runnable daemon-start busy-window test (no child process / shell stub needed).
has "$WRS" 'fn daemon_start_window_refuses_rpc_cmd_and_unlock_without_a_child' "G7: wallet.rs has the cross-platform daemon-start busy-window test"
if [ -f "$WRS" ] && grep -B2 '^    fn daemon_start_window_refuses_rpc_cmd_and_unlock_without_a_child' "$WRS" | grep -qx '    #\[cfg(unix)\]'; then bad "G7: the daemon-start busy-window test is not cfg(unix)" "cfg(unix) still gates it"; else ok "G7: the daemon-start busy-window test is not cfg(unix)"; fi
if [ -f "$WRS" ] && [ "$(grep -c 'staking daemon is starting' "$WRS")" -ge 6 ]; then ok "G7: the server handlers refuse with 'staking daemon is starting' (rpc, cmd, unlock, ensure_rpc)"; else bad "G7: the server handlers refuse with 'staking daemon is starting' (rpc, cmd, unlock, ensure_rpc)" "only $(grep -c 'staking daemon is starting' "$WRS" 2>/dev/null) occurrence(s)"; fi
# G8: kernel lock fallback (F119-F126): static pins for the patch, its tests and the docs.
has "$ROOT/patches/android-lock-fallbacks.patch" 'pub mod os_lock;' "G8: android-lock-fallbacks.patch adds the os_lock module"
has "$ROOT/patches/android-lock-fallbacks.patch" 'flock' "G8: android-lock-fallbacks.patch uses flock(2) on unix"
has "$ROOT/patches/android-lock-fallbacks.patch" 'tests/os_lock.rs' "G8: android-lock-fallbacks.patch adds tests/os_lock.rs"
has "$ROOT/patches/android-lock-fallbacks.patch" 'fn lock_module_uses_kernel_locks_only' "G8: os_lock tests assert kernel locks only"
has "$ROOT/patches/android-lock-fallbacks.patch" 'fn no_sidecar_file_is_created_or_touched' "G8: os_lock tests assert no sidecar (.owner) file is created or touched"
has "$ROOT/patches/android-lock-fallbacks.patch" 'fn stale_or_forged_sidecar_cannot_break_exclusion' "G8: os_lock tests assert a stale/forged sidecar cannot break exclusion"
has "$RN" 'android-lock-fallbacks' "G8: run_native_tests.sh applies android-lock-fallbacks.patch"
has "$AR" 'flock(2)`, kernel-released; no owner file' "G8: ARCHITECTURE describes the vote-journal lock as kernel flock(2) with no owner file"
has "$MG" 'No owner files; leftover `*.owner` files from 3.0.3 or older are ignored' "G8: MIGRATION_V3 says no owner files exist and leftover *.owner files are ignored"
# G9: tests/ui/README checked-in self-test row names the tracked 666-step v3.2.0 report and the JSON agrees.
has "$ROOT/tests/ui/README.md" 'Checked-in self-test result: **the 666-step v3.2.0 report**' "G9: tests/ui/README.md names the checked-in report as the 666-step v3.2.0 report"
lacks "$ROOT/tests/ui/README.md" 'the 527-step WP3 report**' "G9: the stale '527-step WP3 report' checked-in claim is gone"
lacks "$ROOT/tests/ui/README.md" 'is the 478-step C4 report' "G9: the stale 'is the 478-step C4 report' checked-in claim is gone"
if grep -aq '"total":666,"passed":666,"failed":0' "$ROOT/tests/ui/selftest-report.json" && match_f 'Checked-in self-test result: **the 666-step v3.2.0 report**' "$ROOT/tests/ui/README.md"; then ok "G9: the tracked selftest-report.json is the 666/666/0 report the README row names"; else bad "G9: the tracked selftest-report.json is the 666/666/0 report the README row names" "tracked JSON or README mismatch"; fi
# G10: sensitive clipboard (F095): EXTRA_IS_SENSITIVE on API 33+ and the 45 s clear timer.
has "$DA" 'ClipDescription.EXTRA_IS_SENSITIVE' "G10: copySensitive marks the clip EXTRA_IS_SENSITIVE (API 33+)"
has "$DA" 'private static final long CLIP_CLEAR_MS = 45_000L;' "G10: the sensitive clipboard clear timer is 45 s"
body_has "$DA" 'public void copySensitive(final String text, final String label)' 'postDelayed(() -> clearSensitiveClip(false), CLIP_CLEAR_MS)' "G10: copySensitive schedules the 45 s clipboard clear"
# G11: API.md transport claim (WP4 #19).
has "$APIMD" 'A parse failure is answered with HTTP `400` only on routes that map it' "G11: API.md states the parse-failure 400 rule"
# Eclipse eye (v3.1.0 visual refinement): the circular wallet eye is replaced by the locally drawn
# Eclipse eye; the confirmed-state mapping, the SVG fallback, themes/layout and the no-network rule
# are pinned.
EYE="$ROOT/dashboard/src/gabara-wallet-eye.js"
has "$EYE" 'function makeEye(surface,s=0.75){' "eye: Eclipse canvas renderer is present in gabara-wallet-eye.js"
has "$EYE" 'function mountClassic(host) {' "eye: the earlier SVG indicator is kept as mountClassic (fallback)"
has "$EYE" 'return mountClassic(host);' "eye: mount falls back to the SVG indicator if Canvas fails"
has "$EYE" 'eye.show(next === "unlocked", !!animate && flip);' "eye: the Canvas eye opens only for the confirmed unlocked state"
has "$EYE" 'const next = document.hidden ? "unknown" : state;' "eye: a hidden page maps to unknown (closed)"
has "$EYE" 'document.addEventListener("visibilitychange", onHidden);' "eye: visibilitychange closes the eye while hidden"
has "$EYE" 'window.matchMedia("(prefers-reduced-motion: reduce)")' "eye: respects prefers-reduced-motion"
lacks "$EYE" 'fetch(' "eye: the eye component performs no network fetch"
lacks "$EYE" 'XMLHttpRequest' "eye: the eye component uses no XMLHttpRequest"
lacks "$EYE" 'new Image(' "eye: the eye component loads no image files"
has "$CSSC" '.hero-ring .inner .gabara-iris{display:block;position:absolute;top:50%;left:50%;transform:translate(-50%,-50%);width:120%;max-width:none;height:auto;pointer-events:none}' "eye: canvas badge CSS keeps the eye clear of neighbours and non-interactive"
has "$CSSC" '.hero-ring{width:104px;height:104px;flex:0 0 auto;display:grid;place-items:center;position:relative;pointer-events:none}' "eye: the 104 px badge slot is kept in Dark and Light"
lacks "$CSSC" 'conic-gradient(from 210deg,#34d399' "eye: the old conic-gradient ring was removed"
lacks "$CSSC" '[data-theme="light"] .hero-ring .inner{background:#000000' "eye: the old light-theme black disc rule was removed"
has "$ROOT/tests/ui/selftest.js" 'canvas.gabara-iris' "eye: the UI self-test inspects the rendered Canvas eye"
has "$ROOT/tests/ui/selftest.js" 'const renderedEye = canvas => {' "eye: the UI self-test samples rendered eye pixels"
has "$UG" 'Eclipse eye' "eye: the user guide describes the Eclipse eye"
has "$ROOT/tests/ui/capture_eye_gif.ps1" 'gabara-wallet-eye.js' "eye: capture_eye_gif.ps1 drives the real eye component for the README animation"
# v3.2.0 theme pack: the GabaraLooks module in ui.js (local procedural canvases only — no network,
# storage, eval, images, workers or timers), the [data-gabara] token blocks and picker CSS, the
# large kit eye for Eclipse (per-scale pigment cache, per-host instance guard, 924x528), the
# classic eye kept for Dark/Light/Nineveh/Kyoto, the round 55 px Nineveh/Kyoto badge, the mobile
# eye-inset fix, the contained classic fallback, WCAG AA nineveh/kyoto tokens and the unchanged
# wallet-eye state mapping.
THEME_MOD="$(awk '/^const GabaraLooks = \(function \(\) \{/{f=1} f{print} f&&/^\}\)\(\);/{exit}' "$UI")"
THEME_CSS="$(awk '/v3\.2\.0 theme pack: theme picker/{f=1} f{print}' "$CSSC")"
theme_mod_has() { if printf '%s\n' "$THEME_MOD" | match_f -- "$1"; then ok "$2"; else bad "$2" "missing [$1] in the GabaraLooks theme module"; fi; }
theme_mod_lacks() { if printf '%s\n' "$THEME_MOD" | match_f -- "$1"; then bad "$2" "unexpected [$1] in the GabaraLooks theme module"; else ok "$2"; fi; }
theme_css_has() { if printf '%s\n' "$THEME_CSS" | match_f -- "$1"; then ok "$2"; else bad "$2" "missing [$1] in the theme CSS block"; fi; }
theme_css_lacks() { if printf '%s\n' "$THEME_CSS" | match_f -- "$1"; then bad "$2" "unexpected [$1] in the theme CSS block"; else ok "$2"; fi; }
if [ -n "$THEME_MOD" ] && printf '%s\n' "$THEME_MOD" | match_f -- 'return Object.freeze({valid,base,isCustom,choose,choices,decorate,thumbnails,mountEye,makeEye,paint});'; then ok "theme: the GabaraLooks module is present in ui.js and exports its frozen API"; else bad "theme: the GabaraLooks module is present in ui.js and exports its frozen API" "module not found"; fi
theme_mod_has 'const designs = Object.freeze(["eclipse","nineveh","kyoto"]);' "theme: GabaraLooks defines the three custom designs (eclipse, nineveh, kyoto)"
theme_mod_has 'const names = Object.freeze(["dark","light",...designs]);' "theme: GabaraLooks accepts dark/light plus the three custom themes"
theme_mod_has 'canvas.className="gz-real-eye";' "theme: the kit eye canvas carries the .gz-real-eye class"
theme_mod_has 'function mountEye(host){' "theme: GabaraLooks mounts the large kit eye for Eclipse"
theme_mod_has 'function makeEye(surface,s=1.65){' "theme: the kit eye renderer runs at scale 1.65 (924x528)"
theme_mod_has 'const pigmentCache = new Map();' "theme: the kit eye pigment cache is a scale-keyed Map (the 0.55 thumbnail cannot evict the 1.65 eye)"
theme_mod_has 'const instances = new WeakMap();' "theme: the kit eye keeps a per-host instance WeakMap guard"
theme_mod_has 'if(instances.has(host))return instances.get(host);' "theme: mountEye returns the existing per-host instance instead of mounting a second eye"
theme_mod_has 'instances.delete(host);' "theme: destroying the kit eye releases its per-host instance"
theme_mod_has 'const canOpen = state === "unlocked" && !document.hidden;' "theme: the kit eye opens only for the confirmed unlocked state on a visible page"
theme_mod_has 'document.addEventListener("visibilitychange",hide);' "theme: the kit eye closes on visibilitychange while hidden"
theme_mod_has 'window.matchMedia("(prefers-reduced-motion: reduce)")' "theme: the kit eye respects prefers-reduced-motion"
theme_mod_lacks 'fetch(' "theme: the theme module performs no network fetch"
theme_mod_lacks 'XMLHttpRequest' "theme: the theme module uses no XMLHttpRequest"
theme_mod_lacks 'WebSocket' "theme: the theme module uses no WebSocket"
theme_mod_lacks 'sendBeacon' "theme: the theme module uses no sendBeacon"
theme_mod_lacks 'new Image(' "theme: the theme module loads no image files"
theme_mod_lacks 'eval(' "theme: the theme module uses no eval"
theme_mod_lacks 'new Function' "theme: the theme module uses no new Function"
theme_mod_lacks 'localStorage' "theme: the theme module uses no localStorage"
theme_mod_lacks 'sessionStorage' "theme: the theme module uses no sessionStorage"
theme_mod_lacks 'document.cookie' "theme: the theme module does not read or write cookies"
theme_mod_lacks 'setInterval' "theme: the theme module uses no setInterval"
theme_mod_lacks 'setTimeout' "theme: the theme module uses no setTimeout"
theme_mod_lacks 'Worker' "theme: the theme module uses no Worker"
theme_mod_lacks 'http://' "theme: the theme module references no external http host"
theme_mod_lacks 'https://' "theme: the theme module references no external https host"
theme_mod_lacks '</script' "theme: the theme module contains no closing script sequence"
has "$UI" 'if (GabaraLooks.valid(j.theme)) S.prefs.theme = j.theme;' "theme: loadPrefs accepts only valid theme keys from the existing z0ui cookie"
has "$UI" 'const t = GabaraLooks.base(S.prefs.theme);' "theme: applyTheme derives data-theme from the base of the selected theme"
has "$UI" 'GabaraLooks.choose(S.prefs.theme);' "theme: applyTheme delegates data-theme/data-gabara to GabaraLooks.choose"
has "$UI" 'S.prefs.theme = GabaraLooks.base(S.prefs.theme) === "light" ? "dark" : "light";' "theme: the top-bar toggle alternates the base dark/light theme"
has "$UI" 'GabaraLooks.decorate(v, S.prefs.theme);' "theme: renderView decorates custom-theme hero artwork and previews"
has "$UI" 'const eclipse = S.prefs.theme === "eclipse";' "theme: syncWalletEye selects the kit eye only for the eclipse theme"
body_has "$UI" 'function syncWalletEye(opts)' 'renderedEclipseEye = true;' "theme: renderedEclipseEye is set inside the eclipse kit-eye mount path"
body_has "$UI" 'function syncWalletEye(opts)' 'walletEyeApi = GabaraLooks.mountEye(host);' "theme: the eclipse eye is mounted through GabaraLooks.mountEye"
body_has "$UI" 'function syncWalletEye(opts)' 'walletEyeApi = window.GabaraWalletEye.mount(host);' "theme: the classic eye (and the eclipse fallback) mounts through GabaraWalletEye.mount"
count_eq "$UI" 'walletEyeApi = window.GabaraWalletEye.mount(host);' 2 "theme: GabaraWalletEye.mount is used for the classic themes and the eclipse classic fallback"
has "$UI" 'if (!GabaraLooks.valid(t)) return;' "theme: setThemeChoice rejects unknown theme keys before saving"
has "$UI" 'if (b) b.focus({ preventScroll: true });' "theme: setThemeChoice returns focus to the chosen button after re-render"
has "$UI" 'if (GabaraLooks.valid(q.get("theme"))) {' "theme: the ?theme= boot parameter accepts custom themes via GabaraLooks.valid"
has "$UI" 'GabaraLooks.choices(t)' "theme: Settings -> Appearance renders the five-choice picker from GabaraLooks.choices"
lacks "$UI" 'j.theme === "light" || j.theme === "dark"' "theme: loadPrefs no longer restricts stored themes to light/dark"
has "$UI" 'WCAG AA text contrast in all five themes' "theme: the Layout card wording names WCAG AA in all five themes (no stale both-themes claim)"
lacks "$UI" 'WCAG AA text contrast in both themes' "theme: the stale 'in both themes' contrast wording is gone"
lacks "$UI" 'semantic buttons and radio cards' "theme: the stale Layout card wording no longer calls the theme picker radio cards"
has "$ROOT/tests/ui/selftest.js" 'canvas.gz-real-eye' "theme: the UI self-test inspects the rendered Eclipse kit-eye canvas"
has "$ROOT/tests/ui/selftest.js" 'data-gz-choice' "theme: the UI self-test drives the five-choice theme picker"
has "$ROOT/tests/ui/selftest.js" 'theme: WCAG AA contrast probe' "theme: the UI self-test probes WCAG AA contrast for all five themes"
has "$ROOT/tests/ui/selftest.js" '?theme= boot parameter' "theme: the UI self-test covers the ?theme= boot parameter for custom themes"
has "$ROOT/tests/ui/selftest.js" 'canvas.gabara-iris' "theme: the UI self-test still exercises the classic eye for the other four themes"
has "$CSSC" ':root[data-gabara="eclipse"]{' "theme: Eclipse tokens are scoped under :root[data-gabara=eclipse]"
has "$CSSC" ':root[data-gabara="nineveh"]{' "theme: Nineveh tokens are scoped under :root[data-gabara=nineveh]"
has "$CSSC" ':root[data-gabara="kyoto"]{' "theme: Kyoto tokens are scoped under :root[data-gabara=kyoto]"
has "$CSSC" '--blue:#8cc0ff;--red:#ff9a9a;--violet:#c0adff;--emerald:#3fe0aa;' "theme: Nineveh overrides the status tokens for WCAG AA on its lighter surfaces"
has "$CSSC" '--dim:#6b6463;' "theme: Kyoto --dim is the AA value on --surface-3"
has "$CSSC" '--violet:#6d28d9;' "theme: Kyoto --violet is the AA value for .chip.violet"
has "$CSSC" '[data-theme="light"] .vj-also{color:var(--amber-deep)}' "theme: .vj-also uses the deep amber on the light base (Light + Kyoto)"
has "$CSSC" '.gz-options{min-width:0;' "theme: the theme picker fieldset CSS is present"
has "$CSSC" '.gz-choice,.gz-classic{' "theme: the picker card/classic toggle CSS is present"
has "$CSSC" '.gz-thumb[data-gz-mini="nineveh"]{background:linear-gradient(135deg,#0b1f39,#daa451)}' "theme: preview CSS-gradient fallbacks are kept for the custom themes"
has "$CSSC" '.gz-tick::after{content:"✓"}' "theme: the picker tick glyph is present"
has "$CSSC" '[data-gabara] .hero-left .gz-scenery{' "theme: custom-theme hero scenery is scoped under [data-gabara]"
has "$CSSC" '[data-gabara="eclipse"] .hero-ring{order:2;' "theme: Eclipse puts the large eye ring beside the text"
has "$CSSC" '[data-gabara="eclipse"] .gz-real-eye{pointer-events:none;width:100%;height:100%;object-fit:contain;position:absolute;inset:0}' "theme: the Eclipse kit eye is contained in the ring on desktop"
has "$CSSC" '[data-gabara="eclipse"] .gz-real-eye{inset:auto;top:50%;left:50%;width:100%;max-width:272px;max-height:none;height:auto;transform:translate(-50%,-50%)}' "theme: the mobile (<=700px) Eclipse kit eye resets inset so its height follows the canvas ratio"
has "$CSSC" '[data-gabara="eclipse"] .hero-ring .inner .gabara-iris{position:absolute;inset:0;top:0;left:0;transform:none;width:100%;height:100%;max-width:100%;max-height:100%;object-fit:contain;pointer-events:none}' "theme: the classic .gabara-iris fallback is contained and centred in the Eclipse slot"
has "$CSSC" '[data-gabara="nineveh"] .hero-ring,[data-gabara="kyoto"] .hero-ring{width:55px;height:55px;padding:2px;background:var(--gz-accent);box-shadow:none;border-radius:50%;overflow:hidden}' "theme: the Nineveh/Kyoto 55 px ring badge is round and clipped"
lacks "$CSSC" '[data-gabara] .hero::after{' "theme: no [data-gabara] .hero::after rule (F011 stays intact)"
theme_css_lacks 'url(' "theme: the theme CSS block uses no url() assets"
theme_css_lacks '@import' "theme: the theme CSS block uses no @import"
theme_css_lacks 'expression(' "theme: the theme CSS block uses no expression()"
theme_css_lacks 'javascript:' "theme: the theme CSS block uses no javascript: URL"
theme_css_lacks 'http://' "theme: the theme CSS block references no external http host"
theme_css_lacks 'https://' "theme: the theme CSS block references no external https host"
theme_css_lacks '@font-face' "theme: the theme CSS block loads no external fonts"
body_has "$UI" 'function walletEyeStateFor(connected, status)' 'if (!connected || !status) return "unknown";' "theme: walletEyeStateFor mapping unchanged — unknown without connection/status"
body_has "$UI" 'function walletEyeStateFor(connected, status)' 'if ((wl.mode || "voting-only") !== "full" || !wl.wallet_exists) return "locked";' "theme: walletEyeStateFor mapping unchanged — non-full wallet is locked"
body_has "$UI" 'function walletEyeStateFor(connected, status)' 'if (wl.unlocked === true) return "unlocked";' "theme: walletEyeStateFor mapping unchanged — only confirmed unlocked opens"
body_has "$UI" 'function walletEyeStateFor(connected, status)' 'if (wl.staking_locked === true || wl.daemon_running === true) return "attest-only";' "theme: walletEyeStateFor mapping unchanged — attestation-only when staking holds the key"

# LF line endings / deterministic checkouts (v3.2.0, owner directive; see
# validation/audit-303/v320/repro/LF_CHECKOUT_VERIFICATION.md). A clean Windows checkout
# (core.autocrlf=true) must give the same bytes as a Linux checkout: the network manifest
# and build/test scripts are pinned to LF in .gitattributes, and no text file may be stored
# CRLF. All checksum verification (build_apk.sh against network-manifest.txt) stays in place.
GA="$ROOT/.gitattributes"
has "$GA" '* text=auto eol=lf' "LF rule: .gitattributes forces LF for all text on every checkout"
has "$GA" '*.png binary' "LF rule: known binary formats are never converted"
has "$GA" 'app/assets/network-manifest.txt text eol=lf' "LF rule: the network manifest is pinned to LF"
has "$GA" 'app/assets/network-legacy.txt text eol=lf' "LF rule: the network legacy list is pinned to LF"
has "$GA" 'app/assets/network/** text=auto eol=lf' "LF rule: network bundle text files stay LF"
has "$GA" 'scripts/*.sh text eol=lf' "LF rule: build scripts are pinned to LF"
has "$GA" 'scripts/*.pl text eol=lf' "LF rule: build perl helpers are pinned to LF"
has "$GA" 'tests/host/*.sh text eol=lf' "LF rule: host test scripts are pinned to LF"
has "$GA" 'tests/ui/*.sh text eol=lf' "LF rule: UI test scripts are pinned to LF"
has "$GA" '*.patch text eol=lf' "LF rule: patches are pinned to LF"
lacks "$GA" 'network-manifest.txt -text' "LF rule: the network manifest is never excluded from conversion"
n_crlf="$(awk 'sub(/\r$/,""){n++} END{print n+0}' "$ROOT/app/assets/network-manifest.txt" 2>/dev/null || echo x)"
if [ "$n_crlf" = "0" ]; then ok "LF rule: app/assets/network-manifest.txt has no CRLF line endings in this checkout"; else bad "LF rule: app/assets/network-manifest.txt has no CRLF line endings in this checkout" "found $n_crlf CRLF lines"; fi
n_crlf_src="$(awk 'sub(/\r$/,""){n++} END{print n+0}' "$ROOT/scripts/build_android.sh" 2>/dev/null || echo x)"
if [ "$n_crlf_src" = "0" ]; then ok "LF rule: scripts/build_android.sh has no CRLF line endings in this checkout"; else bad "LF rule: scripts/build_android.sh has no CRLF line endings in this checkout" "found $n_crlf_src CRLF lines"; fi

echo
echo "Android hardening contract: $PASS passed, $FAIL failed"
[ "$FAIL" -eq 0 ]
