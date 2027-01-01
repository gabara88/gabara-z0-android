# Recovery Guide

> **v3.1.0 note (versionCode 34, published 2027-01-01, production-signed):** the backup export and restore flow is stricter. Export needs a passphrase of at least 12 characters, the confirmed device credential (Keyguard) and — for a full-mode signing wallet — an unlocked wallet with a fresh passphrase confirmation; the archive leaves out the dashboard/RPC tokens, the P2P identity, `run/voter.addr`, `run/app-lock.json` and `run/machine-id`. Restore is offered on a fresh installation only, refuses an existing/used voter identity, stops the services first, quarantines the restored journals, staking keystore and pairing under `run/previous-device/restore-<stamp>/`, stays signing-locked until the owner confirms activation with the device credential, and only then carries the previous vote journals to `votes.old` / `z0-wallet.votes.old` (never deleting or rolling back a live journal; a damaged or other-chain `.old` makes the voter refuse to start). A restored installation cannot sign until recovery is verified. See [RELEASE_NOTES-v3.1.0.md](RELEASE_NOTES-v3.1.0.md) and the backup sections in [SECURITY.md](SECURITY.md).
>
> **v3.0.0 note:** updating from 2.2.0 never touches wallet files, the voter key or vote journal, `blocks.z0`, backups or tokens. Back up before updating. The first start (and any start after an unclean stop) reopens the stored chain from the last usable checkpoint (or the whole store when none is usable); proofs already verified are not re-checked. The dashboard shows **First replay after the core update N%** once after a core update (`run/replay-pending.json`) and **Replaying saved blocks N%** otherwise. Never roll back a vote journal. See [MIGRATION_V3.md](MIGRATION_V3.md).

This is the **separate database recovery procedure** for Gabara Z0 Node. It covers what an APK
rollback can and cannot restore, how to back up the irreplaceable files, and how to recover the
chain store when pruning or a crash left it in a bad state.

> Golden rules: **never edit, truncate or partially delete `blocks.z0` by hand; never delete
> unfinalized blocks; never run recovery steps while `z0d` is running.** The app never deletes
> chain data on its own.

## 1. What rollback can and cannot restore

| Rollback via `update_android.sh` / reinstalling the previous APK | Restored? |
|---|---|
| App binaries (`z0d`, `z0-voter`, `z0-dashboard`, `z0-updater`) | Yes — assets are re-extracted when the APK changes |
| Voter key, voter journal, `voter.json`, `genesis.json`, RPC token, peers, chain store | Untouched by an APK install/rollback |
| Records already rewritten by proof pruning (now digest form) | **No.** Pruned proofs are gone from this store. An older `z0d` cannot bring them back |
| A chain store deleted or damaged by the user | No — only a backup or a fresh sync can |

**Pruning is one-way for the rewritten blocks.** This applies to proof pruning in general and to
**Gabara Storage Saver** (this app's own storage profile, not an official Z0 feature). Turning
Storage Saver off or rolling back the APK does not bring removed proofs back. After pruning,
those blocks keep their ids, statements and state and the node keeps syncing, serving digest-form
blocks and voting. If the full proofs of a pruned block are needed again (for example to verify
them independently or to serve a syncing peer that requires whole blocks), the local store cannot
provide them: they must come from a backup that still contains them or an available peer/archive
node that still stores them, and the local store rebuilt from scratch (section 4).

Upstream's own sync rule: a new node takes blocks **at or below the assume-valid checkpoint
(53,000 on main with the bundled z0 3.0.1 core; 46,500 in 3.0.0, 28,700 in 2.2.0)** in digest
form where peers offer them. So even a full resync does not guarantee whole proofs for that
early range — keep an archive node if you need them.

**Slashing evidence and watchtowers.** An attestation or session-key registration is a stake
proof inside the block that included it; pruning drops the stake proofs of blocks older than the
retention depth (2,880 blocks one day, 20,160 blocks seven days), while equivocation evidence
must carry the original proofs. `submitvoteevidence` (a session-key double or surround vote) is
accepted only through the 7th epoch after the offence period's epoch (`EVIDENCE_EPOCHS = 7` in
`finality.rs`), i.e. from the start of the offence period to the end of that epoch: 20,520 to
23,040 blocks on main (7 epochs + 360 blocks at the shortest, 8 epochs at the longest; 2,880
blocks per epoch, 360-block key periods). `submitevidence` (a double attestation) has no epoch
limit in the ledger. A bond holder or watchtower therefore cannot
build `submitevidence` / `submitvoteevidence` for those pruned blocks from this node's own
store: run an archive node (`archive: true`) or obtain the proofs from an archive node or a
peer that still holds the whole block. Attesting, claiming, exiting, withdrawing and routine
sync are unaffected (see `docs/PRUNING.md`, “Slashing evidence and watchtowers”).

