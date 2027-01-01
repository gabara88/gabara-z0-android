package com.gabara.z0node;

import java.io.ByteArrayInputStream;
import java.io.ByteArrayOutputStream;
import java.io.File;
import java.io.FileOutputStream;
import java.nio.charset.StandardCharsets;
import java.security.MessageDigest;
import java.util.HashSet;
import java.util.List;
import java.util.Map;
import java.util.Set;
import java.util.regex.Pattern;
import java.util.zip.ZipEntry;
import java.util.zip.ZipInputStream;

/**
 * Host tests for the v3.2.0 guided vote-journal recovery policy (VoteJournalRecovery) and the
 * export backup manifest (BackupZip.createWithManifest / backupLastJson).
 *
 * All fixtures are synthetic (random-looking hex digests, a made-up status shaped like the
 * dashboard's /api/status with the real field names of wallet.rs summary_json / main.rs status
 * plus the v3.2.0 additions of RECOVERY_CONTRACT.md). No Android imports, no device, no real
 * wallet/journal data. Run with tests/host/run_java_tests.sh.
 */
public class VoteJournalRecoveryTest {
    static int pass = 0, fail = 0;

    static void check(String name, boolean ok) {
        if (ok) {
            pass++;
            System.out.println("ok   - " + name);
        } else {
            fail++;
            System.out.println("FAIL - " + name);
        }
    }

    static void eq(String name, Object want, Object got) {
        boolean ok = want == null ? got == null : want.equals(got);
        if (ok) {
            pass++;
            System.out.println("ok   - " + name);
        } else {
            fail++;
            System.out.println("FAIL - " + name + " (want " + want + ", got " + got + ")");
        }
    }

    static final String WD = "a1b2c3d4e5f60718293a4b5c6d7e8f90a1b2c3d4e5f60718293a4b5c6d7e8f90"; // synthetic wallet digest
    static final String VD = "b2c3d4e5f60718293a4b5c6d7e8f90a1b2c3d4e5f60718293a4b5c6d7e8f90a1"; // synthetic voter digest
    static final String AD = "c3d4e5f60718293a4b5c6d7e8f90a1b2c3d4e5f60718293a4b5c6d7e8f90a1b2"; // synthetic aside digest
    static final String CHAIN = "d4e5f60718293a4b5c6d7e8f90a1b2c3d4e5f60718293a4b5c6d7e8f90a1b2c3";
    static final Pattern HEX64 = Pattern.compile("[0-9a-f]{64}");

    // ---------------------------------------------------------------- synthetic status fixture

    /** The probe's "no preserved archive" aside object. */
    static String asideAbsent() {
        return "{\"present\":false,\"status\":\"absent\",\"identical_to_live\":null,\"host_state\":null,\"records\":null,\"floor\":null,\"digest\":null}";
    }

    /** A typed probe object for one journal kind with the given status (aside absent). */
    static String probe(String kind, String status, String confirmedJson, String chainMatchesJson, String digestJson) {
        String hs = "matches";
        if ("host_mismatch".equals(status)) hs = "differs";
        else if ("unbound".equals(status)) hs = "unbound";
        else if ("host_unverifiable".equals(status)) hs = "here_unavailable";
        else if ("damaged".equals(status)) hs = "invalid";
        return "{\"v\":1,\"kind\":\"" + kind + "\",\"status\":\"" + status + "\",\"confirmed\":" + confirmedJson
                + ",\"reason\":\"\",\"size\":1234,\"records\":3,\"floor\":12,\"bond_tagged\":3,\"untagged\":0"
                + ",\"chain_matches\":" + chainMatchesJson + ",\"host_state\":\"" + hs + "\",\"writer_locked\":false"
                + ",\"digest\":" + digestJson + ",\"aside\":" + asideAbsent()
                + ",\"checked_at\":1767225600,\"recoverable\":false,\"recovery_phase\":null,\"recovery_at\":null}";
    }

    /** A confirmed host-mismatch probe object (the only recoverable live state). */
    static String hm(String kind, String digest) {
        return probe(kind, "host_mismatch", "true", "true", "\"" + digest + "\"")
                .replace("\"recoverable\":false", "\"recoverable\":true");
    }

    /** A healthy (this-device) probe object. */
    static String ok(String kind, String digest) {
        return probe(kind, "ok", "false", "true", "\"" + digest + "\"");
    }

    /** A live-missing journal with a fully specified aside object. */
    static String missingAside(String kind, String presentJson, String statusJson, String identicalJson, String hostStateJson, String digestJson, String phaseJson) {
        return "{\"v\":1,\"kind\":\"" + kind + "\",\"status\":\"missing\",\"confirmed\":false,\"reason\":\"\",\"size\":null"
                + ",\"records\":null,\"floor\":null,\"bond_tagged\":0,\"untagged\":0,\"chain_matches\":null,\"host_state\":null"
                + ",\"writer_locked\":false,\"digest\":null"
                + ",\"aside\":{\"present\":" + presentJson + ",\"status\":" + statusJson + ",\"identical_to_live\":" + identicalJson
                + ",\"host_state\":" + hostStateJson + ",\"records\":4,\"floor\":20,\"digest\":" + digestJson + "}"
                + ",\"checked_at\":1767225600,\"recoverable\":true,\"recovery_phase\":" + phaseJson + ",\"recovery_at\":null}";
    }

    /** The interrupted-move resume variant: live missing + valid foreign aside. */
    static String resume(String kind, String asideDigest) {
        return missingAside(kind, "true", "\"ok\"", "null", "\"differs\"", "\"" + asideDigest + "\"", "\"reviewable\"");
    }

    /** A realistic /api/status document built from the dashboard's real field names. */
    static final class St {
        String walletMode = "full";
        boolean walletExists = true;
        boolean unlocked = true;
        String freshSecsLeft = "90";
        String busyJob = "null";
        boolean daemonRunning = false;
        boolean daemonStarting = false;
        boolean daemonPaused = false;
        boolean restorePending = false;
        boolean updatePending = false;
        boolean rpcRunning = true;
        boolean syncPresent = true;
        String staleField = "\"balance_stale\":false";
        String syncError = "null";
        boolean errorActive = false;
        String syncedUnix = "1767225600";
        String lastOkUnix = "1767225600";
        boolean nodeRunning = true;
        boolean nodeRpcOk = true;
        String nodeSyncState = "synced";
        String keyPeriodBlocks = "40";
        String epochBlocks = "20";
        boolean includeFinalityParams = true;
        boolean includeStaking = true;
        String walletJournal = hm("wallet", WD);
        String voterJournal = ok("voter", VD);
        String backup = "{\"last\":{\"at\":1767225600,\"files\":12,\"bytes\":1234,\"manifest_journal_match\":{\"wallet\":true,\"voter\":true}}}";
        String walletLastError = "null";
        String voterLastVoteLine = "null";

        String json() {
            StringBuilder sb = new StringBuilder();
            sb.append("{\"now\":1767225600,\"app_version\":\"3.2.0 (35)\",");
            sb.append("\"node\":{\"running\":").append(nodeRunning)
                    .append(",\"rpc_ok\":").append(nodeRpcOk)
                    .append(",\"sync_state\":").append(nodeSyncState == null ? "null" : "\"" + nodeSyncState + "\"")
                    .append(",\"height\":123},");
            sb.append("\"finality\":{\"enabled\":true");
            if (includeFinalityParams) sb.append(",\"params\":{\"key_period_blocks\":").append(keyPeriodBlocks).append(",\"weekly_from\":null}");
            sb.append("},");
            if (includeStaking) sb.append("\"staking\":{\"enabled\":true,\"height\":123,\"epoch\":3,\"epoch_blocks\":").append(epochBlocks).append("},");
            sb.append("\"voter\":{\"running\":false,\"pid\":null,\"key_exists\":true,\"initialized\":true,\"votes_reported\":2,\"last_vote_line\":")
                    .append(voterLastVoteLine).append(",\"vote_journal\":").append(voterJournal).append("},");
            sb.append("\"wallet\":{\"mode\":").append(walletMode == null ? "null" : "\"" + walletMode + "\"")
                    .append(",\"wallet_exists\":").append(walletExists)
                    .append(",\"restore_pending\":").append(restorePending)
                    .append(",\"has_voter_pairing\":true,\"unlocked\":").append(unlocked)
                    .append(",\"rpc_running\":").append(rpcRunning)
                    .append(",\"daemon_running\":").append(daemonRunning)
                    .append(",\"daemon_starting\":").append(daemonStarting)
                    .append(",\"daemon_paused\":").append(daemonPaused)
                    .append(",\"staking_locked\":").append(daemonRunning && !unlocked)
                    .append(",\"fresh_secs_left\":").append(freshSecsLeft)
                    .append(",\"last_backup_at\":null,\"busy_job\":").append(busyJob)
                    .append(",\"busy_name\":null,\"balance\":null,\"sync\":");
            if (syncPresent) {
                sb.append("{\"height\":123,\"synced_unix\":").append(syncedUnix)
                        .append(",\"last_ok_unix\":").append(lastOkUnix)
                        .append(",\"sync_error\":").append(syncError)
                        .append(",\"error_active\":").append(errorActive)
                        .append(",").append(staleField)
                        .append(",\"node_sync_state\":\"synced\"}");
            } else {
                sb.append("null");
            }
            sb.append(",\"last_error\":").append(walletLastError);
            sb.append(",\"update_pending\":").append(updatePending);
            sb.append(",\"vote_journal\":").append(walletJournal).append("},");
            sb.append("\"backup\":").append(backup).append(",");
            sb.append("\"signing_eligibility\":{\"eligible\":false,\"reasons\":[\"journal_host_mismatch_wallet\"],\"computed_at\":1767225600}");
            sb.append("}");
            return sb.toString();
        }

