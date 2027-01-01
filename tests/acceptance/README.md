# v3.2.0 release-checks acceptance harness (test-only)

This folder holds the **test-only** harness that connects the owner's v3.2.0 release-checks package
(the implementation brief, `TESTING.md`, the 62-case `inputs-approval.json` /
`inputs-restricted.json` inputs and the `check.py` comparator) to the production v3.2.0 code. It
is a development and verification tool: **nothing here is compiled into the Android APK or the
production dashboard**, the app has no acceptance mode, and no test-only endpoint exists in the
shipped dashboard. The fixture server only exposes the `/__acc/*` routes and `/acceptance.js`
when it is explicitly started with `ACC_MODE=1`; without that variable its behaviour is unchanged.

Everything here runs on a **synthetic offline chain** with synthetic wallets, txids and
passphrases. It never holds real keys, addresses or funds, never touches a live wallet, device,
ADB, signing key or the network, and never reads expected results from `check.py` while seeding,
driving or computing observations.

## Mode: approval

The harness implements the **approval** profile only. Unattended bond-only signing while spending
is locked is not supported by the native wallet in this candidate (the owner keys are sealed, the
restricted attestation key cannot spend and `z0-wallet-rpc` has no bond method or scoped
capability), so Automatic Staking works as an authenticated queue: one durable proposal while
locked, fresh owner authentication, refreshed preview and explicit confirmation per bond.
`background_permission` and `locked_capability` are always `false` and restricted mode stays
disabled until an independently reviewed bond-only signer exists. Never switch modes to obtain a
pass; an approval-mode result is disclosed as **owner-confirmed**, not unattended signing.

## Files

| File | Purpose |
|---|---|
| `acc_adapter.rs` | Test-only adapter. Includes the **production** policy modules from `dashboard/src/` through `#[path]` (`autobond.rs`, `viewwatch.rs`, `alerts.rs`, `forecast.rs`) unchanged, and adds a synthetic offline chain/ledger, synthetic wallet identity, synthetic txids and passphrase, and durable synthetic state under `tests/acceptance/run/` (overridable with `ACC_RUN_DIR` / `set_run_dir`). Public functions return JSON strings: `seed`, `auth_fresh` / `auth_cancel`, the `autostake_*`, `watch_*`, `alerts_*` and `storage_forecast` routes, `event`, `restart`, `runtime_json`, `status_patch_json`, `case`, `seed_keys` and `persistent_state_summary`. The synthetic ledger executes the plan returned by the production engine (bond exactly 100 Z0, same-wallet self-preparation only), records fees, preparation, broadcasts, restarts and reorgs, and persists state to disk across restarts. |
| `acc_selftest.rs` | Headless self-test driver (pure std). Drives **all 62 approval-mode cases** from `inputs-approval.json` through the adapter and the production modules, collects the API JSON and runtime facts derived only from the synthetic ledger/engine/monitor/alerts state, writes `acc_selftest_out.json`, and runs extra assertions (auth rejections, relock after each commit, persistence across a real file reload, concurrent commit and poll races, event idempotency, no external payments, reference-ledger equality). With `--oracle <contract.json>` it compares the collected `api`/`runtime` keys against the comparator's contract, read only after every case was driven. |
| `acc_selftest_out.json` | Generated output of `acc_selftest.rs` (do not hand-edit): harness metadata plus one entry per case with `api` and `runtime` values. The `ui` values and evidence paths are **not** produced here — they come from the browser-driven run below; these placeholders are not a complete submission. |
| `acceptance.js` | In-page browser driver (TEST-ONLY), injected by the fixture server when it runs with `ACC_MODE=1` and the page is opened with `?acceptance=1`. It drives the **real production dashboard** (`dashboard/src/ui.js`: all views and controls) in headless Chrome for the same 62 approval-mode cases, never reads expected results, seeds each case from its INPUT only (`POST /__acc/seed`), performs the owner gestures through the rendered UI controls, records the real API JSON (`/api/autostake/status`, `/api/watch/status`, `/api/alerts/status`, `/api/storage/forecast`), parses every `ui` value only from the visible rendered DOM, reads runtime facts from `GET /__acc/runtime`, posts raw artefacts to `POST /__acc/evidence` (`<case>/api.json`, `<case>/ui.txt`, `<case>/runtime.json`), then posts `observations.json` and `acceptance-report.json` and exposes the report in `<pre id="acceptanceReport">`. |
| `run_acceptance.sh` | Local runner (bash, Git Bash or WSL). Rebuilds the test-only fixture server with `ACC_MODE=1`, starts it on a loopback port in the assigned range (default 18146), drives headless Chrome through `run_acceptance.ps1`, and collects evidence under the evidence directory (default `tests/acceptance/out`, cleaned first). `--apk <path>` is required (its SHA-256 is recorded and checked); `--commit <40hex>` (default `git rev-parse HEAD`), `--port`, `--cdp`, `--inputs`, `--evidence`, `--run-dir`, `--timeout` are optional. When `ACC_CHECK_PY` names the owner's `check.py` (WSL path), it also runs `check.py --mode approval check observations.json <apk> <commit>` inside WSL Ubuntu. It never touches a live wallet, tablet, ADB, signing key or external network; only loopback ports 18140–18149 (fixture) and 9340–9349 (Chrome DevTools) are used. |
| `run_acceptance.ps1` | PowerShell CDP driver used by `run_acceptance.sh`: starts headless Chrome, opens `http://127.0.0.1:18146/?acceptance=1` (override with `-Url`/`-Port`), waits for `#acceptanceReport`, writes `report.json` and prints `ACCEPTANCE ok=… total=… passed=… failed=…` plus any errors/failed cases. |

