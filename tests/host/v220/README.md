# Frozen v2.2.0 sources (compatibility proof)

Frozen copies of the published v2.2.0 sources (git tag `v2.2.0`) kept only to prove the
released v2.2.0 updater and AppUpdate helpers still handle current GitHub release metadata.
Do not edit; the working-tree `dashboard/updater` and `app/src` AppUpdate sources may change.

| File | Tag path | SHA-256 |
| --- | --- | --- |
| `updater/src/main.rs` | `dashboard/updater/src/main.rs` | `1015f3a256f2e9fbf8ea7b1da4da608c44955598ae42819e43adc6d0e6be2a5f` |
| `updater/Cargo.toml` | `dashboard/updater/Cargo.toml` | `bee2579ae22d713b95fabaf6ebaf2f96d058c18b1da5977b3c3a89b4d13c8620` |
| `updater/Cargo.lock` | `dashboard/updater/Cargo.lock` | `fb10565f0ac4892377d6fb3ac990cdbd72ad0bcf8922d0ccdd5ba23cb8a4f0c7` |
| `AppUpdate.java` | `app/src/com/gabara/z0node/AppUpdate.java` | `d621bc97ca4beb9b83796877771a4ad355ec5da24bf93ee3175d9297c395a05c` |
| `AppUpdateManager.java` | `app/src/com/gabara/z0node/AppUpdateManager.java` | `744c0e8d0a35195cb09f07b263ebb2c643132c80fb7843eae8bdda644d8b18ea` |

`tests/host/test_v220_updater_compat.sh` pins these five files, builds the v2.2.0 updater from
`updater/` (target directory under the git-ignored `logs/`) and compiles `AppUpdate.java`.
`AppUpdateManager.java` is recorded only (not compiled by the test).
