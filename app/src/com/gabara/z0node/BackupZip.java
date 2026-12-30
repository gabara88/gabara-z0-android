package com.gabara.z0node;

import java.io.ByteArrayOutputStream;
import java.io.File;
import java.io.FileInputStream;
import java.io.FileOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.HashSet;
import java.util.List;
import java.util.Set;
import java.util.zip.ZipEntry;
import java.util.zip.ZipInputStream;
import java.util.zip.ZipOutputStream;

/**
 * Pure-Java builder / restorer for the compact "full app backup" used for device migration and
 * for moving from the test-signed build to the release-signed build (no Android imports, so it
 * runs in the host tests too).
 *
 * Included (allowlist only): the wallet directory files (encrypted wallet, restricted staking
 * keystore, pairing/vote sidecars), the voter key + vote journal, p2p identity, RPC token,
 * optional z0d.json, install/Storage Saver state and the small settings files under run/.
 * Excluded: the blockchain database
 * (tens of GB — the node re-syncs), logs, binaries, the dashboard session file, lock/owner pid
 * files and the Android-Keystore-sealed passphrase (its key cannot leave the device).
 *
 * Restore only ever writes names that pass the allowlist, never paths with ".." or absolute
 * names, and is capped in size.
 */
final class BackupZip {
    private BackupZip() {
    }

    static final long MAX_TOTAL_BYTES = 64L * 1024L * 1024L;
    private static final Set<String> VOTER_FILES = new HashSet<>(Arrays.asList("data/voter/voter.key", "data/voter/voter.json", "data/voter/votes"));
    private static final Set<String> DATA_FILES = new HashSet<>(Arrays.asList("data/p2p-identity", "data/rpc-token", "data/z0d.json"));
    private static final Set<String> RUN_FILES = new HashSet<>(Arrays.asList(
            "run/dashboard-token", "run/wallet.mode", "run/wallet.lock_minutes", "run/miner.json", "run/addressbook.json",
            "run/onboarding.json", "run/perf.json", "run/app-lock.json", "run/voter.addr", "run/app-update-auto",
            "run/app-update-source.txt", "run/install.json", "run/saver.auto.json"));

    /**
     * True when this installation has no wallet and no used voter identity yet: the only state
     * in which restoring a backup (which overwrites wallet, voter key and settings) is safe and
     * offered.
     *
     * On a fresh start z0d is launched with --voter and creates a new voter identity by itself
     * (z0-voter init: voter.key, an empty voter.json and a header-only vote journal) before the
     * dashboard can offer "Restore app backup". That auto-created, never-used identity holds no
     * user history, so the installation still counts as fresh and a restore may replace it.
     * Once the voter has issued or counted any session key, or the journal has a vote record,
     * the identity is in use and the installation is never fresh.
     */
    static boolean isFreshInstall(File z0Base) {
        for (String s : new String[]{"data/wallet/z0-wallet.json", "data/wallet/z0-wallet.json.stakesign"}) {
            if (new File(z0Base, s).exists()) return false;
        }
        File key = new File(z0Base, "data/voter/voter.key");
        File state = new File(z0Base, "data/voter/voter.json");
        File journal = new File(z0Base, "data/voter/votes");
        if (!key.exists() && !state.exists() && !journal.exists()) return true;
        return pristineVoter(state, journal);
    }

    /** True for an auto-created voter identity that has never issued/counted a key or voted. */
    static boolean pristineVoter(File state, File journal) {
        if (!state.isFile()) return !journal.exists(); // `z0-voter init` has only made the key so far
        String js = readSmallText(state);
        if (js == null || !emptyJsonArray(js, "issued") || !emptyJsonArray(js, "counted")) return false;
        if (journal.exists()) {
            String j = readSmallText(journal);
            if (j == null) return false;
            // The journal is a JSON header line plus one line per vote record: an unused journal
            // has only its header.
            int lines = 0;
            for (String ln : j.split("\n", -1)) {
                if (!ln.trim().isEmpty()) lines++;
            }
            if (lines > 1) return false;
        }
        return true;
    }

    private static String readSmallText(File f) {
        try {
            if (f.length() > 1024L * 1024L) return null;
            byte[] b = new byte[(int) f.length()];
            try (InputStream in = new FileInputStream(f)) {
                int off = 0, r;
                while (off < b.length && (r = in.read(b, off, b.length - off)) > 0) off += r;
                if (off != b.length) return null;
            }
            return new String(b, java.nio.charset.StandardCharsets.UTF_8);
        } catch (Throwable t) {
            return null;
        }
    }

    /** True when the JSON object text has "key": [] (empty array; whitespace allowed). */
    private static boolean emptyJsonArray(String json, String key) {
        int i = json.indexOf("\"" + key + "\"");
        if (i < 0) return false;
        int c = json.indexOf(':', i + key.length() + 2);
        if (c < 0) return false;
        int p = c + 1;
        while (p < json.length() && Character.isWhitespace(json.charAt(p))) p++;
        if (p >= json.length() || json.charAt(p) != '[') return false;
        p++;
        while (p < json.length() && Character.isWhitespace(json.charAt(p))) p++;
        return p < json.length() && json.charAt(p) == ']';
    }

