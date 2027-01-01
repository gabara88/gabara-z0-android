# Dashboard HTTP routes and native bridge reference (v3.1.0)

This reference lists the complete loopback HTTP surface of `z0-dashboard` (`dashboard/src/main.rs`
route table, `handle()`) and the Android `window.Z0Native` bridge (the `@JavascriptInterface`
methods of `DashboardActivity.Z0NativeImpl`). It was written for the v3.1.0 remediation (audit
finding F118) and is pinned by static checks in `tests/host/test_android_hardening.sh`, which
compare these lists with the source. Legacy routes are included; nothing is omitted.

## Transport, authentication and CSRF

- The server listens on **127.0.0.1 only** (loopback); the Android network security config allows
  cleartext only to `127.0.0.1`/`localhost`.
- `GET /login` (page) and `POST /login` (form `token=…` or JSON `{"token":"…"}`) are the only
  unauthenticated input. A correct device token (`run/dashboard-token`) creates a 256-bit browser
  session cookie `z0dash=<session id>` (HttpOnly, SameSite=Strict); only the SHA-256 hash of each
  session id is stored (`run/dashboard-sessions.json`). The raw device token is also accepted as
  the cookie value (used by the Android WebView and the native installer probe).
- Every other route requires that cookie: unauthenticated `/api/*` requests get `401 {"error":"auth"}`;
  unauthenticated non-API paths get the login page.
