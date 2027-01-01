# Security model

> **v3.2.0 note (production-signed v3.2.0 release, 2027-01-02):** the embedded core moves to official Z0 v3.0.2 (commit `634501b`, compiled checkpoint 56,400; no consensus change, v3.0.1 restart data reused without a replay). Guided recovery for a vote journal made on another device adds no network listener and no new privilege: the probe (`vote-journal-status`) is read-only and emits no host hash, installation id, chain id or path; the three new dashboard routes (`POST /api/wallet/vote-journal/{status,prepare,recover}`) sit behind the same loopback session cookie and CSRF token as every other wallet route; recovery needs the device credential, a fresh wallet passphrase for the wallet journal, the owner's confirmation that the previous signer is stopped with automatic restarts retired, a current verified backup (`run/backup.last.json` SHA-256 manifest written by the app export; no secrets, only relative paths and digests), stopped writers (the helper additionally holds the journal's own `flock`), and a digest match with the exact bytes the owner reviewed. The helper never edits a host binding, copies a machine id, bypasses registration, drops a record, lowers a floor, overwrites `.old`, rewrites a wallet file (a format-1 file is refused) or holds spending keys; it signs nothing. `run/vote-journal-recovery/` holds only counts, digests, phase names and timestamps. The five themes are local procedural artwork with no fetch/XHR/WebSocket/Image/eval/storage access; the Eclipse eye stays decorative and opens only for a confirmed unlocked spending session. The Storage Saver forecast adds no retention or validation change.
>
> **v3.2.0 additional scope (release-checks work; see the dedicated section below):** no new Android permission, listener or signing authority is added. Automatic Staking is **approval mode only** — unattended bond-only signing while spending is locked is not supported; `background_permission` and `locked_capability` are always `false`, restricted mode stays disabled, and every bond needs per-bond fresh owner authentication and confirmation. The 19 new routes (`/api/autostake/*`, `/api/watch/*`, `/api/alerts/*`, `/api/storage/forecast`) sit behind the loopback session cookie, CSRF + Origin checks and the same request-body caps; autostake enable/fee/prepare/commit/dismiss, watch enroll/enable/fallback and alerts enable (`notifications:true`) need the fresh-auth window, while revoke/disable/cancel and alert category toggles are always allowed without fresh authentication. The dashboard never receives the live-balance view key through the HTTP API. **Emulator-validated in Phase 4:** the Android live-balance scanner (`WatchMonitor.java` + pure `WatchScanner.java`, bridge `watchEnrol`/`watchRevoke`, `POST /api/watch/enroll`, isolated watch-only `z0-wallet-rpc` on 127.0.0.1:9941, atomic snapshot/checkpoint writes, opt-out/identity wipes) and wallet-notification delivery to Android (`WalletAlertsPolicy.java` pure delivery policy, `WalletAlerts.java` channel `z0-wallet-alerts` with `VISIBILITY_SECRET` and a generic `setPublicVersion`, the `NodeService` `z0-alerts` poller with SharedPreferences `z0_alerts` cursor + delivered ids and CSRF-protected `POST /api/alerts/ack`, the `#alertsBlocked` banner actions and the notification-tap route to Settings → Alerts) were exercised on a local isolated x86_64 Android 16 (API 36) emulator running the actual ARM64 APK against a synthetic devnet: Keystore-sealed view material across restarts, Live snapshots with spending locked, screen-off and forced-Doze refresh, reboot/monitor recovery, notification delivery/ack with `vis=SECRET` and generic public versions, category toggles and restart dedupe. The physical tablet was not accessed; scanner first-scan latency, large-wallet history and pruned-node behaviour were not exercised on the emulator (host/synthetic tests cover them). The remaining reward notification kinds (`staking_reward`, `mining_mature`, `staking_mature`) were triggered and verified in the 2027-01-02 remediation devnet run (see below). Until the first snapshot exists the dashboard reports Unavailable/red.

> **v3.1.0 note (versionCode 34, published 2027-01-01, production-signed with the same production key as v3.0.3):** the embedded core is still official Z0 v3.0.1 (commit `db20455`; `0647314` in app 3.0.0–3.0.2) — no consensus change — built from the pinned `native/z0` snapshot with the ten reviewed client-side patches (plus the `miner-parent-watch` patch on `native/z0-Miner`) in `patches/` (the v3.1.0 safety/functional remediation modifies Android app code, the dashboard, the updater, tooling, docs and native client-side patches only). The network bundle is the official `network/` (identical in the v3.0.0 and v3.0.1 release archives; manifest `app/assets/network-manifest.txt`). The app's asset migration stages and SHA-256-verifies every bundled file before an atomic rename, and each release is checked with `scripts/secret_scan.sh`; the updater still verifies SHA-256, package name, versionCode and signing identity and refuses to install during a wallet operation. See [RELEASE_NOTES-v3.1.0.md](RELEASE_NOTES-v3.1.0.md).
>
> **v3.0.3 note:** the embedded core is official Z0 v3.0.1 (commit `db20455`; `0647314` in app 3.0.0–3.0.2), rebuilt from the pinned `native/z0` snapshot with the reviewed patches in `patches/`; the network bundle is the official `network/` (identical in the v3.0.0 and v3.0.1 release archives; manifest `app/assets/network-manifest.txt`). The app's asset migration stages and SHA-256-verifies every bundled file before an atomic rename, and the release was checked with `scripts/secret_scan.sh`; the updater still verifies SHA-256, package name, versionCode and signing identity and refuses to install during a wallet operation.

Gabara Z0 Node runs an official Z0 full node, voter, wallet, staking daemon and optional miner on
an Android device under a foreground service, with a loopback-only control panel. This document
describes the threat model, the key handling and the protections in the source.

## Assets and threats

