# z0 Voter

`z0-voter` casts the finality votes of your z0 stake from an always-on machine, so the wallet
does not have to stay open. It holds voting keys only.

- Makes a weekly voting key for each bond and gives the wallet only the public half. The wallet
  registers it on chain.
- Signs checkpoint votes through its own z0 node, every 5 blocks.
- Never holds a spending key or a bond secret. It cannot move coins or unbond.
- Needs no wallet passphrase, so it starts with the machine.
- Offline time costs only the votes of that time. Nothing is ever slashed.

Weekly voting keys start at block 60,480. Rewards are still claimed by the wallet, once per
epoch while it is online. Open it at least once a week so it registers the voter's keys.

## Requirements

The voter runs beside its own full node (`z0d`), and the node sets the requirements.

| | Minimum | Recommended |
|---|---|---|
| CPU | 2 cores, x86_64 | 2 to 4 cores |
| Memory | 2 GB | 4 GB |
| Disk | 50 GB SSD | 80 GB SSD |
| Network | inbound TCP 39771 from your wallet | also TCP 9931 for inbound peers |
| Uptime | always on | always on, restart on failure |

Measured on 25 December 2026, z0 2.0.0, main at about height 39,000:

| | z0-voter | z0d (not archive) |
|---|---|---|
| Memory | 7 MB | 0.7 GB warm, 2.1 GB peak during the start replay |
| CPU | under 0.1% of one core | about 0.25 of one core averaged over 4.5 hours, including catch-up |
| Disk | under 1 MB | 32.3 GB |

The voter figure is an unpaired voter polling its node. Each vote adds one ML-DSA-87
signature, 0.7 to 2.4 ms. The chain grows with use, so leave room on the disk. The first sync
downloads the whole chain, about the size of the disk figure above.

## Download