        VoteJournalRecovery.Snapshot snap() {
            return VoteJournalRecovery.snapshot(json());
        }
    }

    // ---------------------------------------------------------------- snapshot parsing

    static void testSnapshotParsing() {
        St st = new St();
        VoteJournalRecovery.Snapshot s = VoteJournalRecovery.snapshot(st.json());
        check("snapshot: realistic status JSON parses", s != null);
        if (s == null) return;
        eq("snapshot: wallet.mode", "full", s.walletMode);
        check("snapshot: wallet_exists/unlocked/rpc_running parsed", s.walletExists && s.unlocked && s.rpcRunning);
        eq("snapshot: fresh_secs_left", 90L, s.freshSecsLeft);
        check("snapshot: busy_job null -> not busy", !s.busyJob);
        check("snapshot: daemon flags default false", !s.daemonRunning && !s.daemonStarting && !s.daemonPaused);
        check("snapshot: restore/update pending default false", !s.restorePending && !s.updatePending);
        check("snapshot: wallet.sync present, not stale, no error", s.walletSyncPresent && !s.walletSyncStale && !s.walletSyncErrorActive && !s.walletSyncErrorText);
        eq("snapshot: sync.synced_unix", 1767225600L, s.syncedUnix);
        eq("snapshot: sync.last_ok_unix", 1767225600L, s.lastOkUnix);
        check("snapshot: node running/rpc ok", s.nodeRunning && s.nodeRpcOk);
        eq("snapshot: node.sync_state synced", "synced", s.nodeSyncState);
        eq("snapshot: finality.params.key_period_blocks", 40L, s.keyPeriodBlocks);
        eq("snapshot: staking.epoch_blocks", 20L, s.epochBlocks);
        check("snapshot: wallet journal parsed", s.walletJournal != null && s.walletJournal.present);
        eq("snapshot: wallet journal status host_mismatch", "host_mismatch", s.walletJournal.status);
        check("snapshot: wallet journal confirmed/recoverable", s.walletJournal.confirmed && s.walletJournal.recoverable && !s.walletJournal.resumeVariant);
        eq("snapshot: wallet journal records", 3L, s.walletJournal.records);
        eq("snapshot: wallet journal floor", 12L, s.walletJournal.floor);
        eq("snapshot: wallet journal bond_tagged", 3L, s.walletJournal.bondTagged);
        eq("snapshot: wallet journal untagged", 0L, s.walletJournal.untagged);
        eq("snapshot: wallet journal chain_matches", Boolean.TRUE, s.walletJournal.chainMatches);
        eq("snapshot: wallet journal host_state", "differs", s.walletJournal.hostState);
        eq("snapshot: wallet journal writer_locked", Boolean.FALSE, s.walletJournal.writerLocked);
        eq("snapshot: wallet journal digest", WD, s.walletJournal.digest);
        check("snapshot: wallet journal aside not present", s.walletJournal.aside != null && !s.walletJournal.aside.present);
        eq("snapshot: wallet recovery_phase null", null, s.walletJournal.recoveryPhase);
        check("snapshot: voter journal ok, not recoverable", s.voterJournal.present && "ok".equals(s.voterJournal.status) && !s.voterJournal.recoverable);
        eq("snapshot: voter journal digest", VD, s.voterJournal.digest);
        check("snapshot: backup present with matches", s.backupPresent && Boolean.TRUE.equals(s.walletBackupMatch) && Boolean.TRUE.equals(s.voterBackupMatch));
        eq("snapshot: backup at", 1767225600L, s.backupAt);
        eq("snapshot: backup files", 12L, s.backupFiles);
        eq("snapshot: backup bytes", 1234L, s.backupBytes);

        // busy_job: a non-null value means a wallet job holds the busy slot.
        St busy = new St();
        busy.busyJob = "7";
        check("snapshot: busy_job 7 -> busy", busy.snap().busyJob);

        // contract sync.stale name and the existing balance_stale name both parsed.
        St staleA = new St();
        staleA.staleField = "\"stale\":true";
        check("snapshot: sync.stale true -> stale", staleA.snap().walletSyncStale);
        St staleB = new St();
        staleB.staleField = "\"balance_stale\":true";
        check("snapshot: sync.balance_stale true -> stale", staleB.snap().walletSyncStale);
        St staleC = new St();
        staleC.staleField = "\"neither\":1";
        check("snapshot: sync object reporting neither stale key fails closed as stale", staleC.snap().walletSyncStale);

        St noSync = new St();
        noSync.syncPresent = false;
        VoteJournalRecovery.Snapshot ns = noSync.snap();
        check("snapshot: sync null -> walletSyncPresent false", ns != null && !ns.walletSyncPresent);

        St err = new St();
        err.errorActive = true;
        err.syncError = "\"scan failed\"";
        VoteJournalRecovery.Snapshot es = err.snap();
        check("snapshot: sync error active + text parsed", es.walletSyncErrorActive && es.walletSyncErrorText);
        St errText = new St();
        errText.syncError = "\"scan failed\"";
        check("snapshot: sync_error text without error_active still flagged", errText.snap().walletSyncErrorText);

        // update flag, daemon flags and missing optional blocks.
        St flags = new St();
        flags.daemonRunning = true;
        flags.daemonStarting = true;
        flags.daemonPaused = true;
        flags.restorePending = true;
        flags.updatePending = true;
        flags.unlocked = false;
        flags.rpcRunning = false;
        VoteJournalRecovery.Snapshot fs = flags.snap();
        check("snapshot: daemon/restore/update flags parsed", fs.daemonRunning && fs.daemonStarting && fs.daemonPaused && fs.restorePending && fs.updatePending);
        check("snapshot: locked / rpc stopped parsed", !fs.unlocked && !fs.rpcRunning);

        St noOpt = new St();
        noOpt.includeFinalityParams = false;
        noOpt.includeStaking = false;
        noOpt.backup = "null";
        VoteJournalRecovery.Snapshot no = noOpt.snap();
        check("snapshot: absent finality.params/staking/backup tolerated", no != null && no.keyPeriodBlocks == null && no.epochBlocks == null && !no.backupPresent);
        check("snapshot: absent backup -> matches null", no.walletBackupMatch == null && no.voterBackupMatch == null);

        // negative fresh_secs_left is clamped to 0; a non-number is 0.
        St neg = new St();
        neg.freshSecsLeft = "-30";
        eq("snapshot: negative fresh_secs_left clamps to 0", 0L, neg.snap().freshSecsLeft);
        St txt = new St();
        txt.freshSecsLeft = "\"many\"";
        eq("snapshot: non-numeric fresh_secs_left -> 0", 0L, txt.snap().freshSecsLeft);

        // malformed / non-object / missing-wallet inputs fail closed to a null snapshot.
        eq("snapshot: null text -> null", null, VoteJournalRecovery.snapshot(null));
        eq("snapshot: empty text -> null", null, VoteJournalRecovery.snapshot(""));
        eq("snapshot: malformed JSON -> null", null, VoteJournalRecovery.snapshot("{\"wallet\":{"));
        eq("snapshot: trailing garbage -> null", null, VoteJournalRecovery.snapshot("{\"wallet\":{}} x"));
        eq("snapshot: JSON array -> null", null, VoteJournalRecovery.snapshot("[1,2,3]"));
        eq("snapshot: no wallet object -> null", null, VoteJournalRecovery.snapshot("{\"node\":{\"running\":true}}"));
        eq("snapshot: wallet not an object -> null", null, VoteJournalRecovery.snapshot("{\"wallet\":5}"));
        eq("snapshot: bare string -> null", null, VoteJournalRecovery.snapshot("\"ok\""));
        VoteJournalRecovery.Snapshot empty = VoteJournalRecovery.snapshot("{\"wallet\":{}}");
        check("snapshot: empty wallet object parses fail-closed defaults", empty != null && !empty.unlocked && empty.walletMode == null
                && empty.walletJournal != null && !empty.walletJournal.present && VoteJournalRecovery.recoveryKind(empty) == null);
    }

    // ---------------------------------------------------------------- kind selection (typed only)