## 2. Backing up the voter key and journal

Everything else can be recreated (the chain by syncing), but the **voter key** is the identity of
this voter and should be backed up.

> These `adb run-as` commands need the debuggable test-signed/sideload build (`dist/apk/z0node.apk`). The
> non-debuggable release-signed APK refuses `run-as`; on it, use **Settings → Backup & recovery →
> Export app backup** (it includes the voter key and vote journal). The export needs a passphrase
> of at least 12 characters, the Android screen lock (Keyguard) and — when a full-mode signing
> wallet is unlocked — a fresh wallet passphrase confirmation. Per-installation credentials are never in
> the archive: the dashboard/RPC tokens, the P2P identity, `run/voter.addr`, `run/app-lock.json`
> and `run/machine-id` are excluded. See §5b for restoring it.

```bash
# on the PC, into a private folder that never goes into any repository
adb exec-out run-as com.gabara.z0node tar -cf - files/z0/data/voter \
    files/z0/data/genesis.json files/z0/data/installed-releases.json \
    files/z0/data/p2p-identity > z0node-backup-$(date +%Y%m%d).tar
tar -tf z0node-backup-$(date +%Y%m%d).tar          # verify it is readable
sha256sum z0node-backup-$(date +%Y%m%d).tar > z0node-backup.tar.sha256

# hashes to compare before/after any upgrade or recovery
adb shell run-as com.gabara.z0node sha256sum files/z0/data/voter/voter.key \
    files/z0/data/voter/votes files/z0/data/voter/voter.json files/z0/data/genesis.json
```

Keep the backup offline (encrypted disk/USB). The tar contains the voter private key — treat it
like a wallet. A second copy on a separate device is wise.

## 3. Interrupted pruning or a crash during a prune pass

Nothing to do manually — the prune journal handles it:

- A batch is written to `blocks.z0.prune` (checksummed with SHA3-512) and synced **before** the
  store is modified. On the next start `store` opens → `prune::recover` applies any complete
  journal again and empties it.
- If the process died between writing the new digest payload and its trailing checksum, the
  journal is complete and the store opens with the rewritten record validated from the journal.
- If the journal is torn (crash while writing the journal itself) it is ignored by `decode`; the
  store was never touched by that batch.
- A journal left next to a store it no longer matches (store replaced) is detected and dropped
  (`z0d: prune journal does not match the block store; dropped`).

Do **not** delete `blocks.z0.prune` unless a maintainer asks for it. `prune_finality` /
`prune::tests` cover these paths (see `docs/PRUNING.md` and the patch tests).

Signs of trouble in `z0d.log`: `corrupt`, `bad data`, `panic`, `database error`, or the store
refusing to open. Follow section 4.

## 4. Rebuilding the chain store from scratch (full resync)

Use this when the store cannot be opened, is believed damaged, or you deliberately want a fresh
store (for example after heavy pruning when you need whole proofs again).

Before you start: ensure **60 GB or more of free space** for the new store — requirements grow as
the blockchain grows. If you keep the old store on disk while the new one grows back, you need
room for both (roughly twice the chain size). The voter directory is not touched.

