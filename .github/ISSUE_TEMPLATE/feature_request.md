---
name: Feature request
about: Suggest an improvement for Gabara Z0 Node
title: "[feature] "
labels: enhancement
---

## What would you like?

## Why is it useful?

## Constraints to keep in mind

- Consensus rules, block format and finality rules belong upstream (z0-Network/z0) and are not
  changed here.
- The app runs without root and without a PC. The default wallet mode is voting-only (no spending
  keys on the device); a full local wallet and external watch-only signing are opt-in in
  Settings → Wallet security → Wallet Mode.
- The minimum pruning depth is the reorg horizon (20,160 blocks); blocks inside that horizon are
  never deleted. The Storage Saver profile prunes older blocks without waiting for network
  finality (upstream stock pruning without finality is capped at the 28,700-block assume-valid
  checkpoint: it releases that initial span and then nothing usable as the chain grows).

## Device / Android version (if relevant)

## Alternatives considered