    private static boolean validWalletName(String n) {
        if (!n.startsWith("z0-wallet.") || n.length() > 80 || n.contains("..")) return false;
        if (n.endsWith(".owner") || n.endsWith(".lock") || n.endsWith(".new") || n.endsWith(".tmp")) return false;
        for (int i = 0; i < n.length(); i++) {
            char c = n.charAt(i);
            boolean ok = (c >= 'a' && c <= 'z') || (c >= 'A' && c <= 'Z') || (c >= '0' && c <= '9') || c == '.' || c == '_' || c == '-';
            if (!ok) return false;
        }
        return true;
    }

    /** True when {@code name} is one of the known, safe backup entries. */
    static boolean allowedEntry(String name) {
        if (name == null || name.isEmpty() || name.length() > 120) return false;
        if (name.startsWith("/") || name.contains("\\") || name.contains("..") || name.startsWith("run/..")) return false;
        if (VOTER_FILES.contains(name) || DATA_FILES.contains(name) || RUN_FILES.contains(name)) return true;
        if (name.startsWith("data/wallet/")) return validWalletName(name.substring("data/wallet/".length()));
        return false;
    }

    /** Relative paths of all allowed files currently present (in a stable order). */
    static List<String> collect(File z0Base) {
        List<String> out = new ArrayList<>();
        for (String s : new String[]{"data/voter/voter.key", "data/voter/voter.json", "data/voter/votes", "data/p2p-identity", "data/rpc-token", "data/z0d.json"}) {
            if (new File(z0Base, s).isFile()) out.add(s);
        }
        File wallet = new File(z0Base, "data/wallet");
        File[] wf = wallet.listFiles();
        if (wf != null) {
            Arrays.sort(wf);
            for (File f : wf) {
                String n = f.getName();
                if (f.isFile() && f.length() <= MAX_TOTAL_BYTES && validWalletName(n)) out.add("data/wallet/" + n);
            }
        }
        String[] runList = {"dashboard-token", "wallet.mode", "wallet.lock_minutes", "miner.json", "addressbook.json", "onboarding.json", "perf.json", "app-lock.json", "voter.addr", "app-update-auto", "app-update-source.txt", "install.json", "saver.auto.json"};
        for (String r : runList) {
            if (new File(z0Base, "run/" + r).isFile()) out.add("run/" + r);
        }
        return out;
    }

    /**
     * Write the allowed files under {@code z0Base} as a zip to {@code out} (the stream is
     * finished/closed). Returns the number of files written.
     */
    static int create(File z0Base, OutputStream out) throws IOException {
        List<String> files = collect(z0Base);
        long total = 0;
        int n = 0;
        try (ZipOutputStream zos = new ZipOutputStream(out)) {
            byte[] buf = new byte[1 << 16];
            for (String rel : files) {
                if (!allowedEntry(rel)) continue;
                File f = new File(z0Base, rel);
                if (!f.isFile()) continue;
                long len = f.length();
                if (len < 0 || total + len > MAX_TOTAL_BYTES) continue;
                zos.putNextEntry(new ZipEntry(rel));
                try (InputStream in = new FileInputStream(f)) {
                    int r;
                    while ((r = in.read(buf)) > 0) zos.write(buf, 0, r);
                }
                zos.closeEntry();
                total += len;
                n++;
            }
        }
        if (n == 0) throw new IOException("nothing to back up — no wallet, voter or settings files were found");
        return n;
    }

    /**
     * Restore allowed entries from {@code in} under {@code z0Base}. Unknown / unsafe entries are
     * skipped; files are written atomically (temp + rename) with owner-only permissions. Returns
     * the number of files restored; throws when the archive contains no recognised files.
     */
    static int restore(File z0Base, InputStream in) throws IOException {
        return restoreWithNames(z0Base, in).size();
    }

    /**
     * As {@link #restore}; returns the archive names that were actually written (allowlisted
     * entries, in archive order) so the caller can tell what the backup carried.
     */
    static List<String> restoreWithNames(File z0Base, InputStream in) throws IOException {
        ZipInputStream zis = new ZipInputStream(in);
        byte[] buf = new byte[1 << 16];
        long total = 0;
        List<String> done = new ArrayList<>();
        ZipEntry e;
        while ((e = zis.getNextEntry()) != null) {
            String name = e.getName();
            if (e.isDirectory() || !allowedEntry(name)) continue;
            ByteArrayOutputStream bo = new ByteArrayOutputStream();
            int r;
            while ((r = zis.read(buf)) > 0) {
                total += r;
                if (total > MAX_TOTAL_BYTES) throw new IOException("backup is larger than the allowed limit");
                bo.write(buf, 0, r);
            }
            File dst = new File(z0Base, name);
            File dir = dst.getParentFile();
            if (dir == null || !dir.isDirectory() && !dir.mkdirs()) throw new IOException("cannot create " + name);
            File tmp = new File(dir, dst.getName() + ".restoretmp");
            if (tmp.exists()) tmp.delete();
            try (FileOutputStream os = new FileOutputStream(tmp)) {
                os.write(bo.toByteArray());
            }
            try {
                tmp.setReadable(false, false);
                tmp.setReadable(true, true);
                tmp.setWritable(false, false);
                tmp.setWritable(true, true);
            } catch (Throwable ignored) {
            }
            if (dst.exists()) dst.delete();
            if (!tmp.renameTo(dst)) {
                tmp.delete();
                throw new IOException("could not write " + name);
            }
            done.add(name);
        }
        if (done.isEmpty()) throw new IOException("no recognised Gabara files were found in the backup");
        return done;
    }
}