| Asset | Protection |
|---|---|
| Spending keys / wallet file | Official `z0-wallet` encryption (Argon2id + AES-256-GCM); passphrase never stored in plaintext, never logged, never returned by status; memory-only while the spending session is unlocked; zeroized on lock; fresh re-authentication (120 s) before signing, export or daemon start |
| Staking hot key (restricted signer) | The official `staking-daemon` uses a restricted keystore key that can attest but not spend; starting it requires explicit consent and a fresh passphrase; the bridge then stops `z0-wallet-rpc` and wipes the passphrase |
| Voter key and vote journal | App-private `data/voter/` (0600), file-locked against a second voter process; the journal is never rolled back by the app; vote-duty signing uses the voter key directly and never exposes it to the dashboard API. The journal header binds it to this installation's random host id (`run/machine-id`, passed as `Z0_MACHINE_ID`; only the SHA3 hash is written): a journal that carries a host is refused on another device; a journal written before this build has no host and is bound by whichever device opens it first — let the source device open the journal once before copying/exporting, and never copy `data/voter` to a second signer. When a new journal is created it imports the records and floor of a sibling `<journal>.old` (`data/voter/votes.old`, and the wallet vote journal `data/wallet/z0-wallet.votes.old`), so a journal moved aside with `mv votes votes.old` keeps protecting against double and surrounding votes across installations and registration periods for the records that carry the bond tag (written by current versions); legacy records without a bond tag cannot be matched across installations' different session keys — across devices they contribute only their floor. A damaged, oversized or other-chain `.old` makes the voter refuse to start (fail closed) and is never modified, renamed or deleted. `voter.json` carries a never-aged `ever_issued` marker once a key was issued; a legacy `voter.json` without the field is treated as used when its `issued`/`counted` lists are non-empty, and as unknown (accepted only with a floor-less single header line) when they are empty, so an aged-out identity never looks unused |
| Dashboard/RPC/wallet-RPC tokens | Random tokens in app-private files (0600): 256-bit dashboard token, 192-bit node RPC token (upstream z0d), 128-bit wallet-RPC token; session cookies are hashed in memory/disk; tokens are never written to the dashboard's own logs and are redacted from any log text the UI or APIs return |
| Paired wallet / voter pairing secret | App-private files; the pairing code is shown on demand only in an unlocked wallet with a fresh passphrase confirmation, under screen protection (FLAG_SECURE), and is redacted from log text |
| Chain database | App-private storage; pruning is irreversible and only acts on old whole blocks as configured |

**In scope:** a malicious web page or local network attacker reaching the dashboard (mitigated by
loopback binding, token login, CSRF + Origin checks, session expiry, throttling), a lost or
stolen device (mitigated by the system screen lock, optional Keystore-sealed passphrase and the
dashboard device-lock screen), a malicious app on the same device (mitigated by Android app
sandboxing and private storage), and accidental leakage in published builds (mitigated by the
privacy scan and build hygiene).

**Out of scope / accepted risks:** a rooted or compromised device or a malicious keyboard/OS can
read app memory while the wallet is unlocked; a user who shares the 24-word recovery phrase or
passphrase loses the funds; the node software itself (upstream z0) and the proving circuits are
trusted as published; this is experimental release software — see the README disclaimer; review
the source and test with an empty wallet before relying on it for significant funds.

## Wallet modes

- **Voting-only (default):** no wallet file on the device; node and finality voter run with the
  device's own voter key. Wallet APIs are refused.
- **Full local wallet:** official `z0-wallet` file in `data/wallet/`; create/import through the
  wizard or Settings. Lock/unlock with the passphrase; optional "remember passphrase" seals it
  with an Android Keystore AES-256-GCM key (ciphertext only at rest). New seals use the
  auth-bound v2 key: a time-bound key that Android itself allows to be used only for 30 seconds
  after a device-credential confirmation (Keyguard; API 30+ `setUserAuthenticationParameters(30,
  AUTH_DEVICE_CREDENTIAL | AUTH_BIOMETRIC_STRONG)`, API 28–29
  `setUserAuthenticationValidityDurationSeconds(30)`), so saving asks for the device lock once
  (REQ_SEAL) and unsealing asks for it right before the attempt (unseal() is also armed only
  after the verified Keyguard result, single-use). Legacy non-auth-bound v1 seals still open
  and are upgraded to v2 on the next device-lock unseal (or the next save); until then the UI
  labels the saved passphrase as the old format and a screen-lock change does not invalidate
  it. Keystore user-auth binding is therefore in place for new seals, with these residual
  limits: within the 30-second validity window any code in the app UID can use the key without
  a new prompt; hardware binding of the key depends on the device (TEE / StrongBox); a
  screen-lock change invalidates the v2 key and the vault only — tap Unlock with device lock
  once (it reports the change and removes the unusable save) or Forget saved passphrase, then
  enter the passphrase again and save it (the wallet file is unaffected, so there is no
  permanent lockout); a transient Keystore error while unsealing keeps the saved passphrase so
  it can be retried or forgotten; device acceptance (Keyguard and Keystore v2 behaviour on the
  tablet) is a WP5 item.
- **External / watch-only:** import a view key from an externally signed wallet; balances and
  history are shown, every signing operation stays on the external wallet.
- **Restricted signing for automatic attestations:** the staking daemon runs with only the
  staking key K_s. While it runs the spending session is locked (`staking_locked: true`) and
  the wallet RPC is stopped; the daemon keeps attesting. Spending requires stopping the daemon or
  unlocking a full session. Swapping wallet modes locks the wallet and stops the daemon first.

## Dashboard and API security

- **Loopback only.** The dashboard binds `127.0.0.1:8080`, node RPC `127.0.0.1:9930`, wallet RPC
  `127.0.0.1:9940` (only while unlocked) and the voter endpoint `127.0.0.1:39771`. By default
  the P2P port `9931` is the only network-facing listener; if the owner sets `run/voter.addr` to
  the tablet's LAN address, `z0-voter` additionally listens on `0.0.0.0:39771` (opt-in; see
  `config/voter.addr.example`). Do not expose the dashboard port to the internet.
- **Login and sessions.** The device token (256-bit for fresh installs; an existing valid token
  is preserved) is exchanged at `POST /login` for a random session cookie (`HttpOnly`,
  `SameSite=Strict`; idle 12 h, absolute 24 h; logout invalidates; login failures throttled).
  Only `SHA-256(session)` is stored (`run/dashboard-sessions.json`, 0600) so sessions survive a
  dashboard restart without a usable cookie at rest. Settings → Access & security can show,
  copy and regenerate the token (regeneration invalidates old sessions and does not echo the
  token in JSON). "Forgot access token?" recovers access offline after the system
  device-credential prompt. The in-app WebView sets the device cookie in-process; navigation is
  restricted to loopback and the native bridge (`Z0Native`) is exposed only to that page.
- **CSRF and Origin.** Every non-GET `/api/*` request must carry the per-process `X-Z0-CSRF`
  token and a loopback `Origin`.
