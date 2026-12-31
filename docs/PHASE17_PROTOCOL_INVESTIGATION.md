# Phase 17 — Protocol Investigation & Implementation Plan (v2.1.0-rc1 "all-in-one" app)

Date: 2026-12-28 ~20:25–20:45 AEDT. Read-only investigation of the official sources in
`native/` (z0 v2.0.0, z0-Wallet v2.1.0, z0-Voter, z0-Miner v1.0.0); nothing on the tablet was
touched (the 24 h v2.0.0-rc1 stability run continues). This is the Phase 17.1 deliverable plus
the phased plan for 17.2–17.12.

Sources inspected: `native/z0/crates/z0-wallet/src/{bin/*,store.rs,scan.rs,send.rs,rewards.rs,
governance.rs,recovery.rs,mnemonic.rs,address_book.rs,voter.rs,vote_duty.rs,stake*.rs,
wallet_rpc.rs}`, `native/z0/crates/z0-wallet-gui/src/*`, `native/z0/crates/z0-node/src/
{rpc.rs,public_rpc.rs,stall.rs}`, docs `wallet.md`, `finality.md`, `payments.md`, `issuance.md`,
`known-limitations.md`, `native/z0-Voter/README.md`, `native/z0-Miner/{README.md,src/*}`.

## 1. Official wallet (Phase 17.2, 17.7)

### 1.1 `z0-wallet` CLI (official, `crates/z0-wallet/src/bin/z0-wallet.rs` + `bin/z0-wallet-cli/extra.rs`)

Global: `--wallet <file>` (default `z0-wallet.json`), `--passphrase-env <VAR>` (default
`Z0_WALLET_PASSPHRASE`), `--passphrase-file <F>`, `--node <url>` (default
`http://127.0.0.1:9930`), `--token-file`, `--public-node <URL>` (light mode), `--network-dir`.

| Group | Commands |
|---|---|
| Wallet lifecycle | `create [--network z0-main] [--no-phrase] [--birthday 0] [--backup-out B] [--recovery-key-out K]`; `restore [--backup B --recovery-key-file K \| --phrase-file F \| --phrase-env V]`; `backup --backup-out B --recovery-key-out K`; `show-phrase`; `export-view-key --out F [--full]`; `create-watch --view-key F` |
| Addresses / receive | `address [--request [--amount] [--label] [--message]]`; `new-address [--label]`; `addresses [--full]`; `receive [--auto-register]`; `register_address` via RPC; `resolveaddress` on node |
| Balance / notes | `balance`; `notes`; `pending`; `sync`; `transfers [--min-height] [--in\|--out]` |
| Payments | `send --to <label\|addr\|z0:link\|hex> [--amount] [--fee zero\|low\|normal\|high\|<Z0>] [--max-inputs 4] [--no-consolidate] [--merge-inputs 8] [--dry-run] [--register] [--auto-register]` (up to 7 `--to addr:amount`); `consolidate [...]`; `prove-payment`; `verify-payment` |
| Staking | `stake [--amount A \| --denomination D] [--max-bonds] [--term 30] [--fee] [--send-fee] [--dry-run]`; `bonds`; `unstake [--bond N \| --all \| --amount A] [--fee] [--dry-run]`; `withdraw`; `recover-bonds`; `staking-daemon [--poll 10] [--window-fraction 0.5] [--once]` |
| Rewards | `rewards`; `claim-rewards` |
| Voter pairing | `voter-pair <code>`; `voter-setup --address <h:p> <out>`; `voter-unpair`; `voter-request <out>`; `voter-import <answer>` |
| Governance | `governance keygen\|new\|sign\|show` |

### 1.2 `z0-wallet-rpc` (official HTTP JSON API, `bin/z0-wallet-rpc.rs`, `wallet_rpc.rs`)

- `--listen 127.0.0.1:9940`, `--token-file` (auto-created 0600, bearer token), `--node`,
  `--node-token-file`, `--prover-*`, `--auto-consolidate`, `--auto-register`, `--sync-every`,
  `--credit-depth 40` etc. JSON `{method, params}` → `{result}` / `{error}`.
