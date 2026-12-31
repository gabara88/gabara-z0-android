# Android log-privacy patch: keep the pairing code out of z0d's log (`Z0_NO_PAIRING_CODE_LOG`)

Patch: [`android-log-privacy.patch`](android-log-privacy.patch) (190 lines, sha256
`e1fe69c247ba7236b08c7c1330b9b7173e664c409d2f526f07ad21019de7eb93`, applies with
`git apply -p1` at the root of the z0 source tree). It touches one file, in the `z0-node`
crate only:

- `crates/z0-node/src/bin/z0d.rs` — pure rule `hide_code_value(v: Option<&str>) -> bool`;
  `pairing_note` reads `Z0_NO_PAIRING_CODE_LOG` and passes
  `hide_code_value(std::env::var("Z0_NO_PAIRING_CODE_LOG").ok().as_deref())` to
  `pairing_note_with(code, created, dir, hide_code)`; new unit tests
  `pairing_hide_value_rule`, `pairing_note_is_hidden_when_the_environment_variable_is_set` and
  `pairing_note_keeps_the_code_out_of_the_log_when_it_is_hidden`; the existing
  `the_pairing_secret_is_printed_only_when_the_voter_key_is_made` now calls
  `pairing_note_with`; module doc and doc comments updated

No secrets, tablet paths or app-specific values are in it. Consensus, ledger, network, RPC and
prover rules are untouched: only what z0d prints about the voter pairing at `--voter` start
changes.

## Purpose (R4 — pairing secrets must not reach persistent raw logs)

At a `--voter` start z0d runs `z0-voter code` and prints the pairing note on stderr:

- when the voter key was just created: `pairing code z0v1:<address>:<fingerprint>:<80-hex
  pairing secret>` — the full code, i.e. the pairing secret;
- on later starts: only the fingerprint and the command that prints the code again.

`NodeService` (the Android app) appends z0d's stderr to `logs/z0d.log`, a persistent raw log,
so the first start after voter creation wrote the pairing secret into that log. The dashboard's
`z0-voter code` call (full wallet mode: Staking & Voting -> Voting -> Show pairing code) runs
only after fresh authentication, captures stdout and never logs it, and the voter directory's
pairing file (`data/wallet/z0-wallet.voter`) holds the secret by design.

With a non-empty `Z0_NO_PAIRING_CODE_LOG` in z0d's environment (the Android app's NodeService
sets `Z0_NO_PAIRING_CODE_LOG=1` for z0d), the note never contains the code, whether or not the
voter key was just created:

- created: `voter fingerprint <fingerprint> (pairing code hidden from logs; show it in the
  dashboard in full wallet mode: Staking & Voting -> Voting -> Show pairing code)`
- not created: the existing fingerprint text, unchanged (it never carried the code).

The Show pairing code control exists only in the dashboard's full wallet mode (simple mode has
no Voting tools), so the hidden note names the mode and the path to the control.

The value rule is the pure function
`hide_code_value(v: Option<&str>) -> bool { v.is_some_and(|s| !s.trim().is_empty()) }`:
unset (`None`) or blank after `trim` (empty, spaces, tabs/newlines) shows the code as before;
any non-empty value hides it, including `0`, `1` or ` yes `. The fingerprint extraction is the
existing rule (split on `:`, drop a trailing 80-character part — the pairing secret —, the last
remaining part is the fingerprint), factored into `pairing_note_with` so the hidden and shown
notes cannot diverge. `pairing_note(code, created, dir)` is a thin wrapper that reads
`Z0_NO_PAIRING_CODE_LOG`, applies `hide_code_value` and calls `pairing_note_with`.

The legitimate pairing workflow is unchanged: the pairing code is still generated and stored
in the pairing file, the voter answers only requests signed with the pairing secret, and the
authenticated dashboard flow (full wallet mode: Staking & Voting -> Voting -> Show pairing
code, fresh-auth gated) still shows the full code. Only the passive copy in z0d's startup log
line is suppressed.

## Ordering

The ninth patch of the ten-patch stack (the tenth and last is
`upstream-wallet-claim-binding-pairing`, applied after it; WP3 F022), applied **last of the
patches that touch `z0d.rs`**: generated against the tree with the other eight patches
(`android-lock-fallbacks`, `upstream-wallet-rpc-owner-binder`,
`upstream-wallet-dry-run-safety`, `upstream-wallet-rpc-flush-save`, `android-v3-storage`,
`android-statements-cache`, `android-v3-storage-tests`, `android-journal-safety`) applied in CI
order. It touches only `crates/z0-node/src/bin/z0d.rs`, and it is not the only patch of the
stack that changes that file: `android-v3-storage` (its storage/prune options in `main()` and
the `NetArgs` struct) and `android-statements-cache` (the GABARA-ANDROID legacy-options
paragraph of the module doc around lines 44-56, its option parsing in `main()` and `NetArgs`)
also modify `z0d.rs`, in other regions. This patch is generated against the tree with all
eight applied, and its three hunks do not overlap theirs: the module doc around line 32,
`pairing_note`/`hide_code_value`/`pairing_note_with` after `start_voter`, and the `mod tests`
block at the end of the file.

- `scripts/build_android.sh` applies it right after `android-journal-safety`
  (`apply_patch "$ROOT/native/z0" "$ROOT/patches/android-log-privacy.patch"`), then applies
  `upstream-wallet-claim-binding-pairing.patch` after it. Its order
  differs from the CI order only in where `android-lock-fallbacks` sits
  (owner-binder, dry-run-safety, flush-save, lock-fallbacks, v3-storage, statements-cache,
  v3-storage-tests, journal-safety, log-privacy, claim-binding-pairing); both orders apply
  cleanly to a fresh `native/z0` and produce identical trees.