## Build and run

From the repository root (Windows host, Git Bash; no external crates for the Rust parts):

### 1. Headless adapter self-test (API/runtime level)

```bash
rustc --edition 2021 tests/acceptance/acc_selftest.rs -o tests/acceptance/acc_selftest.exe
tests/acceptance/acc_selftest.exe --inputs <package>/inputs-approval.json --out tests/acceptance/acc_selftest_out.json
```

`--edition 2021` is required: the adapter includes `dashboard/src/forecast.rs`, which uses
edition-2021 `use FJ::*` imports that the 2015 edition rejects. The same applies to the fixture
server (`rustc --edition 2021 -O tests/ui/fixture_server.rs -o tests/ui/fixture_server.exe`).

Options: `--inputs <inputs-approval.json>` (also read from `ACC_INPUTS`), `--out <path>` (also
`ACC_OUT`), `--oracle <contract.json>`, `--no-write`. The run directory
`tests/acceptance/run/` is cleaned before seeding and after the run. Build outputs (`*.exe`) and
the transient `run/` and `out/` directories are local test artefacts.

### 2. Real-UI acceptance run (browser + evidence + owner comparator)

```bash
# optional: locate the owner's comparator (WSL path to check.py) so the run also executes it
export ACC_CHECK_PY=/path/inside/wsl/to/check.py
bash tests/acceptance/run_acceptance.sh \
    --apk <candidate.apk> \
    --commit <full-40-hex-git-commit> \
    --inputs <package>/inputs-approval.json \
    --evidence <evidence-dir>
```

What the runner does: passes `ACC_MODE=1`, `ACC_INPUTS`, `ACC_EVIDENCE_DIR`, `ACC_APK_SHA256` and
`ACC_COMMIT` to the test-only fixture server (which serves the production UI plus the test-only
`/acceptance.js` and `/__acc/{inputs,meta,seed,event,restart,runtime,evidence,observations,report}`
routes), opens the page with `?acceptance=1` in headless Chrome and lets `acceptance.js` drive
all 62 approval-mode cases. Evidence (per-case `api.json`, `ui.txt`, `runtime.json`, plus
`observations.json` and `acceptance-report.json`) is written under the evidence directory. The
default `--inputs` in `run_acceptance.sh` points at the owner's package when it sits next to the
repository; pass `--inputs` explicitly if it lives elsewhere.

The comparator can also be run by hand from the owner's Python package (Python 3.10+, no
third-party packages):

```bash
python check.py --mode approval selftest
python check.py --mode approval contract > contract_approval.json
python check.py --mode approval check <evidence-dir>/observations.json <candidate.apk> <full-40-hex-commit>
```

`check.py` verifies the supplied fields against the contract and checks the APK digest and
manifest; it cannot prove genuine execution by itself — review the raw evidence independently.
A comparator self-test pass is never an app test.

**Result for this candidate:** the verified run result, the comparator outcome and the evidence
path are recorded in the final v3.2.0 engineering report (with the candidate APK SHA-256 and Git
commit). No pass counts or hashes are claimed in this README.

## Observations and evidence format

The submission format is the one defined by the owner's `TESTING.md`. In summary:
`package` (`com.gabara.z0node`), `version` (`3.2.0`), `versionCode` (`36`), `apk_sha256` and
`commit` of the actual candidate, `isolated: true`, `synthetic: true`, `mode: "approval"`, and
`cases` covering every ID of the chosen inputs file. Each case carries separate `api`, `ui` and
`runtime` values plus relative evidence paths under the evidence directory
(`api_evidence`, `ui_evidence`, `runtime_evidence`). Amounts are exact integer atoms
(1 Z0 = 100,000,000 atoms), storage rates are two-place decimal strings in decimal GB/day. Never
put passphrases, view keys, live addresses or real wallet records in a report or an evidence
file.

## What this harness is and is not

- It **verifies the production policy modules and the real UI end to end against a synthetic
  chain**: the synthetic ledger stands in for an offline development chain and executes the plan
  returned by the production engine; view cases use an independent reference replay of the same
  synthetic ledger; the browser driver reads UI values from the rendered DOM and API/runtime
  values from the real routes and adapter.
- It **does not** prove real native `z0-wallet` / `z0d` dev-chain bond broadcast, real Android
  device behaviour or physical storage reclamation on Android. Those were exercised separately
  in Phase 4 on a local isolated x86_64 Android 16 emulator running the actual ARM64 APK against
  a local synthetic devnet (Keystore ViewVault seal/open, live scanner incl. screen-off/Doze and
  restart/reboot recovery, notifications, automatic-staking bond creation/confirmation and
  failure paths) — see the engineering report; the physical tablet was not accessed, and
  first-scan latency, large-wallet history and pruned-node behaviour on a physical device
  remain unexercised.
- The headless adapter core (`acc_selftest.exe --oracle`) is verified at API/runtime level
  against the owner's 62 approval-mode cases with 0 mismatches against the comparator contract at
  that level; that is not a substitute for the complete real-UI submission produced by
  `run_acceptance.sh` and checked by `check.py`.
- Test-only adapter code, endpoints and drivers are not in the APK, the native binaries or the
  production dashboard.
