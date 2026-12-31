package com.gabara.z0node;

/**
 * Pure-Java re-lock policy for the dashboard device-lock protection (R1 follow-up).
 *
 * Returning to the dashboard from ANY system prompt the dashboard launched (SAF file pickers,
 * screen-lock / Keyguard confirmations, Settings, the notification permission dialog, and the
 * Node screen's battery-optimisation Settings prompt) or from the QR scanner's camera permission
 * dialog requires the device credential again, because Android gives the app no reliable signal
 * about what happened while a system activity was on top. The single exception is a Keyguard
 * device-credential confirmation that just returned RESULT_OK: the user authenticated in that
 * very moment, so that confirmation counts as the authentication for this return (no second
 * prompt). This relies on Android delivering the prompt result before onResume (AOSP order); a
 * device that delivers it later shows an extra prompt, never a missing lock. A cancelled or
 * failed confirmation locks the dashboard instead. The pending-prompt markers are persisted by
 * the activities so an activity relaunch or process death while a prompt was open still locks
 * on return. The app's own screens (the Node screen and the QR scanner) are not system prompts
 * and are handled by the background-lock flag instead.
 *
 * No Android imports, so the same rule runs in the app (DashboardActivity) and in the host
 * tests.
 */
final class RelockPolicy {
    private RelockPolicy() {
    }

    /**
     * True when the dashboard must lock after returning from a prompt.
     *
     * @param externalPrompt          a system prompt/picker/confirmation/Settings/permission
     *                                dialog was launched since the last resume and the app
     *                                returned to the dashboard (or the Node screen's own
     *                                battery-optimisation Settings prompt returned)
     * @param credentialJustConfirmed a Keyguard confirmation returned RESULT_OK in this round
     * @param locked                  the dashboard is already locked
     * @param lockEnabled             the owner's device-lock switch is on
     * @param deviceSecure            the device has a secure lock screen (PIN/pattern/password/biometric)
     */
    static boolean shouldLockAfterPrompt(boolean externalPrompt, boolean credentialJustConfirmed, boolean locked, boolean lockEnabled, boolean deviceSecure) {
        return externalPrompt && !credentialJustConfirmed && !locked && lockEnabled && deviceSecure;
    }
}