    static void testKindSelection() {
        eq("kind: null snapshot -> null", null, VoteJournalRecovery.recoveryKind(null));
        eq("kind: wallet host_mismatch only -> wallet", "wallet", VoteJournalRecovery.recoveryKind(new St().snap()));
        St v = new St();
        v.walletJournal = ok("wallet", WD);
        v.voterJournal = hm("voter", VD);
        eq("kind: voter host_mismatch only -> voter", "voter", VoteJournalRecovery.recoveryKind(v.snap()));
        St both = new St();
        both.voterJournal = hm("voter", VD);
        eq("kind: both journals host_mismatch -> both", "both", VoteJournalRecovery.recoveryKind(both.snap()));
        St none = new St();
        none.walletJournal = ok("wallet", WD);
        eq("kind: both ok -> null", null, VoteJournalRecovery.recoveryKind(none.snap()));

        String[] never = {"ok", "unbound", "host_unverifiable", "missing", "damaged", "wrong_format",
                "wrong_chain", "too_large", "unreadable", "unavailable"};
        boolean allNull = true;
        for (String status : never) {
            St st = new St();
            st.walletJournal = probe("wallet", status, "false", status.equals("missing") || status.equals("damaged") ? "null" : "true", "\"" + WD + "\"");
            allNull &= VoteJournalRecovery.recoveryKind(st.snap()) == null;
        }
        check("kind: every non-mismatch status (ok/unbound/host_unverifiable/missing/damaged/wrong_format/wrong_chain/too_large/unreadable/unavailable) is never recoverable", allNull);

        // wrong chain: the probe reports host_mismatch with confirmed=false (chain not verified).
        St wrongChain = new St();
        wrongChain.walletJournal = probe("wallet", "host_mismatch", "false", "false", "\"" + WD + "\"");
        VoteJournalRecovery.Snapshot wc = wrongChain.snap();
        eq("kind: host_mismatch with confirmed=false (wrong chain) -> null", null, VoteJournalRecovery.recoveryKind(wc));
        eq("digest: host_mismatch confirmed=false -> null", null, VoteJournalRecovery.reviewDigest(wc, "wallet"));
        check("prePrompt: wrong chain confirmed=false refused as not recoverable", VoteJournalRecovery.NOT_RECOVERABLE_WALLET.equals(VoteJournalRecovery.prePromptError(wc, "wallet", true)));

        St chainNull = new St();
        chainNull.walletJournal = probe("wallet", "host_mismatch", "true", "null", "\"" + WD + "\"");
        eq("kind: host_mismatch confirmed=true chain_matches=null -> wallet (confirmed is the typed verdict)", "wallet", VoteJournalRecovery.recoveryKind(chainNull.snap()));

        St confNull = new St();
        confNull.walletJournal = probe("wallet", "host_mismatch", "null", "true", "\"" + WD + "\"");
        eq("kind: host_mismatch with confirmed=null -> null", null, VoteJournalRecovery.recoveryKind(confNull.snap()));

        St unknownStatus = new St();
        unknownStatus.walletJournal = probe("wallet", "host_mismatch_like", "true", "true", "\"" + WD + "\"");
        eq("kind: unknown status token -> null", null, VoteJournalRecovery.recoveryKind(unknownStatus.snap()));
        eq("snapshot: unknown status token is not stored (whitelist)", null, unknownStatus.snap().walletJournal.status);

        St okConfirmed = new St();
        okConfirmed.walletJournal = probe("wallet", "ok", "true", "true", "\"" + WD + "\"");
        eq("kind: status ok with confirmed=true (contradictory) -> null", null, VoteJournalRecovery.recoveryKind(okConfirmed.snap()));

        St missingObj = new St();
        missingObj.walletJournal = "null";
        VoteJournalRecovery.Snapshot mo = missingObj.snap();
        eq("kind: vote_journal null -> null", null, VoteJournalRecovery.recoveryKind(mo));
        check("snapshot: vote_journal null -> present false", mo.walletJournal != null && !mo.walletJournal.present);

        // Untagged legacy records are still typed host_mismatch at this layer (the helper refuses untagged_history).
        St untagged = new St();
        untagged.walletJournal = hm("wallet", WD).replace("\"untagged\":0", "\"untagged\":2");
        eq("kind: host_mismatch with untagged records stays typed recoverable (helper blocks untagged_history)", "wallet", VoteJournalRecovery.recoveryKind(untagged.snap()));
        eq("snapshot: untagged count parsed", 2L, untagged.snap().walletJournal.untagged);
    }

    // ---------------------------------------------------------------- resume variant

    static void testResumeVariant() {
        St st = new St();
        st.walletJournal = resume("wallet", AD);
        VoteJournalRecovery.Snapshot s = st.snap();
        eq("resume: wallet live missing + valid foreign aside -> wallet", "wallet", VoteJournalRecovery.recoveryKind(s));
        check("resume: flagged resumeVariant/recoverable", s.walletJournal.resumeVariant && s.walletJournal.recoverable);
        eq("resume: recoverable wallet -> reviewDigest is aside.digest", AD, VoteJournalRecovery.reviewDigest(s, "wallet"));
        eq("resume: recovery_phase parsed", "reviewable", s.walletJournal.recoveryPhase);
        eq("resume: aside records/floor parsed", 4L, s.walletJournal.aside.records);
        eq("resume: aside floor parsed", 20L, s.walletJournal.aside.floor);
        eq("resume: aside host_state differs", "differs", s.walletJournal.aside.hostState);
        eq("resume: aside identical_to_live null", null, s.walletJournal.aside.identicalToLive);
        eq("resume: prePrompt wallet passes on a valid snapshot", null, VoteJournalRecovery.prePromptError(s, "wallet", true));

        St v = new St();
        v.walletJournal = ok("wallet", WD);
        v.voterJournal = missingAside("voter", "true", "\"ok\"", "null", "\"differs\"", "\"" + AD + "\"", "null");
        VoteJournalRecovery.Snapshot vs = v.snap();
        eq("resume: voter live missing + valid foreign aside -> voter", "voter", VoteJournalRecovery.recoveryKind(vs));
        eq("resume: voter reviewDigest is aside.digest", AD, VoteJournalRecovery.reviewDigest(vs, "voter"));
        eq("resume: voter prePrompt passes", null, VoteJournalRecovery.prePromptError(vs, "voter", true));

        // Every condition of the resume variant is required.
        String[][] bad = {
                {"aside.present false", "false", "\"ok\"", "null", "\"differs\"", "\"" + AD + "\""},
                {"aside.status absent", "true", "\"absent\"", "null", "\"differs\"", "\"" + AD + "\""},
                {"aside.status damaged", "true", "\"damaged\"", "null", "\"differs\"", "\"" + AD + "\""},
                {"aside.status wrong_chain", "true", "\"wrong_chain\"", "null", "\"differs\"", "\"" + AD + "\""},
                {"aside.status wrong_format", "true", "\"wrong_format\"", "null", "\"differs\"", "\"" + AD + "\""},
                {"aside.status too_large", "true", "\"too_large\"", "null", "\"differs\"", "\"" + AD + "\""},
                {"aside.status unreadable", "true", "\"unreadable\"", "null", "\"differs\"", "\"" + AD + "\""},
                {"aside.status null", "true", "null", "null", "\"differs\"", "\"" + AD + "\""},
                {"aside.host_state matches", "true", "\"ok\"", "null", "\"matches\"", "\"" + AD + "\""},
                {"aside.host_state unbound", "true", "\"ok\"", "null", "\"unbound\"", "\"" + AD + "\""},
                {"aside.host_state here_unavailable", "true", "\"ok\"", "null", "\"here_unavailable\"", "\"" + AD + "\""},
                {"aside.host_state null", "true", "\"ok\"", "null", "null", "\"" + AD + "\""},
                {"aside.identical_to_live true", "true", "\"ok\"", "true", "\"differs\"", "\"" + AD + "\""},
                {"aside.identical_to_live false", "true", "\"ok\"", "false", "\"differs\"", "\"" + AD + "\""}
        };
        boolean allBad = true;
        for (String[] b : bad) {
            St st2 = new St();
            st2.walletJournal = missingAside("wallet", b[1], b[2], b[3], b[4], b[5], "null");
            VoteJournalRecovery.Snapshot s2 = st2.snap();
            boolean notRecoverable = VoteJournalRecovery.recoveryKind(s2) == null && VoteJournalRecovery.reviewDigest(s2, "wallet") == null;
            if (!notRecoverable) System.out.println("     not refused: " + b[0]);
            allBad &= notRecoverable;
        }
        check("resume: each missing condition (present/status/host_state/identical_to_live) is NOT recoverable", allBad);
        // an ok aside without a valid digest is typed recoverable, but there is no review digest to execute.
        St noDigest = new St();
        noDigest.walletJournal = missingAside("wallet", "true", "\"ok\"", "null", "\"differs\"", "null", "null");
        VoteJournalRecovery.Snapshot nd = noDigest.snap();
        eq("resume: aside.digest missing -> typed wallet but no review digest", "wallet", VoteJournalRecovery.recoveryKind(nd));
        eq("resume: aside.digest missing -> reviewDigest null (fail closed)", null, VoteJournalRecovery.reviewDigest(nd, "wallet"));

        // A host_mismatch live journal with an identified-identical aside is the normal variant, not resume.
        St hmIdent = new St();
        hmIdent.walletJournal = hm("wallet", WD).replace("\"aside\":" + asideAbsent(),
                "\"aside\":{\"present\":true,\"status\":\"ok\",\"identical_to_live\":true,\"host_state\":\"differs\",\"records\":3,\"floor\":12,\"digest\":\"" + WD + "\"}");
        VoteJournalRecovery.Snapshot hi = hmIdent.snap();
        check("resume: host_mismatch with an identical aside is the normal variant (live digest)", hi.walletJournal.recoverable && !hi.walletJournal.resumeVariant && WD.equals(VoteJournalRecovery.reviewDigest(hi, "wallet")));
    }

    // ---------------------------------------------------------------- review digest

    static void testReviewDigest() {
        VoteJournalRecovery.Snapshot s = new St().snap();
        eq("digest: wallet live digest", WD, VoteJournalRecovery.reviewDigest(s, "wallet"));
        eq("digest: voter (ok journal) -> null", null, VoteJournalRecovery.reviewDigest(s, "voter"));
        St v = new St();
        v.walletJournal = ok("wallet", WD);
        v.voterJournal = hm("voter", VD);
        eq("digest: voter live digest", VD, VoteJournalRecovery.reviewDigest(v.snap(), "voter"));
        eq("digest: wallet (ok journal) -> null", null, VoteJournalRecovery.reviewDigest(v.snap(), "wallet"));
        eq("digest: kind both -> null (one digest per kind)", null, VoteJournalRecovery.reviewDigest(s, "both"));
        eq("digest: null kind -> null", null, VoteJournalRecovery.reviewDigest(s, null));
        eq("digest: unknown kind -> null", null, VoteJournalRecovery.reviewDigest(s, "WALLET"));
        eq("digest: null snapshot -> null", null, VoteJournalRecovery.reviewDigest(null, "wallet"));

        // Malformed digests never pass through: exactly 64 lowercase hex characters required.
        String[] badDigests = {WD.toUpperCase(), WD.substring(0, 63), WD + "1", "g" + WD.substring(1), "", null};
        boolean allNull = true;
        for (String d : badDigests) {
            St st = new St();
            st.walletJournal = probe("wallet", "host_mismatch", "true", "true", d == null ? "null" : "\"" + d + "\"");
            allNull &= VoteJournalRecovery.reviewDigest(st.snap(), "wallet") == null;
        }
        check("digest: uppercase/short/long/non-hex/empty/null digest -> null", allNull);
        check("digest: isDigest accepts 64 lowercase hex only", VoteJournalRecovery.isDigest(WD) && !VoteJournalRecovery.isDigest(WD.toUpperCase())
                && !VoteJournalRecovery.isDigest(WD.substring(1)) && !VoteJournalRecovery.isDigest(null) && !VoteJournalRecovery.isDigest(CHAIN + "0"));

        St resumeBad = new St();
        resumeBad.walletJournal = resume("wallet", WD.toUpperCase());
        eq("digest: resume variant with malformed aside.digest -> null", null, VoteJournalRecovery.reviewDigest(resumeBad.snap(), "wallet"));
    }