- **Fresh authentication.** Sensitive operations (send/transfer/consolidate, stake/unstake/withdraw,
  claim rewards, backup, show recovery phrase, export view key, voter pairing, showing the voter
  pairing code, starting the staking daemon) require a passphrase confirmation within the last
  120 s (`POST /api/auth/fresh`). In v3.2.0 this also covers enabling Automatic Staking,
  changing its fee limit, preparing and committing a bond approval, enabling live balances,
  changing their fallback interval and enabling wallet notifications; revoking or cancelling is
  immediate and never requires fresh authentication. Wrong in-memory confirmations (`/api/auth/fresh` and unlocking
  an already-unlocked wallet) are throttled server-side: 5 free failures, then progressive
  1/2/4/8 s delays, and a 300 s lockout after 10 failures within 10 minutes, persisted in
  `run/wallet.authguard.json` so a dashboard restart cannot reset it; a correct confirmation or a
  full Argon2id unlock clears it (delays sleep outside the wallet lock). Concurrent confirmations
  are serialized and the throttle/lockout is re-evaluated after each delay before the passphrase
  is compared, so parallel requests cannot bypass the delay or the lockout.
  The full-app backup export is gated too (D7): a 12-character passphrase minimum, the Android
  system screen-lock (Keyguard) prompt, and — when a full-mode signing wallet exists — the
  wallet unlocked with a fresh passphrase confirmation (a voting-only or external wallet file
  needs the Keyguard confirmation only; an unknown mode with a wallet file fails closed as
  signing); the gate is evaluated in Java (the native bridge), the wallet state is read off the
  UI thread, and the gate is re-checked after the file picker before writing.
  The CLI `consolidate` needs the same confirmation as the RPC method. Dry-run previews never
  submit anything and never write the wallet file, staking keystore, claim keys or stake queue
  (the preview mode is derived only from the `--dry-run` flag actually handed to `z0-wallet` for
  send, stake, unstake and consolidate; a preview requested for any other command — including
  create, create-watch, restore, voter-code and the staking daemon — is refused before anything
  runs instead of running for real). Opening a wallet file in the pre-v3 legacy format still
  performs upstream's one-time file-format upgrade (a brief `.v1.bak` next to the rewritten
  file) on the first open, previews included; once the wallet is in the current format previews
  never write it. A new stake (amount or single denomination) is refused while the unfinished
  stake queue is non-empty unless resume is explicit; a resume whose queued entry matches a live
  bond already in the wallet (a stale queue left by an older build) is refused unless the caller
  explicitly drops the stale entry (`--reconcile-existing`) or asks to create the queued bond
  anyway (`--resume-existing`). Confirm stays disabled until a matching Preview succeeded.
- **Read-only node RPC proxy.** The dashboard exposes a whitelist of read methods only (no
  explorer or signing methods such as `getblockinfo`).
- **Device-lock screen.** When the screen turns off, the device locks, or the user leaves the app
  (Home/Recents/another app) from the dashboard, the Node screen or the QR scanner, the native
  "Dashboard locked" screen covers the WebView and pauses rendering/polling; unlock uses the
  system PIN/pattern/password/biometric. Returning to the dashboard from any app-launched
  system prompt (SAF file picker, screen-lock confirmation, Settings or permission dialog —
  including the notification permission dialog, the Node screen's battery-optimisation prompt
  and the QR scanner's camera permission dialog) requires the device credential again
  (`RelockPolicy`): Android gives the app no reliable signal about what happened while a system
  activity was on top, so the dashboard locks. A successful screen-lock confirmation that just
  returned OK for a sensitive action (unlock, saved-passphrase unseal or save, token recovery,
  restore activation) counts as that authentication, so there is no second prompt; a cancelled or failed confirmation locks the dashboard too.
  Returning from the backup export/import file
  picker does ask for the device lock again: the confirmation for the export happened before
  the picker, and the picker itself may have been left. The no-second-prompt exception relies
  on Android delivering the prompt result before onResume (AOSP order; a vendor ROM that
  delivers it later causes an extra prompt, never a missing lock). The app's own screens (the
  Node screen and the QR scanner) are not system prompts and return without an extra lock —
  except the QR scanner's camera permission dialog, which is a system prompt and re-locks the
  dashboard when the scanner returns; leaving the app while one of them is on top is caught by
  the background lock. The locked state survives an activity relaunch (rotation, font scale,
  display size or locale change) or a process restart while a prompt was open; the
  pending-prompt markers are persisted as well (SharedPreferences `z0node_lock`:
  `dashboard_locked`, `prompt_pending`, `battery_prompt_pending`), so a recreated dashboard
  locks on return unless a screen-lock confirmation just returned OK. The lock is cleared by
  the device-credential unlock, or when the switch is turned off / the screen lock is removed.
  Node, voter, staking and mining keep running; the wallet's own auto-lock still applies to
  the spending session, and with spending locked the restricted staking daemon keeps attesting.
  The setting ("Lock the dashboard when the device locks or the app is left",
  `run/app-lock.json` `lock_on_screen_off`, default on) disables all of this when turned off;
  if the device has no secure lock screen, nothing can be required.
- **Screen capture.** FLAG_SECURE is scoped: it is set while the dashboard is locked, while a
  one-time secret overlay is on screen (recovery phrase, backup + recovery key, view key, voter
  key setup, pairing code) and whenever the app is in the background — set in `onPause()` and
  `onStop()` before the super call so the system Recents snapshot is protected on every
  supported Android version (best-effort timing on API 28–32, where the snapshot is taken right
  after `onPause()`; deterministic on API 33+ via `setRecentsScreenshotEnabled(false)`). A
  sensitive overlay keeps FLAG_SECURE across backgrounding until it closes or the page reloads.
  The ordinary dashboard in the foreground remains capturable by the owner
  (screenshots/recordings).
- **Cleartext traffic.** The app uses an Android network security config
  (`res/xml/network_security_config.xml`) that permits plain HTTP only to 127.0.0.1 and
  localhost (in-app dashboard/WebView, updater status check); every other host requires HTTPS.
  targetSdk stays 28 so the bundled ARM64 binaries can keep executing from app storage (W^X
  applies from API 29); the SDK migration is tracked separately.
- **Native startup screen.** Shows status cards and a collapsed Advanced section (PIDs, device,
  RPC, loopback URL, log paths). It never prints the dashboard token.
- **Constant-time comparisons** are used for tokens and passphrases.