```bash
# 1. stop the node gracefully and confirm everything is down
adb shell run-as com.gabara.z0node sh -c 'echo stop > files/z0/run/ctl'
sleep 10
adb shell run-as com.gabara.z0node pidof z0d z0-voter z0-dashboard   # expect only dashboard (if anything)

# 2. save the voter data (and hashes) as in section 2
# 3. move the old store aside — do not delete it until the new node is healthy
cd files/z0/data 2>/dev/null || cd .
adb shell run-as com.gabara.z0node sh -c 'cd files/z0/data && mkdir -p store-old && mv blocks.z0 blocks.z0.statements blocks.z0.prune checkpoint.z0 store-old/ 2>/dev/null; ls -la'
#    optional, rebuildable caches can also be moved: verifier-cache witness archive
#    keep: genesis.json, voter/, rpc-token, p2p-identity, peers.txt, installed-releases.json,
#          epoch-roots/, payment-suites/, stake-suites/

# 4. start again through the control channel
adb shell run-as com.gabara.z0node sh -c 'echo start > files/z0/run/ctl'
# 5. watch progress
adb shell run-as com.gabara.z0node tail -n 20 files/z0/logs/z0d.log
```

`z0d` creates a new `blocks.z0` and syncs from the seeds and discovered peers (taking the
checkpoint and digest-form history that peers serve). The dashboard shows the height rising; the
voter re-attaches using the existing key/journal. Once the node is at tip and healthy, verify the
voter key hash is unchanged and remove `store-old/` to get the space back
(`adb shell run-as com.gabara.z0node rm -rf files/z0/data/store-old` — this deletes only the
store you moved aside yourself; it is irreversible).

If old data must be kept but space is tight, move the old store to a PC first:
`adb exec-out run-as com.gabara.z0node cat files/z0/data/blocks.z0 > blocks-old.z0`.

## 5. Restoring the voter key after a lost tablet or uninstall

Uninstalling the app deletes `files/z0` (including the voter key). To restore on a new
installation:

```bash
# install the same (or newer) APK; open it once to create files/z0, then STOP the service:
adb shell run-as com.gabara.z0node sh -c 'echo stop > files/z0/run/ctl'
sleep 8
# push the backup tar and extract only the voter directory into the app's data dir
adb push z0node-backup-YYYYMMDD.tar /data/local/tmp/z0bak.tar
adb shell run-as com.gabara.z0node sh -c 'tar -xf /data/local/tmp/z0bak.tar files/z0/data/voter files/z0/data/genesis.json'
adb shell run-as com.gabara.z0node sh -c 'chmod 600 files/z0/data/voter/voter.key files/z0/data/voter/votes files/z0/data/voter/voter.json'
adb shell run-as com.gabara.z0node sha256sum files/z0/data/voter/voter.key     # compare with the backup hash
# move the old vote journal aside: it carries the old device's host hash (a new or reinstalled
# installation has a new run/machine-id), so the voter would refuse it as "made on another machine"
adb shell run-as com.gabara.z0node mv files/z0/data/voter/votes files/z0/data/voter/votes.old
adb shell run-as com.gabara.z0node sh -c 'echo start > files/z0/run/ctl'
```