    // ---------------------------------------------------------------- pre-prompt / post-prompt policy

    static void testPrePromptWallet() {
        St base = new St();
        eq("pre: wallet valid snapshot passes", null, VoteJournalRecovery.prePromptError(base.snap(), "wallet", true));
        eq("pre: null snapshot fails closed", VoteJournalRecovery.STATUS_UNAVAILABLE, VoteJournalRecovery.prePromptError(null, "wallet", true));
        eq("pre: device not secure refused", VoteJournalRecovery.DEVICE_MSG, VoteJournalRecovery.prePromptError(base.snap(), "wallet", false));
        check("pre: device message mentions the device lock", VoteJournalRecovery.DEVICE_MSG.contains("PIN, pattern, password or biometric"));
        eq("pre: kind both refused as invalid kind", VoteJournalRecovery.INVALID_KIND, VoteJournalRecovery.prePromptError(base.snap(), "both", true));
        eq("pre: kind null refused as invalid kind", VoteJournalRecovery.INVALID_KIND, VoteJournalRecovery.prePromptError(base.snap(), null, true));
        eq("pre: kind unknown refused as invalid kind", VoteJournalRecovery.INVALID_KIND, VoteJournalRecovery.prePromptError(base.snap(), "voters", true));

        St t = new St();
        t.walletMode = "voting-only";
        eq("pre: wallet mode voting-only refused", VoteJournalRecovery.MODE_MSG, VoteJournalRecovery.prePromptError(t.snap(), "wallet", true));
        t.walletMode = "external";
        eq("pre: wallet mode external refused", VoteJournalRecovery.MODE_MSG, VoteJournalRecovery.prePromptError(t.snap(), "wallet", true));
        t.walletMode = null;
        eq("pre: wallet mode missing refused", VoteJournalRecovery.MODE_MSG, VoteJournalRecovery.prePromptError(t.snap(), "wallet", true));

        t = new St();
        t.walletJournal = ok("wallet", WD);
        eq("pre: wallet journal ok refused (not recoverable)", VoteJournalRecovery.NOT_RECOVERABLE_WALLET, VoteJournalRecovery.prePromptError(t.snap(), "wallet", true));
        t.walletJournal = probe("wallet", "wrong_chain", "false", "false", "\"" + WD + "\"");
        eq("pre: wallet journal wrong_chain refused (not recoverable)", VoteJournalRecovery.NOT_RECOVERABLE_WALLET, VoteJournalRecovery.prePromptError(t.snap(), "wallet", true));
        t.walletJournal = probe("wallet", "damaged", "false", "null", "null");
        eq("pre: wallet journal damaged refused (not recoverable)", VoteJournalRecovery.NOT_RECOVERABLE_WALLET, VoteJournalRecovery.prePromptError(t.snap(), "wallet", true));
        t.walletJournal = "null";
        eq("pre: wallet journal missing object refused (not recoverable)", VoteJournalRecovery.NOT_RECOVERABLE_WALLET, VoteJournalRecovery.prePromptError(t.snap(), "wallet", true));

        t = new St();
        t.unlocked = false;
        eq("pre: locked wallet refused", VoteJournalRecovery.LOCKED_MSG, VoteJournalRecovery.prePromptError(t.snap(), "wallet", true));

        t = new St();
        t.freshSecsLeft = "0";
        eq("pre: fresh window expired (0 s) refused", VoteJournalRecovery.FRESH_MSG, VoteJournalRecovery.prePromptError(t.snap(), "wallet", true));
        t.freshSecsLeft = "-5";
        eq("pre: negative fresh window refused", VoteJournalRecovery.FRESH_MSG, VoteJournalRecovery.prePromptError(t.snap(), "wallet", true));
        t.freshSecsLeft = "1";
        eq("pre: fresh window with 1 s left passes", null, VoteJournalRecovery.prePromptError(t.snap(), "wallet", true));
        check("pre: fresh-window reason carries the dashboard's 'reauth required' marker for the page's re-auth retry and has no path separator", VoteJournalRecovery.FRESH_MSG.toLowerCase().contains("reauth required") && !VoteJournalRecovery.FRESH_MSG.contains("/") && !VoteJournalRecovery.FRESH_MSG.contains("\\"));

        t = new St();
        t.busyJob = "4";
        eq("pre: running wallet job refused", VoteJournalRecovery.BUSY_MSG, VoteJournalRecovery.prePromptError(t.snap(), "wallet", true));

        t = new St();
        t.daemonRunning = true;
        eq("pre: daemon running refused", VoteJournalRecovery.DAEMON_MSG, VoteJournalRecovery.prePromptError(t.snap(), "wallet", true));
        t = new St();
        t.daemonStarting = true;
        eq("pre: daemon starting refused", VoteJournalRecovery.DAEMON_MSG, VoteJournalRecovery.prePromptError(t.snap(), "wallet", true));
        t = new St();
        t.daemonPaused = true;
        eq("pre: daemon_paused alone is not a blocker", null, VoteJournalRecovery.prePromptError(t.snap(), "wallet", true));

        t = new St();
        t.restorePending = true;
        eq("pre: restore pending refused", VoteJournalRecovery.RESTORE_MSG, VoteJournalRecovery.prePromptError(t.snap(), "wallet", true));
        t = new St();
        t.updatePending = true;
        eq("pre: update pending refused", VoteJournalRecovery.UPDATE_MSG, VoteJournalRecovery.prePromptError(t.snap(), "wallet", true));

        t = new St();
        t.nodeRunning = false;
        eq("pre: node not running refused", VoteJournalRecovery.NODE_OFFLINE_MSG, VoteJournalRecovery.prePromptError(t.snap(), "wallet", true));
        t = new St();
        t.nodeRpcOk = false;
        eq("pre: node rpc not ok refused", VoteJournalRecovery.NODE_RPC_MSG, VoteJournalRecovery.prePromptError(t.snap(), "wallet", true));
        String[] notSynced = {"catching_up", "offline", "starting", "stalled", "unknown", "paused", "no_peers", "replaying"};
        boolean allNotSynced = true;
        for (String ss : notSynced) {
            St u = new St();
            u.nodeSyncState = ss;
            allNotSynced &= VoteJournalRecovery.NODE_SYNC_MSG.equals(VoteJournalRecovery.prePromptError(u.snap(), "wallet", true));
        }
        check("pre: node sync_state other than synced refused (catching_up/offline/starting/stalled/unknown/paused/no_peers/replaying)", allNotSynced);
        t = new St();
        t.nodeSyncState = null;
        eq("pre: node sync_state missing refused", VoteJournalRecovery.NODE_SYNC_MSG, VoteJournalRecovery.prePromptError(t.snap(), "wallet", true));

        t = new St();
        t.rpcRunning = false;
        eq("pre: wallet rpc not running refused", VoteJournalRecovery.RPC_MSG, VoteJournalRecovery.prePromptError(t.snap(), "wallet", true));

        t = new St();
        t.syncPresent = false;
        eq("pre: wallet sync state missing refused", VoteJournalRecovery.SYNC_STATE_MSG, VoteJournalRecovery.prePromptError(t.snap(), "wallet", true));
        t = new St();
        t.errorActive = true;
        t.syncError = "\"backup scan failed\"";
        eq("pre: wallet sync error active refused", VoteJournalRecovery.SYNC_ERROR_MSG, VoteJournalRecovery.prePromptError(t.snap(), "wallet", true));
        t = new St();
        t.syncError = "\"scan failed\"";
        eq("pre: wallet sync_error text refused", VoteJournalRecovery.SYNC_ERROR_MSG, VoteJournalRecovery.prePromptError(t.snap(), "wallet", true));
        t = new St();
        t.staleField = "\"balance_stale\":true";
        eq("pre: wallet sync stale (balance_stale) refused", VoteJournalRecovery.SYNC_STALE_MSG, VoteJournalRecovery.prePromptError(t.snap(), "wallet", true));
        t = new St();
        t.staleField = "\"stale\":true";
        eq("pre: wallet sync stale (stale) refused", VoteJournalRecovery.SYNC_STALE_MSG, VoteJournalRecovery.prePromptError(t.snap(), "wallet", true));
        t = new St();
        t.staleField = "\"neither\":1";
        eq("pre: wallet sync without stale flag refused (fail closed)", VoteJournalRecovery.SYNC_STALE_MSG, VoteJournalRecovery.prePromptError(t.snap(), "wallet", true));

        // The backup record is informational at this layer (the dashboard endpoint and the UI gate it).
        t = new St();
        t.backup = "null";
        eq("pre: missing backup record does not block the prompt pre-check", null, VoteJournalRecovery.prePromptError(t.snap(), "wallet", true));
        t = new St();
        t.backup = "{\"last\":{\"at\":1767225600,\"files\":12,\"bytes\":1234,\"manifest_journal_match\":{\"wallet\":false,\"voter\":null}}}";
        eq("pre: stale backup record does not block the prompt pre-check", null, VoteJournalRecovery.prePromptError(t.snap(), "wallet", true));
    }