- 20 methods: `refresh, get_height, get_balance, get_address, new_address (getnewaddress),
  list_addresses, get_transfers, transfer, transfer_many, consolidate, get_transfer_status,
  list_jobs, prove_payment, verify_payment, validate_address, register_address,
  register_addresses, get_registration, get_reward_account, claim_rewards`.

### 1.3 Wallet file, encryption, recovery (`store.rs`, `docs/wallet.md:93-166, 214-254`)

- `z0-wallet.json` v2: `kdf: "argon2id-v19"` (m_cost 65536 KiB, t 3, p 1), `salt`, `nonce`,
  `ciphertext`; master = Argon2id(passphrase, salt); subkeys derived with SHA3-256 labels;
  payload AES-256-GCM with header as AD; unknown header fields refused; wrong passphrase and
  tampering give the same error. Minimum passphrase length 8 bytes on create. v1 is migrated.
- **No passphrase change / re-key** and **no rollback detection** (documented limitation).
- Core `Wallet::open` / `unlock(passphrase) -> WalletKeys`; the GUI holds `data_key` while
  signed in, unseals spending keys per action, wipes them on sign-out or after 30 min idle.
- **Mnemonic**: BIP-39 English wordlist **word encoding only** — 24 words (256-bit entropy +
  8-bit checksum); keys are derived with SHAKE256 labels (`recovery.rs`), not BIP-39 seed /
  BIP-32; no 25th word / passphrase. `create` prints the words once; `show-phrase` re-derives
  keys and checks the address before showing.
- **Backup**: JSON `z0-wallet-backup {capability, encrypted_backup}` + 32-byte recovery key hex
  (`backup --backup-out --recovery-key-out`, `restore --backup --recovery-key-file`).
- **View keys / watch-only**: `export-view-key`, `create-watch` — cannot spend.
- One wallet per file; no multi-wallet manager; multiple addresses (subaddresses) per wallet via
  `new_address`.
- **Address book**: `<wallet>.contacts.json`, `z0-address-book` v2, AES-256-GCM under the wallet
  data key, labels 1..64 chars.

### 1.4 Addresses, QR, transactions

- Address codec: Bech32m of F4Jumble(`0x01` || capability), HRP `z0`/`z0t`/`z0dev`, max 4296
  chars (`crates/z0-address`). Validation: `address::decode`, `canonical`, `looks_like_address`;
  short addresses exist but are not supported in `z0:` links / address book yet.
- `z0:` payment request URIs: parse/format in `uri.rs`; GUI `qr::address_qr` renders the
  **upper-case address** with `qrcodegen` (alphanumeric, ECC L, up to version 40). **The official
  GUI has no QR scanner/camera code** (`rqrr` is a dev-dependency for tests only).
- Payment: `send.rs` — witness built locally (`isspent`, `getspendwitness`, `getpaymentcontext`,
  `getpaymentparameters`, `resolveaddress`, `getpaymentsuites`), proof by prover
  (`pa2-prover`/sa2), `submitpayment`; `--dry-run` builds and checks without proving/submitting.
  Fee tiers: zero 0, low 1,000, normal 10,000, high 100,000 atoms + floor 0.001 Z0 base + per
  item; always 2 outputs, 1..=8 inputs, max 7 recipients; no 5/7-input or >2-output payments.
- Tracking: pending spends with `valid_until_height`; `gettxstatus`; confirmations =
  `tip − height + 1`, `final`, `safe` at credit depth 40; history in the encrypted wallet payload
  (`notes`, `sent`, `pending`, `nullifiers`, `jobs`, `queued_sends`).
- Balance fields (`scan.rs`): `total` (excludes pending-spend notes), `mature`, `immature`,
  `spendable`, `confirming`, `pending_out`, by role (`miner`, `development`, `staking`,
  `founder`, `launch_reserve`, `received`, `tip`); RPC adds `unlocked`, `payable_now`, `merging`.
  **Bonded balance is not part of `balance`** — staking is exposed through `stake`/`bonds` and
  `get_reward_account`.

## 2. Staking and rewards (Phase 17.3, 17.5)