The `mv` step is needed for any vote journal written by this build (it carries the `host` hash of
the device that wrote it), including a same-tablet uninstall/reinstall, because `run/machine-id`
is regenerated on every fresh installation. **Why `votes.old` and not `rm`:** the move-aside keeps
the journal — never delete it. When the voter creates the new live journal (`data/voter/votes`)
it imports that sibling `votes.old`: the records and the floor of the old journal carry over into
the new installation's journal, so the moved-aside history still protects against a double vote
or a surrounding vote across installations and registration periods for the records that carry
the bond tag (records written by current versions — the tag lets a link of the same bond in a
later registration period be matched even though the new installation's session keys differ); a
legacy record without a bond tag cannot be matched across different installations' keys — across
devices it contributes only its floor (and a re-vote can never go below the recorded floor).
The old file itself stays untouched as the preserved journal. A damaged, oversized (over 8 MiB)
or other-chain `votes.old` makes the voter refuse to start (fail closed); restore a good copy
rather than deleting it. Never roll back or delete a vote journal.
The `run-as` commands need the debuggable
test-signed/sideload build; the non-debuggable release-signed APK refuses `run-as` (use Settings
→ Backup & recovery, or clear the app data).

The running voter holds the vote-journal lock (`flock(2)` on `votes.lock`) for as long as it
runs; the kernel releases it when the voter exits or crashes, so no lock owner file exists to go
stale. A leftover `votes.lock.owner` from v3.0.3 or older is ignored (it can be deleted). Do not
restore `run/` from another device (it contains the old dashboard token and state files); the
app recreates them.

**Vote-journal host binding (journal-safety patch).** On Android the voter journal is bound to
the installation's random host id (`run/machine-id`, passed to the processes as
`Z0_MACHINE_ID`; the header carries only its SHA3 hash as `host`). A journal copied to another
device/installation is refused with *"was made on another machine; a copy must not vote"* and
left unchanged — moving it aside starts a new installation (the next registration votes). A
journal from v3.0.3 or older has no `host` field: the first open binds it (on whichever device
opens it first).
`voter.json` also records `ever_issued` once a key was issued; that marker survives ageing and
pruning and is what lets the app tell a never-used auto-created voter from a used one. A legacy
`voter.json` without the field is treated as used on its first open when its `issued`/`counted`
lists are non-empty; with empty lists it stays unknown and is accepted only with a floor-less
single header line.

## 5b. Restoring the full app backup (new device, reinstall or test-signed → release)

Use **Settings → Backup & recovery → Restore app backup** on a **fresh installation** only: the
app requires `run/install.json` `fresh:true`, no wallet file (`z0-wallet.*`), a pristine
never-used voter identity (`voter.key` + `voter.json` with empty `issued`/`counted` and
`ever_issued:false`, and a vote journal that is exactly one valid `z0-vote-journal` v1 header
line) and no pending restore. A legacy `voter.json` without `ever_issued` is accepted only with
a floor-less single header line (a journal with a floor could belong to an aged-out used voter).
An in-place app update rewrites an existing `run/install.json` `fresh:true` entry to
`fresh:false` (upgraded installations are never fresh); a missing `install.json` is treated as
fresh (the first start before the service wrote it). Upgraded installs (`fresh:false`) or a
used voter cannot restore in place — uninstall and reinstall first.

What happens, in order:

1. The archive is decrypted and validated **before anything is stopped** (a wrong passphrase or
   bad archive changes nothing).
2. The services (`z0d`, `z0-voter`, `z0-dashboard`, miner, updater) are stopped under the
   watchdog lock; the restore is refused if a wallet operation is running. Freshness is
   re-checked immediately before writing.
3. This device's own voter identity (`voter.key`/`voter.json`), vote journal (`data/voter/votes`,
   lock files), journals, lock files and any wallet journals are **moved, never deleted**, to
   `run/previous-device/restore-<stamp>/local/`. The backup's
   anti-double-sign journals (vote/staking journals, registrations, staking log), its staking
   keystore and a LAN pairing (the pairing file's own address, or `run/voter.addr` in older
   backups) are written **verbatim** to `run/previous-device/restore-<stamp>/backup/` — not to
   live paths; a quarantined LAN pairing must be re-paired.
4. `run/restore.pending.json` is written **before** any live file. While it exists, `z0d` starts
   without `--voter` (and any `z0-voter` is stopped) and the dashboard refuses to start the
   staking daemon: the restored installation **cannot sign votes or attestations**.
5. The wallet file, voter key, settings and address book are restored live. Tokens, P2P
   identity, `run/voter.addr` and `run/app-lock.json` are not transferred (the dashboard token
   of the fresh install stays valid; the voter endpoint stays loopback; device-lock protection
   defaults to ON). Re-pair the wallet after moving devices.