    static void testPrePromptVoter() {
        St v = new St();
        v.walletJournal = ok("wallet", WD);
        v.voterJournal = hm("voter", VD);
        eq("voter pre: valid snapshot passes", null, VoteJournalRecovery.prePromptError(v.snap(), "voter", true));
        eq("voter pre: null snapshot fails closed", VoteJournalRecovery.STATUS_UNAVAILABLE, VoteJournalRecovery.prePromptError(null, "voter", true));
        eq("voter pre: device not secure refused", VoteJournalRecovery.DEVICE_MSG, VoteJournalRecovery.prePromptError(v.snap(), "voter", false));

        // Voter kind needs no wallet passphrase: locked / voting-only / no fresh window / daemon /
        // wallet sync state do not block it.
        St votingOnly = new St();
        votingOnly.walletMode = "voting-only";
        votingOnly.unlocked = false;
        votingOnly.freshSecsLeft = "0";
        votingOnly.rpcRunning = false;
        votingOnly.daemonRunning = true;
        votingOnly.daemonStarting = true;
        votingOnly.staleField = "\"balance_stale\":true";
        votingOnly.syncError = "\"scan failed\"";
        votingOnly.errorActive = true;
        votingOnly.syncPresent = false;
        votingOnly.walletJournal = ok("wallet", WD);
        votingOnly.voterJournal = hm("voter", VD);
        eq("voter pre: passes in voting-only / locked / no fresh window / daemon running / wallet sync failed", null, VoteJournalRecovery.prePromptError(votingOnly.snap(), "voter", true));

        St t = new St();
        t.walletJournal = ok("wallet", WD);
        eq("voter pre: voter journal ok refused (not recoverable)", VoteJournalRecovery.NOT_RECOVERABLE_VOTER, VoteJournalRecovery.prePromptError(t.snap(), "voter", true));
        t.voterJournal = probe("voter", "wrong_chain", "false", "false", "\"" + VD + "\"");
        eq("voter pre: voter journal wrong_chain refused (not recoverable)", VoteJournalRecovery.NOT_RECOVERABLE_VOTER, VoteJournalRecovery.prePromptError(t.snap(), "voter", true));
        t.voterJournal = "null";
        eq("voter pre: voter journal object missing refused", VoteJournalRecovery.NOT_RECOVERABLE_VOTER, VoteJournalRecovery.prePromptError(t.snap(), "voter", true));

        t = new St();
        t.walletJournal = ok("wallet", WD);
        t.voterJournal = hm("voter", VD);
        t.busyJob = "9";
        eq("voter pre: running wallet job refused", VoteJournalRecovery.BUSY_MSG, VoteJournalRecovery.prePromptError(t.snap(), "voter", true));
        t = new St();
        t.walletJournal = ok("wallet", WD);
        t.voterJournal = hm("voter", VD);
        t.restorePending = true;
        eq("voter pre: restore pending refused", VoteJournalRecovery.RESTORE_MSG, VoteJournalRecovery.prePromptError(t.snap(), "voter", true));
        t = new St();
        t.walletJournal = ok("wallet", WD);
        t.voterJournal = hm("voter", VD);
        t.updatePending = true;
        eq("voter pre: update pending refused", VoteJournalRecovery.UPDATE_MSG, VoteJournalRecovery.prePromptError(t.snap(), "voter", true));
        t = new St();
        t.walletJournal = ok("wallet", WD);
        t.voterJournal = hm("voter", VD);
        t.nodeRunning = false;
        eq("voter pre: node not running refused", VoteJournalRecovery.NODE_OFFLINE_MSG, VoteJournalRecovery.prePromptError(t.snap(), "voter", true));
        t.nodeRunning = true;
        t.nodeRpcOk = false;
        eq("voter pre: node rpc not ok refused", VoteJournalRecovery.NODE_RPC_MSG, VoteJournalRecovery.prePromptError(t.snap(), "voter", true));
        t.nodeRpcOk = true;
        t.nodeSyncState = "catching_up";
        eq("voter pre: node not synced refused", VoteJournalRecovery.NODE_SYNC_MSG, VoteJournalRecovery.prePromptError(t.snap(), "voter", true));
        t.nodeSyncState = "synced";
        eq("voter pre: node synced again passes", null, VoteJournalRecovery.prePromptError(t.snap(), "voter", true));
    }

    static void testPostPrompt() {
        St base = new St();
        eq("post: valid wallet snapshot passes", null, VoteJournalRecovery.postPromptError(base.snap(), "wallet"));
        VoteJournalRecovery.Snapshot s = base.snap();
        eq("post: equals prePromptError with deviceSecure=true (wallet)", VoteJournalRecovery.prePromptError(s, "wallet", true), VoteJournalRecovery.postPromptError(s, "wallet"));

        St t = new St();
        t.freshSecsLeft = "0";
        eq("post: fresh window expired during the prompt refused (wallet)", VoteJournalRecovery.FRESH_MSG, VoteJournalRecovery.postPromptError(t.snap(), "wallet"));
        t = new St();
        t.unlocked = false;
        eq("post: locked wallet refused", VoteJournalRecovery.LOCKED_MSG, VoteJournalRecovery.postPromptError(t.snap(), "wallet"));
        t = new St();
        t.walletMode = "voting-only";
        eq("post: mode changed to voting-only refused", VoteJournalRecovery.MODE_MSG, VoteJournalRecovery.postPromptError(t.snap(), "wallet"));
        t = new St();
        t.busyJob = "2";
        eq("post: job started during the prompt refused", VoteJournalRecovery.BUSY_MSG, VoteJournalRecovery.postPromptError(t.snap(), "wallet"));
        t = new St();
        t.daemonStarting = true;
        eq("post: daemon starting refused", VoteJournalRecovery.DAEMON_MSG, VoteJournalRecovery.postPromptError(t.snap(), "wallet"));
        t = new St();
        t.restorePending = true;
        eq("post: restore pending refused", VoteJournalRecovery.RESTORE_MSG, VoteJournalRecovery.postPromptError(t.snap(), "wallet"));
        t = new St();
        t.updatePending = true;
        eq("post: update pending refused", VoteJournalRecovery.UPDATE_MSG, VoteJournalRecovery.postPromptError(t.snap(), "wallet"));
        t = new St();
        t.nodeSyncState = "offline";
        eq("post: node became unsynced refused", VoteJournalRecovery.NODE_SYNC_MSG, VoteJournalRecovery.postPromptError(t.snap(), "wallet"));
        t = new St();
        t.staleField = "\"balance_stale\":true";
        eq("post: wallet sync became stale refused", VoteJournalRecovery.SYNC_STALE_MSG, VoteJournalRecovery.postPromptError(t.snap(), "wallet"));
        t = new St();
        t.errorActive = true;
        t.syncError = "\"boom\"";
        eq("post: wallet sync error refused", VoteJournalRecovery.SYNC_ERROR_MSG, VoteJournalRecovery.postPromptError(t.snap(), "wallet"));
        t = new St();
        t.walletJournal = ok("wallet", WD);
        eq("post: journal no longer recoverable refused", VoteJournalRecovery.NOT_RECOVERABLE_WALLET, VoteJournalRecovery.postPromptError(t.snap(), "wallet"));
        t = new St();
        t.walletJournal = probe("wallet", "host_mismatch", "false", "false", "\"" + WD + "\"");
        eq("post: wrong chain (confirmed=false) refused", VoteJournalRecovery.NOT_RECOVERABLE_WALLET, VoteJournalRecovery.postPromptError(t.snap(), "wallet"));
        eq("post: null snapshot fails closed", VoteJournalRecovery.STATUS_UNAVAILABLE, VoteJournalRecovery.postPromptError(null, "wallet"));

        St v = new St();
        v.walletJournal = ok("wallet", WD);
        v.voterJournal = hm("voter", VD);
        eq("post: valid voter snapshot passes", null, VoteJournalRecovery.postPromptError(v.snap(), "voter"));
        St vt = new St();
        vt.walletJournal = ok("wallet", WD);
        vt.voterJournal = hm("voter", VD);
        vt.busyJob = "1";
        eq("post: voter busy job refused", VoteJournalRecovery.BUSY_MSG, VoteJournalRecovery.postPromptError(vt.snap(), "voter"));
        vt.busyJob = "null";
        vt.nodeSyncState = "catching_up";
        eq("post: voter node unsynced refused", VoteJournalRecovery.NODE_SYNC_MSG, VoteJournalRecovery.postPromptError(vt.snap(), "voter"));
        vt.nodeSyncState = "synced";
        vt.voterJournal = ok("voter", VD);
        eq("post: voter journal no longer recoverable refused", VoteJournalRecovery.NOT_RECOVERABLE_VOTER, VoteJournalRecovery.postPromptError(vt.snap(), "voter"));
    }

    // ---------------------------------------------------------------- redacted details