### 2.1 Staking transaction kinds and rules (`z0-ledger/src/stake.rs`, `z0-stake/src/params.rs`)

- Kinds: `BondCreate` (1), `BondExit` (2), `Attestation` (3), `Evidence` (4), `VoteBatch` (5),
  `VoteEvidence` (6), `RegistryUpdate` (7), `Unbond` (8, "unbond_request"). **There is no
  increase-stake / top-up / re-delegate / cancel-unbond kind** — "increase stake" = create
  another bond; `stake --amount` splits into whole bonds (`split_amount`); a remainder below
  100 Z0 stays liquid.
- **Main/test (note version 3, open-ended bonds)**: denominations **100 / 1,000 / 10,000 /
  100,000 Z0**, no term, **minimum stake 100 Z0**, **max 16 bonds per stake**, no maximum.
  (Fixed-term bonds with terms 30/90/180/360 epochs are note-version-2 **dev-only**.)
- **Activation**: `activation_epoch = creation_epoch + activation_delay_epochs` — 1 epoch
  (2,880 blocks) on main/test, 2 on dev. The bond creation must be mined in its creation epoch;
  reference height within the payment window (480 main).
- **Unbond (open bonds)**: request mined in epoch E; the bond still attests/earns through E;
  `leave_epoch = E + 1`; exit from `E + 1 + unlock_lag_epochs` (lag **7** on main/dev, 1 on
  test → exit at **E + 8** on main, 7 epochs ≈ 7 days wait). **Cannot be cancelled.**
  `withdraw`/exit returns denomination − fee as an ordinary note, no extra maturity.
- **Attestation**: blocks `E*L + 60 ..= (E+1)*L − 1` (`getstakinginfo.attestation_window`) by a
  bond active in E; mints `floor(D * B_{E−1} / W_elig(E))`; unclaimed budget expires after E
  (offline = no reward for that epoch, nothing slashed).
- **Weekly voting keys**: `weekly_from` 60,480 main (registrations from 40,320), week =
  7 epochs, registration proven against epoch `E_w = 7(w−1)`, mined in week w−1 from
  `E_w*L + 60`; per-period keys: period 360 blocks, deadlines in `getfinality.registration[]`.
  The wallet's staking-daemon registers both automatically (the wallet must be opened weekly, or
  a paired voter supplies the keys).
- CLI: `stake [--amount Z0 | --denomination Z0 --term N] [--max-bonds 16] [--dry-run] [--fee]
  [--send-fee]`; `bonds`; `unstake [--bond N | --all | --amount Z0] [--dry-run] [--fee]`;
  `withdraw`; `recover-bonds`; `staking-daemon [--poll 10] [--window-fraction 0.5] [--once]`.
  Node RPC: `submitbond`, `submitexit`, `submitunbond` `{statement_hex, proof_hex,
  reference_height, proof_suite?}` → `{id, kind, epoch, claim_amount, fee}`.

### 2.2 Where balances / staking status appear

- Wallet `balance` / `get_balance`: `total, mature, immature, spendable, pending_out, confirming,
  confirming_at, by_role{miner, development, staking, founder, launch_reserve, received}`;
  `by_role.staking` = unspent staking-reward notes (incl. immature). **Bonded principal is not in
  the wallet balance** (spent into bonds).
- Wallet `bonds` (`BondView`): `status` (submitted, pending activation, active, unlocking,
  exitable, exiting, exited, slashed, ejected), `claims`, `claimed`, `missed`,
  `estimate_per_epoch`, `activation_epoch`, `unlock_epoch`, `exit_epoch`, `exit_height`,
  `unstake_requested`, `unbond_epoch`, `commitment`.
- Node `getbonds {from?, count?}` → `bonds[{commitment, denomination, term_epochs, open,
  creation_epoch, activation_epoch, unlock_epoch, exit_epoch, height, status:
  pending|active|locked|exitable}], slashed, forfeited, unbond_requests, unbond_totals[…]`;
  `getbond {commitment}`; `getunbond {end_tag}` → `{requested, denomination, request_epoch,
  leave_epoch, exit_epoch, height, exited, slashed, forfeited}`; `getunbonds`.
