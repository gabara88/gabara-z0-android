# Gabara Z0 Android

![Gabara Z0 running on Android. The phone shows Storage Saver and the tablet shows system resources.](docs/images/gabara/gabara-android.png)

**[Get the latest APK](https://github.com/gabara88/gabara-z0-android/releases/latest)** · [Installation](docs/INSTALLATION.md) · [User guide](docs/USER_GUIDE.md) · [Recovery](docs/RECOVERY.md) · [Release history](CHANGELOG.md)

Run a full Z0 node on an Android phone or tablet without leaving a PC on. Start in **Voting-only** mode or choose **Full local wallet** to manage payments, bonds and rewards. You can check sync, storage and background services from the same dashboard. No root required.

> [!WARNING]
> **Experimental community software — use with caution.** Gabara Z0 is an independently developed Android application created by a Z0 enthusiast. It is unaffiliated with the official Z0 development team and is not an official Z0 release. It has been tested on the developer's own devices; compatibility, stability and security cannot be guaranteed across all devices. Start with an empty test wallet. Keep your recovery words offline and verify your backup before updating. Never run two voters with the same identity. Use at your own risk. Feedback, improvements, contributions and forks are welcome.

## Which version should I install?

**[v3.1.0](https://github.com/gabara88/gabara-z0-android/releases/tag/v3.1.0)** is the latest published release (`GabaraZ0Node-v3.1.0-release.apk`, versionCode 34, published 2027-01-01). It is the v3.1.0 remediation release: it keeps the embedded Z0 core at **v3.0.1** (commit `db20455`; no consensus change) and fixes security, reliability, storage, update and mining issues across the app, dashboard, updater and build tooling. Already using v3.0.3 or an earlier release? Open **Settings → Updates → Check for Updates**. Android will ask you to confirm installation; wallet, voter key and vote journal, chain data, settings and Storage Saver state stay in place. Release notes: [v3.1.0](docs/RELEASE_NOTES-v3.1.0.md) · [v3.0.3](docs/RELEASE_NOTES-v3.0.3.md) · [v3.0.2](docs/RELEASE_NOTES-v3.0.2.md) · [v3.0.1](docs/RELEASE_NOTES-v3.0.1.md) · [v3.0.0](docs/RELEASE_NOTES-v3.0.0.md) · [CHANGELOG](CHANGELOG.md).

The release assets are `GabaraZ0Node-v3.1.0-release.apk`, its checksum sidecar `GabaraZ0Node-v3.1.0-release.apk.sha256` (SHA-256 `216d1ae1e35d99ad78719b9f2e4411ffe15f01ab02b8dbd9a7279e4a2bea43bc`, `48685778` bytes), the sanitised source archive `GabaraZ0Node-v3.1.0-source.zip` with its `.sha256` sidecar, and `SHA256SUMS`. Always download the APK and its `.sha256` from the [v3.1.0 release](https://github.com/gabara88/gabara-z0-android/releases/tag/v3.1.0) and compare the checksum before installing. A test-signed build cannot update a production-signed installation.

<details>
<summary><strong>What changed in v3.1.0</strong></summary>

**Remediation release — app 3.1.0 (versionCode 34). Embedded Z0 core unchanged at v3.0.1 (commit `db20455`; no consensus change), ten client-side patches on Z0 v3.0.1 plus the `miner-parent-watch` patch on z0-Miner v1.0.0.**

- **Security and safety:** wallet auto-lock tied to real user actions; Keystore auth-bound saved-passphrase vault v2 (older v1 saves still open and upgrade); re-lock after system prompts; export/restore gates and a two-phase restore; voting-journal `.old` carry-over; kernel `flock(2)` file-lock fallback; fresh-authentication gates and throttling; pairing-code log privacy; loopback-only network security config; Recents/`FLAG_SECURE` protection for locked and one-time secret screens.
- **Wallet eye:** the wallet status eye is now the Eclipse eye — open only while spending is unlocked, closed when locked, disconnected or unknown, and static (no idle animation).
- **Synchronisation and watchdog:** one synchronisation state across the dashboard, service and native screen; honest stall and replay reporting; capped automatic `z0d` respawns; keeper heartbeat; `miner-parent-watch` so `z0-miner` stops itself when the app process dies.
- **Storage Saver and database:** storage-key ownership (a hand-edited `data/z0d.json` is never rewritten); safer database recovery and install-origin checks.
- **Updater and updates:** the highest published version is selected, pre-releases are not offered to stable installs, unreadable tags are reported, "Cannot compare versions" replaces a false "up to date", install-outcome notice, download retry and an automatic-attestations warning.
- **Mining, navigation and accessibility:** one-shot Stop miner, saved-versus-active miner configuration, honest thermal/hashrate reporting, bond statuses, the Android Back button, larger touch targets and WCAG AA contrast.
- **Tooling, tests and documentation:** `scripts/update_android.sh`, CI steps, documentation reconciliation, host test suites (Java 1075 checks, hardening 1472, dashboard Rust 131 Windows / 135 Linux incl. the 4 unix-only tests, updater 13, API smoke 392, update simulation 97, UI self-test 547/547, update_android 217, update-health 20, v2.2.0 compatibility 44, 10-patch native stack verified on Linux: 272 tests), privacy scan 93/0 default and 108/0 with the private term list plus the release binaries and APK.

See [docs/RELEASE_NOTES-v3.1.0.md](docs/RELEASE_NOTES-v3.1.0.md) for the full notes, upgrade steps and known limitations.

</details>

## Get started

1. **Check your device.** Use Android 9 or newer on a 64-bit ARM device (`arm64-v8a`) with at least 4 GB of RAM. We recommend 6 GB or more. Plan for 60 GB or more of free internal storage for an unpruned node. Space needs grow with the chain. The chain database does not support microSD or USB storage.
2. **Install the APK.** Get the APK and its matching `.sha256` file from the [same release](https://github.com/gabara88/gabara-z0-android/releases/latest). Compare the checksum before installing. Follow the setup prompts for notifications and battery settings.
3. **Choose a wallet mode.** Use **Voting-only** to run the node without a local wallet. To try the wallet, open **Settings → Wallet mode**, choose **Full local wallet** and create an empty wallet.
4. **Watch the first sync.** In **Node & Storage → Node**, check that peers connect, the block height advances and the latest block is recent. Compare the local height with the [Z0 explorer](https://explorer.z0.network/). Wait for a successful wallet scan before relying on the balance.

If a core update shows **Replaying saved blocks**, let the replay finish. If the wallet height is ahead of the node, the balance may be stale while the node catches up. **Don’t clear app data or uninstall to fix sync.** Both remove local files. See [Troubleshooting](docs/TROUBLESHOOTING.md).

### Will the APK work on my device?

| Requirement | What to check |
| --- | --- |
| Device | Android 9 or newer on a 64-bit ARM phone or tablet (`arm64-v8a`). No root required. |
| Memory | At least 4 GB RAM. 6 GB or more recommended. |
| Storage | 60 GB or more of free internal storage recommended for an unpruned node — requirements grow as the blockchain grows. The block file alone used about 46 GB in one test, and an unpruned node grows about 6–6.5 GB/day. Fresh installs arm the one-day proof profile (2,880 blocks + 256 MiB statements cache) after the first caught-up sync; Storage Saver (seven days, 20,160 blocks) is a switch. |

This build doesn’t support 32-bit ARM or x86 devices. It can’t store the chain on a microSD card or USB drive. See [Compatibility](docs/COMPATIBILITY_MATRIX.md) and [Installation](docs/INSTALLATION.md).

The app package is `com.gabara.z0node` (launcher label **Gabara Z0**). The first-run wizard guides through permissions, wallet mode and services. The dashboard is available in the app and at `http://127.0.0.1:8080/` on the device; from a PC run `adb forward tcp:18080 tcp:8080`, open `http://127.0.0.1:18080/` and sign in with your dashboard token from **Settings → Access & security**. For 24/7 operation keep the device on power, allow notifications and exempt the app from battery optimisation; vendor-specific steps are in [Background settings by manufacturer](docs/MANUFACTURER_GUIDES.md).

## App screens

These examples and the banner use published demo screens of the v3.1.0 UI captured from the fixture server with fictional data. Labels and layout can vary by version.

| Overview — holdings, sync, staking, voting and storage health | Wallet — balance, address, backup controls and transactions |
| :---: | :---: |
| [![Overview: verified holdings, node sync, staking daemon, voting readiness and storage health](docs/images/gabara/overview.png)](docs/images/gabara/overview.png) | [![Wallet: total holdings, prover readiness, wallet address and security and backup controls](docs/images/gabara/wallet.png)](docs/images/gabara/wallet.png) |

| Staking & Voting → Voting — voter status, finality and key registration schedule | Rewards — staking rewards, mining credits and reward-account claims |
| :---: | :---: |
| [![Voter status, finality and key registration schedule](docs/images/gabara/staking-voting.png)](docs/images/gabara/staking-voting.png) | [![Rewards: lifetime recorded staking rewards, rewards by epoch and reward history](docs/images/gabara/rewards.png)](docs/images/gabara/rewards.png) |

| Mining — optional CPU pool miner, hashrate history and worker configuration | Node & Storage → Node — synchronisation, peers, epoch and node controls |
| :---: | :---: |
| [![Mining: miner process, hashrate, shares, thermal protection and pool configuration](docs/images/gabara/mining.png)](docs/images/gabara/mining.png) | [![Node and Storage: synchronisation state, peers, node controls and watchdog status](docs/images/gabara/node-storage.png)](docs/images/gabara/node-storage.png) |

<details>
<summary><strong>More screens: System, Storage Saver, Settings, security controls, updates, phone and tablet layouts, light and dark themes</strong></summary>

| System → Resources — CPU, memory, battery and available storage over time | System → Services — service controls and running processes |
| :---: | :---: |
| [![System Resources: CPU, memory, battery and free storage charts with reliability readings](docs/images/gabara/system-resources.png)](docs/images/gabara/system-resources.png) | [![System Services: service controls and process list](docs/images/gabara/system-services.png)](docs/images/gabara/system-services.png) |

| Node & Storage → Storage — Gabara Storage Saver active (dark theme) | Node & Storage → Storage on a phone — Storage Saver controls |
| :---: | :---: |
| [![Gabara Storage Saver active with measured physical figures, retention profiles and projections](docs/images/gabara/storage-saver.png)](docs/images/gabara/storage-saver.png) | [![Storage Saver controls on a phone](docs/images/gabara/phone-storage.png)](docs/images/gabara/phone-storage.png) |

| Settings → Access & security — dashboard token and device-lock protection | Settings → Updates — Gabara App Updates and official upstream releases |
| :---: | :---: |
| [![Settings Access and security: masked dashboard access token, device lock protection and security facts](docs/images/gabara/security.png)](docs/images/gabara/security.png) | [![Settings Updates: Gabara App Updates card and official z0 upstream releases](docs/images/gabara/updates.png)](docs/images/gabara/updates.png) |

| Settings → Appearance — light theme | System → Device on a tablet — device detection and feature compatibility |
| :---: | :---: |
| [![Settings Appearance screen in the light theme](docs/images/gabara/settings-appearance.png)](docs/images/gabara/settings-appearance.png) | [![System Device screen on a tablet portrait viewport: device detection and feature compatibility](docs/images/gabara/tablet-device.png)](docs/images/gabara/tablet-device.png) |

</details>

## What you can do

| Section | What you can do |
| --- | --- |
| **Overview** | Verified holdings, node sync, staking daemon, voting readiness and storage health at a glance, plus recent activity and network/epoch cards. |
| **Wallet** | Send and receive Z0, review transactions and check the last wallet scan. |
| **Staking & Voting** | Review bonds, preview a stake, request an exit, pair a voter and check key registration. |
| **Rewards** | Review staking rewards separately from payments and mining receipts. Check claimable rewards where supported. |
| **Mining** | Configure optional CPU pool mining, worker count, charging and temperature limits. Mining starts disabled. |
| **Node & Storage** | Check peers, block age, sync progress and physical disk usage. |
| **System** | Inspect service status, resource charts, device compatibility and diagnostic logs. |
| **Settings** | Wallet security, access, staking automation, node, storage, mining, appearance, alerts, updates, backup, advanced options, performance and about. |

### Full node

The app runs the full Z0 node (`z0d`) on the device and connects directly to Z0 mainnet peers — no PC is needed. **Node & Storage → Node** shows the synchronisation state, current and network height, finalised height, connected peers, last block age, epoch, eligible stake weight, node and voter version, uptime, watchdog restarts and the node/voter controls (Start, Restart, Stop). The embedded Z0 core is **Z0 v3.0.1** (commit `db20455`) in the published v3.0.3 — multi-peer sync, checkpoints to block 53,000, no consensus change — and unchanged in v3.1.0 (plus ten client-side patches, no consensus change).

On v3.0.1 and newer the native **Node screen** is reachable directly from the dashboard sidebar below **System** (and from **System → Services → Open node screen**): node, sync, storage, battery and background cards, Advanced details, and Open control panel / Start / Stop all / Reload.

After a core update the first start migrates the bundled files and reopens the stored chain, shown once as **First replay after the core update N%**; after an unclean stop the node shows **Replaying saved blocks N%**. Let the replay finish. The local node does not expose peer-reported chain heights over RPC, so the sync state uses the node's own tip age, outbound peers and a height-progress clock.

### Wallet management

- **Voting-only** (the fresh-install default) runs the node without a local wallet: no spending keys exist on the device.
- **Full local wallet** uses the bundled official `z0-wallet` / `z0-wallet-rpc` binaries (restricted to loopback). You can create an empty wallet, restore from a 24-word recovery phrase or from a backup file plus recovery key, send and receive Z0 (with QR codes), manage subaddresses, use the address book, review transaction history and export an encrypted backup or the recovery phrase behind fresh re-authentication.
- **External (watch-only)** imports a view key exported from your signing wallet.
- Every payment, stake or bond is previewed (dry run) and confirmed by you. In v3.1.0 the wallet auto-lock is tied to real user actions, "Remember passphrase" uses the auth-bound Keystore vault v2, and transaction previews and refresh outcomes report what actually happened.

### Staking and automatic attestations

**Staking & Voting** has four sub-tabs: **Overview** (composition donut for active, pending, unbonding and exited bonds, epoch and attestation window, the staking daemon card, voting-readiness checklist), **My Bonds** (bond cards with id, amount, activation epoch, status, claims, missed and estimated reward; unbond, withdraw and recover), **Voting** and **Network** (stake, finality, period keys and weekly schedule). Stakes are previewed and confirmed; an unbond exit takes 8 epochs on mainnet.

**Start automatic attestations** launches the official `z0-wallet staking-daemon` with restricted signing. It attests and claims for every active bond in each epoch window and registers weekly/per-period voting keys, while only the staking keystore key stays in memory — see [Can I lock my wallet and keep staking?](#can-i-lock-my-wallet-and-keep-staking).

### Voting and rewards

**Voting.** The finality voter (`z0-voter`) runs as a child of `z0d` (which re-spawns it if it exits). **Staking & Voting → Voting** shows the voter process, identity and vote journal, finality status (enabled/active, justified and finalised height, stake floor, period keys, vote pool, offences, parameters), the **Key Registration Schedule** (period and weekly keys) and the pairing card (**Pair this wallet with this tablet's voter**, Show pairing code, Unpair). Voting activates once the network's stake floor is met; until then blocks settle by credit depth and the voter votes automatically once finality activates. **Finality voting pays no separate reward under the current protocol.**

**Rewards.** The **Rewards** screen separates staking rewards, mining credits and reward-account claims. Staking rewards are minted inside the attestation transaction of each epoch (the staking daemon claims them automatically while it runs) and become spendable after the 20,160-block maturity; mining credits are pool credits held by the node in the reward account and turned into a note by an optional claim request. The screen shows lifetime recorded staking rewards, immature and mature amounts, per-epoch and cumulative charts, reward history and the reward-account status. No figure is a promise.

### CPU pool mining

The optional pool miner (official `z0-miner`, QPoW CPU) is disabled by default and independent of the node, staking and voting. In **Mining** you can configure the reward address (validated as a Z0 mainnet address), an HTTPS pool site (default `https://pool.z0.network`), a rig name, CPU workers (1–64, capped by the performance profile) and pause-above-battery-temperature (30–45 °C, hard ceiling 45 °C) plus charging-only. The app pauses the miner when Android thermal status is at or above 3, when the battery is at or above the temperature limit, or (with charging-only) while the tablet is not charging. Hashrate, accepted/rejected shares and pool status come from the miner log. **Solo mining is not supported on Android** (it needs the Linux-only `z0-pool`). v3.1.0 makes Stop miner final (a stopped miner never restarts by itself) and shows saved-versus-active configuration and guard pauses honestly.

### Background services and watchdog

The app runs an Android foreground service that starts and supervises the node `z0d`, the finality voter, the wallet/staking daemon, the dashboard and — only when you enable it — the miner. A watchdog restarts missing processes; an `AlarmManager` watchdog (every 15 minutes) re-arms the service, and the service restarts after reboot. **System → Services** shows the service controls (Start / Restart / Stop node & voter, Start / Restart / Stop miner, Lock spending (keep staking), Stop staking daemon) and the process list with PIDs and uptime. **Settings → Access & security** also offers **Stop all services** (nothing is deleted; open the app again to restart the node service). For 24/7 operation allow notifications and exempt the app from battery optimisation — see [Background settings by manufacturer](docs/MANUFACTURER_GUIDES.md). v3.1.0 improves recovery: a keeper heartbeat file reports the supervision loop honestly, automatic `z0d` respawns are capped (5 per 10 minutes), a stalled node is restarted only when peers allow it, and the `miner-parent-watch` patch makes `z0-miner` stop itself if the app process dies.

### In-app updates

In **Settings → Updates** (also **Node & Storage → Updates**) the **Gabara App Updates** card checks the project's GitHub Releases repository (`gabara88/gabara-z0-android`, configurable) automatically while the node service runs, or when you tap **Check for Updates**. It shows the available version, its release notes, the download size and the update package. Before anything is installed the app verifies the APK's SHA-256 checksum, package name, a strictly newer versionCode and the signing identity, then asks you to confirm (and Android asks again). Your wallet, voter key and vote journal, chain data, settings and Storage Saver settings stay in place across an update. Downgrades and differently signed builds are refused, and installation is blocked while a wallet operation is in progress. Official z0 upstream releases (node, wallet, miner) are listed on the same screen separately and are never installed as app updates.

v3.1.0 tightens update selection and reporting: the updater selects the highest version among published (non-draft) releases, stable installations are offered stable releases only, a release whose tag carries a pre-release suffix (for example `v4.0.0-rc1`) is treated as a pre-release, tags `vX.Y.Z`, `X.Y.Z` and `android-vX.Y.Z` are understood (date-like tags are not versions), unreadable tags are listed as ignored, and a version that cannot be compared shows **Cannot compare versions** instead of claiming the app is up to date. It also adds an install-outcome notice, download retry after a failure and a warning when a running staking daemon will stop during an install.

### Security and privacy protections

- **Protect each credential.** Your dashboard token is separate from your wallet passphrase. Keep both private, along with pairing codes, recovery words and backup keys. Manage the dashboard token in **Settings → Access & security**; the dashboard listens on loopback only (`127.0.0.1:8080`), sessions are server-side 256-bit (only their SHA-256 hash is stored), and CSRF and Origin checks protect state changes.
- **Device-lock protection.** **Settings → Access & security** can cover the dashboard when the device locks or the app is left, pausing rendering and polling while services keep running; unlock with your device lock.
- **Fresh re-authentication.** Moving value or exporting keys, showing the voter pairing code, changing voter pairing, starting the staking daemon and CLI `consolidate` require the passphrase to be re-confirmed within 120 s; wrong in-memory confirmations are throttled (5 free tries, then progressive delays and a 300 s lockout persisted across restarts). Dry-run previews never perform the action.
- **Restricted signing.** The staking daemon never holds spending keys: only the staking keystore key stays in memory (attest, not spend), and the dashboard locks spending and wipes the passphrase when it starts.
- **Encrypted backups.** App backups are encrypted with AES-256-GCM; the archive does not carry dashboard/RPC tokens or device identity files. Sensitive outputs (backup, recovery phrase, view key, pairing code) use **Copy securely** and lose generic Copy/Download buttons.
- **Voting journal integrity.** The vote journal is bound to this installation, a second voter on the same journal is refused, and journals must never be deleted, reset or rolled back to get past a refusal.
- **Network and log hygiene.** Cleartext HTTP is allowed only to `127.0.0.1`/`localhost` (loopback-only network security config). Logs redact tokens.
- **Before sharing screenshots or logs**, hide balances, addresses, QR codes, tokens and device identifiers. Report security issues privately — follow the [security policy](SECURITY.md).

v3.1.0 tightens these controls further: wallet auto-lock tied to user actions, Keystore auth-bound saved-passphrase vault v2 (v1 saves still open and upgrade on the next device-lock unseal or save), re-lock after system prompts, nested export/restore gates, voting-journal `.old` carry-over, kernel `flock(2)` file-lock fallback, pairing-code log privacy (the code is no longer written to `z0d.log`), Recents/`FLAG_SECURE` protection for locked and one-time secret screens, and the storage-key ownership check that stops Storage Saver rewriting a hand-edited `data/z0d.json`. See [docs/SECURITY.md](docs/SECURITY.md) and [docs/RELEASE_NOTES-v3.1.0.md](docs/RELEASE_NOTES-v3.1.0.md).

### Backup and recovery

- **Back up before updating.** Export an app backup in **Settings → Backup & recovery** and make sure your 24 recovery words are offline. Follow the [recovery guide](docs/RECOVERY.md) for wallet backups, the voter key and signing history. Never delete, reset or roll back a signing journal to get past a refusal.
- **Verify your backup** before clearing data or [uninstalling](https://developer.android.com/training/data-storage/app-specific) — both remove local app files.
- Backups export an encrypted file plus a 32-byte recovery key; both are shown once and deleted from the dashboard. Store them offline and separately.
- **Restore** from the Wallet (recovery phrase, or backup file plus recovery key) or restore a full app backup on a new device or after a reinstall (**Settings → Backup & recovery**). v3.1.0 validates the archive before anything is stopped, quarantines restored journals/keys under `run/previous-device/`, and keeps the installation signing-locked until you confirm activation with the device credential. A test-signed APK cannot update a production-signed installation — use the encrypted backup to move between signing identities.
- For an interrupted prune or an unusable chain store, see [Database recovery](docs/DATABASE_RECOVERY.md) and the [recovery guide](docs/RECOVERY.md) before deleting anything.

## Can I lock my wallet and keep staking?

**Yes, for existing bonds.** In **Staking & Voting**, choose **Start automatic attestations** and confirm when prompted. The staking service uses a restricted key. Once it is running, you can lock spending and leave the service to attest for eligible bonds.

![The wallet eye closes when spending locks and opens when spending unlocks](docs/images/gabara/wallet-eye.gif)

*An open eye means spending is unlocked. Staking can continue with the eye closed.*

The eye shows the **spending lock**. Check **Staking & Voting** separately for the staking service and voter status, especially after installing an update or restarting the app. Keep the node synced and [allow background operation](docs/MANUFACTURER_GUIDES.md).

**Automatic attestations do not create new bonds.** To stake more Z0, preview the amount and fee, then confirm the transaction yourself.

<details>
<summary><strong>Automatic attestations have their own status</strong></summary>

Here, spending is unlocked and the staking daemon is stopped. The card shows the daemon status, mode (restricted signing while running) and whether the wallet is unlocked for spending.

![Staking Daemon card: stopped, wallet unlocked for spending, Start automatic attestations](docs/images/gabara/attestations.webp)

</details>

## Gabara Storage Saver

Open **Node & Storage → Storage** and look at **Physical blockchain size**. This is the space used on disk. The block file can still appear much larger because the filesystem can free space within the file.

| Profile | Recent blocks kept with full proofs | Statements cache |
| --- | ---: | ---: |
| **One day** · default for fresh installs after sync | 2,880 | 256 MiB |
| **Seven days** · Storage Saver on | 20,160 | 256 MiB |
| **Stock** · Storage Saver off | At least 40,320 | Unbounded |

**One day** uses the least space. **Seven days** keeps a longer history of full proofs. **Stock** prunes eligible proofs only below the checkpoint. Existing installations can retain earlier settings. Check the active profile after updating.

**Fresh installations arm the one-day profile automatically.** In v3.0.0 a new installation starts with **Storage Saver** in **Waiting for initial sync**. Once the node is genuinely caught up — running, answering, with peers and new blocks arriving — and stays that way, the app saves the **one-day profile** (`prune_depth 2880`, the upstream z0 3.0.0 default depth, with the 256 MiB statements cache) and performs **one controlled graceful restart** when no wallet operation or voting duty is active. The status becomes **Active** once the node runs with those settings. Network finality (a separate network-wide state shown next to the status) is not required. The one-day profile keeps only about one day of full proofs, so a reorganisation deeper than 2,880 blocks is not followed.

**Your ON/OFF choice is permanent.** Turn Storage Saver on or off in **Settings → Storage**, **Node & Storage → Storage** or **Node & Storage → Pruning**. The five statuses are **Active**, **Waiting for initial sync**, **Activation pending** (saved and waiting for the node restart), **Disabled** and **Error**. ON selects the seven-day Storage Saver profile (20,160 blocks + 256 MiB cache). OFF selects the **stock retention profile** (40,320 blocks, proofs pruned only below the assume-valid checkpoint, unbounded statements cache — the z0 2.2.0 stock rule), not the more aggressive one-day default: on z0 3.0.0 a node without prune settings keeps only one day. A **Storage retention profiles** card offers the three explicit choices — **Seven days** (20,160), **One day** (2,880, upstream default) and **Stock** (40,320, checkpoint only) — each confirmed before it is saved. Turning Storage Saver off is permanent — automatic mode never turns it back on. Existing installations keep their storage settings through the v3.0.0 migration (Storage Saver ON stays 20,160; archive and custom depths are kept; an opt-out keeps the 2.2.0 stock retention), and custom `z0d.json` settings are never overwritten. In v3.1.0 Storage Saver also records a fingerprint of the storage keys it wrote and never rewrites a `data/z0d.json` edited outside it.

When active, **Storage Saver** keeps the latest **20,160 blocks** in full (the one-day profile keeps 2,880). It can replace eligible older blocks with summaries and free space on supported devices. It limits the statements cache (a rebuildable lookup index of block statements) to **256 MiB** and rebuilds older entries as needed.

> [!IMPORTANT]
> **Pruning is irreversible.** The node replaces eligible older proofs with summaries. It cannot follow a chain reorganisation deeper than the full proofs it retains. Switching to a longer profile cannot recover proofs already removed. Turning Storage Saver off won’t bring them back; you’ll need a backup or another node that still has those proofs.

### How much space does it save?

- **Measured on one tablet** — The first pruning pass and cache reduction freed **2.70 GiB** in a one-time test. Over the next hour the block file grew by **311 MiB** in file length but used only **158 MiB** of additional disk space. One hour can’t establish a daily savings rate.
- **Projected daily growth** — After the seven-day window fills, the model estimates about **209 MiB per day** (219 MB), down from roughly **6–6.5 GB per day** without pruning. That’s a projected **96–97% reduction in daily growth**. It is a projection, not a multi-day measurement. Total storage still grows, and long-term savings vary by device and chain activity.

[Read the measurements, assumptions and trade-offs](docs/PRUNING.md#measured-results-and-projections) · [View the Storage Saver screen](docs/images/gabara/storage-saver.png)

<details>
<summary><strong>Tablet results and Windows comparison</strong></summary>

On the test tablet (measured when Storage Saver first activated), pruning and the one-time cache reduction freed **2.70 GiB** of disk space. Over the next hour the block file grew by **311 MiB** in file length but used only **158 MiB** of additional disk space. One hour can’t establish a daily savings rate. Longer-term figures are labelled: the **Optimised growth** projection and, until enough measured samples exist, the lifespan estimate are projections or estimates — not multi-day measurements; **Measured daily growth** comes from measured physical (allocated) samples (3 stable samples over at least 20 min). [docs/PRUNING.md](docs/PRUNING.md) lists the measured results separately from the model projections; the statements-cache cap moves the projected daily saving to about 98.4 % once it binds, and the conservative **96–97 %** headline is kept.

The official Z0 v3.0.0 release reclaims digest-record space on Linux, macOS and Windows; Gabara's Android build uses `fallocate` hole punching on whole file-system blocks (ext4/F2FS), skipped automatically on a file system where punching releases nothing. No Windows benchmark was run.

</details>

## Known limitations

- **Device coverage.** Compatibility beyond the reference device (a Samsung Galaxy Tab A11+, ARM64, Android 16) is untested; 32-bit ARM devices and x86 emulators are not supported. Help fill in [docs/COMPATIBILITY_MATRIX.md](docs/COMPATIBILITY_MATRIX.md) with your results.
- **Storage.** Proof pruning is irreversible; old proofs cannot be restored by disabling Storage Saver. The chain database must stay in app-private internal storage — moving it to microSD or USB is not implemented. Storage estimates are model projections when not measured and are labelled as such.
- **Mining.** The optional miner is off by default, pool-only, and pauses on thermal or battery limits; solo mining is not supported on Android.
- **Device acceptance.** App 3.1.0 (versionCode 34) was production-signed with the same release key as v2.2.0 and v3.0.0–v3.0.3 (certificate SHA-256 `12b961d3097c5ab4d56207d88b7d741c2223ceb2e4de2056c119974dae3c0f02`) and published 2027-01-01. Android device acceptance of the v3.1.0 runtime paths (device-lock/Keystore prompts, Recents/`FLAG_SECURE`, SAF backup/restore, in-app update install, mining controls, sync/watchdog behaviour) was not performed as part of the automated validation — install the published build through the tablet's **Settings → Updates**; compatibility beyond the reference device (a Samsung Galaxy Tab A11+, ARM64, Android 16) is untested.
- **Host-only verification.** Automated validation runs on the host (Rust, Java, native patch stack, UI self-test, API smoke, update simulation, privacy scans) against fixtures; the unix-only suites were verified on Linux (WSL2 Ubuntu 26.04, Docker `rust:1.96`, 2027-01-01): native stack 272 tests and dashboard 135 tests including the 4 unix-only tests. `ci.yml` ran on GitHub for the v3.0.3 host-tests job (run 52732698100); the v3.1.0 steps added there (update tooling tests, API smoke, update simulation, v2.2.0 compatibility, UI self-test) have not run on a GitHub runner yet, and `android-build.yml` (ARM64 binaries + APK + privacy scan) is authored and has not run on a CI runner yet.
- **Not offered.** No external storage relocation, no solo mining, no desktop app; Storage Saver estimates are projections until enough measured samples exist.

See [docs/ROADMAP.md](docs/ROADMAP.md) and [docs/MIGRATION_V3.md#known-limitations-and-coverage](docs/MIGRATION_V3.md#known-limitations-and-coverage).

## Documentation

| I want to… | Start here |
| --- | --- |
| Set up a phone or tablet | [Installation](docs/INSTALLATION.md) · [Compatibility](docs/COMPATIBILITY_MATRIX.md) · [Background settings by manufacturer](docs/MANUFACTURER_GUIDES.md) |
| Learn the controls | [User guide](docs/USER_GUIDE.md) · [Feature list](docs/FEATURE_INVENTORY.md) |
| Diagnose a problem | [Troubleshooting](docs/TROUBLESHOOTING.md) · [Wallet and voter recovery](docs/RECOVERY.md) · [Database recovery](docs/DATABASE_RECOVERY.md) |
| Understand the design | [Architecture](docs/ARCHITECTURE.md) · [Security model](docs/SECURITY.md) · [Storage rules](docs/PRUNING.md) |
| Follow development | [Roadmap](docs/ROADMAP.md) · [Changelog](CHANGELOG.md) · [All releases](https://github.com/gabara88/gabara-z0-android/releases) |

<details>
<summary><strong>Full document index</strong></summary>

| Document | Content |
|---|---|
| [docs/INSTALLATION.md](docs/INSTALLATION.md) | requirements, install, first run, 24/7 operation, backups, updates (incl. upgrade from v3.0.3 to v3.1.0) |
| [docs/BUILD_GUIDE.md](docs/BUILD_GUIDE.md) | toolchain, build steps, patches, signing (incl. release builds), reproducible build, tests, privacy scan |
| [docs/USER_GUIDE.md](docs/USER_GUIDE.md) | dashboard sections, native startup screen, wallet/staking/voting/rewards/mining, Storage Saver, configuration files |
| [docs/PRUNING.md](docs/PRUNING.md) | Gabara Storage Saver — retention profiles, eligibility, hole-punch backend, statements cache, automatic activation, measured results and projections, the one-way caveat |
| [docs/MIGRATION_V3.md](docs/MIGRATION_V3.md) | v3.0.0 upgrade: upstream pins, safe asset/config migration, first replay, legacy storage settings, tablet steps, known limitations and coverage |
| [docs/RELEASE_NOTES-v3.1.0.md](docs/RELEASE_NOTES-v3.1.0.md) | v3.1.0 release notes (remediation; also the GitHub release text) |
| [docs/RELEASE_NOTES-v3.0.3.md](docs/RELEASE_NOTES-v3.0.3.md) | v3.0.3 release notes (Z0 core v3.0.1: faster sync; also the GitHub release text) |
| [docs/RELEASE_NOTES-v3.0.2.md](docs/RELEASE_NOTES-v3.0.2.md) | v3.0.2 release notes (in-app update fix on Android 12+; also the GitHub release text) |
| [docs/RELEASE_NOTES-v3.0.1.md](docs/RELEASE_NOTES-v3.0.1.md) | v3.0.1 release notes (restore fix, navigation cleanup; also the GitHub release text) |
| [docs/RELEASE_NOTES-v3.0.0.md](docs/RELEASE_NOTES-v3.0.0.md) | v3.0.0 release notes (also the GitHub release text) |
| [docs/SECURITY.md](docs/SECURITY.md) | threat model, key handling, dashboard/API security, permissions, secrets layout, privacy and release hygiene |
| [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) | components, supervision, data layout, wallet bridge, Storage Saver backend, telemetry |
| [docs/API.md](docs/API.md) | dashboard HTTP routes and native bridge reference |
| [docs/RECOVERY.md](docs/RECOVERY.md) | backup/restore, wallet recovery, voter key/journal safety |
| [docs/DATABASE_RECOVERY.md](docs/DATABASE_RECOVERY.md) | safe copies, replay/recovery, prune journal |
| [docs/TROUBLESHOOTING.md](docs/TROUBLESHOOTING.md) | common problems and fixes |
| [docs/COMPATIBILITY_MATRIX.md](docs/COMPATIBILITY_MATRIX.md) | honest device compatibility status |
| [docs/MANUFACTURER_GUIDES.md](docs/MANUFACTURER_GUIDES.md) | per-manufacturer background-reliability settings |
| [docs/FEATURE_INVENTORY.md](docs/FEATURE_INVENTORY.md) | feature map of the dashboard |
| [docs/ROADMAP.md](docs/ROADMAP.md) | current release, next steps, known limitations |
| [docs/PHASE17_PROTOCOL_INVESTIGATION.md](docs/PHASE17_PROTOCOL_INVESTIGATION.md) | official wallet/staking/voting/rewards/mining protocol notes |
| [CHANGELOG.md](CHANGELOG.md) | version history |
| [SECURITY.md](SECURITY.md) | how to report vulnerabilities |
| [CONTRIBUTING.md](CONTRIBUTING.md) | ground rules and where changes go |
| [tests/ui/README.md](tests/ui/README.md) | UI/API test harness |

</details>

## Build and contribute

The Android app lives in [app/](app/). The Rust dashboard and updater live in [dashboard/](dashboard/). The build applies [Android patches](patches/) to [upstream sources](native/).

Follow the [build guide](docs/BUILD_GUIDE.md) to set up the toolchain, then run these commands from the repository root (Linux/WSL, or Git Bash on Windows):

```bash
export ANDROID_NDK_HOME=/path/to/android-ndk-r28c
export RUSTUP_TOOLCHAIN=1.96.0
export Z0_JDK_BIN=/path/to/jdk-17/bin Z0_BUILD_TOOLS_DIR=/path/to/build-tools/37.0.0 Z0_ANDROID_JAR=/path/to/platforms/android-36/android.jar
bash scripts/build_android.sh     # nine ARM64 binaries -> dist/android-arm64/
bash scripts/build_apk.sh         # -> dist/apk/z0node.apk (+ .sha256)
```

For a non-debuggable, release-signed build for distribution (`Z0_RELEASE=1` with your own keystore) and signing details, see [docs/BUILD_GUIDE.md](docs/BUILD_GUIDE.md#signing).

Use the [UI and API test harness](tests/ui/README.md) with fictional wallets. Run the [privacy scan](docs/BUILD_GUIDE.md#privacy-scan-before-sharing-any-build) before sharing builds or logs. See [Contributing](CONTRIBUTING.md) for the project guidelines.

<details>
<summary><strong>Repository layout</strong></summary>

```text
app/                 Android app: manifest, res/ (adaptive launcher icon, AppTheme), Java sources
                     (NodeService, MainActivity, DashboardActivity, StoragePolicy, BackupZip, ...),
                     libs/ (ZXing core 3.5.3 + licenses, checksums), assets/network/ (official
                     mainnet network bundle: genesis.json, payment-suites, stake-suites, epoch-roots)
dashboard/           z0-dashboard (Rust std + qrcodegen): main.rs (HTTP API, status, Storage Saver
                     backend), wallet.rs, insights.rs, sha256.rs, ui.html, ui.css, ui.js,
                     ui_icons.svg, gabara-wallet-eye.js, ui_logo.jpg
dashboard/updater/   z0-updater: upstream release checker + --app app-update check
native/              pristine upstream snapshots: z0 v3.0.1 (commit db20455), z0-Miner v1.0.0,
                     z0-Wallet v3.0.1 (desktop reference), z0-Voter (docs-only)
                     (z0 is MIT; z0-Miner is Apache-2.0 — see NOTICE)
patches/             Android patches: lock fallbacks, v3 storage (hole punch, probe gate, legacy
                     config keys) + storage tests, statements cache; upstream wallet patches
                     (owner binder, dry-run safety, refresh flush-save, claim-binding pairing);
                     journal safety (Z0_MACHINE_ID vote-journal host binding, ever_issued voter
                     marker, atomic staking journal with restore barrier); log privacy (ten
                     patches on native/z0 listed in CI / host-test order; scripts/build_android.sh
                     applies the three upstream-wallet-* patches first, then the rest); plus
                     miner-parent-watch (F090: z0-miner stops itself when the app process dies;
                     applied to native/z0-Miner; companion patches/miner-parent-watch.md)
scripts/             android_env.sh, build_android.sh, build_apk.sh, ZipFix.java, update_android.sh,
                     secret_scan.sh (+ scan_image_meta.pl, utf16_extract.pl, find_archives.pl),
                     storage_measure.sh, move_data_to_sdcard.sh (experimental draft, not supported)
config/              example configuration (z0d pruning/archive, voter.addr, storage simulation,
                     installed-releases.json)
tests/host/          pure-Java helper tests (367) + StoragePolicy (63) + AssetSync/ReplayLog (126)
                     + SyncPolicy (102) + NodeRpcJson (97) + C2Helpers (204: KeeperHeartbeat, WatchdogPolicy, MinerGuard) + WP3Helpers (30: MinerActive) + WP4Helpers (41: AppUpdate busy/outcome/verified helpers) + WP4InstallGuard (45: AppUpdateManager.install() against Android stubs and a loopback mock);
                     Android hardening source contract (1472); update-health (20); update_android.sh
                     host tests (217: replay, stopped node, wallet-busy guard, offline check); published v2.2.0
                     updater compatibility (44); run_native_tests.sh (the 10-patch native stack on a
                     clean copy: z0-wallet lib + os_lock/stake_journal/stake_signer/stake_history/
                     vote_duty tests + z0-node z0d bin tests; --node-tests adds the z0-node
                     statements, pruning_staking and epoch_roots produce_final targets);
                     check_docs_links.sh (README/docs relative link, image and anchor check)
tests/ui/            UI harness: fixture server + fictitious fixtures, 547-step self-test,
                     API smoke test, local screenshot/layout capture scripts (capture_v310.ps1,
                     capture_rc11.ps1, capture_screens.ps1; captures are git-ignored; only the
                     small curated set on this page is published; see tests/ui/README.md)
tests/punchtest/     standalone hole-punch filesystem test tool (Rust + libc)
tests/locktest/      Rust file-lock probe (historical)
docs/                installation, build, user, architecture, API, pruning, security, recovery,
                     database recovery, troubleshooting, roadmap, compatibility, manufacturer
                     guides, feature inventory, protocol investigation, release notes
assets/              project icon
.github/             CI workflows and issue templates: ci.yml (host tests, API smoke, update simulation,
                     v2.2.0 compat, UI self-test job) ran on GitHub only for the v3.0.3 host-tests job
                     (run 52732698100) — the v3.1.0 additions have not run on a GitHub runner yet;
                     android-build.yml (ARM64 binaries + APK + privacy scan) is authored and has not run on a CI runner yet
```

</details>

## Testing and privacy scan

```bash
(cd dashboard && cargo test --release --locked)          # 131 tests on Windows (135 on Linux incl. the 4 unix-only tests; Linux run verified 2027-01-01)
(cd dashboard/updater && cargo test --release --locked)  # 13 tests
Z0_JDK_BIN=/path/to/jdk-17/bin bash tests/host/run_java_tests.sh   # 367 + 63 + 126 + 102 + 97 + 204 + 30 + 41 + 45 checks (= 1075)
bash tests/host/test_android_hardening.sh                          # 1472 Android source-contract checks
bash tests/host/test_update_health.sh                              # 20 checks
bash tests/host/test_update_android.sh                             # 217 checks (update_android.sh host tests)
bash tests/host/test_v220_updater_compat.sh                        # 44 checks (frozen v2.2.0 snapshots)
bash tests/host/run_native_tests.sh [--node-tests]                  # 10-patch native stack: z0-wallet + z0d bin tests on a clean patched copy (--node-tests adds the z0-node statements/pruning/epoch-root suites; the ~66k-block bond-exit test is #[ignore]d)
bash tests/host/check_docs_links.sh                                 # README/docs relative links, images and anchors
bash scripts/secret_scan.sh --all-files --terms /path/to/private-terms.txt
```

The UI self-test (547 steps, checked-in [selftest-report.json](tests/ui/selftest-report.json): 547 passed, 0 failed), API smoke test (392 checks) and isolated update simulation (`tests/ui/update_sim_test.sh`, 97 checks with the real updater and simulated newer releases) run against fixtures with fictitious wallets and a fictional demo device; see [tests/ui/README.md](tests/ui/README.md). The miner parent-watch patch on `native/z0-Miner` carries its own `parent_watch` unit tests and integration tests on Windows (including a forced-kill supervisor runtime test) in the patched crate — see [CHANGELOG.md](CHANGELOG.md). The screenshot/layout capture scripts are local-only: they write into a git-ignored `screenshots/` folder. Only the small curated set of app screens shown on this page is published in the repository; the full capture set is not.

Privacy scan status at the v3.1.0 release: the default clean-tree scan reports **93 checks / 0 hits**; the terms-list scan with the freshly built ARM64 binaries and the release APK reports **108 checks / 0 hits**. The published images under [docs/images/gabara/](docs/images/gabara/) are fixture captures with synthetic demo data; their PNG/WebP files carry no descriptive metadata (the supplied banner's Inkscape tEXt chunk is stripped).

## License and credits

**Made by Gabara** for the [Z0 community](https://z0.network/). This project is available under the [MIT License](LICENSE). The upstream Z0 projects and bundled libraries retain their own licenses. See [NOTICE](NOTICE) for credits and third-party terms.

This project packages and patches third-party open-source software — official z0, z0-Wallet, z0-Voter, z0-Miner, ZXing core, the qrcodegen crate and the updater's Rust crates (ureq, serde_json and their transitive dependencies pinned in `dashboard/updater/Cargo.lock`) — whose licenses and notices are preserved in their source directories or crate metadata and summarised in [NOTICE](NOTICE). "Z0" and the names of the upstream projects belong to their respective authors. This project is an independent community packaging effort and is not an official Z0 release.

<details>
<summary><strong>Support my work</strong></summary>

If you enjoy using the app and would like to support my work, here is my Z0 address. Thank you for your support! :)

All features are available to everyone. Donations are optional. Verify the Z0 mainnet address in **Settings → About → Support my work** before sending.

**Z0 mainnet · Short address**  
You can also check this address in **Settings → About → Support my work**.

```text
z01zrpa7cchh9pwrjaj8nwt0hvjuyfk68fty9jxwgms80fp8qmxxgcf5ld2cfc
```

</details>