    static void testRedactedDetails() {
        VoteJournalRecovery.Snapshot s = new St().snap();
        List<String> w = VoteJournalRecovery.redactedDetails(s, "wallet");
        String wj = join(w);
        check("redacted: wallet journal line with the relative name", wj.contains("Journal: wallet vote journal (data/wallet/z0-wallet.votes)"));
        check("redacted: status/binding phrase", wj.contains("Status: host_mismatch — written on a different device/installation"));
        check("redacted: confirmed", wj.contains("Confirmed: true"));
        check("redacted: records with bond-tagged/untagged", wj.contains("Records: 3 (bond-tagged: 3, untagged: 0)"));
        check("redacted: floor", wj.contains("Finality floor: 12"));
        check("redacted: chain matches", wj.contains("Chain matches: true"));
        check("redacted: host state", wj.contains("Host state: differs"));
        check("redacted: writer stopped", wj.contains("Writer: stopped"));
        check("redacted: archive absent", wj.contains("Archive: no preserved archive yet"));
        check("redacted: recovery phase not started", wj.contains("Recovery: not started"));
        check("redacted: backup current", wj.contains("Backup: current"));

        List<String> vv = VoteJournalRecovery.redactedDetails(s, "voter");
        check("redacted: voter journal line with the relative name", join(vv).contains("Journal: finality voter vote journal (data/voter/votes)"));
        check("redacted: voter status ok", join(vv).contains("Status: ok — matches this device"));
        check("redacted: unknown kind -> empty list", VoteJournalRecovery.redactedDetails(s, "both").isEmpty() && VoteJournalRecovery.redactedDetails(s, null).isEmpty());
        check("redacted: null snapshot -> empty list", VoteJournalRecovery.redactedDetails(null, "wallet").isEmpty());

        // Hostile diagnostic/digest/path text in every free-text field must never reach the details.
        String hostile = "z0-wallet: bad data: vote journal: /data/user/0/com.gabara.z0node/files/z0/data/wallet/z0-wallet.votes was made on another machine; a copy must not vote (move it aside to start a new installation) adb shell mv " + VD;
        St h = new St();
        h.walletJournal = "{\"v\":1,\"kind\":\"wallet\",\"status\":\"damaged\",\"confirmed\":false,\"reason\":\"bad_host /data/user/0/x " + WD + "\""
                + ",\"size\":1234,\"records\":3,\"floor\":12,\"bond_tagged\":3,\"untagged\":0,\"chain_matches\":null,\"host_state\":\"invalid\""
                + ",\"writer_locked\":true,\"digest\":\"" + WD + "\",\"aside\":{\"present\":true,\"status\":\"damaged\",\"identical_to_live\":false,\"host_state\":\"differs\",\"records\":2,\"floor\":5,\"digest\":\"" + AD + "\"}"
                + ",\"checked_at\":1767225600,\"recoverable\":false,\"recovery_phase\":\"blocked\",\"recovery_at\":1767225700,\"note\":\"" + hostile.replace("\"", "'") + "\"}";
        h.walletLastError = "\"" + hostile.replace("\"", "'") + "\"";
        h.voterLastVoteLine = "\"vote " + VD + " " + hostile.replace("\"", "'") + "\"";
        VoteJournalRecovery.Snapshot hs = h.snap();
        String hj = join(VoteJournalRecovery.redactedDetails(hs, "wallet"));
        String hv = join(VoteJournalRecovery.redactedDetails(hs, "voter"));
        String both = hj + "\n" + hv;
        check("redacted: never contains an absolute path (/data/)", !both.contains("/data/"));
        check("redacted: never contains any 64-hex token (digest/host/installation/chain/key)", !HEX64.matcher(both).find() && !both.contains(WD) && !both.contains(VD) && !both.contains(AD));
        check("redacted: never contains diagnostic text (another machine / move it aside / adb / mv)", !both.contains("another machine") && !both.contains("move it aside") && !both.contains("adb") && !both.contains("mv "));
        check("redacted: never contains the reason field", !both.contains("bad_host") && !both.contains("reason"));
        check("redacted: hostile damaged record shows only enums/numbers/bools", hj.contains("Status: damaged — damaged or conflicting records")
                && hj.contains("Writer: another writer is using the journal") && hj.contains("Recovery: blocked")
                && hj.contains("Archive: a preserved archive exists (damaged, host: differs, records: 2, floor: 5)"));
        check("redacted: voter ok journal of the hostile status stays clean", hv.contains("Status: ok — matches this device") && !hv.contains("damaged"));

        // Voter details never carry the wallet's hostile text either.
        check("redacted: voter details contain no hex token or path", !HEX64.matcher(hv).find() && !hv.contains("/data/"));

        // Resume variant details: aside fields only; the aside digest is never shown.
        St r = new St();
        r.walletJournal = resume("wallet", AD);
        String rj = join(VoteJournalRecovery.redactedDetails(r.snap(), "wallet"));
        check("redacted: resume variant shows missing + reviewable + aside enums", rj.contains("Status: missing — missing") && rj.contains("Recovery: needs review") && rj.contains("Archive: a preserved archive exists (ok, host: differs, records: 4, floor: 20)"));
        check("redacted: resume variant never shows the aside digest", !HEX64.matcher(rj).find() && !rj.contains(AD));
        check("redacted: resume variant reports the backup state", rj.contains("Backup: current"));

        // Phase texts and archive variations.
        String[] phases = {"reviewable", "in_progress", "done", "blocked"};
        String[] phaseText = {"needs review", "in progress", "completed", "blocked"};
        boolean phasesOk = true;
        for (int i = 0; i < phases.length; i++) {
            St p = new St();
            p.walletJournal = hm("wallet", WD).replace("\"recovery_phase\":null", "\"recovery_phase\":\"" + phases[i] + "\"");
            phasesOk &= join(VoteJournalRecovery.redactedDetails(p.snap(), "wallet")).contains("Recovery: " + phaseText[i]);
        }
        check("redacted: all recovery phases mapped (reviewable/in_progress/done/blocked)", phasesOk);
        St ph = new St();
        ph.walletJournal = hm("wallet", WD).replace("\"recovery_phase\":null", "\"recovery_phase\":\"weird\"");
        check("redacted: unknown recovery phase token is dropped -> not started", join(VoteJournalRecovery.redactedDetails(ph.snap(), "wallet")).contains("Recovery: not started"));

        St ident = new St();
        ident.walletJournal = hm("wallet", WD).replace("\"aside\":" + asideAbsent(),
                "\"aside\":{\"present\":true,\"status\":\"ok\",\"identical_to_live\":true,\"host_state\":\"differs\",\"records\":null,\"floor\":null,\"digest\":\"" + WD + "\"}");
        check("redacted: identical archive shown", join(VoteJournalRecovery.redactedDetails(ident.snap(), "wallet")).contains("Archive: a preserved archive exists (ok, identical, host: differs)"));

        St unk = new St();
        unk.walletJournal = "{\"status\":\"host_mismatch;<script>alert(1)</script>\",\"confirmed\":false,\"records\":null,\"floor\":null,\"untagged\":null,\"bond_tagged\":null,\"writer_locked\":null,\"recovery_phase\":null,\"aside\":{\"present\":true,\"status\":\"evil\",\"host_state\":\"evil\",\"records\":null,\"floor\":null,\"identical_to_live\":null,\"digest\":null}}";
        String uj = join(VoteJournalRecovery.redactedDetails(unk.snap(), "wallet"));
        check("redacted: forged status/aside tokens are whitelisted to unknown, never echoed", !uj.contains("script") && !uj.contains("evil")
                && uj.contains("Status: unknown") && uj.contains("Confirmed: false") && uj.contains("Records: unknown") && uj.contains("Finality floor: not recorded")
                && uj.contains("Chain matches: unknown") && uj.contains("Host state: unknown") && uj.contains("Writer: unknown")
                && uj.contains("Archive: a preserved archive exists (unknown)") && uj.contains("Recovery: not started"));

        St noj = new St();
        noj.walletJournal = "null";
        String nj = join(VoteJournalRecovery.redactedDetails(noj.snap(), "wallet"));
        check("redacted: absent journal object -> status unavailable only", nj.contains("Journal: wallet vote journal (data/wallet/z0-wallet.votes)") && nj.contains("Status: unavailable") && !nj.contains("Confirmed"));

        // Backup status variants.
        St nb = new St();
        nb.backup = "null";
        check("redacted: no backup record -> Backup: none", join(VoteJournalRecovery.redactedDetails(nb.snap(), "wallet")).contains("Backup: none"));
        St fb = new St();
        fb.backup = "{\"last\":{\"at\":1767225600,\"files\":12,\"bytes\":1234,\"manifest_journal_match\":{\"wallet\":false,\"voter\":true}}}";
        String fbj = join(VoteJournalRecovery.redactedDetails(fb.snap(), "wallet"));
        check("redacted: changed journal -> Backup: not current", fbj.contains("Backup: not current"));
        check("redacted: voter backup match is per kind", join(VoteJournalRecovery.redactedDetails(fb.snap(), "voter")).contains("Backup: current"));
        St ub = new St();
        ub.backup = "{\"last\":{\"at\":1767225600,\"files\":12,\"bytes\":1234,\"manifest_journal_match\":{\"wallet\":null,\"voter\":null}}}";
        check("redacted: journal not in the last backup -> Backup: none", join(VoteJournalRecovery.redactedDetails(ub.snap(), "wallet")).contains("Backup: none"));

        // backupCurrent helper.
        check("backupCurrent: current/not current/none", Boolean.TRUE.equals(VoteJournalRecovery.backupCurrent(s, "wallet"))
                && Boolean.TRUE.equals(VoteJournalRecovery.backupCurrent(s, "voter"))
                && Boolean.FALSE.equals(VoteJournalRecovery.backupCurrent(fb.snap(), "wallet"))
                && VoteJournalRecovery.backupCurrent(nb.snap(), "wallet") == null
                && VoteJournalRecovery.backupCurrent(ub.snap(), "wallet") == null
                && VoteJournalRecovery.backupCurrent(null, "wallet") == null
                && VoteJournalRecovery.backupCurrent(s, "both") == null);
    }

