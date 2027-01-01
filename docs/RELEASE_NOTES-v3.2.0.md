# Gabara Z0 Android v3.2.0 — release notes (local candidate, not published)

> **Status: local candidate on branch `feat/v3.2.0`; nothing pushed, tagged, published or
> installed.** Target: app **3.2.0 (versionCode 35)**, package `com.gabara.z0node`, embedded core
> **Z0 v3.0.2** (upstream commit `634501b2083c47bebe2b03067f4345696a4d50fe`) with the ten
> client-side patches plus `miner-parent-watch` on z0-Miner v1.0.0 — no consensus change. Public
> downloads, the release tag and the published v3.1.0 records remain untouched until the owner
> approves publication; production signing is performed only after the acceptance review.

## Highlights

### 1. Automatic attestations: guided recovery for a voting history from another device

Since v3.1.0 each vote journal carries the hash of the device that wrote it. A journal copied
from another device (for example a desktop `z0-wallet.votes` placed in the Android data
directory) is refused — correctly — with *"was made on another machine; a copy must not vote"*,
and the staking daemon stops. v3.2.0 replaces that dead end with a guided, history-preserving
recovery:

- **Wallet and Staking & Voting** show **Automatic attestations stopped** — *"This wallet's
  voting history belongs to another device. Confirm the previous signer has stopped before
  reviewing recovery."* — with **Review recovery**, **View redacted details** and **Cancel**.
  The banner comes from a read-only typed probe of the journal, never from log or error text.
- **Review recovery** explains what changes and what does not, and checks: device credential;
  unlocked wallet + fresh passphrase (wallet journal); the checkbox that the previous signer has
  stopped and automatic restart mechanisms are retired (closing a window is not enough); a
  **verified current backup** (export an app backup; v3.2.0 writes `run/backup.last.json` with a
  SHA-256 of every exported file); a synced node on the right chain; writers stopped.
- The helper archives the original journal **byte-for-byte** as `<journal>.old` (never
  overwriting a different archive), writes a new journal with a fresh random installation id on
  this device, the same chain, the same floor and every record in order, stages and validates it,
  renames atomically and reads it back. It is resumable after a crash at any step and repeated
  taps are idempotent (*already migrated*).
- It **refuses** damaged, double/surround-voting, below-floor, wrong-format/chain, unconfirmed,
  untagged (legacy), wrong-wallet/wrong-voter, stale (behind the chain) or pre-existing-archive
  histories with a short code and a safe next step — never a manual rename or copy.
- It never edits the host binding, never copies a machine id, never bypasses registration and
  never starts an empty journal; it signs nothing and holds no spending keys (the wallet is
  opened read-only; a legacy format-1 wallet file is refused, not rewritten).
- **After recovery**: the new installation uses new voting session keys; the previous
  installation's key for the current key period remains the registered one until the next
  registration window (the daemon reports *not registered by this installation* for that period
  and votes nothing); carried bond-tagged records keep refusing double/surround votes across
  installations. **No reward is promised** — epochs without an attestation or vote earn nothing.
  The wallet balance is marked cached until the next successful scan. The status card separates
  bond status, spending lock, node health, voter status, daemon health (running process vs
  registration pending vs attested this epoch) and signing eligibility. Use **Start automatic
  attestations** when ready (fresh passphrase; this locks spending and blocks sends while
  restricted attestation continues).
- For the voter journal the app briefly stops `z0d` and `z0-voter` while the helper writes
  (the dashboard stays up) and resumes the node service afterwards.
- Advanced/desktop use: `z0-wallet vote-journal-status` (read-only typed probe) and
  `z0-wallet vote-journal-migrate` (same helper; JSON output; exit 0 only on success). See
  `docs/RECOVERY.md` section 5c.

### 2. Storage Saver: truthful retention phase and forecast

- One readable summary per Storage Saver surface with expandable details; the duplicated
  retention explanations are gone; irreversible pruning/reorg warnings remain visible; the
  chosen profile (seven-day Saver default), cache limit and stop reserve are unchanged and
  nothing is changed automatically.
- The dashboard now derives the retention **phase** from the running policy, the stored
  full-proof records, the local height, reorg base, compiled checkpoint and measured telemetry:
  *Saver enabled*, *Filling retention window*, *Eligible for pruning*, *Reclaiming space*,
  *Steady growth measured*, *Paused or blocked*, *Insufficient data*. Network finality is shown
  separately. A **0 B prune report is normal while the window is still filling**.
- It shows measured allocated growth with its window, logical growth, free space, estimated
  additional fill, projected free space at fill end, estimated eligibility height/time, the
  post-fill projection and — once a real post-fill window exists — the measured post-fill rate.
  App-wide and chain-only figures are separate; allocation difference, prune-reported bytes and
  one-time cache compaction are never added together.
- The linear "estimated lifespan" headline is replaced by **estimated time to the configured
  stop reserve**, accounting for the post-fill rate. If free space (or projected free space at
  fill end) reaches the reserve first, an immediate warning is shown. When no trustworthy
  post-fill rate exists yet, the UI says so and shows the old constant-rate figure only as a
  clearly labelled scenario — not an expiry date.