- `.github/workflows/ci.yml` lists it after `android-journal-safety` in the patch-stack apply
  loop (the tenth patch `upstream-wallet-claim-binding-pairing` follows it); the
  `wallet-lock-tests` job runs `tests/host/run_native_tests.sh`, whose `PATCHES` array lists it
  ninth and ends with `upstream-wallet-claim-binding-pairing`, and which now also runs the
  `z0-node` z0d bin tests.
- `NOTICE`, `docs/BUILD_GUIDE.md` and `docs/MIGRATION_V3.md` list it as the ninth of ten patches
  (`upstream-wallet-claim-binding-pairing` is the tenth, applied after it).

## Tests

`crates/z0-node/src/bin/z0d.rs` `mod tests` has 7 tests: the 4 pre-existing ones
(`the_port_is_mapped_only_when_asked_and_never_through_a_proxy`,
`a_setup_file_already_taken_does_not_stop_a_restart`,
`the_pairing_secret_is_printed_only_when_the_voter_key_is_made`,
`a_voter_at_a_public_address_answers_on_every_interface`) and 3 R4 tests:

- `pairing_hide_value_rule` — the pure value rule: `None`, `Some("")`, `Some("  ")` and
  `Some("\t\n")` do not hide; `Some("0")`, `Some("1")` and `Some(" yes ")` hide (any non-empty
  value hides).
- `pairing_note_keeps_the_code_out_of_the_log_when_it_is_hidden` — `pairing_note_with(&code,
  true, dir, true)` is exactly `voter fingerprint {fp} (pairing code hidden from logs; show it
  in the dashboard in full wallet mode: Staking & Voting -> Voting -> Show pairing code)` and
  contains neither `z0v1:`, the 80-hex secret, the full code nor the address; `hide_code =
  false` keeps the exact previous `pairing code {code}`; not created is the existing
  fingerprint text with and without hiding (never the secret or the code, and the same for an
  IPv6 address in the code).
- `pairing_note_is_hidden_when_the_environment_variable_is_set` — the real environment path
  through `pairing_note`: with `Z0_NO_PAIRING_CODE_LOG` removed → `pairing code {code}`; set to
  `"  "` → `pairing code {code}`; set to `"1"` → the hidden note (starts with `voter
  fingerprint {fp}`, contains `pairing code hidden from logs` and `full wallet mode`, and
  contains neither `z0v1:`, the secret, the full code nor the address) and, for a later start,
  the existing fingerprint text. The variable is process-global, so the test serializes on a
  static `std::sync::Mutex<()>` and a drop guard restores the previous value (removes it when
  it was unset) also when an assertion fails. The other pairing tests call `pairing_note_with`
  directly and no other test reads the variable, so parallel test threads are not affected.
  The workspace is edition 2021, so `std::env::set_var` / `remove_var` need no `unsafe` block.

The existing `the_pairing_secret_is_printed_only_when_the_voter_key_is_made` now calls
`pairing_note_with(&code, created, dir, false)` instead of `pairing_note`, so it is independent
of `Z0_NO_PAIRING_CODE_LOG` in the environment of whoever runs the tests.

Host run (Windows, Rust 1.96.0, patched tree), each also with the variable exported in the
shell:

- `cargo test --locked -p z0-node --bin z0d -- --test-threads=1` → 7 passed, 0 failed;
- `Z0_NO_PAIRING_CODE_LOG=1 cargo test --locked -p z0-node --bin z0d -- --test-threads=1` →
  7 passed, 0 failed;
- `Z0_NO_PAIRING_CODE_LOG=" " cargo test --locked -p z0-node --bin z0d -- --test-threads=1` →
  7 passed, 0 failed.

Android compile check (scripts/android_env.sh, NDK r28c, Rust 1.96.0):
`cargo check --locked -p z0-node --bin z0d --target aarch64-linux-android` → exit 0.

`bash tests/host/run_native_tests.sh` (the `wallet-lock-tests` job) applies the ten patches to
a clean copy, runs the z0-wallet suites and then
`cargo test --locked -p z0-node --bin z0d -- --test-threads=1`: lib 194, os_lock 12,
stake_journal 8, vote_duty 8 (stake_history and stake_signer compile with 0 tests on the
Windows host, as before), z0d bin 7, all passed; exit 0.

Pre-fix: `hide_code_value` and `pairing_note_with` do not exist (the tests would not compile
against the old code); the old `pairing_note(code, true, dir)` returned `pairing code {code}`
unconditionally, with no environment check, so the full code (and its 80-hex pairing secret)
was written to z0d's stderr and hence to `logs/z0d.log` on the first voter start.

## Limits

- z0d still prints the fingerprint when the code is hidden; the fingerprint is not a secret
  (it is also the dashboard's pairing identifier and is shown by `z0-voter code`).
- The pairing file `data/wallet/z0-wallet.voter` and the fresh-auth-gated dashboard
  `z0-voter code` call still produce the code by design; this patch only removes the
  persistent raw-log copy in z0d's own output.
- `Z0_NO_PAIRING_CODE_LOG` is only honoured by z0d's `--voter` start line; setting it for z0d
  (NodeService) is part of the Android side, not this patch.
- The hidden note's pointer (`full wallet mode: Staking & Voting -> Voting -> Show pairing
  code`) is text only; the dashboard flow and its control are unchanged.

Suggested upstream commit message: `z0d: Z0_NO_PAIRING_CODE_LOG keeps the pairing code out of
the --voter start log line (fingerprint only)`.