    // ---------------------------------------------------------------- copy constants / typed-only detection

    static void testCopyConstants() {
        eq("copy: title", "Automatic attestations stopped", VoteJournalRecovery.TITLE);
        eq("copy: body", "This wallet's voting history belongs to another device. Confirm the previous signer has stopped before reviewing recovery.", VoteJournalRecovery.BODY);
        eq("copy: button Review recovery", "Review recovery", VoteJournalRecovery.BUTTON_REVIEW);
        eq("copy: button View redacted details", "View redacted details", VoteJournalRecovery.BUTTON_DETAILS);
        eq("copy: button Cancel", "Cancel", VoteJournalRecovery.BUTTON_CANCEL);
        eq("copy: checkbox text", "The previous signer has stopped and automatic restart mechanisms are retired (I closed its wallet/daemon and disabled any automatic restart â autostart, service, scheduled task or auto-launch â on that device; closing its window only is not enough).", VoteJournalRecovery.CHECKBOX);
        check("copy: checkbox requires retired automatic restart + says closing the window is not enough", VoteJournalRecovery.CHECKBOX.contains("disabled any automatic restart") && VoteJournalRecovery.CHECKBOX.contains("closing its window only is not enough"));
        eq("copy: voter variant title", "Finality voter stopped", VoteJournalRecovery.VOTER_TITLE);
        eq("copy: voter variant body", "This device's voting history belongs to another device. Confirm the previous signer has stopped before reviewing recovery.", VoteJournalRecovery.VOTER_BODY);
        eq("copy: both-journals line", "Also: the finality voter's history belongs to another device.", VoteJournalRecovery.ALSO_VOTER);
        eq("copy: blocker line uses the relative name only", "The staking daemon stopped because data/wallet/z0-wallet.votes was written on a different device or installation. Nothing has been changed.", VoteJournalRecovery.BLOCKER_LINE);
        eq("copy: review sub-line", "Confirm the previous signer has stopped, then review what will change.", VoteJournalRecovery.REVIEW_SUB);
        eq("copy: recover button", "Recover voting history", VoteJournalRecovery.RECOVER_BUTTON);
        eq("copy: completion heading", "Voting history recovered", VoteJournalRecovery.COMPLETE_HEADING);
        eq("copy: failure heading", "Recovery not completed", VoteJournalRecovery.FAIL_HEADING);
        eq("copy: done message (no reward wording)", "Recovered. Start automatic attestations from Staking & Voting when ready.", VoteJournalRecovery.DONE_MESSAGE);
        eq("copy: no-reward line", "Epochs without an attestation or vote earn nothing.", VoteJournalRecovery.NO_REWARD_LINE);

        String main = (VoteJournalRecovery.TITLE + " " + VoteJournalRecovery.BODY + " " + VoteJournalRecovery.CHECKBOX + " "
                + VoteJournalRecovery.VOTER_TITLE + " " + VoteJournalRecovery.VOTER_BODY + " " + VoteJournalRecovery.DONE_MESSAGE).toLowerCase();
        check("copy: owner copy and done message make no reward promise", !main.contains("reward") && !main.contains("earn") && !main.contains("profit"));
        check("copy: validateConfirm(false) refuses", VoteJournalRecovery.CONFIRM_MSG.equals(VoteJournalRecovery.validateConfirm(false)));
        eq("copy: validateConfirm(true) passes", null, VoteJournalRecovery.validateConfirm(true));

        Object parsed = null;
        try {
            parsed = NodeRpcJson.parse(VoteJournalRecovery.copyJson());
        } catch (Throwable ignored) {
        }
        check("copy: copyJson() parses as a JSON object", parsed instanceof Map);
        if (parsed instanceof Map) {
            Map<?, ?> m = (Map<?, ?>) parsed;
            check("copy: copyJson carries the exact strings", VoteJournalRecovery.TITLE.equals(m.get("title"))
                    && VoteJournalRecovery.BODY.equals(m.get("body"))
                    && VoteJournalRecovery.BUTTON_REVIEW.equals(m.get("button_review"))
                    && VoteJournalRecovery.BUTTON_DETAILS.equals(m.get("button_details"))
                    && VoteJournalRecovery.BUTTON_CANCEL.equals(m.get("button_cancel"))
                    && VoteJournalRecovery.CHECKBOX.equals(m.get("checkbox"))
                    && VoteJournalRecovery.VOTER_TITLE.equals(m.get("voter_title"))
                    && VoteJournalRecovery.VOTER_BODY.equals(m.get("voter_body"))
                    && VoteJournalRecovery.DONE_MESSAGE.equals(m.get("done_message")));
            boolean rewardInValues = false;
            for (Object v : m.values()) {
                if (v instanceof String && String.valueOf(v).toLowerCase().contains("reward")) rewardInValues = true;
            }
            check("copy: copyJson values have no reward wording", !rewardInValues);
        }
    }

    static void testTypedOnlyDetection() {
        // Error / log text saying "another machine" must never make a healthy journal recoverable.
        St st = new St();
        st.walletJournal = ok("wallet", WD);
        st.walletLastError = "\"staking daemon exited (exit status: 1): z0-wallet: bad data: vote journal: /data/user/0/com.gabara.z0node/files/z0/data/wallet/z0-wallet.votes was made on another machine; a copy must not vote (move it aside to start a new installation)\"";
        st.voterLastVoteLine = "\"vote failed: another machine /data/user/0/votes\"";
        VoteJournalRecovery.Snapshot s = st.snap();
        eq("typed-only: status ok + last_error 'another machine' is NOT recoverable", null, VoteJournalRecovery.recoveryKind(s));
        eq("typed-only: reviewDigest null for that status", null, VoteJournalRecovery.reviewDigest(s, "wallet"));
        check("typed-only: prePrompt wallet refuses it as not recoverable", VoteJournalRecovery.NOT_RECOVERABLE_WALLET.equals(VoteJournalRecovery.prePromptError(s, "wallet", true)));

        // A forged "recoverable":true flag in the journal object is ignored when the typed status says ok.
        St forged = new St();
        forged.walletJournal = probe("wallet", "ok", "false", "true", "\"" + WD + "\"").replace("\"recoverable\":false", "\"recoverable\":true");
        eq("typed-only: forged recoverable:true with status ok is ignored", null, VoteJournalRecovery.recoveryKind(forged.snap()));

        // last_error is never copied into the snapshot or the redacted details.
        St le = new St();
        le.walletLastError = "\"SECRET-ERROR-TEXT\"";
        String det = join(VoteJournalRecovery.redactedDetails(le.snap(), "wallet"));
        check("typed-only: diagnostic text is never copied into the snapshot details", !det.contains("SECRET-ERROR-TEXT"));

        // The snapshot type has no field for error text at all (structure check via reflection).
        boolean hasTextField = false;
        for (java.lang.reflect.Field f : VoteJournalRecovery.Snapshot.class.getDeclaredFields()) {
            String n = f.getName().toLowerCase();
            if (n.contains("error") && f.getType() == String.class) hasTextField = true;
        }
        check("typed-only: Snapshot stores no error-text string field", !hasTextField);

        // Hostile last_error text is never echoed by the redacted details even with a recoverable journal.
        St h = new St();
        h.walletLastError = "\"" + "z0-wallet: bad data: /data/user/0/x was made on another machine (move it aside)" + "\"";
        h.voterLastVoteLine = "\"z0-voter: bad data: " + VD + " another machine\"";
        String hj = join(VoteJournalRecovery.redactedDetails(h.snap(), "wallet")) + join(VoteJournalRecovery.redactedDetails(h.snap(), "voter"));
        check("typed-only: recoverable status details never include last_error/last_vote_line text", !hj.contains("another machine") && !hj.contains("/data/") && !hj.contains(VD));
    }

    // ---------------------------------------------------------------- bridge helpers

    static void testHelpers() {
        // CSRF meta tag extraction (dashboard/src/ui.html line 7 shape).
        eq("csrf: ui.html meta tag", "0123456789abcdef0123456789abcdef", VoteJournalRecovery.csrfTokenFromHtml("<head><meta name=\"csrf\" content=\"0123456789abcdef0123456789abcdef\"></head>"));
        eq("csrf: reversed attribute order", "abcdef0123456789abcdef0123456789", VoteJournalRecovery.csrfTokenFromHtml("<meta content=\"abcdef0123456789abcdef0123456789\" name=\"csrf\">"));
        eq("csrf: single quotes", "0123456789abcdef", VoteJournalRecovery.csrfTokenFromHtml("<meta name='csrf' content='0123456789abcdef'>"));
        eq("csrf: uncomposed template placeholder rejected", "", VoteJournalRecovery.csrfTokenFromHtml("<meta name=\"csrf\" content=\"__Z0_CSRF__\">"));
        eq("csrf: non-hex content rejected", "", VoteJournalRecovery.csrfTokenFromHtml("<meta name=\"csrf\" content=\"abc;evil=1\">"));
        eq("csrf: absent meta -> empty", "", VoteJournalRecovery.csrfTokenFromHtml("<html><body>no meta here</body></html>"));
        eq("csrf: null -> empty", "", VoteJournalRecovery.csrfTokenFromHtml(null));
        eq("csrf: oversized token rejected", "", VoteJournalRecovery.csrfTokenFromHtml("<meta name=\"csrf\" content=\"" + repeat('a', 129) + "\">"));
        eq("csrf: other meta tags ignored, csrf found later", "ab12", VoteJournalRecovery.csrfTokenFromHtml("<meta name=\"viewport\" content=\"width=device-width\"><meta name=\"csrf\" content=\"ab12\">"));

        // Request bodies.
        Object rb = parseOrNull(VoteJournalRecovery.recoverRequestBody("wallet", WD));
        check("body: recover body carries kind, expect_digest and confirm:true", rb instanceof Map
                && "wallet".equals(((Map<?, ?>) rb).get("kind"))
                && WD.equals(((Map<?, ?>) rb).get("expect_digest"))
                && Boolean.TRUE.equals(((Map<?, ?>) rb).get("confirm")));
        Object pb = parseOrNull(VoteJournalRecovery.prepareRequestBody("voter"));
        check("body: prepare body carries kind", pb instanceof Map && "voter".equals(((Map<?, ?>) pb).get("kind")) && ((Map<?, ?>) pb).size() == 1);
        Object sb = parseOrNull(VoteJournalRecovery.statusRequestBody());
        check("body: status refresh body", sb instanceof Map && Boolean.TRUE.equals(((Map<?, ?>) sb).get("refresh")));

        Object ej = parseOrNull(VoteJournalRecovery.errorJson("precondition", "a \"quoted\" reason"));
        check("errorJson: ok false + error + code, quoted safely", ej instanceof Map
                && Boolean.FALSE.equals(((Map<?, ?>) ej).get("ok"))
                && "a \"quoted\" reason".equals(((Map<?, ?>) ej).get("error"))
                && "precondition".equals(((Map<?, ?>) ej).get("code")));

        eq("quote: escapes quotes, backslash and controls", "\"a\\\"b\\\\c\\nd\\u0001\"", VoteJournalRecovery.quote("a\"b\\c\nd\u0001"));
        eq("quote: null -> empty string literal", "\"\"", VoteJournalRecovery.quote(null));
        check("isSingleKind: wallet/voter only", VoteJournalRecovery.isSingleKind("wallet") && VoteJournalRecovery.isSingleKind("voter")
                && !VoteJournalRecovery.isSingleKind("both") && !VoteJournalRecovery.isSingleKind(null) && !VoteJournalRecovery.isSingleKind(""));
    }