**Activation (D5).** Only when the old device is stopped and its app data wiped/uninstalled (or
this is the same device reinstalled) confirm in **Settings → Backup & recovery → Confirm the
previous device is retired**. The Android device credential is required; the app copies the
quarantined backup vote journals to the `.old` siblings of the new live journals — the archived
voter vote journal to `data/voter/votes.old` and the archived wallet vote journal to
`data/wallet/z0-wallet.votes.old` (from the backup's live journal name, or from its `.old` name
when the backup was taken from a restored device whose journals were not yet started) — so the
new journals inherit the previous vote history (records and floor are imported from
`<journal>.old`; only for a regular backup journal of 1 byte–8 MiB, and never overwriting an
existing live journal or `.old`). `recovery.json` records `vote_history_imported` and
`vote_history_files` for the `.old` files actually present after activation (including one
carried by an earlier interrupted attempt). Backups include `data/voter/votes.old` when present
(kept quarantined on restore), and exporting a backup is refused while a restore is pending (the
restored vote journals are still quarantined) — activate or reset first. The app then writes
`recovery.json` into the preserved archive, removes `run/restore.pending.json` and restarts the
node, which then creates fresh journals (the vote journal gets a new random installation id
bound to this device's `run/machine-id`; the staking journal is created with a restore barrier
at the current epoch). The staking journals, registrations, staking log and staking keystore
stay quarantined and are never carried to live paths. Never activate while the old
device/installation still runs: two signers with the same keys can lose funds or forfeit bonds.
Never roll back or delete the preserved
journals. After activation, if a wallet was restored, run **Recover bonds** (Staking → My Bonds)
to rebuild the staking keystore — it is rebuilt with `created_here=false`, keeping the restore
barrier at the current epoch — then **Start automatic attestations**.

## 5a. Wallet backup, restore and recovery (v2.1.0-rc1; UI updated in v2.2.0-rc1)

Only relevant if you chose a wallet mode on the tablet (default is voting-only — no wallet file
exists).

> **v2.2.0-rc1 notes.** The same backup/restore/phrase/view-key flows are in Wallet → More and
> Settings → Backup & recovery (each requires fresh re-authentication; Settings shows the time of
> the last backup made through the panel, `run/wallet.last-backup`). If you copied the staking
> sidecars from a PC wallet, keep them together with
> `z0-wallet.json`: `.staking`, `.stakesign`, `.staking-log`, `.votes` (and `.registrations`) are
> part of the official wallet state and the anti-double-sign journal protects against
> double-attestation. Do **not** copy `run/wallet.bonds.json`, `run/addressbook.json` or
> `run/history.jsonl` between devices — they are convenience caches only. Installing an update
> stops the running staking daemon and locks the wallet; after the update re-unlock and start the
> daemon again (consent + fresh-auth).

**Where it lives.** `files/z0/data/wallet/z0-wallet.json` (official encrypted wallet file,
Argon2id + AES-256-GCM) plus, if paired, `files/z0/data/wallet/z0-wallet.voter` (the official
`<wallet>.voter` pairing file). The file
is useless without the passphrase; still treat it as sensitive. Nothing in the app can recover a
lost passphrase or a lost file on its own.

**Make backups (Wallet tab → More → Export backup + recovery key, or Settings → Backup & recovery; wallet unlocked):**

- **Export backup + recovery key** produces two separate things: an encrypted backup file and a
  32-byte recovery key (hex). **Both** are needed to restore; they are shown once, deleted from
  the dashboard, and cleared from the job on the next poll. Store them offline, separately
  (e.g. backup file on a USB stick, recovery key on paper).
- **Show recovery phrase** displays the 24-word phrase once. Anyone with the phrase can spend
  the funds; write it on paper, offline.
- **Export view key** (incoming-only, or `--full`) is for a watch-only wallet on this tablet
  (external mode) or elsewhere; it reveals incoming payments (and with `--full` spends and
  subaddresses) — treat it like a backup, not as a spending key.
- An encrypted copy of the app data also exists in the pre-upgrade backup made by
  `scripts/update_android.sh` (`backups/`), but that is a convenience, not a substitute for the
  wallet backup + phrase kept offline.

**Restore after a lost tablet, uninstall or data wipe:**