## v3.2.0 additional scope — Automatic Staking, live balances and alerts

- **Authority boundary.** Creating a new bond commits spendable funds: it needs the unsealed owner
  keys, which the restricted attestation keystore key does not have, and `z0-wallet-rpc` has no
  bond method or scoped bond-only capability. Automatic Staking therefore never signs, submits or
  holds owner keys while spending is locked. The engine (`dashboard/src/autobond.rs`) only
  evaluates durable state and plans; `background_permission` and `locked_capability` are always
  `false`; restricted mode stays disabled. Implementing a locked bond-only capability would need
  a new key/relation design and an independent security review, which is not part of this
  release.
- **Approval-mode controls.** While locked and eligible (confirmed spendable ≥ 110 Z0 exact
  atoms), the engine stores **one** durable proposal (`run/autostake.json`, 0600) shown as
  **Approval required**. Nothing is signed until the owner completes the fresh-authentication
  window, refreshes the preview with a read-only stake dry run (`POST
  /api/autostake/approve/prepare`), and confirms (`POST /api/autostake/approve/commit`). The
  commit rebuilds the inputs and refuses with `inputs changed; fresh authentication and
  confirmation required` when the digest (spendable, fee limit, term, wallet identity or chain
  tip) differs from the prepared proposal. Only then is a durable Submitting intent persisted
  and the normal wallet stake job started (`z0-wallet stake --amount 100 --max-bonds 1 --fee 0
  --send-fee 0 --max-fee-atoms <owner limit>` with server-fixed `--plan-json`/`--result-json`
  files under `run/`; client `fee`/`send_fee`/`max_fee_atoms`/path fields are refused) while the
  wallet is unlocked with the fresh window; the wallet relocks after the job. The plan must be
  exactly one 100 Z0 bond; when no exact 100 Z0 note exists the server-validated preview may
  include a same-wallet preparation payment and note merges (never an external destination,
  ordinary send, beneficiary change or limit change), with the total fee within the owner fee
  limit and any nonzero total fee requiring `owner_confirmed_fee:true`; the native CLI enforces
  the fee cap before every proof. A queued proposal never counts as a bond; the result JSON
  classifies the outcome (bond submitted → Pending; preparation paid without a bond →
  `prep_paid_bond_missing`; clean refusal before broadcast → Failed; ambiguous/missing →
  Unknown), a starting job marker prevents a fresh submission being resolved to Unknown while
  its job starts, a job exit alone never confirms, and confirmation requires exactly one new
  exact-100-Z0 bond index versus the pre-commit baseline in the cached bond list fetched at/after
  approval (multiple new bonds are ambiguous and stay Pending). Unresolved intents can only be
  dismissed with the fresh-authentication window and server-computed verified evidence;
  reconciliation refuses foreign txids and never replaces a transaction on timeout. Disabling is
  immediate, needs no fresh authentication, cancels a proposal, stops approved-but-not-broadcast
  intents and keeps only broadcast intents for reconciliation.
- **Identity binding and fail-closed.** Authorisations are bound to the stable wallet identity
  `run/wallet.identity` (a domain-separated SHA-256 prefix of the wallet file's public v2 header
  salt, written on first unlock; not a secret). The engine fails closed (Paused/Off) on a restore
  pending, a wallet journal recovery, an identity mismatch, a missing identity or a corrupt state
  file (kept as `run/autostake.json.corrupt`). The authorisations are not exported in backups and
  must be granted again with fresh authentication after restore, recovery or a wallet change.
- **Live balances (read-only).** The live-balance path uses only the official full view key
  capability (`z0-wallet export-view-key --full`, watch-only wallet via `create-watch`): no
  spending keys, no spending RPC, no public RPC fallback. The dashboard never accepts the view
  key through its HTTP API. Enrolment runs from the Android bridge (`Z0Native.watchEnrol`,
  `POST /api/watch/enroll` with the fresh-auth window and an unlocked full-mode wallet): the
  dashboard exports the full view key into a 0600 `run/secrets` temp file, creates the isolated
  watch-only wallet under `data/watch/z0-wallet.json` (`create-watch --birthday`), deletes the
  temp secrets on every path and never returns or logs the view key. The bridge generates the
  watch-only wallet's own passphrase in Java (32 `SecureRandom` bytes, 64 hex; never the signing
  wallet's passphrase, never sent to the page), sends it only in the loopback POST body, zeroizes
  its buffers and seals the `{"v":1,"kind":"watch-wallet-passphrase","pass","identity",
  "fingerprint"}` envelope into `run/watch.sealed` with `ViewVault.java` (AndroidKeyStore
  AES-256-GCM key alias `gabara_z0_watch_v1`), excluded from backups, logs, the WebView and
  notifications, and wiped on opt-out or identity change. `open()` fails closed on missing,
  corrupt, tampered or invalidated material. `WatchMonitor.java` (owned by `NodeService`) runs
  the pure `WatchScanner.java` state machine on one worker thread: it unseals the watch-wallet
  passphrase, writes a 0600 `run/secrets/watchrpc-<nonce>.txt` temp file, spawns the isolated
  watch-only `z0-wallet-rpc` on 127.0.0.1:9941 (`--wallet data/watch/z0-wallet.json --listen
  127.0.0.1:9941 --token-file run/watch-rpc-token --node http://127.0.0.1:9930 --node-token-file
  data/rpc-token --passphrase-file <temp> --sync-every 0`; no prover or auto flags; environment
  scrubbed of `Z0_WALLET_PASSPHRASE`, `Z0_RESTORE_PHRASE`, `Z0_WALLET_FILE`, `Z0_PROVER`,
  `Z0_PA2_PROVER`, `Z0_SA2_PROVER`; logs to `logs/watch-rpc.log`), deletes the passphrase file as
  soon as the port accepts, and writes `run/watch.snapshot.json` and `run/watch.scan.json`
  atomically. Hardening from the independent review: the material identity is derived from the
  primary wallet's public v2 header (`data/wallet/z0-wallet.json`, the dashboard's identity
  basis) and the watch-only wallet header must also be a valid v2 wallet (the watch-only wallet
  has its own random salt); the bridge holds the monitor (`beginEnroll`/`endEnroll` around the
  whole enrol -> seal -> enable sequence) so its decision loop cannot wipe a fresh enrolment;
  revocation/enrolment bump a material generation so an in-flight cycle can never rewrite a
  snapshot/checkpoint after the wipe; port 127.0.0.1:9941 is checked free before spawn, the
  child is trusted only after its own watch-only `serving` log line and an alive settle (the
  bearer token is sent only then), and the best-effort mismatch POST sends the dashboard cookie
  only when the app's `z0-dashboard` process is running and an unauthenticated sign-in probe
  matches. The watch-only wallet has no spending keys, so the rpc runs with no prover
  (`keys=None`). The snapshot status machine (`dashboard/src/viewwatch.rs`) exposes amounts only
  in the **Live** state (healthy synced node + fresh canonical full-view scan); stale,
  unavailable or cached states never expose fresh numbers, a fresh partial scan never turns
  stale totals green, an incoming-only view is an upper bound reported Unavailable, and the eye
  opens only when Live, spending unlocked, screen unlocked and the app in the foreground. Bonds
  and staking rewards come from the separately verified signing-wallet bond cache
  (`run/wallet.bonds.json`); when it is absent, unparseable or stale (older than 30 minutes or its header more than 256 blocks from the node tip) the snapshot reports
  `bonds_known:false`, `bond_cache_at`/`bond_cache_height` provenance, and the dashboard withholds
  those figures instead of showing zeros. Opt-out (`POST /api/watch/disable` or
  `Z0Native.watchRevoke`) stops the child, wipes `run/watch.sealed` and deletes
  `data/watch/z0-wallet.json`, the token, snapshot/checkpoint and watch temp files; an identity
  mismatch does the same and POSTs `/api/watch/disable`. The watch-only rpc's command line is
  excluded from the hot-wallet process checks so it never blocks a backup restore, and
  `killAll`/migration stop the monitor first. Device verification items remain: Keystore
  round-trip, lock-screen/screenshot state, Doze catch-up, first-scan latency and large-wallet
  behaviour on a real device.