    // ---------------------------------------------------------------- backup manifest (run/backup.last.json)

    static String sha256Hex(byte[] data) throws Exception {
        MessageDigest md = MessageDigest.getInstance("SHA-256");
        byte[] d = md.digest(data);
        StringBuilder sb = new StringBuilder();
        for (int i = 0; i < d.length; i++) sb.append(String.format("%02x", d[i] & 0xff));
        return sb.toString();
    }

    static void testBackupManifest() throws Exception {
        File base = tmpDir("vjr-manifest");
        String walletVotes = "{\"format\":\"z0-vote-journal\",\"version\":1}\n{\"record\":1}\n";
        String voterVotes = "{\"format\":\"z0-vote-journal\",\"version\":1}\n";
        write(new File(base, "data/wallet/z0-wallet.json"), "WALLET");
        write(new File(base, "data/wallet/z0-wallet.votes"), walletVotes);
        write(new File(base, "data/voter/votes"), voterVotes);
        write(new File(base, "data/voter/voter.key"), "VK");
        write(new File(base, "run/wallet.mode"), "full");
        // never part of a backup: the backup record itself, machine id, tokens, lock files
        write(new File(base, "run/backup.last.json"), "{}");
        write(new File(base, "run/machine-id"), "id");
        write(new File(base, "data/wallet/z0-wallet.votes.lock"), "");
        ByteArrayOutputStream bos = new ByteArrayOutputStream();
        BackupZip.Created created = BackupZip.createWithManifest(base, bos);
        byte[] zipBytes = bos.toByteArray();
        eq("manifest: files counted", 5, created.files);
        int wantBytes = "WALLET".length() + walletVotes.length() + voterVotes.length() + "VK".length() + "full".length();
        eq("manifest: plaintext byte total", (long) wantBytes, created.bytes);
        eq("manifest: covers exactly the files written", 5, created.sha256.size());
        eq("manifest: wallet journal sha256", sha256Hex(walletVotes.getBytes(StandardCharsets.UTF_8)), created.sha256.get("data/wallet/z0-wallet.votes"));
        eq("manifest: voter journal sha256", sha256Hex(voterVotes.getBytes(StandardCharsets.UTF_8)), created.sha256.get("data/voter/votes"));
        eq("manifest: wallet json sha256", sha256Hex("WALLET".getBytes(StandardCharsets.UTF_8)), created.sha256.get("data/wallet/z0-wallet.json"));
        check("manifest: keys are relative with '/' separators", created.sha256.containsKey("run/wallet.mode") && created.sha256.containsKey("data/voter/voter.key"));
        check("manifest: excludes backup record, machine-id and lock files", !created.sha256.containsKey("run/backup.last.json") && !created.sha256.containsKey("run/machine-id") && !created.sha256.containsKey("data/wallet/z0-wallet.votes.lock"));
        check("manifest: run/backup.last.json is not a backup entry", !BackupZip.allowedEntry("run/backup.last.json"));
        boolean allHex = true;
        for (String h : created.sha256.values()) allHex &= VoteJournalRecovery.isDigest(h);
        check("manifest: every hash is 64 lowercase hex", allHex);

        // Every manifest key is an entry of the zip (and vice versa).
        Set<String> zipNames = new HashSet<String>();
        try (ZipInputStream zis = new ZipInputStream(new ByteArrayInputStream(zipBytes))) {
            ZipEntry e;
            while ((e = zis.getNextEntry()) != null) zipNames.add(e.getName());
        }
        eq("manifest: zip entries equal the manifest keys", zipNames, created.sha256.keySet());

        // run/backup.last.json content (v3.2.0 contract section 4).
        String json = BackupZip.backupLastJson(created, 1767225600L);
        Object parsed = parseOrNull(json);
        check("manifest: backupLastJson parses", parsed instanceof Map);
        if (parsed instanceof Map) {
            Map<?, ?> m = (Map<?, ?>) parsed;
            eq("manifest: v == 1", 1L, m.get("v"));
            eq("manifest: at", 1767225600L, m.get("at"));
            eq("manifest: files", 5L, m.get("files"));
            eq("manifest: bytes", (long) wantBytes, m.get("bytes"));
            Object man = m.get("manifest");
            check("manifest: manifest object carries both journal hashes", man instanceof Map
                    && sha256Hex(walletVotes.getBytes(StandardCharsets.UTF_8)).equals(((Map<?, ?>) man).get("data/wallet/z0-wallet.votes"))
                    && sha256Hex(voterVotes.getBytes(StandardCharsets.UTF_8)).equals(((Map<?, ?>) man).get("data/voter/votes")));
            eq("manifest: manifest entry count", 5, man instanceof Map ? ((Map<?, ?>) man).size() : -1);
            check("manifest: no absolute path in the record", !json.contains("/data/") && !json.contains("C:") && !json.contains(":/"));
        }
        check("manifest: record ends with a newline", json.endsWith("}\n"));

        // BackupZip.create() keeps its old signature/return value.
        ByteArrayOutputStream bos2 = new ByteArrayOutputStream();
        eq("manifest: BackupZip.create still returns the file count", 5, BackupZip.create(base, bos2));

        // A backup with no journal files omits them from the manifest (dashboard reports null match).
        File noj = tmpDir("vjr-manifest-nojournal");
        write(new File(noj, "run/wallet.mode"), "voting-only");
        write(new File(noj, "data/z0d.json"), "{}");
        ByteArrayOutputStream bos3 = new ByteArrayOutputStream();
        BackupZip.Created c3 = BackupZip.createWithManifest(noj, bos3);
        eq("manifest: no journal files -> 2 files", 2, c3.files);
        check("manifest: no journal files -> journal keys absent", !c3.sha256.containsKey("data/wallet/z0-wallet.votes") && !c3.sha256.containsKey("data/voter/votes"));
        Object p3 = parseOrNull(BackupZip.backupLastJson(c3, 10L));
        check("manifest: no journal files -> manifest has no journal entries", p3 instanceof Map && ((Map<?, ?>) ((Map<?, ?>) p3).get("manifest")).size() == 2);

        deleteTree(base);
        deleteTree(noj);
    }

    // ---------------------------------------------------------------- helpers

    static Object parseOrNull(String json) {
        try {
            return NodeRpcJson.parse(json);
        } catch (Throwable t) {
            return null;
        }
    }

    static String join(List<String> lines) {
        StringBuilder sb = new StringBuilder();
        for (String s : lines) sb.append(s).append('\n');
        return sb.toString();
    }

    static String repeat(char c, int n) {
        StringBuilder sb = new StringBuilder();
        for (int i = 0; i < n; i++) sb.append(c);
        return sb.toString();
    }

    static File tmpDir(String name) {
        File d = new File(System.getProperty("java.io.tmpdir"), "z0-" + name + "-" + System.nanoTime());
        d.mkdirs();
        return d;
    }

    static void write(File f, String s) throws Exception {
        File p = f.getParentFile();
        if (p != null && !p.isDirectory()) p.mkdirs();
        try (FileOutputStream os = new FileOutputStream(f)) {
            os.write(s.getBytes(StandardCharsets.UTF_8));
        }
    }

    static void deleteTree(File f) {
        File[] kids = f.listFiles();
        if (kids != null) {
            for (File k : kids) deleteTree(k);
        }
        f.delete();
    }

    public static void main(String[] args) throws Exception {
        testSnapshotParsing();
        testKindSelection();
        testResumeVariant();
        testReviewDigest();
        testPrePromptWallet();
        testPrePromptVoter();
        testPostPrompt();
        testRedactedDetails();
        testCopyConstants();
        testTypedOnlyDetection();
        testHelpers();
        testBackupManifest();
        System.out.println();
        System.out.println("VoteJournalRecovery tests: " + pass + " passed, " + fail + " failed");
        if (fail != 0) System.exit(1);
    }
}
