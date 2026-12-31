# Recovery Guide

> **v3.0.0 note:** updating from 2.2.0 never touches wallet files, the voter key or vote journal, `blocks.z0`, backups or tokens. Back up before updating. The first start replays the stored block store once; never roll back a vote journal. See [MIGRATION_V3.md](MIGRATION_V3.md).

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
(28,700 on main)** in digest form where peers offer them. So even a full resync does not
guarantee whole proofs for that early range — keep an archive node if you need them.

## 2. Backing up the voter key and journal

Everything else can be recreated (the chain by syncing), but the **voter key** is the identity of
this voter and should be backed up.

> These `adb run-as` commands need the debuggable test-signed/sideload build (`dist/apk/z0node.apk`). The
> non-debuggable release-signed APK refuses `run-as`; on it, use **Settings → Backup & recovery →
> Export app backup** (it includes the voter key and vote journal).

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
adb shell run-as com.gabara.z0node sh -c 'echo start > files/z0/run/ctl'
```

The running voter holds the vote-journal lock (`flock(2)` on `votes.lock`) for as long as it
runs; the kernel releases it when the voter exits or crashes, so no lock owner file exists to go
stale. A leftover `votes.lock.owner` from v3.0.3 or older is ignored (it can be deleted). Do not
restore `run/` from another device (it contains the old dashboard token and state files); the
app recreates them.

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
convenience: ciphertext sealed by the Android Keystore key of **this device**. It is not a
backup — it cannot be unsealed on another device, and it is cleared when a wallet is created or
restored and by **Forget**. Never copy it between devices or restore it from a backup.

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
   diagnosis.
3. Compare the voter key/journal hashes with your backup.
4. If the node won't become healthy after stop/start, use section 4; the chain can always be
   re-synced, the voter key cannot be recreated.
5. After recovery, check the dashboard: node at tip, peers > 0, voter running with the journal
   lock, storage forecast sensible.