- **Wallet alerts.** `dashboard/src/alerts.rs` and `main.rs` implement the private-by-default
  alert engine (`run/alerts.json` version 2, 0600, atomic, not backed up; corrupt JSON is moved
  aside once to `run/alerts.json.corrupt` and detection restarts with a silent baseline). The
  outbox/history carry only `seq,id,kind,at,amount_z0` (the display amount is needed for the
  unlocked notification detail; ledger-derived ids are hashed), never an address, txid, key, path
  or log text. `GET /api/alerts/status` returns history only as generic public title/body per
  kind and never an amount; `amount_z0` is returned only by the token-authenticated loopback
  `GET /api/alerts/outbox` route. On Android, `WalletAlertsPolicy.java` (pure Java) parses the
  bounded outbox reply (whitelisted fields only) and decides delivery: cursor + delivered-id
  dedupe (256 ids, persisted with the cursor in SharedPreferences `z0_alerts` — seq numbers,
  opaque ids, category booleans and permission strings only, never amounts or event text),
  per-category toggles, permission-denied events kept in-app only (never retro-posted), and
  `POST /api/alerts/ack` carries only integers and enum strings (acked cursor, delivered seqs,
  permission, system_blocked, duplicate count — never an id or amount). `NodeService`'s
  `z0-alerts` poller thread (foreground service; loopback HTTP with the `run/dashboard-token`
  cookie and the per-process `X-Z0-CSRF` token for acks; bounded 1.5 s connect / 15 s read
  timeouts, 256 KiB reply cap, exponential backoff; never takes `SUPERVISE_LOCK`) posts through
  `WalletAlerts.java`: channel `z0-wallet-alerts` (`IMPORTANCE_DEFAULT`, `VISIBILITY_SECRET`),
  every notification `VISIBILITY_SECRET` with a generic PUBLIC VERSION (`setPublicVersion`:
  fixed title "Z0 wallet activity" + a kind-only sentence), generic text whenever the screen is
  locked at post time (fail closed), unlocked detail (kind + display amount) only while
  unlocked, and a PendingIntent that opens `DashboardActivity` with `EXTRA_OPEN_ALERTS`
  (Settings -> Alerts; the app lock is never bypassed — the route applies only after unlock).
  When POST_NOTIFICATIONS is denied or notifications/channel are blocked
  (`WalletAlerts.systemBlocked`), nothing is posted, the ack reports `permission:"denied"` /
  `system_blocked:true`, the dashboard shows `#alertsBlocked`, `system_alerts` does not increase
  and the events stay in the in-app history. **Emulator-validated (Phase 4):** the delivery
  pipeline, parsers, cursor/dedupe policy and UI wiring are host-tested
  (`WalletAlertsPolicyTest` 453 checks, `WalletAlertsDeliveryTest` 433 checks) and were
  exercised on the local isolated Android 16 emulator with the actual APK: channel delivery and
  ack for seven kinds, `vis=SECRET` + generic public version, no content on a secure keyguard,
  no duplicates after restart and category persistence. **2027-01-02 remediation:** the remaining
  reward kinds were triggered and verified on the local one-day synthetic devnet —
  `staking_reward` (height 2940, 11,553.47012742 Z0), `mining_mature` (heights 2881 and 2962,
  8.02602997 Z0 each; no spurious mature alert when the staking claim cache arrived) and
  `staking_mature` (height 5820, 11,553.47012742 Z0) — on channel `z0-wallet-alerts` with the
  generic public version. The physical tablet was not accessed.
- **Storage Saver forecast contract.** `GET /api/storage/forecast` is read-only and reuses the
  existing forecast inputs; `contract_eval` only formats them (exact decimal strings, the model
  labelled and never substituted for a measurement, `unconditional_days_left` and
  `assumes_reclaimed` always `false`). It adds no retention, pruning or validation change.

## Permissions

| Permission | Why |
|---|---|
| `INTERNET`, `ACCESS_NETWORK_STATE` | node networking, loopback dashboard, upstream/app update checks |
| `WAKE_LOCK`, `FOREGROUND_SERVICE`, `RECEIVE_BOOT_COMPLETED`, `POST_NOTIFICATIONS` | keep node/voter/wallet/dashboard alive 24/7 with a visible foreground notification; restart after reboot |
| `REQUEST_IGNORE_BATTERY_OPTIMIZATIONS` | ask the user to exempt the app so Android does not freeze it |
| `REQUEST_INSTALL_PACKAGES` | install a verified app update through Android's PackageInstaller (user confirms) |
| `CAMERA` | optional QR scanning in the app (no image stored or sent) |

## Secrets and files