- Every authenticated request whose method is not `GET`/`HEAD` must carry the per-process CSRF
  token in `X-Z0-CSRF` (from the page's `<meta name="csrf">`); a browser `Origin` header, when
  present, must be loopback (`http://127.0.0.1:…` / `http://localhost:…`). Otherwise `403
  {"error":"csrf"}`.
- Request bodies are capped: 16 KiB for `/login`, 2 MiB for every other route (`413
  {"error":"request body too large"}`); JSON nesting is bounded at 64 containers (the parser
  rejects deeper input). A parse failure is answered with HTTP `400` only on routes that map it
  to a 400 explicitly: `POST /login`, and `/api/storage/saver`, `/api/storage/profile`,
  `/api/walletjob` and `/api/control`, which treat the unparsed body as missing input and answer
  their own `400 {"error":…}`. Most other routes parse leniently
  (`parse_json(...).unwrap_or(J::Null)` / `.ok()`) and answer `200` with their normal
  route-specific `{"error":…}` (e.g. `/api/wallet/rpc`, `/api/wallet/cmd`, `/api/app-lock`,
  `/api/app-update/source`, `/api/app-update/auto`, `/api/perf`).
- Responses carry `Cache-Control: no-store`, `X-Content-Type-Options: nosniff`,
  `X-Frame-Options: DENY`, `Referrer-Policy: no-referrer` — except the static
  `GET /brand/logo.jpg`, which is served with `Cache-Control: public, max-age=86400`. For an
  authenticated request, unknown routes return `404` (unauthenticated `/api/*` requests return
  `401`; unauthenticated other paths get the `200` login page).

## HTTP route inventory

| Method | Path | Auth | Purpose |
|---|---|---|---|
| GET | `/` | cookie | v7 dashboard page (UI, CSS, JS and icon sprite composed inline) |
| GET | `/classic` | cookie | legacy v5 single-page dashboard (CSRF meta injected, logout link hidden in the app) |
| GET | `/brand/logo.jpg` | cookie | bundled brand logo image |
| POST | `/login` | none | device-token login (form or JSON body) → 303 + session cookie; throttled after 8 failures |
| GET | `/logout` | optional | invalidate the browser session (device-token cookie keeps working) → 303 |
| GET | `/api/history` | cookie | telemetry history (`?hours=N`, 1–168, downsampled to ≤ 480 points) |
| GET | `/api/logs` | cookie | log tails (`?file=&q=&level=&limit=`, redacted, whitelisted files only) |
| GET | `/api/wallet/bonds` | cookie | cached last successful `bonds` output (`run/wallet.bonds.json`) |
| GET | `/api/addressbook` | cookie | saved address book (`run/addressbook.json`) |
| POST | `/api/addressbook` | cookie+CSRF | validate and save the address book |
| POST | `/api/auth/fresh` | cookie+CSRF | confirm the wallet passphrase (120 s fresh window; throttled/lockout) |
| GET | `/api/auth/token` | cookie | dashboard access token (shown on request in the app UI; never persisted elsewhere) |
| POST | `/api/auth/regenerate` | cookie+CSRF | regenerate the 256-bit device token; invalidates all other sessions |
| GET | `/api/app-lock` | cookie | device-lock dashboard protection settings (`lock_on_screen_off`) |
| POST | `/api/app-lock` | cookie+CSRF | save the app-lock setting |
| GET | `/api/app-update` | cookie | Gabara app-update state: `configured`, `source`, `auto`, `report` (stale-source reports are dropped, WP4 F145), `install` (last Android install outcome, WP4 F144) |
| POST | `/api/app-update/source` | cookie+CSRF | save/clear the GitHub Releases update source (clears the report) |
| POST | `/api/app-update/auto` | cookie+CSRF | enable/disable the 12 h automatic check |
| POST | `/api/app-update/check` | cookie+CSRF | run the bundled `z0-updater --app` (≤ 25 s) and return the refreshed state; clears the install outcome |
| GET | `/api/perf` | cookie | Settings → Performance profile (`run/perf.json`) |
| POST | `/api/perf` | cookie+CSRF | save the performance profile (poll interval 3–60 s, CPU caps) |
| GET | `/api/status` | cookie | full status object (node, voter, finality, system, storage, wallet, miner, keeper, migration, app version; may wait on node RPCs) |
| POST | `/api/control` | cookie+CSRF | node/service control: `start`, `stop`, `restart`, `miner-start`, `miner-stop`, `miner-restart`, `stop-all` (written to `run/ctl`), `wallet-enable`/`wallet-disable` (`run/wallet.want`) |
| POST | `/api/storage/saver` | cookie+CSRF | Storage Saver ON/OFF switch (`{"enabled":true|false}`) |
| POST | `/api/storage/profile` | cookie+CSRF | explicit retention profile `{"profile":"one-day"|"seven-day"|"stock"}` |
| POST | `/api/walletjob` | cookie+CSRF | legacy bridge: queue `run/walletjob` for one of balance/bonds/transfers/notes/addresses/address/pending (used by the legacy `/classic` page) |
| GET | `/api/wallet/busy` | cookie | **v3.1.0 (WP4 F148)**: tiny install-guard probe from in-memory state only (`busy`, `busy_job`, `busy_name`, `update_pending`, `update_pending_id` — the run/update.pending nonce the guard wrote, or null); no node/wallet RPC |
| POST | `/api/wallet/unlock` | cookie+CSRF | unlock the wallet (passphrase; fresh-auth window opens) |
| POST | `/api/wallet/lock` | cookie+CSRF | lock the spending session (a running staking daemon keeps attesting) |
| POST | `/api/wallet/rpc` | cookie+CSRF | hot-wallet JSON-RPC proxy (whitelisted methods; signing methods need the fresh window; refused while an update is pending) |
| POST | `/api/wallet/cmd` | cookie+CSRF | start one official `z0-wallet` CLI job (send, stake, unstake, consolidate, bonds, create, create-watch, restore, voter-*, …); refused while another job is busy or an update is pending |
| POST | `/api/wallet/job` | cookie+CSRF | poll one job (`id`) incl. live progress tail (non-sensitive jobs) |
| GET | `/api/wallet/jobs` | cookie | list recent jobs |
| POST | `/api/wallet/daemon` | cookie+CSRF | staking daemon `stop` / `start` (start needs unlock, consent and no pending update) |
| POST | `/api/wallet/mode` | cookie+CSRF | set wallet mode `full` / `voting-only` / `external` (refused while a job runs) |
| POST | `/api/node/rpc` | cookie+CSRF | read-only z0d RPC proxy (whitelisted methods only) |
| POST | `/api/qr` | cookie+CSRF | render a QR code SVG for a text/byte payload |
| POST | `/api/settings/lock_minutes` | cookie+CSRF | idle auto-lock minutes (capped at 240; `run/wallet.lock_minutes`) |
| GET | `/api/miner/config` | cookie | saved miner configuration (`run/miner.json`) |
| POST | `/api/miner/config` | cookie+CSRF | validate and save the miner configuration (z0 mainnet reward address, https-only pool site, temperature limit 30–45 °C) |
| GET | `/api/onboarding` | cookie | first-run onboarding state (`run/onboarding.json`) |
| POST | `/api/onboarding` | cookie+CSRF | complete onboarding (profile, optional wallet mode) |
| POST | `/api/onboarding/reset` | cookie+CSRF | delete `run/onboarding.json` |
| GET | `/api/wallet/logs` | cookie | redacted tails of the wallet daemon and wallet-rpc logs |
| POST | `/api/wallet/vote-journal/status` | cookie+CSRF | **v3.2.0**: force (or reuse) the read-only typed vote-journal probe; `{"refresh":true}` forces — `{"ok":true,"wallet":<probe>,"voter":<probe>,"backup":<backup>}` |
| POST | `/api/wallet/vote-journal/prepare` | cookie+CSRF | **v3.2.0**: read-only recovery preflight for one journal (`{"kind":"wallet"\|"voter"}`, helper `--prepare-only`); nothing is written |
| POST | `/api/wallet/vote-journal/recover` | cookie+CSRF | **v3.2.0**: guided vote-journal recovery `{"kind":"wallet"\|"voter","expect_digest":"<64 hex>","confirm":true}`; wallet kind stops the staking daemon (fresh passphrase window required), voter kind needs no node (the app quiesces z0d + z0-voter around the request); returns the helper JSON and fresh probes |
| GET | `/api/autostake/status` | cookie | **v3.2.0 (approval mode only)**: automatic staking status (`run/autostake.json`, missing/corrupt → fail-closed off): `auto`, `auto_state` (`off\|waiting\|paused\|approval\|pending\|confirmed\|failed`), `state_label`, `reason`, `message`, `next_action`, `spending_locked`, `confirmed_new_bonds`, `confirmed_bond_values_atoms`, `history`, `pending`, `approval_required`, `fee_atoms`, `max_fee_atoms`, `remaining_after_atoms`, `prep_required`, `authorised`, `term`, `term_approved`, `background_permission` (always false), `locked_capability` (false), `threshold_atoms` 11000000000, `bond_atoms` 10000000000, `fee_limit_z0`, short `wallet_identity`; fails closed on wallet-identity mismatch or pending recovery; queues one durable proposal (never signs); reconciles unresolved intents against the cached bonds list |
| POST | `/api/autostake/enable` | cookie+CSRF | **v3.2.0**: owner opt-in `{"term":"open","max_fee_atoms":N,"max_fee_z0":"0.01"}`; requires the fresh-auth window; binds to the stable wallet identity (`run/wallet.identity`); fee limit capped at 10 Z0; persists `run/autostake.json` (0600); returns the status |
| POST | `/api/autostake/fee` | cookie+CSRF | **v3.2.0**: update the approved fee limit only (`max_fee_atoms`/`max_fee_z0`, must agree, ≤ 10 Z0); requires the fresh-auth window; identity mismatch fails closed; returns the status |
| POST | `/api/autostake/disable` | cookie+CSRF | **v3.2.0**: revoke automatic staking immediately (always allowed; no fresh auth; cancels a Proposed proposal, stops approved-but-not-broadcast intents, keeps broadcast intents only for reconciliation; no signature) |
| POST | `/api/autostake/approve/prepare` | cookie+CSRF | **v3.2.0 Phase 3**: requires the fresh-auth window and an unlocked wallet; ensures one durable proposal, runs the read-only patch-11 stake dry-run (`stake --amount 100 --max-bonds 1 --fee 0 --send-fee 0 --max-fee-atoms <owner limit> --dry-run --plan-json run/autostake.plan.json --result-json run/autostake.result.json`; server-fixed paths, nothing signed), validates the plan JSON strictly (100 Z0 bond, same-wallet preparation inputs/fees/floor/change, total fee ≤ owner fee limit, no queue) and records the full approval fields + `run_id`/`plan_digest` in `run/autostake.prepared.json`; `allow_preparation` is informational only (same-wallet preparation is planned when required; no external payment); returns `{ok,intent_id,run_id,plan,plan_digest,chain,bond_atoms,bond_fee_atoms,send_fee_atoms,total_fee_atoms,total_fee_z0,fee_limit_atoms,prep_required,prep_input_count,prep_input_atoms[],prep_inputs[],prep_input_total_atoms,prep_to_self_atoms,prep_payment_fee_atoms,prep_fee_floor_atoms,prep_change_atoms,merge_count,merge_fee_atoms,merge_fee_floor_atoms,merge_input_total_atoms,remaining_after_atoms,notes_after_atoms[],owner_confirmed_fee_required,can_commit,preview_changed,fee_disclosure,disclosure_text,approval_required,fresh_auth_required,dry_run}` (plan `.prep` adds `fee_atoms`,`fee_floor_atoms`,`merge_count`,`merge_fee_atoms`,`merge_input_total_atoms`,`inputs_hash`) |
| POST | `/api/autostake/approve/commit` | cookie+CSRF | **v3.2.0 Phase 3**: requires the fresh-auth window and an unlocked wallet; body `{owner_confirmed_fee?,run_id?,allow_preparation?}` — client `fee`/`send_fee`/`max_fee_atoms`/paths are rejected; `owner_confirmed_fee:true` is required whenever total fee > 0 (or disclosure text is non-empty); re-plans read-only on current state and requires the full approval fields + plan digest + tip to match the prepared sidecar (any change → `inputs changed; fresh authentication and confirmation required`); persists the durable Submitting intent + baseline + starting marker, clears any stale result, then runs the normal wallet stake job with the exact approved values and server paths (`--fee 0 --send-fee 0 --max-fee-atoms <approved total> --plan-json run/autostake.commit.plan.json --result-json run/autostake.result.json`; the CLI enforces the cap before every proof and writes the result through); the watcher classifies the result JSON (bond submitted → Pending; prep paid/no bond → PrepPaid `prep_paid_bond_missing`; clean pre-broadcast refusal → Failed; missing/malformed/digest mismatch/timeout → Unknown; stdout tokens never decide), relocks after the job; returns `{ok,intent_id,job_id,run_id,plan_digest,total_fee_atoms,total_fee_z0,max_fee_atoms,fee_limit_atoms,bond_fee_atoms,send_fee_atoms,prep_required,prep_fee_atoms,prep_to_self_atoms,prep_change_atoms,prep_input_count,prep_input_atoms[],prep_inputs_hash,merge_count,merge_fee_atoms,remaining_after_atoms,plan,confirmed:false,state}` |
| POST | `/api/autostake/cancel` | cookie+CSRF | **v3.2.0**: cancel a Proposed/Stopped proposal only (always allowed; no signature); returns the status plus `ok`, `cancelled` |
| POST | `/api/autostake/reconcile` | cookie+CSRF | **v3.2.0**: reconcile an unresolved intent against the cached bonds list and wallet state (exactly ONE new exact-100-Z0 bond index vs the baseline in a list fetched after approval confirms it once; two or more new bonds are ambiguous and stay Pending; otherwise Pending/Unknown is kept; a leftover Submitting intent with no running job/marker becomes Unknown); never broadcasts; returns the status |
| POST | `/api/autostake/dismiss` | cookie+CSRF | **v3.2.0 Phase 3**: body `{intent_id,confirm:true,stop_after_prep?}`; requires the fresh-auth window; server computes dismissal evidence: fresh cached bonds list (at ≥ approval, baseline known) shows ZERO new 100 Z0 bond indices AND (complete result JSON says `submitted:false` with no bond, or a clean `error_before_submit`, or an unconfirmed creation's deadline `reference_height + payment_window + 1` is past at the node tip and the commitment is not in `getstakepool`); otherwise refused with the exact reason. Only Unknown/PrepPaid intents may be dismissed; appends a history entry (`dismissed` or `failed`) disclosing prep/merge/bond payment ids and fees paid, clears the pending intent, never changes automatic-staking settings unless `stop_after_prep`; a late matching bond is surfaced as `late_bond` rather than double counted; returns the status plus `ok:true,dismissed,dismissed_intent_id,dismissed_state` |
| GET | `/api/watch/status` | cookie | **v3.2.0**: live balances while locked (read-only full view key; settings `run/watch.json`, device snapshot `run/watch.snapshot.json`, never the view key): `ok`, `watch`, `auto`, `fallback_seconds`, `alerts`, `spending_locked`, `screen_locked`, `balance_state` (`live\|stale\|unavailable\|cached`), `indicator` (`green\|yellow\|red`), `status_text`, `eye_open`, `balance_eligible`, `stale`, exact-integer `spendable_atoms`/`immature_atoms`/`bonded_atoms`/`total_atoms`/`bond_count`/`pending_change_atoms`/`pending_out_atoms`/`deposits_atoms`/`mining_rewards_atoms`/`staking_rewards_atoms` (null unless Live), `scan_height`, `node_height`, `last_success_at`, `stale_reason`, `view_level`, `snapshot_missing` (true when no scanner snapshot file exists yet; false when present, valid or unreadable), `fields:[{field,source}]`, `permission` (default `unknown`, never fabricated as `granted`); the snapshot parser fails closed (complete ledger fields, non-empty tip hashes, non-zero heights, `snapshot_at <= now`; any missing/invalid field → unavailable/red); identity mismatch fails closed. **v3.2.0 Phase 1 additive**: honest bond provenance `bonds_known`, `bonds_source` (`verified_cache\|unknown\|unavailable`), `bond_cache_at`, `bond_cache_height` (from the optional snapshot `bonds_known`/`bond_cache_at`/`bond_cache_height`; a legacy snapshot without `bonds_known` keeps bonds known, while `bonds_known:false` withholds `bonded_atoms`/`bond_count`/`staking_rewards_atoms`/`total_atoms` — never shown as zero — and marks those `fields` sources `unavailable`); optional recent history `transfers:[{type,direction,kind,amount_atoms,fee_atoms,height,confirmations,final,spent}]` (from the optional snapshot `transfers` array, ≤100 entries, malformed entries skipped, strings sanitized to `[a-z0-9_-]` tokens, exact integer atoms, no address/txid/memo; empty unless Live) and optional unclaimed reward-account diagnostics `rewards:{supported,registered,claimable_atoms,total_atoms}\|null` (from the optional snapshot `rewards` object; null unless Live) |
| POST | `/api/watch/enable` | cookie+CSRF | **v3.2.0**: owner opt-in `{"fallback_seconds":60}` (clamped 30–600); requires the fresh-auth window; binds the enrolment to the wallet identity; persists `run/watch.json` (0600); returns the watch status plus `scanner_ready` (false until the Android side enrols the sealed view material) and an explanatory `notice`; the view key is never accepted through the API |
| POST | `/api/watch/enroll` | cookie+CSRF+unlocked | **v3.2.0 Phase 1**: enrol the isolated read-only live-balance scanner; body `{"passphrase":"<64 lowercase hex>","fallback_seconds":N?}` where `passphrase` is the NEW watch-only wallet's passphrase generated on the device (never the signing wallet's passphrase) and `fallback_seconds` is clamped 30–600 (default 60); requires the fresh-auth window and an unlocked full-mode wallet; refuses before touching any file when the passphrase shape is invalid, the wallet is not in full mode, the wallet/identity is missing, a wallet job is busy, a vote-journal recovery is in flight, the staking daemon is starting, or an update is pending; birthday = `run/wallet.birthday` (written 0600 by a successful `create`/`restore`) else the hot wallet's lowest incoming transfer height − 1, else (empty history) the hot wallet's OWN persisted scan tip (`result.height` of `get_transfers`), clamped to 1..min(wallet tip, node height); an unavailable hot RPC refuses with "unlock the wallet first" and an empty history without a wallet tip refuses rather than guessing node height (a node-height birthday could skip notes the hot wallet has not scanned yet); wipes previous `data/watch/z0-wallet.json`/tmp files/`run/watch.snapshot.json`/`run/watch.scan.json`/`run/watch-rpc-token` (never `run/watch.sealed`); exports the FULL view key with `z0-wallet export-view-key --full` into a 0600 `run/secrets` temp (hot passphrase only in that child's environment) and creates `data/watch/z0-wallet.json` with `z0-wallet create-watch --birthday B` (child environment without `Z0_WALLET_PASSPHRASE`, `Z0_RESTORE_PHRASE` or `Z0_WALLET_FILE`); verifies the watch-wallet public header (v2 format, salt, network = node network); temp secrets are always deleted (including any `viewkey-*.tmp-<childpid>` sibling and dead-child temps on sweep), the busy slot released and the hot RPC restored; a stale `bound_identity` from a previous wallet is cleared while watch=false so the following enable can bind the current identity; returns `{ok,identity,wallet_fingerprint,birthday,view_level:"full",fallback_seconds,scanner_ready,watch}` (`scanner_ready` means the watch material/sealed view material exists, not that a snapshot has been produced yet) and never the view key or either passphrase |
| POST | `/api/watch/fallback` | cookie+CSRF | **v3.2.0**: change the fallback scan interval `{"fallback_seconds":N}` (clamped 30–600); requires the fresh-auth window; updates through `enable_watch` when watching is enabled, otherwise stores the normalized interval without enabling; returns the status |
| POST | `/api/watch/disable` | cookie+CSRF | **v3.2.0**: revoke live-balance monitoring immediately (always allowed); disables `run/watch.json`, wipes `run/watch.snapshot.json`, records `secret_accessible:false`; `run/watch.sealed` is owned by the Android ViewVault and not deleted here |
| GET | `/api/alerts/status` | cookie | **v3.2.0**: wallet alert settings and redacted in-app history (`run/alerts.json`): `ok`, `notifications`, `permission` (`granted\|denied\|unknown`), `system_blocked`, `system_notifications_blocked` (additive alias equal to `system_blocked`, the acceptance-contract field name), `unique_event_count`, `duplicates`, `history:[{id,kind,title,body,at}]` (generic public title/body per kind; no amount/address/txid), `system_alerts`. **v3.2.0 Phase 2** (alert engine, `run/alerts.json` version 2, 0600, written atomically under the staking/watch file lock): the route first runs the alert engine tick (detects incoming payments, mining/staking rewards received and matured from consecutive Live canonical watch snapshots with increasing `scan_height`; automatic-staking proposal/confirmed/failed from the durable `run/autostake.json`; monitoring interruption/recovery — red immediately, yellow after 600 s, once per episode; silent baseline on enable/corrupt state; bounded outbox 256 / history 200 / seen 512) and then adds `categories` (10 canonical kind toggles), `acked_seq`, `outbox_seq`, `pending` (deliverable unacked events; 0 while the master switch is off), `last_event_at`, `baseline_pending`, `monitor_state` (`off\|live\|down`), `permission_at`. History stays generic: never an amount (the `amount_z0` display string lives only in the 0600 state file and the token-authenticated outbox route) |
| POST | `/api/alerts/settings` | cookie+CSRF | **v3.2.0**: `{"notifications":true\|false}`; enabling requires the fresh-auth window, disabling is always allowed; persists `run/alerts.json` (0600) preserving history/permission; returns the alerts status. **v3.2.0 Phase 2**: body `{"notifications"?:bool, "categories"?:{"<kind>":bool, ...}}` (at least one field; keys must be the 10 canonical kind strings, unknown keys / non-boolean values rejected); `notifications:true` still requires the fresh-auth window, `false` and category toggles are always allowed (categories are stored inert while the master switch is off); turning the master switch off — or on from off — resets the detection baseline (silent baseline on the next tick) while the outbox, history, seen ids, sequence and ack cursor are preserved; writes version 2 and returns the alerts status |
| GET | `/api/alerts/outbox` | cookie | **v3.2.0 Phase 2**: Android delivery poll `?after=<seq>&limit=<n>` (`after` = non-negative integer, default 0, invalid → `{"error":"after must be a non-negative integer"}`; `limit` default 16, clamped 1..=64). Runs the alert engine tick first — which also evaluates/queues/reconciles automatic staking so a warranted 100 Z0 proposal is detected with no UI open — then returns `ok`, `seq`, `after`, `limit`, `notifications`, `categories`, `permission`, `system_blocked`, `acked_seq`, `trimmed_below` (oldest retained outbox seq, `seq+1` when empty; a cursor below `trimmed_below-1` missed trimmed events), `more`, `events:[{seq,id,kind,at,amount_z0}]` (deliverable entries with `seq > after` and an enabled category, ascending, ≤ `limit`; master switch off → `events:[]`, `more:false`, `seq` unchanged). `amount_z0` is the only potentially sensitive value and goes only to the token-authenticated loopback caller; never an address, txid or detail text. Stable dedupe ids: `<kind>:<height>:<16 hex fnv1a64>` (opaque, ledger-derived), `autostake_proposal:intent:<id>`, `bond_confirmed:intent:<id>`, `bond_failed:intent:<id>`, `monitor_failed:<episode>:<reason_code>`, `monitor_recovered:<episode>` |
| POST | `/api/alerts/ack` | cookie+CSRF | **v3.2.0 Phase 2**: Android delivery acknowledgement + permission report `{acked_seq?:int 0..=1000000000, delivered?:[int] (≤128 entries), permission?:"granted"\|"denied"\|"unknown", system_blocked?:bool, duplicates?:int 0..=1000}` (bounded; invalid fields → error). No fresh-auth window (watermark/telemetry only, no signing or wallet access). Idempotent: `acked_seq = max(old, min(acked_seq, seq))`, unique delivered seqs in `(old, new]` increment `system_alerts`, replayed delivered seqs `<= old` and the reported `duplicates` increment `duplicates`; records the permission/blocked report even while the master switch is off; persists `run/alerts.json` (0600); returns `{ok,acked_seq,seq,system_alerts,duplicates}` |
| GET | `/api/storage/forecast` | cookie | **v3.2.0**: Storage Saver contract JSON (`phase`, `measured_gb_day`, `logical_gb_day`, `eligibility`, `remaining_blocks`, `days_to_eligibility`, `extra_gb`, `free_after_gb`, `model_label`, `projected_mb_day`, `projected_30d_gb`, `reserve_warning`, `reclaim_warning`, `cutoff`, `unconditional_days_left`, `assumes_reclaimed`, `eligible_now`, `substituted_model_for_measurement`); identical to `/api/status` → `storage_saver.forecast.contract` |

`GET /api/status` additionally carries the additive `watch` and `alerts` objects (same shapes as
the two status routes above) and `storage_saver.forecast.contract`. Automatic staking never signs
while spending is locked: unattended bond-only signing is not available and restricted mode stays
disabled.

Count: 64 `match` arms in `handle()` (61 under `/api/`, 3 pages/assets) plus the `POST /login`
and `GET /logout` handlers above. The five previously undocumented legacy/live routes called out
by the audit are `/api/walletjob`, `/api/wallet/logs`, `/api/settings/lock_minutes`, `/api/qr` and
`/api/onboarding/reset`. The 19 v3.2.0 additional-scope routes (`/api/autostake/*`,
`/api/watch/*`, `/api/alerts/*`, `/api/storage/forecast`) sit behind the same loopback session
cookie and CSRF checks: the release-checks work added 15, Phase 1 adds `POST /api/watch/enroll`,
Phase 2 adds `GET /api/alerts/outbox` and `POST /api/alerts/ack`, and Phase 3 adds
`POST /api/autostake/dismiss`.

Android consumer of the Phase 2 routes: `NodeService`'s `z0-alerts` poller thread polls
`GET /api/alerts/outbox?after=<cursor>&limit=16` with the `run/dashboard-token` cookie, posts
notifications through `WalletAlerts` (policy in `WalletAlertsPolicy.deliver`) and acknowledges
with `POST /api/alerts/ack` (cookie + `X-Z0-CSRF`, the CSRF token cached in memory and refreshed
once on 403) whenever it delivered something, the cursor or the permission/blocked state changed,
or the 60 s heartbeat is due. A notification tap opens `DashboardActivity` with the
`z0_open_alerts` boolean extra (`EXTRA_OPEN_ALERTS`), which routes the page to
`#/settings/alerts` only after the dashboard lock (if enabled) is dismissed. The
wallet-notifications card's `#alertsBlocked` banner actions use the existing bridge methods
`requestNotifications()` and `openSecuritySettings()`; no new bridge method was added in Phase 2.

## Native bridge (`window.Z0Native`)

`DashboardActivity` injects `window.Z0Native` only into the loopback dashboard page it loads
(`http://127.0.0.1:8080`); navigation to any non-loopback URL is blocked. The 32 @JavascriptInterface bridge methods are listed below.
The 18 void methods report their result asynchronously through
`window.z0NativeCb(op, ok, data)` via `evaluateJavascript`. The 14 boolean/String-returning
methods — `secureStoreAvailable()`, `hasSealed()`, `sealedFormat()`, `deviceSecure()`,
`scannerAvailable()`, `permissionStatus()`, `appUpdateSupported()`, `appUpdatePending()`,
`discardAppUpdate()`, `isFreshForRestore()`, `recoverVoteJournal(kind, expectDigest)`,
`preflightVoteJournal(kind)`, `watchEnrol(fallbackSeconds)` and `watchRevoke()` —
return their value synchronously to the page (for example `Z0Native.appUpdatePending()` returns
the JSON string directly). Methods marked "uncalled" are not referenced by any shipped web page
and are kept as compatibility helpers.

| # | Method | Called by the page | Purpose |
|---|---|---|---|
| 1 | `secureStoreAvailable()` | no (uncalled) | whether the Android Keystore sealed-passphrase store is usable on this device |
| 2 | `hasSealed()` | yes | whether a sealed passphrase file exists |
| 3 | `sealedFormat()` | yes | sealed format tag (`v1`, `v2` or empty) |
| 4 | `deviceSecure()` | yes | whether a device screen lock is configured |
| 5 | `scannerAvailable()` | yes | whether QR scanning is available |
| 6 | `sealPassphrase(pass)` | yes | seal the wallet passphrase with the auth-bound Keystore key (Keyguard prompt) |
| 7 | `unsealPassphrase()` | yes | unseal after a device-credential confirmation (single-use) |
| 8 | `forgetPassphrase()` | yes | delete the sealed passphrase and its keys |
| 9 | `scanQr(field)` | yes | launch the ZXing camera scanner (`QrScanActivity`) |
| 10 | `recoverAccess()` | yes (classic login page) | "Forgot access token?" step 1: device credential before token recovery |
| 11 | `recoverToken()` | yes | step 2: return the dashboard token once after the device lock |
| 12 | `permissionStatus()` | yes | notification / battery-optimisation permission status JSON |
| 13 | `requestNotifications()` | yes | request the Android 13+ notification permission |
| 14 | `requestBatteryExemption()` | yes | open the battery-optimisation exemption prompt |
| 15 | `openSecuritySettings()` | yes | open Android security settings |
| 16 | `stopAllServices()` | yes | send `ACTION_STOP` to `NodeService` (Stop all services) |
| 17 | `appUpdateSupported()` | no (uncalled) | always true in the Android app; compatibility helper |
| 18 | `openNodeScreen()` | yes | open the native Node screen (`MainActivity`) |
| 19 | `downloadAppUpdate(apkUrl, shaUrl, apkName)` | yes | download + verify (SHA-256, package, newer versionCode, same signers) the app-update APK; progress/result via `z0NativeCb("appUpdate", …)` |
| 20 | `installAppUpdate()` | yes | install guard (busy probe, update-pending marker, re-checks) then hand the verified APK to Android's PackageInstaller; result via `z0NativeCb("appUpdateInstall", …)` |
| 21 | `appUpdatePending()` | yes (v3.1.0) | re-validate the verified update on disk after a reload; returns `{"pending":true,…}` or `{"pending":false}` (stale files deleted) |
| 22 | `discardAppUpdate()` | yes (v3.1.0) | delete the stored verified update files (source/release changed, or cleanup) |
| 23 | `isFreshForRestore()` | no (uncalled) | whether the installation is fresh (restore allowed); compatibility helper |
| 24 | `exportAppBackup(pass)` | yes | encrypted full-app backup export (device lock + wallet gate, SAF create-document picker) |
| 25 | `importAppBackup(pass)` | yes | restore an encrypted backup on a fresh installation (SAF open-document picker) |
| 26 | `activateRestoredSigning()` | yes | confirm the previous device is retired (device credential) and enable signing after a restore |
| 27 | `copySensitive(text, label)` | yes | copy a one-time secret to the clipboard with `EXTRA_IS_SENSITIVE` (Android 13+) and a 45 s auto-clear |
| 28 | `setSensitiveScreen(on)` | yes | enable/disable `FLAG_SECURE` while a one-time secret overlay is on screen |
| 29 | `recoverVoteJournal(kind, expectDigest)` | yes (v3.2.0) | guided vote-journal recovery (`kind` `wallet` or `voter`): typed pre-check on a fresh authenticated `/api/status`, reviewed-digest match, Keyguard device-credential prompt (`REQ_RECOVERY_CRED`), post-prompt re-check, then `POST /api/wallet/vote-journal/recover` with the per-process `X-Z0-CSRF` token and the device-token cookie (voter kind: `NodeService.quiesceForVoterRecovery()` stops z0d + z0-voter around the POST and `resumeAfterRestore(true)` runs in `finally`). Called on the WebView's JavaBridge thread (never the UI thread); it waits there (bounded) for the prompt result and the recovery worker and returns the final JSON to the page — the endpoint's reply, or a local `{"ok":false,"error":<short reason>,"code":<machine code>}` when refused (nothing is written) — and also reports the same JSON through `z0NativeCb("voteJournalRecover", ok, json)` |
| 30 | `preflightVoteJournal(kind)` | yes (v3.2.0) | read-only prepare preflight: authenticated `POST /api/wallet/vote-journal/prepare` `{"kind":"wallet"\|"voter"}` with the CSRF token and device-token cookie; returns the dashboard JSON synchronously (or `{"ok":false,"error":…,"code":…}` when the dashboard is unreachable). The forced-refresh `POST /api/wallet/vote-journal/status {"refresh":true}` is called directly by the page through `api("POST", …)` (CSRF from the page meta tag), so no extra bridge method exists for it |
| 31 | `watchEnrol(fallbackSeconds)` | yes (v3.2.0 Phase 1) | live-balance enrolment (single-flight, synchronous String return on the WebView JavaBridge thread, `z0NativeCb("watchEnrol", ok, json)` too). Validates `fallbackSeconds` 30–600 (default 60), generates the NEW watch-only wallet's passphrase in Java (32 `SecureRandom` bytes, 64 lowercase hex; never the signing wallet's passphrase and never sent to the page), POSTs `{"passphrase":"<64 hex>","fallback_seconds":N}` to `POST /api/watch/enroll` with the device-token cookie and per-process `X-Z0-CSRF` header (byte body, 180 s read timeout; the response never contains the passphrase), seals `{"v":1,"kind":"watch-wallet-passphrase","pass":"<64 hex>","identity":"<z0w1:…>","fingerprint":"…"}` into `run/watch.sealed` with `ViewVault.seal`, POSTs `POST /api/watch/enable {"fallback_seconds":N}` and calls `NodeService.watchWake()`. Every buffer (`rnd`, passphrase hex, request body, plaintext) is zeroized; the passphrase is never logged, returned or reported in `z0NativeCb`. Any failure after sealing (including `reauth required` from enable) wipes the seal (`ViewVault.wipe`), best-effort POSTs `/api/watch/disable` and returns `{"ok":false,"code":"reauth_required"\|"enroll_failed"\|"dashboard_unavailable"\|"invalid_fallback","error":"<short, no secrets>"}` (the page confirms again and retries once on `reauth_required`). Returns `{"ok":true,"watch":true,"scanner_ready":true,"fallback_seconds":N,"wallet_fingerprint":"…"}` |
| 32 | `watchRevoke()` | yes (v3.2.0 Phase 1) | live-balance revocation (refused with `code:"busy"` while an enrolment is in flight): POSTs `POST /api/watch/disable "{}"` (cookie + CSRF; always allowed), wipes the sealed secret (`ViewVault.wipe`), calls `NodeService.watchWipe()` (stops the watch-only rpc and deletes its material) plus a local file wipe of `data/watch/z0-wallet.json`/tmp files, `run/watch-rpc-token`, `run/watch.scan.json`, `run/watch.snapshot.json` and `run/secrets/watchrpc-*`, then `NodeService.watchWake()`. The local wipe always runs, even when the loopback dashboard is unreachable (then returns `{"ok":false,"code":"revoke_partial","error":…}` and the page falls back to `POST /api/watch/disable`); on success returns `{"ok":true,"watch":false,"scanner_ready":false}` and reports `z0NativeCb("watchRevoke", ok, json)` |

Method names and count are checked against `DashboardActivity.java` (the `@JavascriptInterface`
annotations) by `tests/host/test_android_hardening.sh`; the route table is checked against the
`("GET"|"POST", "/…")` arms of `dashboard/src/main.rs`.
