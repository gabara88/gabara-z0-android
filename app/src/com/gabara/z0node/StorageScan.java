package com.gabara.z0node;

import android.os.StatFs;
import android.system.ErrnoException;
import android.system.Os;
import android.system.OsConstants;
import android.system.StructStat;

import java.io.File;
import java.io.IOException;
import java.util.HashSet;
import java.util.Set;

/**
 * Allocated bytes of a directory tree from file-system metadata (Android):
 *
 *  - allocated = sum of st_blocks * 512 of every regular file and directory, each inode once
 *    (hard links counted once); this is what the volume actually holds, holes included;
 *  - logical = sum of st_size of the regular files (the apparent length);
 *  - available = StatFs.getAvailableBytes() of the volume holding the directory (space an
 *    unprivileged app may still use);
 *  - temporary = allocated bytes of a checkpoint temp file (checkpoint.z0.tmp) if one is being
 *    written: the sample is then marked unstable and the forecast ignores it.
 *
 * The tree is walked with lstat. A symbolic link inside the tree, a file of another type, a
 * file on another device, an unreadable directory or a root whose device/inode changes during
 * the walk raises IOException: the reading is then unavailable rather than partial or wrong.
 * Scan time is bounded (depth 64, 250,000 entries).
 */
public final class StorageScan {
    public static final int MAX_DEPTH = 64;
    public static final int MAX_ENTRIES = 250_000;
    public static final String TEMP_FILE = "checkpoint.z0.tmp";

    private StorageScan() {
    }

    public static final class Snapshot {
        public long logical;
        public long allocated;
        public long temporary;
        public long available;
        public long device;
        public long inode;
        public int files;
        /** True while a checkpoint temp file exists (the sample is not stable). */
        public boolean temporaryWrite;
        /** "dev:ino" of the scanned directory: a remount, a moved tree or a reinstall changes it. */
        public String mount = "";
    }

    public static Snapshot read(File root) throws IOException {
        if (root == null) throw new IOException("no storage directory");
        File dir = root.getCanonicalFile();
        if (!dir.isDirectory()) throw new IOException("storage directory missing: " + dir);
        StructStat before = lstat(dir);
        Reader r = new Reader(before.st_dev);
        r.walk(dir, 0, true);
        r.s.available = new StatFs(dir.getPath()).getAvailableBytes();
        if (r.s.available < 0) throw new IOException("available space unavailable");
        StructStat after = lstat(dir);
        if (after.st_dev != before.st_dev || after.st_ino != before.st_ino) throw new IOException("mount changed during the scan");
        r.s.device = before.st_dev;
        r.s.inode = before.st_ino;
        // Device and inode of the data directory: a remount, a moved tree or a reinstall changes
        // it and starts a fresh forecast window (a reboot resets the monotonic clock instead).
        r.s.mount = before.st_dev + ":" + before.st_ino;
        return r.s;
    }

    private static StructStat lstat(File f) throws IOException {
        try {
            return Os.lstat(f.getPath());
        } catch (ErrnoException e) {
            throw new IOException("lstat " + f.getName() + ": " + e.getMessage());
        }
    }

    private static final class Reader {
        final Snapshot s = new Snapshot();
        final long device;
        final Set<Long> seen = new HashSet<Long>();

        Reader(long device) {
            this.device = device;
        }

        void walk(File file, int depth, boolean root) throws IOException {
            if (depth > MAX_DEPTH) throw new IOException("tree too deep");
            if (seen.size() > MAX_ENTRIES) throw new IOException("too many entries");
            StructStat st = lstat(file);
            int mode = st.st_mode;
            if (st.st_dev != device) throw new IOException("different volume inside the tree: " + file.getName());
            if (OsConstants.S_ISLNK(mode)) throw new IOException("symbolic link inside the tree: " + file.getName());
            if (!root && !seen.add(st.st_ino)) return; // a hard link to an inode already counted
            if (root) seen.add(st.st_ino);
            if (st.st_blocks < 0 || st.st_size < 0) throw new IOException("missing file metadata: " + file.getName());
            long alloc;
            try {
                alloc = Math.multiplyExact(st.st_blocks, 512L);
                s.allocated = Math.addExact(s.allocated, alloc);
            } catch (ArithmeticException e) {
                throw new IOException("allocation overflow");
            }
            if (OsConstants.S_ISDIR(mode)) {
                File[] kids = file.listFiles();
                if (kids == null) throw new IOException("incomplete scan: cannot list " + file.getName());
                for (File k : kids) walk(k, depth + 1, false);
            } else if (OsConstants.S_ISREG(mode)) {
                try {
                    s.logical = Math.addExact(s.logical, st.st_size);
                } catch (ArithmeticException e) {
                    throw new IOException("logical size overflow");
                }
                s.files++;
                if (file.getName().equals(TEMP_FILE)) {
                    s.temporaryWrite = true;
                    try {
                        s.temporary = Math.addExact(s.temporary, alloc);
                    } catch (ArithmeticException e) {
                        throw new IOException("temporary size overflow");
                    }
                }
            } else {
                throw new IOException("unexpected file type: " + file.getName());
            }
        }
    }
}