1. Install the app, open the dashboard, **Settings → Wallet security → Wallet Mode → Full local wallet**.
2. Wallet tab → **Import an existing wallet**:
   - *From the 24-word recovery phrase*: paste the 24 words, set the **birthday height** to the
     block height when the wallet was first funded (0 scans from genesis — slower), choose a new
     passphrase for this device → **Restore from phrase**; or
   - *From a backup file and its recovery key*: paste the backup JSON and the hex recovery key,
     choose a new passphrase → **Restore from backup**.
3. Wait for the restore job to finish (the official `z0-wallet restore` scans the chain from the
   birthday using the local node). Then unlock the wallet.
4. Staking bonds, transfer history and the reward account are on-chain and reappear after the
   scan. Re-pair the voter if you use the staking daemon / voting tools (**Voting** tab).

**Keystore-sealed passphrase (optional, in-app panel).** `files/z0/run/wallet.sealed` is only a
convenience: ciphertext sealed by the Android Keystore key of **this device** (new saves use the
`v2:` format with a key bound to the device lock, usable 30 s after a device-credential
confirmation; legacy `v1:` saves still open, are labelled as the old format, and are upgraded
to `v2:` on the next device-lock unseal or a new save — until then a screen-lock change does
not invalidate them). It is not a
backup — it cannot be unsealed on another device, and it is cleared when a wallet is created or
restored and by **Forget**. Changing the device screen lock invalidates and removes a `v2:`
save (the wallet file is unaffected): tap **Unlock with device lock** once (it reports the
change and removes the unusable save) or **Forget saved passphrase**, then enter the passphrase
and save it again. A temporary Keystore error while unsealing keeps the saved passphrase so it
can be retried or forgotten. Never copy it between devices or restore it from a backup.

**Manual file copy (advanced).** While the wallet is locked you may copy the encrypted wallet
directory out for safekeeping:

```bash
adb exec-out run-as com.gabara.z0node tar -cf - files/z0/data/wallet | cat > wallet-files-YYYYMMDD.tar
```

Restore it the same way as the voter key (§5) with the wallet **locked** and the app stopped; do
not copy `run/` files (dashboard token, `wallet-rpc-token`, `wallet.sealed`) between devices.

**Forgotten passphrase.** If you still have the 24-word phrase or the backup file + recovery key,
restore into a fresh wallet file with a new passphrase as above. Without either, the wallet
cannot be recovered — nobody, including this app, holds a copy of your passphrase or phrase.

## 6. Emergency checklist

1. Keep the tablet on power; do not clear app data or uninstall.
2. Copy out `files/z0/logs/service.log`, `z0d.log` and `files/z0/data/blocks.z0.prune` for
   diagnosis. These raw files are app-private; apart from the pairing-code scrub below the app
   does not rewrite them. On Android z0d no longer writes the voter pairing code to
   `logs/z0d.log` (`NodeService` passes `Z0_NO_PAIRING_CODE_LOG=1`; z0d logs only
   `voter fingerprint <fp> (pairing code hidden from logs; show it in the dashboard in full wallet mode: Staking & Voting -> Voting -> Show pairing code)`
   at voter-key creation, and the code is shown only through full wallet mode → Staking &
   Voting → Voting → Show pairing code, which requires the unlocked wallet and a fresh
   passphrase confirmation). Logs written by earlier versions may still contain a pairing code
   until `NodeService` starts z0d: it rewrites `logs/z0d.log` in place replacing every `z0v1:…`
   code with `z0v1:[redacted]` (and logs how many were masked). Raw logs may still contain other
   diagnostic text and device details. Redact tokens, cookies, any pairing codes and personal
   addresses before sharing a raw log; the in-app **System → Diagnostics & Logs** viewer and its
   "Download log text" button only ever receive redacted text (tokens, cookies, Bearer
   headers and `z0v1:` pairing codes are masked before display or search).
3. Compare the voter key/journal hashes with your backup.
4. If the node won't become healthy after stop/start, use section 4; the chain can always be
   re-synced, the voter key cannot be recreated.
5. After recovery, check the dashboard: node at tip, peers > 0, voter running with the journal
   lock, storage forecast sensible.