- `getstakinginfo`: `enabled, verifier, height, epoch, epoch_blocks, next_height,
  attestation_window, eligible_weight, next_epoch_eligible_weight, attestation_context,
  open_epochs[{epoch, budget, claimed, unclaimed}], reserved_staking, total_issued, bonds,
  slashed, open_bonds, unlock_lag_epochs, activation_epochs, reward_maturity, unbond_requests,
  ended_count, ended_root, unbond_totals, tallies, pool`; `getvote {vote_nullifier}` →
  `{epoch, denomination, checkpoint_id, claim_amount, claim_commitment, height}`; `getepochinfo`;
  `getendedset`; `getepochroot`; `getstakesuites`.
- Pending staking txs live in the wallet file only (`stake_queue`, `BondEntry.creation/exit`,
  `StakingState.unbonds`); the node exposes counts only (`getstakinginfo.pool`,
  `getinfo.staking.pool`); `getmempool` lists payments only; `gettxstatus` covers payments only.
- Reward history: wallet `notes` / `get_transfers` (`kind: "staking"`), `bonds` claims/claimed/
  missed; node `getblockinfo.rewards[].role = "staking"`, `getvote.claim_amount`,
  `getsupply.issued_by.staking_claims`, `getissuance`.

### 2.3 Rewards — how they are actually paid/claimed

