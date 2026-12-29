---
name: Bug report
about: Something does not work as documented
title: "[bug] "
labels: bug
---

## What happened

<!-- A clear description of the problem. -->

## Expected

## Environment

- Gabara Z0 Node version (`run/app-version`, e.g. `2.0.0-rc1 (10)`):
- Upstream versions shown in the dashboard (`z0 v…`):
- Tablet model / Android version / RAM:
- Storage free (dashboard "Storage free"):
- Pruning enabled (`data/z0d.json` present)? yes/no:
- Network: Wi-Fi / Ethernet / other:

## Steps to reproduce

1.
2.
3.

## Logs (redact secrets!)

<!--
  adb shell run-as com.gabara.z0node cat files/z0/run/manager.state
  adb shell run-as com.gabara.z0node tail -n 80 files/z0/logs/service.log
  adb shell run-as com.gabara.z0node tail -n 80 files/z0/logs/z0d.log
  A few lines from files/z0/logs/soak.jsonl around the problem (use jq to pick fields)
  NEVER paste the dashboard token, RPC token, pairing code, voter key or a journal.
-->

```text

```

## Anything else

<!-- Screenshots welcome (redact tokens), especially of the dashboard cards. -->