`z0-voter` ships in the z0 release archives next to `z0d`:
[z0 v2.0.0](https://github.com/z0-Network/z0/releases/tag/v2.0.0).

| Archive | Platform |
|---|---|
| `z0-2.0.0-g20fab19-x86_64-linux-gnu.tar.gz` | Linux x86_64 |
| `z0-2.0.0-g20fab19-x86_64-windows-gnu.zip` | Windows x86_64 |

Check the archive against the `SHA256SUMS` published with the release, then the files inside
it:

```
sha256sum -c SHA256SUMS --ignore-missing
tar xzf z0-2.0.0-g20fab19-x86_64-linux-gnu.tar.gz
cd z0-2.0.0-g20fab19-x86_64-linux-gnu
sha256sum -c SHA256SUMS
```

## Setup on a VPS

Debian 12 or Ubuntu 22.04 and later. As root, from the unpacked archive:

```
install -m 0755 bin/z0d bin/z0-voter /usr/local/bin/
install -m 0644 systemd/z0d@.service /etc/systemd/system/
install -m 0644 systemd/sysusers.d/z0.conf /usr/lib/sysusers.d/
systemd-sysusers
install -d -o z0 -g z0 -m 0700 /var/lib/z0d/main
cp -a network/genesis.json network/payment-suites network/stake-suites network/epoch-roots /var/lib/z0d/main/
chown -R z0:z0 /var/lib/z0d/main
install -d /etc/z0
install -m 0644 examples/main.env /etc/z0/main.env
```

Add the voter to `Z0D_ARGS` in `/etc/z0/main.env`, with the address your wallet reaches:

```
Z0D_ARGS=--network main --voter 203.0.113.5:39771 --seed ...
```

Keep the `--seed` entries that are already there. Open the ports and start:

```
ufw allow 39771/tcp
ufw allow 9931/tcp
systemctl daemon-reload
systemctl enable --now z0d@main
journalctl -u z0d@main -f
```

On the first start z0d creates the voter key in `/var/lib/z0d/main/voter` and prints the
pairing code:

```
z0d: voter in /var/lib/z0d/main/voter answering on 0.0.0.0:39771; pairing code z0v1:203.0.113.5:39771:...
```

The code carries a pairing secret. Keep it private. The first start replays and syncs the
chain, which takes a while. The voter waits for the node.

## Setup on a home PC

Any always-on x86_64 PC works. On Linux, follow the VPS steps. On Windows, from PowerShell in
the unpacked archive:

```
$data = "$env:LOCALAPPDATA\z0\voter-node"
New-Item -ItemType Directory -Force $data
Copy-Item -Recurse network\genesis.json, network\payment-suites, network\stake-suites, network\epoch-roots $data
.\bin\z0d.exe --network main --voter 192.168.1.20:39771 $data 127.0.0.1:9930 0.0.0.0:9931
```

Use the PC's own address on your network and allow z0d through Windows Firewall when asked.
The wallet then reaches the voter while it is on the same network. To pair from elsewhere,
forward TCP 39771 on the router and give the public address instead. If the wallet's built-in
node runs on the same PC, it already uses other ports.

To start it with Windows, create a task in Task Scheduler: trigger At startup, action
`z0d.exe` with the arguments above and the full data path, "Run whether user is logged on or
not".

## Pair with the wallet

Desktop wallet, Stake page, Voter section. Pair one of two ways.

**Pairing code.** Paste the code from the voter's first start, enter the wallet passphrase and
press Pair.

![Pair with a code](docs/pair-code.png)

**New voter key.** The wallet makes the key instead. Enter the voter's address, choose where to
save the setup file and press Create. Copy the file to the voter machine and start z0d once with
`--voter-setup`. z0d imports the key and removes the file.

![Make a new voter key](docs/new-voter-key.png)

```
install -o z0 -g z0 -m 0600 voter-setup.json /var/lib/z0d/main/
# in /etc/z0/main.env
Z0D_ARGS=--network main --voter 203.0.113.5:39771 --voter-setup /var/lib/z0d/main/voter-setup.json --seed ...
```

The option is ignored once the key is imported, so it can stay in the file.

Once paired, the wallet shows the voter's address and the voter votes from the next week.

![Paired](docs/paired.png)

After pairing, open the wallet at least once a week. Each time, it asks the voter for the next
week's keys and registers them on chain, with nothing to do by hand. A wallet pairs with one
voter at a time, and pairing another replaces it. Remove ends the pairing and the wallet votes
with its own keys again from the next week.

Command line:

```
z0-wallet voter-pair z0v1:203.0.113.5:39771:<fingerprint>:<secret>
z0-wallet voter-setup --address 203.0.113.5:39771 voter-setup.json
```

When the wallet cannot reach the voter, move the weekly request by file:

```
z0-wallet voter-request request.json
z0-voter --dir /var/lib/z0d/main/voter answer request.json answer.json
z0-wallet voter-import answer.json
```

Print the pairing code again at any time:

```
sudo -u z0 z0-voter --dir /var/lib/z0d/main/voter code --address 203.0.113.5:39771
```

## Run as a service

The `z0d@main` unit from the archive runs the voter: `--voter` in `Z0D_ARGS` starts
`z0-voter` from the same directory as `z0d`, restarts it if it stops and stops it with the
node. The unit restarts z0d on failure and starts it at boot.

```
systemctl status z0d@main
journalctl -u z0d@main | grep -E 'voter|key '
```

`key <n>: ...` lines report each vote. `waiting for z0d` means the node is still starting.

The voter also runs on its own against a node you already have:

```
z0-voter --dir /var/lib/z0-voter init --address 203.0.113.5:39771
z0-voter --dir /var/lib/z0-voter run --node http://127.0.0.1:9930 \
  --token-file /var/lib/z0d/main/rpc-token --listen 0.0.0.0:39771
```

## Update

```
sha256sum -c SHA256SUMS --ignore-missing
tar xzf z0-<version>-x86_64-linux-gnu.tar.gz
install -m 0755 z0-<version>-x86_64-linux-gnu/bin/z0d z0-<version>-x86_64-linux-gnu/bin/z0-voter /usr/local/bin/
systemctl restart z0d@main
z0-voter --version
```

Copy any new files from the archive's `network/` directory into `/var/lib/z0d/main` when the
release notes say so. The voter key stays in `/var/lib/z0d/main/voter`, so no new pairing is
needed.

## Files

| Path | |
|---|---|
| `<data_dir>/voter/voter.key` | voter secret, mode 0600 |
| `<data_dir>/voter/voter.json` | chain id and the keys given to the wallet |
| `<data_dir>/voter/votes` | vote journal, which refuses to sign a conflicting vote |
| TCP 39771 | key requests from the paired wallet, signed with the pairing secret |
| 127.0.0.1:9930 | node RPC, local only |

Lose the voter key and nothing is at risk: pair a new voter. Never run one voter key on two
machines.

## Source

`z0-voter` is built from [z0-Network/z0](https://github.com/z0-Network/z0)
(`crates/z0-wallet/src/bin/z0-voter.rs`) with the rest of the release. Report security issues
as described in its `SECURITY.md`.

## License

MIT. See [LICENSE](LICENSE).
