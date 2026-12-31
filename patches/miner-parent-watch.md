# Miner parent-process watch patch: z0-miner stops itself when the app process that supervises it dies

Patch: [`miner-parent-watch.patch`](miner-parent-watch.patch) (763 lines, sha256
`61663f19dd98ddd4d9b2951dca737bab2bdaa82347aef856b8608b3c44def80f`, applies with `git apply -p1`
at the root of the `native/z0-Miner` source tree, upstream z0-Miner v1.0.0). It is applied to
`native/z0-Miner` by `scripts/build_android.sh` (idempotent: reverse-check, then apply, same
`apply_patch` helper as the `native/z0` stack); the `native/z0` ten-patch stack is unchanged.

F090 follow-up (Phase 1 and Phase 1 extension). Client-side only, pool miner only: no
consensus, network, RPC, prover, hash or argument-parsing change, and the miner's command line
is unchanged.

## What it changes

- `src/miner/parent_watch.rs` (new) — the watch:
  - `PARENT_WATCH_ENV` = `Z0_MINER_PARENT_WATCH` (enabled only by the value `1`; unset, empty
    or any other value leaves the watch off);
  - `enabled_for(value)`, `orphaned_at_start(ppid)`, `parent_gone(enabled, recorded, current)`
    and `poll_parent(recorded, max_checks, sample, sleep)` are pure functions (unit-tested on
    every host);
  - `spawn_from_env()` (called once at the top of `cli::main()`, after the logger is set up):
    * Unix (the Android build): records `getppid()` (`std::os::unix::process::parent_id()`) at
      startup, stops at once if the miner was already re-parented before it could record its
      parent (pid 0/1 = init), and otherwise starts a dedicated `parent-watch` thread that
      calls `getppid()` once per second (`POLL_INTERVAL` 1 s) and ends the whole process with
      `std::process::exit(0)` as soon as the parent pid differs from the recorded one.
    * Windows (host testing only; not compiled into the Android binary): a Windows child is not
      re-parented, so the parent pid is read from a Toolhelp32 process snapshot
      (`CreateToolhelp32Snapshot` / `Process32FirstW` / `Process32NextW`, kernel32 declared
      with `extern "system"` — no new crate) at startup, a `SYNCHRONIZE` handle to it is opened
      once with `OpenProcess(SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION, …)` (the handle
      is signaled exactly when that process terminates and holding it keeps the pid from being
      reused), and the same 1 s thread waits on the handle with a zero timeout
      (`WaitForSingleObject(handle, 0) != WAIT_TIMEOUT` = parent gone). `OpenProcess` failure
      at startup means there is no living parent: the miner stops at once.
    * Before exiting, both paths log exactly `parent process exited; miner stopping` (level
      WARN, written to stderr, which the app appends to `logs/miner.log`; env_logger flushes
      stderr per record and the thread flushes stderr once more). Other hosts ignore the
      variable (no watch).
- `src/miner.rs` — declares `pub mod parent_watch;` (`#[path = "miner/parent_watch.rs"]`).
- `src/miner/cli.rs` — `super::parent_watch::spawn_from_env();` at the top of `main()`,
  before `Cli::parse()` and before any pool, engine or file work.
- `tests/parent_watch.rs` (new) — integration tests against the built binary:
  - without the variable, and with `0`/empty/`true`/`yes`, the CLI behaves as before (the
    usual missing-address usage error; no stop line);
  - with `Z0_MINER_PARENT_WATCH=1` and a living parent the CLI behaves as before and the stop
    line is never logged;
  - `#[cfg(unix)]` clean-exit re-parenting: a stub parent shell starts the miner in the
    background with the variable, stays alive 1.5 s, then exits; the re-parented miner logs
    `parent process exited; miner stopping` and its process disappears;
  - `#[cfg(any(unix, windows))]` **unexpected supervisor termination runtime tests**: the test
    binary re-executes itself as a helper supervisor process (`--exact supervisor_process_body
    --ignored`, env-configured), which starts the real `z0-miner` binary (CPU-only, pool
    `127.0.0.1:9` closed loopback port, `--reconnect-secs 5`, so it keeps retrying and never
    exits by itself), writes its pid and stays alive; the test then force-kills the supervisor
    (`Child::kill`: `TerminateProcess` on Windows, `SIGKILL` on Unix — no clean-up runs in the
    supervisor):
      * `miner_stops_itself_when_its_supervisor_is_force_killed`: with the watch enabled the
        miner logs the stop line and its process is gone within 5 s;
      * `miner_keeps_running_without_the_watch_after_the_supervisor_is_force_killed` (negative
        control): with the watch disabled the miner is still running 2.5 s after the kill and
        no stop line is logged; the test then kills it.
    A `Drop` guard kills any surviving miner/supervisor, so no child process is left behind.

## Why `getppid()` / handle polling and not `PR_SET_PDEATHSIG`

- The miner is spawned by the Android app process (`ProcessBuilder`, no shell), so the app
  process is its parent. When that process dies abruptly (crash, OOM kill) the kernel
  re-parents the miner to init (or the nearest subreaper): `getppid()` changes at that moment,
  independent of pid reuse later.
- `PR_SET_PDEATHSIG` fires when the *thread* that forked the child exits; the Java process
  has many threads and the forking thread is not the process. The watch thread also keeps
  running if hashing worker threads are restarted, and `std::process::exit(0)` ends the process
  whatever the engine threads are doing (they do not check a stop flag).
- Nothing changes for manual or host runs: without `Z0_MINER_PARENT_WATCH=1` no thread is
  started and no code path changes.
- `NodeService.spawn()` sets `Z0_MINER_PARENT_WATCH=1` only for `z0-miner` (the other children
  ignore it); argv and flags are unchanged.

## Verification performed (host, this repository)

- Fresh LF copy of `native/z0-Miner` (no `target/`, 0 CR bytes): `git -c core.autocrlf=false
  apply --check`, `apply` and `apply --check --reverse` all succeed; the applied tree is
  byte-identical to the patch authoring tree; the `scripts/build_android.sh` `apply_patch`
  logic was exercised on a scratch repo (fresh apply, then "already applied").
- Patched copy, Rust 1.96.0, CPU-only configuration of the Android build:
  `cargo test --offline --locked --no-default-features` — lib **32** passed (25 existing + 7
  new `parent_watch` unit tests, one of them the Windows parent-pid/handle test), integration
  `tests/parent_watch.rs` **5 passed, 1 ignored** on Windows (the ignored one is the helper
  supervisor process; the two force-kill supervisor runtime tests pass, 6 consecutive runs,
  ~2.7-5.8 s, no leftover `z0-miner` process), 0 failed, no warnings;
  `cargo build --release --offline --locked --no-default-features` — ok.
- Cross-compile for the Android target with `scripts/android_env.sh` (NDK r28c, privacy path
  remaps active): `cargo build --release --offline --locked --no-default-features --target
  aarch64-linux-android` — ok; the binary contains `Z0_MINER_PARENT_WATCH` and
  `parent process exited; miner stopping`, contains none of the Windows-only kernel32 entry
  points (the `#[cfg(windows)]` path is not compiled for Android), and no personal path
  strings remain.
- Not executed here: on-device behaviour (the Android app process dying and the miner exiting
  under Android's kernel/scheduler), and the Unix-only `sh`-stub clean-exit integration test
  (no Linux host or WSL available in this session). The Unix force-kill supervisor runtime
  test compiles only on Unix and was not run here either.