- Example (the owner's device in the filling phase, used as a synthetic regression fixture):
  tip 57,793, depth 20,160, first full-proof record 53,001, free 75.0 GB, reserve 5.37 GB,
  6.63 GB/day measured over 355 min, 0 B prune-reported → records are eligible at tip 73,161
  (15,368 blocks ≈ 5.34 days at 30 s); the fill adds ≈ 35.4 GB leaving ≈ 39.6 GB free; the
  post-fill rate is not yet measurable and the 10.5-day constant-rate figure is labelled as a
  scenario only.
- Further savings investigations are separate and do not change validation or retention rules.

### 3. Embedded core: official Z0 v3.0.2

- `native/z0` moves from v3.0.1 (`db20455`) to **v3.0.2** (tag `v3.0.2` → commit
  `634501b2083c47bebe2b03067f4345696a4d50fe`; 51 files changed, including the compiled
  assume-valid checkpoint `main.bin` extended to **56,400** blocks).
- Checkpoints are a superset of v3.0.1's, so existing restart data is reused without a first
  replay; peers, sync and wallet behaviour follow upstream v3.0.2. No consensus change; the app
  keeps its own local proof verification and does not adopt desktop-only behaviours (public-node
  fallback, snapshot auto-download, desktop file replacement).
- All ten Android patches and `miner-parent-watch` re-checked on the v3.0.2 source and apply
  unchanged (the extended journal-safety patch applies byte-identically).
- Pins updated: `Z0D_GIT_DESCRIBE=g634501b`, core version `3.0.2 (g634501b)`, `AssetSync`,
  `config/installed-releases.json` (`z0` → `v3.0.2`), dashboard compiled checkpoint 56,400. The
  app network bundle is unchanged (the 114 app files are byte-identical to the v3.0.2 release
  `network/`; three archive metadata files are not read by `z0d`).
- z0-Miner stays pinned at v1.0.0; z0-Wallet v3.0.2 is a desktop GUI release and is reported
  for review without changing the app's v3.0.1 desktop-reference inventory pin.

### 4. Five themes: Original Dark, Original Light, Eclipse, Nineveh, Kyoto

- **Settings → Appearance → Theme** offers the two original designs (unchanged; Dark stays the
  default) plus three illustrated themes from the Gabara Z0 Theme Kit: **Eclipse** (dark nebula
  with the large realistic eye in the overview hero), **Nineveh** (sunset walls and palms) and
  **Kyoto** (paper, red sun, pines). Preview cards and theme backgrounds are drawn locally in
  the page — no external assets, fonts, network requests or tracking; preview data never
  leaves the app.
- Switching is immediate and persists in the existing dashboard preferences cookie across
  restarts and upgrades; an unknown stored value falls back to dark. The top-bar toggle keeps
  alternating between the original Dark and Light base designs.
- The Eclipse eye is the same procedural iris/lash renderer at a sharper scale for the large
  hero, decorative only, and only a confirmed unlocked spending session opens it; it closes for
  a spending lock, attestation-only mode, unknown state, disconnect and backgrounding, waits for
  fresh status on return, respects reduced motion and low-power settings and runs no idle
  animation. The other four themes keep the original small status eye. Text alternatives and
  the accessible state label are unchanged.
- Nineveh status colours were adjusted so chips, status text and operation cards meet WCAG AA
  contrast on their actual backgrounds; the other four themes were re-measured. The theme code
  is self-contained (no fetch/XHR/WebSocket/Image/eval/storage or timers) and is covered by
  static hardening pins and new self-test steps.

### 5. CI failures from the v3.1.0 publication run resolved

- **Android hardening contract (65 failures on the Ubuntu runner):** a harness race, not failing
  contracts — `grep -q` closed its pipe at the first match, the producer then died with SIGPIPE
  and `set -o pipefail` reported the pipeline as failed for large method bodies. The harness now
  uses pipe-draining matchers and awk loops that read to EOF (`line_of` is pure bash); every
  assertion is unchanged. Verified on Windows Git Bash and on Linux (Docker, mawk): 1472 passed,
  0 failed on both.
- **Native storage pruning test (`a_store_that_cannot_punch_holes_is_not_rewritten`, 8 vs 12):**
  a wrong test expectation in a unix-only test — with prune depth 4 at tip 12 the cutoff is
  `tip − depth = 8`, so 8 records are rewritten, not 12. The expectation is corrected with a
  comment; production pruning code is unchanged and nothing is relaxed.

## Upgrade and compatibility

- Upgrading in place from v3.0.3 or v3.1.0 keeps the wallet, transaction history, voter key,
  voting journals, staking keystore and journals, settings, encryption, bonds, rewards, node
  watchdogs, Storage Saver state and the in-app updater. The core update requires no replay of
  already-verified blocks.
- Backup before updating (**Settings → Backup & recovery → Export app backup**). Exports made
  with v3.2.0 also write `run/backup.last.json`, which the guided recovery uses to confirm the
  backup is current.
- Your existing Light/Dark choice keeps working; older builds ignore the three new theme names
  and fall back to Dark (forward-only preference).
- The live tablet and the owner's desktop wallet were not touched while preparing this
  candidate; device acceptance checks are listed in the engineering report.

## Verification summary (local candidate)

- Native: ten-patch stack on v3.0.2 applies cleanly; Docker rust:1.96 test list including
  `vote_recovery` (14) and `vote_journal_recovery` (3) — see the engineering report for the
  final counts and the storage pruning target on Linux.
- Dashboard Rust (Windows / Linux Docker), Java host checks, UI self-test (five themes, guided
  recovery and Storage Saver steps), Android hardening contract, API smoke test, update tooling
  tests, secret/privacy scan, isolated upgrade simulations and two clean builds: recorded in
  `v320` engineering report with exact counts.