| Path (app-private `files/z0/`) | Content | Protection |
|---|---|---|
| `data/wallet/z0-wallet.json` (+ `.staking`, `.stakesign`, `.votes`, `.registrations`, pairing file) | official encrypted wallet state | created only when a full wallet is chosen; app-private |
| `run/wallet.sealed` | optional Keystore-sealed passphrase (ciphertext); new `v2:` seals are bound to the device lock (auth-bound time-bound Keystore key, usable 30 s after a device-credential confirmation; legacy `v1:` seals still open and migrate) and unseal also requires a verified device-credential confirmation in the app | 0600 |
| `run/wallet.authguard.json` | in-memory passphrase-confirmation throttle (failure counters + lockout time only, never a passphrase) | 0600 |
| `data/voter/voter.key`, `data/voter/votes`, `voter.json` | voter key, vote journal, pairing | 0600, locked |
| `run/dashboard-token`, `data/rpc-token`, `run/wallet-rpc-token` | random tokens | 0600 |
| `run/dashboard-sessions.json` | SHA-256 hashes of sessions | 0600 |
| `data/p2p-identity` | node P2P identity key | app-private |
| `run/install.json`, `run/saver.auto.json` | Storage Saver fresh-install flag and decision state (no secrets) | app-private |
| `run/machine-id` | random per-install host id (64 hex) for the vote-journal binding (`Z0_MACHINE_ID`); not backed up | 0600 |
| `run/restore.pending.json`, `run/previous-device/` | restored-installation lock marker and the preserved previous-device journals/keystore (never deleted) | app-private |
| `run/keeper.heartbeat`, `run/keeper.pid`, `run/manager.state` | WP2 C2 (D3): keeper heartbeat ("<epoch_secs> <pid>", rewritten every 2 s tick, removed on stop), diagnostics pid, and the service status/telemetry snapshot (`sync_state`, `miner_state`, uptimes, migration flags; no secrets) | app-private, never backed up; no new Android permission, listener or exported component was added for the watchdog heartbeat reader |
| `run/miner.json`, `run/miner.want`, `run/miner.active.json` | WP3: saved miner configuration (includes the public reward address), the one-shot enabled request, and the arguments the running miner was spawned with (no secrets; the pool certificate pin/token live only in `z0-miner`'s memory) | app-private, 0600 |
| `run/autostake.json` | v3.2.0 Automatic Staking state and owner authorisation (flags, term, fee limit, wallet-identity binding, one durable proposal/intent, confirmed history; no keys or passphrase) | 0600; not backed up; corrupt file kept as `run/autostake.json.corrupt`, engine fails closed |
| `run/wallet.identity` | v3.2.0 stable public wallet identity (SHA-256 prefix of the wallet's public v2 header salt) that binds Automatic Staking and live-balances authorisations; fails closed when missing, mismatched or during a pending restore | app-private; not a secret; not backed up |
| `run/watch.json` | v3.2.0 live-balances settings (opt-in, fallback interval, alerts preference, wallet-identity binding) | 0600; not backed up |
| `data/watch/z0-wallet.json` | v3.2.0 isolated watch-only wallet (`z0-wallet create-watch` of the full view key only; read-only, no spending keys, no staking state) opened by the scanner's `z0-wallet-rpc` | app-private; never backed up; wiped on revoke/identity change; never read by the dashboard HTTP API |
| `run/watch.snapshot.json` | v3.2.0 read-only device snapshot written atomically (0600) by `WatchMonitor.java` from the watch-only scanner: required ledger fields + additive `bonds_known`/`bond_cache_at`/`bond_cache_height`, `rewards`, and up to 100 sanitized history rows (kind/direction tokens, exact atoms, height, confirmations, final/spent; never addresses, txids, memos or the view key) | app-private; not backed up; wiped on revoke |
| `run/watch.scan.json` | v3.2.0 scanner checkpoint ring (`identity`, `last_good_*`, at most 32 verified checkpoints within 2048 blocks with their ledgers; no secrets) written atomically (0600) by `WatchMonitor.java` | app-private; not backed up; wiped on revoke |
| `run/watch-rpc-token` | v3.2.0 bearer token of the scanner's isolated watch-only `z0-wallet-rpc` (127.0.0.1:9941), generated by `WatchMonitor.java` (32 random bytes hex) | 0600; never logged, never sent to the page or the dashboard, never backed up; wiped on revoke |
| `run/secrets/watchrpc-*.txt` | v3.2.0 short-lived 0600 passphrase file handed to the watch-only `z0-wallet-rpc` at spawn (`--passphrase-file`; never argv) | 0600; deleted as soon as the port accepts and on every failure path; stale files cleaned at monitor start, on stop and on revoke |
| `run/watch.sealed` | v3.2.0 Android `ViewVault` sealed watch-wallet passphrase envelope (`w1:<nonce>:<ciphertext>` under the AndroidKeystore key alias `gabara_z0_watch_v1`; `{"v":1,"kind":"watch-wallet-passphrase","pass","identity","fingerprint"}` — the watch-only wallet's passphrase, which decrypts only the full-view-key wallet) | 0600; never exported, logged, shown in the WebView or put in a notification; wiped on opt-out/identity change; device round-trip unverified |
| `run/wallet.birthday` | v3.2.0 scan start height recorded (0600) by the dashboard when a `create`/`restore` CLI job exits 0; used by live-balance enrolment so the watch-only wallet starts from the same height (never a secret) | 0600; not backed up |
| `run/wallet.bonds.json` | v3.2.0 cache of the last successful signing-wallet `bonds` output (`at` + text), the separately verified source of bonded/bond_count/staking-reward figures for the scanner | app-private; not backed up |
| `run/wallet.staking.json` | v3.2.0 public staking-claim metadata cache written by the signing wallet (`bonds --staking-json`: `version`, `height`, `reward_maturity`, `claims[{bond,epoch,height,amount_atoms}]` — no keys, openings, addresses or commitments); read by the scanner only to compute the immature staking-reward bucket. Existing-but-unreadable/oversized files fail closed (previous snapshot kept), never treated as absent | app-private; not backed up; do not copy between devices |
| SharedPreferences `z0_alerts` (Android app-private, managed by `NodeService.java`) | v3.2.0 Phase 2 wallet-alert delivery state of the `z0-alerts` poller: cursor (`last_seq`, `acked_seq`), delivered event ids (at most 256 opaque dedupe ids), queued ack seqs, category toggles, notifications flag, last reported permission/blocked mirror and timestamps. No amounts, event text, tokens or keys | app-private (Android SharedPreferences); never backed up; cleared only with the app data |
| `run/alerts.json` | v3.2.0 wallet alert state (version 2): master switch, 10 per-category toggles, Android permission/blocked report, ack cursor/counters, the bounded outbox (delivery records with `seq,id,kind,at,amount_z0` — the display amount is needed only for the unlocked notification detail), deduplicated in-app history (same shape), opaque dedupe ids (ledger-derived ids are hashed) and the detection baseline (last Live ledger counters, monitor state, autostake watermarks); no addresses, txids, keys, paths or log text. `/api/alerts/status` returns history as generic kind/title/body/at only (never an amount); `amount_z0` is returned only by the token-authenticated loopback `/api/alerts/outbox` route | 0600; not backed up; corrupt JSON is moved aside once to `run/alerts.json.corrupt` and detection restarts with a silent baseline |
| `data/z0d.json` | optional node/storage profile | app-private |

Never commit any of these to a repository, paste them into an issue or include them in a
screenshot. Logs redact tokens: the log viewer, status tails and wallet logs mask the current
dashboard, node-RPC and wallet-RPC tokens, session cookies (z0dash=...), Bearer tokens and voter
pairing codes (z0v1:...) before returning them; the dashboard does not write tokens to logs or
URLs. On Android z0d no longer writes the voter pairing code to `logs/z0d.log`: the pairing code
is hidden from the log by the `NodeService` environment `Z0_NO_PAIRING_CODE_LOG=1` (with
`patches/android-log-privacy.patch`, z0d logs only
`voter fingerprint <fp> (pairing code hidden from logs; show it in the dashboard in full wallet mode: Staking & Voting -> Voting -> Show pairing code)`
at voter-key creation), and the legitimate workflow is full wallet mode → Staking & Voting →
Voting → Show pairing code, which requires the unlocked wallet and a fresh passphrase
confirmation. Logs written by earlier versions may still contain a pairing code: before
starting z0d, `NodeService` rewrites `logs/z0d.log` in place replacing every `z0v1:…` code with
`z0v1:[redacted]` (it logs how many were masked). Raw logs may still contain other diagnostic
text (peer addresses, job errors, wallet/daemon output) and must be redacted before sharing.
Redaction of the API output happens at the API boundary; apart from that pairing-code scrub,
raw log files on disk are not rewritten.

## Update and backup security

- **PC-side deployment** (`scripts/update_android.sh --deploy`): a verified flow for **debuggable
  test-signed builds only** — a non-debuggable release APK or a non-debuggable installed app is
  refused up front (`adb shell run-as` is refused for non-debuggable installs, F029), and
  `--build` with `Z0_RELEASE=1` is refused before building. It verifies the APK signature and,
  when the `.sha256` sidecar is present, the APK's SHA-256 (a mismatch refuses; a missing
  sidecar only prints the computed hash); backs up the installed APK and snapshots voter
  key/journal hashes; refuses while a wallet job or a `z0-wallet`/`pa2-prover`/`sa2-prover`
  process is active — the optional long-running staking daemon (`z0-wallet … staking-daemon`,
  identified from `/proc/<pid>/cmdline` like the app does) is not a wallet job and does not
  block (F142) — reading `GET /api/wallet/busy` through a loopback `adb forward` with a
  `GET /api/status` (`wallet.busy_job`) fallback when an older dashboard answers HTTP 404, and
  failing closed on any unreadable state (failed forward, empty/unreadable token, other errors)
  unless `--force` (F042); optionally stops a running node gracefully (`--graceful`), runs
  `pm install -r`, checks the node comes back healthy (RPC, height not regressed, voter files
  unchanged; a first replay is waited for while its logged percentage advances, F028; a node
  stopped on purpose, under a low-storage hold or user-stopped is verified without RPC and never
  started, F041); a `--graceful`-stopped node is started again on every exit path, including an
  install-time wallet-guard refusal; and it rolls back to the backup APK on failure.
- **In-app updates:** the update source is a GitHub Releases repository — the project repository
  `gabara88/gabara-z0-android` by default, overridable with another `owner/repo`, and disabled
  when cleared ("Update source not configured."). Releases are checked automatically every 12 h
  and on demand (**Check for Updates**); the card shows the available version, release notes,
  download size and package. The updater only reads release metadata; the app downloads an APK
  only over https from GitHub hosts after the release's SHA-256 matches, the package name is
  `com.gabara.z0node`, the versionCode is strictly newer than the installed one and the signing
  certificate set matches the installed app, then asks Android's PackageInstaller to install
  after an in-app confirmation and the system confirmation. Equal or lower versionCodes and
  differently signed packages are refused; installation is refused while a wallet operation is
  active. An in-place update preserves wallet, voter, chain, settings and Storage Saver data.
  The released line is `2.2.0` → `3.0.0` → `3.0.1` → `3.0.2` → `3.0.3` → `3.1.0` → `3.2.0` (the current
  release is v3.2.0, versionCode 36, published 2027-01-02, production-signed with the same
  production key as v3.0.3–v3.1.0; the previous release is v3.1.0, versionCode 34, remediation,
  published 2027-01-01). The updater selects the highest semantic
  version among published (non-draft) releases (`vX.Y.Z`, `X.Y.Z` or `android-vX.Y.Z` tags),
  treats a release as a pre-release when GitHub flags it or its tag carries a pre-release
  suffix, offers a stable installation stable releases only, and reports a comparison it could
  not make (installed version unreadable, or no published release tag readable as a version) as
  `update_available: null` with "Cannot compare versions" — never as up to date; unreadable
  tags alongside valid ones are listed as ignored and the valid release is reported.
- **Encrypted app backup:** PBKDF2-HMAC-SHA256 + AES-256-GCM archive of an allowlist (wallet,
  staking keystore, voter key/journal, settings; 64 MB cap; chain DB/logs excluded). Export
  requires a passphrase of at least 12 characters (older 8-character backups still restore), the
  confirmed Android device credential (Keyguard) and — for a full-mode signing wallet — an
  unlocked wallet with a fresh passphrase confirmation. Per-installation credentials are never
  transferred: the
  dashboard/RPC tokens and the P2P identity are excluded, as are `run/voter.addr` (the voter
  endpoint stays loopback), `run/app-lock.json` and `run/machine-id`. The v3.2.0 additional-scope
  files `run/autostake.json`, `run/watch.json`, `run/watch.snapshot.json`, `run/watch.sealed`,
  `run/alerts.json` and `run/wallet.identity` are also absent from the `BackupZip` allowlist and
  are never exported or restored, so Automatic Staking, live-balance monitoring and alert
  history fail closed / start off on a restored installation. Restore is offered only
  on a fresh installation (`run/install.json` fresh:true, no wallet files, a pristine never-used
  voter identity with a serde-exact header-only vote journal and no pending restore). An
  in-place app update rewrites an existing `run/install.json` fresh:true entry to fresh:false
  (upgraded installations are never fresh); a missing `install.json` is treated as fresh (first
  start before the service wrote it). A legacy `voter.json` without `ever_issued` is accepted
  only with empty lists and a floor-less single header line (non-empty lists are treated as
  used on first open); the archive is decrypted and validated before any service is touched
  (every entry is read through a 128 MiB decompressed-size cap), the services are stopped
  under the watchdog lock, and freshness is re-checked immediately before writing. Restored
  anti-double-sign journals, the staking keystore and a LAN pairing (the pairing file's own
  address, or `run/voter.addr` in older backups) are NOT activated: they are preserved under
  `run/previous-device/restore-<stamp>/backup/` (this device's own voter identity
  `voter.key`/`voter.json`, journals, lock files and wallet journals under `.../local/`), and a
  quarantined LAN pairing must be re-paired; `run/restore.pending.json` is written before any
  live file, and while it exists `z0d` starts without `--voter`, any `z0-voter` is stopped and
  the dashboard refuses to start the staking daemon. Only an explicit owner confirmation through
  the device credential writes `recovery.json` into the archive, removes the marker and unlocks
  signing; journals are never deleted. On activation the quarantined backup vote journals are
  copied verbatim to `data/voter/votes.old` and `data/wallet/z0-wallet.votes.old` (never
  overwriting an existing live journal or `.old`, only for a regular file of 1 byte–8 MiB) so
  the fresh journals created on the next start import the previous vote history (records and
  floor); `recovery.json` records `vote_history_imported`. A damaged or other-chain `.old`
  makes the voter refuse to start (fail closed); staking journals, registrations and the
  staking log stay quarantined. Wallet recovery phrase and view-key exports are separate,
  fresh-authenticated one-time outputs; their in-app "Copy securely" action uses a sensitive
  clipboard entry (`EXTRA_IS_SENSITIVE` on Android 13+) cleared after 45 s, and when leaving
  the app if the clipboard is still readable (Android 10+ blocks reads in the background, so
  the 45 s timer finishes the clear). Delete exported files after use.

## Storage Saver safety (v2.2.0)

Fresh installations arm automatic Storage Saver; it writes the three profile keys and requests
one graceful restart only after a sustained caught-up sync — caught up means the app's one
synchronisation state (WP2 D1) is **Synchronized** (running, RPC answering, height > 0, at least
one outbound peer, stall data present with the tip not stalled and current within 600 s, no
900 s height-progress stall) — and defers while a wallet job is busy, a voting duty is recent or
the node replays its saved blocks. It never overrides
an explicit OFF, never modifies a custom storage configuration, caps restart attempts at two, and
reports an error instead of looping. Since the v3.1.0 safety patch Storage Saver records a
`fingerprint` of the storage keys it wrote in `run/saver.auto.json` and never rewrites or restarts
for a configuration that differs from it (archive, custom depth/cache, a hand edit); an explicit,
confirmed ON / retention-profile choice in the app replaces an owner-managed configuration once
(a one-shot `claim`), and a corrupt `data/z0d.json` is reported as an error without being written.
The synchronisation state is diagnostic only: it never gates signing, voting or funds. The
structured RPC reader (`NodeRpcJson`, WP2 D2) only parses the node's loopback RPC replies: it
executes nothing, reads no files and opens no connection, and its size (1 MiB), nesting depth
(32) and value-count (200,000) limits bound a hostile or corrupt reply. Pruning drops old proof
bodies irreversibly — see [PRUNING.md](PRUNING.md), [DATABASE_RECOVERY.md](DATABASE_RECOVERY.md)
and [RECOVERY.md](RECOVERY.md) before enabling it on data you may need to verify later.

## Privacy and release hygiene

- No keystore, keystore password, token, voter key, journal, wallet file or production database
  is committed. Build scripts remap and strip builder paths out of compiled binaries and refuse
  to package a binary that still contains one.
- Test fixtures contain only fictitious wallet and device data (placeholder addresses containing
  `fixture`, sample balances, a fictional demo device). Screenshots captured with the test tooling
  come from the fixture server, not from a real wallet, and the full capture set is kept local:
  `screenshots/` is git-ignored. Only the small curated set of balance-free screens shown on the
  README main page is published in this repository.
- `scripts/secret_scan.sh` (see [BUILD_GUIDE.md](BUILD_GUIDE.md)) scans the tree and Git history,
  the entire project folder including ignored/untracked files (`--all-files`), the compiled
  binaries and both APKs, including TAR/TAR.GZ/GZ/XZ/BZ2 archives, nested archives, image metadata
  and UTF-16 text, against credential patterns, personal path patterns and an optional private
  terms file. Run it before any publication; its hit output never prints secret values. Its
  long-form z0-address rule flags any `z01…` literal of 100+ characters in tracked/project
  files outside the upstream `native/z0` test vectors. Only two kinds are exempt: literals
  containing `fixture` (placeholder addresses such as `z012fixtureaddress…`), and an explicit,
  content-pinned allowlist of reviewed synthetic test vectors — the three
  `tests/ui/fixtures/address-valid.txt`, `address-valid2.txt` and `address-badcheck.txt`
  fixtures (matched by exact file sha256) and the all-`a` `ADDR_A` placeholder constant in
  `tests/host/com/gabara/z0node/WP3HelpersTest.java` (exact path + exact content); see the
  comment in `scripts/secret_scan.sh`. Any other long-form literal is a hit, and the hit message
  lists only the non-excluded files.
- The only wallet address shipped in the app is the developer's public donation address shown
  in Settings → About ("Made by Gabara"); it is the only address intended to be public.

## Disclosure

Report security issues privately as described in [../SECURITY.md](../SECURITY.md). Never attach
real keys, tokens, passphrases, personal data or unredacted logs.
