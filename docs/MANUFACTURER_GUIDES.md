# Manufacturer Background-Reliability Guides (Phase 21)

A 24/7 Z0 node lives or dies by the Android background-execution rules. The app does its part
independently of the manufacturer:

- a **foreground service** with a persistent notification (`NodeService`, `START_STICKY`);
- a **15-minute AlarmManager watchdog** (`WatchdogReceiver`) that re-arms the service;
- **boot restart** (`BOOT_COMPLETED`, `MY_PACKAGE_REPLACED`, `QUICKBOOT_POWERON`);
- **watchdog recovery** for the node, voter, dashboard, updater and (if enabled) miner;
- a **battery-optimisation exemption request** button on the app screen;
- **network-loss handling** and automatic reconnect.

Some vendors add their own "app sleep" layers on top of Android. The dashboard shows the
matching guide automatically in **System → Device → Background Reliability** based on the
detected manufacturer. These are guidance only — the app never changes system settings itself
and never bypasses Android security. Always keep `Battery optimization exemption: ON` on the app
screen first.

| Detected manufacturer | Guide shown | Key settings |
|---|---|---|
| **Samsung** (One UI) | Samsung (One UI) | Settings → Battery → Background usage limits → add the app to **Never sleeping apps** (not Sleeping); Apps → Gabara Z0 Node → Battery → **Unrestricted**; turn off "Put unused apps to sleep" |
| **Google** (Pixel) | Google Pixel | Apps → Gabara Z0 Node → App battery usage → **Unrestricted**; keep Adaptive Battery on unless paused |
| **Xiaomi / Redmi / POCO** (MIUI, HyperOS) | Xiaomi | Apps → Manage apps → **Autostart ON**; Battery saver → **No restrictions**; lock the app in Recents |
| **OnePlus / Oppo / Realme** (OxygenOS, ColorOS) | OnePlus / Oppo / Realme | Battery optimisation → **Don't optimise**; Battery usage → Allow background activity; lock in Recents |
| **Vivo / iQOO** (Funtouch, OriginOS) | Vivo | Battery → Background power consumption management → **Allow**; iManager → Autostart ON; lock in Recents |
| **Honor** (MagicOS) | Honor | Battery → App launch → Manage manually: Auto-launch + Run in background ON; Battery → Unrestricted |
| **Motorola** | Motorola | Apps → Battery → Unrestricted; turn off battery saver while running 24/7 |
| **Lenovo** | Lenovo | same as Motorola |
| **ASUS** | ASUS | Battery optimisation → Unrestricted; disable PowerMaster / battery saver |
| any other / unknown | Other Android devices | Apps → Battery → Unrestricted; exclude from battery optimisation; keep on USB power; tap "Allow running in background" |

## Notes

- Keep the tablet/phone on **USB/AC power** for 24/7 operation; the optional miner additionally
  pauses when "charging-only" is set and the device is not charging, and on thermal status ≥ 3.
- Android 12+ restricts starting foreground services from the background; the app's
  `WatchdogReceiver` and `BOOT_COMPLETED` paths start the service with `startForegroundService`
  and call `startForeground` immediately (the code already handled the API 28–36 differences;
  API 28–35 behaviour is untested on a physical device).
- Doze on battery will delay the 15-minute alarm; the foreground service keeps the process
  alive while Doze is not forcing it, but some OEMs still freeze apps on battery — the guides
  above are the vendor-specific exceptions.
- If the node still stops overnight on a particular phone, capture `files/z0/logs/service.log`
  and the Device page contents for that model and add a row here.