- **Staking rewards are not coinbase outputs.** An `Attestation` tx for epoch E carries the claim
  note (RewardOpening role Staking) paid from budget `B_{E−1}`; it is minted when the attestation
  is mined and matures after `reward_maturity` (20,160 blocks main, 10,080 dev, 2,880 test).
  There is **no separate staking-claim transaction** ("claim" = the embedded claim produced
  automatically by the wallet's staking-daemon / GUI auto-attest).
- **Reward account** (miner credits / registered short address, note version 3): CLI
  `z0-wallet rewards`, `z0-wallet claim-rewards`; wallet RPC `get_reward_account` →
  `{supported, registered, maturity_blocks, total, claimable, credits[{height, atoms,
  claimable_from}]}`, `claim_rewards` → `{requested, claimable, status}`; node RPC
  `getrewardaccount {address}` → `{handle, maturity_blocks, total, claimable, credits}` and
  `claimrewards {address}` → `{requested: true, claimable}`. A claim turns all mature credits into
  one note; the request stays in that node's memory, is not relayed and is lost on restart, so
  the node must mine (or serve a miner's templates) for it to land. Credits need a registered
  address on note version 3; otherwise `Unsupported` / `Unregistered`.
- **Finality votes earn no separate reward** (`docs/finality.md`).
- Limits: public/light RPC refuses staking, votes and submissions; light-mode wallets cannot
  stake; `z0-wallet-rpc` exposes no staking/bond/attestation methods (only `get_reward_account`,
  `claim_rewards`, `get_balance.by_role.staking`); `z0-voter` cannot move coins or unbond;
  dev-native staking is not private and refused on main/test; mainnet runs without finality
  until ≥ 1/10 of issued supply is bonded in ≥ 16 bonds.

## 3. Voting / finality (Phase 17.4)

### 3.1 `z0-voter` CLI (official)

`--dir` (or `Z0_VOTER_DIR`), subcommands: `init --address host:port` (creates `voter.key`,
refuses overwrite, prints pairing code), `code --address`, `pairing-file --address <out>`,
`import <setup>` (installs `voter.key` from a VoterSetup file, refuses a different existing key,
deletes the file), `answer <request> <out>` (offline key request), and `run [--node]
[--token-file] [--listen 127.0.0.1:39771] [--every 10]` (plus hidden `--parent-pid`,
`--parent-stdin` used by `z0d`). **There is no `status`, `list`, `unpair` or key-export command.**

- Pairing code `z0v1:<address>:<fingerprint16B>:<secret80B>`; secret derived from the voter
  secret **and the exact address string** → changing the address changes the code (relevant to
  the v2.0.0-rc1 change of the default endpoint to loopback: the pairing code with the LAN
  address is the one the wallet paired with — the voter key itself is unchanged).
- `voter.key`: 32 random bytes (hex, 0600); identity ML-DSA-87 derived from it.
- Files in the voter dir: `voter.key`, `voter.json` (`chain_id`, `issued`, `counted`), `votes`
  (journal, line-JSON `z0-vote-journal` with header + records, atomic rewrite, lock file),
  `votes.lock` (held with `flock(2)` by the running voter while it lives).

### 3.2 Wallet-side (the official staking daemon does registration & keys)

- **There is no voter "registration transaction" and no register RPC.** A registration is a
  stake attestation with duty `session_key_duty_id(period)` or `week_key_duty_id(week)`,
  submitted through `submitattestation {statement_hex, proof_hex}`.
- The wallet's `staking-daemon` (`stake_daemon.rs`) does it automatically for active bonds:
  it pairs with the voter (`voter-pair` / `voter-setup` + `voter-import`), asks the voter for the
  period/week public key over `POST http://<address>/keys` (MAC-authenticated with the pairing
  secret, ML-KEM-1024 sealed answer, max 4 bonds/request, 256 keys per pairing per week), proves
  registration with the bond's stake secret and queues it (`<wallet>.registrations`), resubmitting
  until the deadline. If no voter key is given, the wallet registers its own.
- Registration schedule from `getfinality`: `registration[]` per period `{period, duty_id,
  first_height, last_height, deadline_height, registered}` and `weekly.registration[]`
  `{week, duty_id, epoch, first_height, last_height, first_period, registered, context}`; weekly
  keys from `weekly_from` (main 60,480; registration opens 20,160 blocks before).
- **Commands**: `z0-wallet voter-pair <code|@pairing-file>`, `voter-setup --address <h:p> <out>`,
  `voter-unpair`, `voter-request <out>` + `z0-voter answer req out` + `z0-wallet voter-import
  <answer>` (offline flow for keeping spending keys off the server).

### 3.3 RPC (local `z0d` only; refused on public RPC)

`getfinality` — `enabled, active, params{version, activation_height, checkpoint_interval,
key_period_blocks, registration_lead_periods, vote_delay, vote_window, quorum_numerator,
quorum_denominator, deactivation_height, min_stake_share, min_stake_bonds, bond_forfeit,
weekly_from}, tip_height, mode (checkpoint|stalled|none|conflict), conflict, justified_slot,
justified_height, final_slot, checkpoint_final_height, finalized_height, finality_lag,
stall_blocks, finality_depth, depth_hint_height, reorg{…}, period, period_keys, denominator,
stake_floor_met, vote_target{…}, offences[{key_id, height}], registration[..], weekly{from_height,
week_blocks, period_keys, denominator, stake_floor_met, registration[..]}, vote_pool`.

`getcheckpoint {slot?}` — slot, height, block_id, justified, justified_by_height, final,
links[]. `getvotekeys {period?, public_keys?}` — period, week, denominator, weekly_denominator,
keys[{index, key_id, denomination, height, ejected, weekly, links[[s,t]], public_key?}].
`getvotetarget`. `submitvote {link_hex, key_index, signature_hex} | {statement_hex}`.
`submitvoteevidence {statement_hex, proof_hex?}`. `getstallreport` (finalized_height,
finality_conflict, stalled …). `getinfo.finality` mirrors finality state.

**Vote history / missed opportunities**: no RPC exists. What is verifiable: `getvotekeys[].links`
(counted links), `getcheckpoint.links`, `getfinality.offences/vote_pool`, and locally the
voter's journal + z0-voter output lines `key <n>: <status>` (voted / pending / ejected / journal
behind the chain / refused: DoubleVote | SurroundVote | BelowFinal / not accepted: … / not
registered by this installation) which the dashboard already captures
(`voter.last_vote_line`, `votes_reported`). Any "votes submitted / missed" display must be
labelled as **local report**, not protocol truth.

### 3.4 Duplicate / conflicting vote protection

`votes` journal (`z0-vote-journal`, chain id + installation + machine binding) refuses a second
vote for the same target slot (`DoubleVote`), a surrounding vote (`SurroundVote`), or a source
below the final floor (`BelowFinal`); `reserve_for` allows idempotent retries; the journal lock
refuses a second voter process (verified on the tablet: `vote journal: locked: another voting
duty uses this journal`). The same key on two machines is unsafe by design (documented).

## 4. Mining and RPC surface (Phase 17.6)

### 4.1 `z0-miner` (official, v1.0.0)

- Transport: QUIC (quinn, UDP), TLS 1.3 with certificate pinned by SHA-256, ALPN `z0-pool/1`.
  Discovery: `GET <pool-site>/api/config` → lanes `{algo:"qpow", host, port, cert_sha256, token}`;
  `POST <pool-site>/api/register {"address":…}` → `worker_id`; account `<worker_id>.<rig>`
  (default rig `rig1`). Default mainnet pool site `https://pool.z0.network` (fallback
  `mine.z0.network:7777`); test has no default pool.
- Flags: `--address`, `--rig`, `--network main|test|dev`, `--pool-site`, `--pool`,
  `--pool-cert-sha256[-file]`, `--token` (env `Z0_POOL_TOKEN`)/`--token-file`, `--account`,
  `--engine auto|cpu|cuda|wgpu`, `--devices`, `--cpu-workers N`, `--gpu-batch`,
  `--allow-integrated`, `--gpu-throttle-ms`, `--reconnect-secs`; subcommands `devices`,
  `benchmark`.
- Protocol messages: `Hello{token, account}`, `Job{job_id, pre_hash, nonce_prefix,
  share_target}`, `Share{job_id, nonce}`, `ShareAck{job_id, accepted, reason, found}`.
- Stats: counters hashes, shares sent/accepted/rejected, quantus blocks, z0 blocks; every 10 s
  log line `"<rate> (avg <avg>, up <N>s) | shares sent N ok N bad N | quantus blocks N | z0 blocks N"`.
- **z0-miner is pool-only.** It has no z0d-RPC "solo" mode; official solo mining runs a pool
  daemon (`z0-poold`, Linux-only release binary, not in this repo) beside a z0d and points the
  miner at it. On Android, solo mining would require re-implementing the `z0-pool/1` pool layer
  (getblocktemplate → Job → Share → seal → submitblock); **not part of v2.1.0** — the Mining
  section uses the official pool protocol (miner bundled as optional binary, disabled by default).

### 4.2 `z0d` RPC (local, bearer token, 61 methods; 22 on the opt-in public RPC)

- Mining: `getmininginfo` (`{height, tip_time, families[{family, blocks, target_hex,
  expected_hashes, difficulty, spacing_seconds, hashrate}]}`), `getblocktemplate {family, payout,
  anchors?, payouts?}`, `submitblock {header_hex, seal_hex, body_hex}`, `submitparentheaders`,
  `getanchorstate`, `getpoolshare`, `getstallreport`, `getmemoryinfo`, `getmempool`,
  `reconsiderblock`.
- Staking/rewards: `getstakinginfo`, `getepochinfo {epoch?}`, `getbond {commitment}`,
  `getbonds {from?, count?}`, `getunbond {end_tag}`, `getunbonds`, `getendedset {epoch?}`,
  `getepochroot {height?}`, **`getrewardaccount {address}` → `{handle, maturity_blocks, total,
  claimable, credits}`**, **`claimrewards {address}` → `{requested, claimable}`**,
  `submitbond`, `submitexit`, `submitunbond`, `submitattestation`, `submitevidence`,
  `submitregistryupdate`, `submitvoteevidence`, `getvote {vote_nullifier}`.
- Finality: `getfinality`, `getcheckpoint`, `getvotekeys`, `getvotetarget`, `submitvote`.
- Chain/wallet: `getinfo`, `getblockcount`, `getpeerinfo`, `stop`, `getpaymentsuites`,
  `getstakesuites`, `getblocks`, `getstatements`, `getheaders`, `getstateproof`,
  `gethistoryproof`, `getanchors`, `getnotepath`, `getoriginpath`, `getpaymentcontext`,
  `getspendwitness`, `isspent`, `submitpayment`, `getsupply`, `gettxstatus`, `getblockinfo`,
  `getblocksummary`, `getissuance`, `getdevfund`, `getburns`, `getregistrybucket`, `getregistry`,
  `resolveaddress`.
- No `getblockchaininfo` / `getrawtransaction` / `sendtoaddress`; local RPC is plain HTTP on
  loopback (the wallet's light client uses TLS to public nodes).
- z0d methods used by the official wallet core: getinfo, getblocks, getheaders, getstateproof,
  getpaymentsuites, getstakesuites, getstakinginfo, getanchors, getnotepath, getspendwitness,
  getpaymentcontext, isspent, resolveaddress, gettxstatus, submitpayment, getrewardaccount,
  claimrewards, getblockcount, submitbond, submitexit, submitunbond, getunbond, getbonds,
  getbond, getfinality, getendedset, getvotekeys, getvote, getvotetarget, submitvote,
  submitattestation.

## 5. What this means for the Android all-in-one app (architecture for v2.1.0-rc1)

### 5.1 Reuse official code, add no invented protocol

- **Wallet engine**: reuse the official `z0-wallet` crate (not a re-implementation) through a new
  Android-targeted **wallet bridge** binary built from `native/z0` (`z0-wallet-bridge`, thin
  wrapper over the official library/RPC logic) exposing an authenticated loopback JSON API to the
  app's UI. The official `z0-wallet-rpc` binary is the reference for method set and semantics; a
  bridge crate is needed because (a) `z0-wallet-rpc` takes the passphrase from env/file at
  start-up instead of an in-memory session unlock, (b) the UI needs lock/unlock/session controls,
  (c) official CLI-only functions (create, restore, backup, show-phrase, voter pairing, stake,
  unstake, withdraw, rewards, claim) are not all in `z0-wallet-rpc`.
- **Passphrase / keys**: wallet file stays the official Argon2id + AES-256-GCM `z0-wallet.json`
  in app-private storage (`files/z0/data/wallet/`). Passphrase is **never written to disk in
  plaintext**; bridge receives it over the loopback connection into memory only (mlock-like
  zeroization via `zeroize`). Optional "remember" uses an AES-256-GCM key generated in the
  **Android Keystore** (StrongBox when available, user-auth required → `BiometricPrompt`, API 28+)
  wrapping the passphrase; wallet stays locked otherwise. Node and voter keep running while the
  wallet is locked. Voting-only mode = wallet disabled/absent; external-signing mode = wallet
  bridge exposes only watch/view-key/unsigned transactions (official `create-watch`/view keys).
- **Same process model as today**: `NodeService` starts `z0-wallet-bridge` only when wallet mode
  is enabled and unlocked (or per request), with its own loopback port and token; it stops
  (wiping keys) on lock/timeout/stop. Wallet mode stays **off by default** (preserves the
  v2.0.0-rc1 tablet behaviour).
- **Staking**: official `stake` / `unstake` / `withdraw` / `recover-bonds` flows through the
  bridge (dry-run preview first, explicit confirmation, then prove+submit); the official
  `staking-daemon` logic for weekly key registration is run inside the bridge only while
  unlocked, or left to the desktop wallet (external-signing mode). `get_stakinginfo`,
  `get_bonds`, `get_reward_account`, `claim_rewards` provide status; **no APY figures** — only
  protocol parameters (`getfinality.params`, `getstakinginfo`).
- **Voting**: keep `z0d --voter` + `z0-voter` exactly as today (existing key/journal untouched).
  New Voting section shows `getfinality`/`getvotekeys`/`getcheckpoint` data, voter journal and
  log lines, start/stop/restart controls, pairing (`voter-setup`/`voter-import`/`voter-pair`
  through the bridge; offline `voter-request`/`answer`/`voter-import` allowed while the wallet is
  locked), registration tasks from `getfinality.registration[]`/`weekly.registration[]` with
  deadlines, and local vote history. Duplicate/conflicting votes remain prevented by the
  official journal; the bridge never touches `voter.key`/`votes` except through official
  `z0-voter` commands.
- **Rewards**: Rewards section reads `getrewardaccount` per address (claimable/credits) and the
  wallet transfer history; separates voting/mining (role `miner`, `staking`, `received`).
  Claiming uses the official `claim_rewards` (proves + submits a claim transaction with explicit
  confirmation). Optional auto-claim is off by default with explicit opt-in, caps and per-claim
  confirmation policy.
- **Mining**: bundle `z0-miner` as an optional app binary (not started by default): Mining
  section manages `--address`, `--cpu-workers`, `--pool-site`/`--pool`, start/stop/restart, shows
  the counters from the miner log, enforces thermal/battery/charging-only rules in `NodeService`
  (pause at thermal ≥ 3 or battery ≥ 40 °C as today; priority to node/voter). Solo mining is not
  supported on Android (needs `z0-poold`); document as limitation.
- **UI**: replace the single-page dashboard with a **12-section dashboard v6** (Overview, Wallet,
  Staking, Voting, Rewards, Mining, Node, Storage & Pruning, System, Updates, Logs, Settings)
  plus a first-time onboarding wizard. Served loopback-only by `z0-dashboard`; the app shows it
  in an embedded WebView (or tablet browser), with all actions backed by real endpoints
  (`/api/...`), CSRF-safe cookie auth, confirmation dialogs for every signing action, and the
  existing HTML-entity bug fixed. QR display generated server-side/official `qrcodegen`;
  QR scanning via camera is a separate optional module (CAMERA permission, ZXing/Apache-2.0 or
  platform BarcodeDetector) — to be assessed in 17.C; not claimed until implemented.
- **Onboarding wizard**: profile selection (node only / node+voter / node+wallet+staking /
  node+mining / complete) sets `run/modules.json`; checks device (ARM64, Android ≥ 9, RAM, free
  storage), starts sync, offers wallet create/import/restore (with the official 24-word phrase
  + backup), staking, voter pairing/registration and explains what needs funds, a transaction
  signature or on-chain eligibility.

### 5.2 Testing strategy (Phase 17.11; no real funds, soak untouched)

- Rust unit/integration tests of the bridge against official `z0-wallet` test fixtures and a
  **dev-network z0d** instance on the PC (`--network dev`) — wallet create/restore/backup,
  encrypt/unlock/lock, send dry-run/insufficient balance/invalid address, staking tx
  construction, voter pairing/registration on dev where permitted (dev-native staking rules
  apply; main/test stake proof tests use existing test vectors), reward-account/claim decoding.
- Dashboard v6 API tests (unit + local mock), HTML/UI checks, onboarding flows with a mock
  backend.
- No wallet is created on the production tablet; the existing voter key/journal and chain store
  stay untouched while the 24 h soak runs. Any tablet test happens only after the soak and with
  approval.

## 6. Phased plan and status

| Phase | Content | Status |
|---|---|---|
| 17.1 | Official protocol investigation (this document) | **DONE** (initial; staking details below) |
| 17.2 | Wallet bridge (official z0-wallet reuse), passphrase/session security, Android Keystore | planned — next |
| 17.3 | Staking management (stake/unstake/withdraw/bonds/rewards account) | planned |
| 17.4 | Voting management section (voter status, pairing, registration tasks, history) | planned |
| 17.5 | Rewards section (claim flows, separation of roles, optional auto-claim off by default) | planned |
| 17.6 | Mining section (official z0-miner, optional, thermal/battery guards) | planned |
| 17.7 | Wallet security (Keystore, biometric, auto-lock, no plaintext passphrase, no keys via API) | planned |
| 17.8 | Interface redesign: 12-section dashboard v6 + onboarding wizard | planned |
| 17.11 | Tests on dev networks / fixtures; release build v2.1.0-rc1 (code 11) | planned |
| 17.12 | Update desktop project folder, docs, release notes; approval before tablet upgrade; no GitHub push | planned |

**Open design decisions** (do not block 17.1): whether "external-signing mode" should be
the default for staking on the tablet (spending keys stay on a PC wallet; the tablet holds only
view keys + voter) or whether full wallet-with-passphrase on the tablet is wanted; which QR
scanner dependency is acceptable (CAMERA permission + Apache-2.0 ZXing core vs. no scanning).
