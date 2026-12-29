//! punchtest — standalone filesystem hole-punching test tool for Android ARM64 and Linux.
//!
//! Uses only disposable files in `--dir` (default: current directory; default 8 MiB main file,
//! every file smaller than ~17 MiB in total). It exercises: file creation, pattern writes,
//! logical (st_size) and physical (st_blocks * 512) sizes, FALLOC_FL_PUNCH_HOLE |
//! FALLOC_FL_KEEP_SIZE via `fallocate(2)`, reads of retained and punched regions, SEEK_HOLE /
//! SEEK_DATA, mmap compatibility, concurrent reads + writes, flock and fcntl locks, fsync and
//! reopen persistence, process termination (clean _exit after fsync, and SIGKILL mid-write) and
//! a final integrity pass. Every check prints a line; `--json FILE` writes a machine-readable
//! summary. Exit codes: 0 PASS, 1 FAIL, 3 UNSUPPORTED (aligned hole punching not available).
//!
//! Build for Android ARM64:  . scripts/android_env.sh && cd tests/punchtest &&
//!   cargo build --release --target aarch64-linux-android
//! On Android, run inside the app's private storage:
//!   run-as com.gabara.z0node <dir>/punchtest --dir files/z0/run/punchtest-work
//! (tablet runs are deferred until the 24 h / 72 h soak completes)

use std::ffi::{CStr, CString};
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::os::unix::fs::MetadataExt;
use std::os::unix::io::AsRawFd;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const BLK: usize = 4096;

// ----------------------------------------------------------------------------- helpers

fn err_name(e: i32) -> String {
    match e {
        libc::EINVAL => "EINVAL".into(),
        libc::EOPNOTSUPP => "EOPNOTSUPP".into(),
        libc::ENOSYS => "ENOSYS".into(),
        libc::EBADF => "EBADF".into(),
        libc::ENOSPC => "ENOSPC".into(),
        libc::EPERM => "EPERM".into(),
        libc::EACCES => "EACCES".into(),
        libc::EIO => "EIO".into(),
        libc::EAGAIN => "EAGAIN".into(),
        libc::ERANGE => "ERANGE".into(),
        libc::ENODEV => "ENODEV".into(),
        libc::ENOTTY => "ENOTTY".into(),
        other => format!("errno {other}"),
    }
}

fn last_err() -> i32 {
    std::io::Error::last_os_error().raw_os_error().unwrap_or(-1)
}

fn fs_name(t: u64) -> &'static str {
    match t {
        0xEF53 => "ext4/ext2/ext3",
        0xF2F52010 => "F2FS",
        0x01021994 => "tmpfs",
        0x58465342 => "XFS",
        0x9123683E => "btrfs",
        0x794C7630 => "overlayfs",
        0x65735546 => "fuseblk/fuse",
        0x5346544E => "NTFS",
        0x2011BAB0 => "exFAT",
        0x4D44 => "FAT (msdos/vfat)",
        0x2FC12FC1 => "ZFS",
        0xCA451A4E => "bcachefs",
        _ => "unknown",
    }
}

struct FsInfo {
    f_type: u64,
    name: &'static str,
    bsize: u64,
    frsize: u64,
    blocks: u64,
    bavail: u64,
}

fn statfs_of(path: &Path) -> Result<FsInfo, i32> {
    let c = CString::new(path.to_str().unwrap_or(".")).map_err(|_| libc::EINVAL)?;
    let mut st: libc::statfs = unsafe { std::mem::zeroed() };
    if unsafe { libc::statfs(c.as_ptr(), &mut st) } != 0 {
        return Err(last_err());
    }
    let t = st.f_type as u64;
    Ok(FsInfo { f_type: t, name: fs_name(t), bsize: st.f_bsize as u64, frsize: st.f_frsize as u64, blocks: st.f_blocks as u64, bavail: st.f_bavail as u64 })
}

struct Sizes {
    logical: u64,
    alloc: u64,
}

fn sizes(p: &Path) -> Result<Sizes, String> {
    let m = fs::metadata(p).map_err(|e| e.to_string())?;
    Ok(Sizes { logical: m.len(), alloc: m.blocks() * 512 })
}

fn mb(n: u64) -> String {
    format!("{:.2} MiB ({n} B)", n as f64 / 1048576.0)
}

/// Deterministic byte pattern of block `blk`, offset `j` inside the block.
#[inline]
fn pat(blk: u64, j: usize) -> u8 {
    ((blk as u8).wrapping_mul(37)).wrapping_add((j as u8).wrapping_mul(13)) ^ 0x5A
}

fn fill_block(blk: u64, buf: &mut [u8; BLK]) {
    for (j, b) in buf.iter_mut().enumerate() {
        *b = pat(blk, j);
    }
}

/// Create (or truncate) `path` with `blocks` blocks of the pattern, fsynced.
fn create_pattern_file(path: &Path, blocks: u64) -> std::io::Result<File> {
    let mut f = OpenOptions::new().read(true).write(true).create(true).truncate(true).open(path)?;
    let mut buf = [0u8; BLK];
    for i in 0..blocks {
        fill_block(i, &mut buf);
        f.write_all(&buf)?;
    }
    f.sync_all()?;
    Ok(f)
}

fn punch(f: &File, off: u64, len: u64) -> Result<(), i32> {
    let r = unsafe {
        libc::fallocate(f.as_raw_fd(), libc::FALLOC_FL_PUNCH_HOLE | libc::FALLOC_FL_KEEP_SIZE, off as libc::off_t, len as libc::off_t)
    };
    if r == 0 {
        Ok(())
    } else {
        Err(last_err())
    }
}

/// Full verification of a file against the pattern with block ranges `[start_block, end_block)`
/// expected to be holes (zeros).
fn verify_blocks(f: &mut File, total_blocks: u64, holes: &[(u64, u64)]) -> Result<(), String> {
    let mut buf = [0u8; BLK];
    let mut exp = [0u8; BLK];
    for i in 0..total_blocks {
        let hole = holes.iter().any(|&(s, e)| i >= s && i < e);
        f.seek(SeekFrom::Start(i * BLK as u64)).map_err(|e| format!("seek block {i}: {e}"))?;
        f.read_exact(&mut buf).map_err(|e| format!("read block {i}: {e}"))?;
        if hole {
            if buf.iter().any(|&x| x != 0) {
                return Err(format!("hole block {i} is not zero (first byte {:#x})", buf[0]));
            }
        } else {
            fill_block(i, &mut exp);
            if buf != exp {
                let bad = buf.iter().zip(exp.iter()).position(|(a, b)| a != b).unwrap_or(0);
                return Err(format!("block {i} pattern differs at byte {bad}"));
            }
        }
    }
    Ok(())
}

struct Report {
    items: Vec<(String, String, String)>,
    pass: usize,
    fail: usize,
    unsupported: usize,
}

impl Report {
    fn new() -> Self {
        Report { items: Vec::new(), pass: 0, fail: 0, unsupported: 0 }
    }
    fn add(&mut self, name: &str, status: &str, detail: String) {
        println!("[{status}] {name} — {detail}");
        match status {
            "PASS" => self.pass += 1,
            "FAIL" => self.fail += 1,
            "UNSUPPORTED" => self.unsupported += 1,
            _ => {}
        }
        self.items.push((name.to_string(), status.to_string(), detail));
    }
    fn pass(&mut self, name: &str, detail: impl Into<String>) {
        self.add(name, "PASS", detail.into());
    }
    fn fail(&mut self, name: &str, detail: impl Into<String>) {
        self.add(name, "FAIL", detail.into());
    }
    fn info(&mut self, name: &str, detail: impl Into<String>) {
        self.add(name, "INFO", detail.into());
    }
    fn unsupported(&mut self, name: &str, detail: impl Into<String>) {
        self.add(name, "UNSUPPORTED", detail.into());
    }
    fn verdict(&self) -> &'static str {
        if self.fail > 0 {
            "FAIL"
        } else if self.unsupported > 0 {
            "UNSUPPORTED"
        } else {
            "PASS"
        }
    }
}

fn jesc(s: &str) -> String {
    let mut o = String::new();
    for c in s.chars() {
        match c {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            '\n' => o.push_str("\\n"),
            '\r' => o.push_str("\\r"),
            '\t' => o.push_str("\\t"),
            c if (c as u32) < 0x20 => o.push(' '),
            c => o.push(c),
        }
    }
    o
}

// ----------------------------------------------------------------------------- tests

fn test_env(rep: &mut Report, dir: &Path) {
    let mut u: libc::utsname = unsafe { std::mem::zeroed() };
    if unsafe { libc::uname(&mut u) } == 0 {
        let s = |a: &[libc::c_char]| unsafe { CStr::from_ptr(a.as_ptr()) }.to_string_lossy().into_owned();
        rep.info("uname", format!("{} {} {}", s(&u.sysname), s(&u.release), s(&u.machine)));
    }
    match statfs_of(dir) {
        Ok(fs) => rep.info(
            "filesystem",
            format!("{} (magic {:#x}) bsize {} frsize {} total {} avail {}", fs.name, fs.f_type, fs.bsize, fs.frsize, mb(fs.blocks * fs.frsize), mb(fs.bavail * fs.frsize)),
        ),
        Err(e) => rep.fail("filesystem", format!("statfs failed: {}", err_name(e))),
    }
    rep.info("page_size", format!("{}", unsafe { libc::sysconf(libc::_SC_PAGESIZE) }));
    rep.info("dir", format!("{}", dir.display()));
}

/// A. Main file: aligned punches, sizes, verification, SEEK_HOLE, reclaim accounting.
fn test_aligned(rep: &mut Report, dir: &Path, size_mb: u64) -> Option<PathBuf> {
    let path = dir.join("punchtest-main.bin");
    let blocks = size_mb * 256; // 256 blocks per MiB
    let mut f = match create_pattern_file(&path, blocks) {
        Ok(f) => f,
        Err(e) => {
            rep.fail("create", format!("{}: {e}", path.display()));
            return None;
        }
    };
    let s0 = sizes(&path).unwrap();
    if s0.logical != blocks * BLK as u64 {
        rep.fail("create", format!("logical size {} != {}", s0.logical, blocks * BLK as u64));
        return None;
    }
    rep.pass("create_pattern_file", format!("{} blocks = {}; logical {}; allocated {}", blocks, mb(blocks * BLK as u64), mb(s0.logical), mb(s0.alloc)));
    match verify_blocks(&mut f, blocks, &[]) {
        Ok(()) => rep.pass("readback_before_punch", format!("all {blocks} blocks match the pattern")),
        Err(e) => {
            rep.fail("readback_before_punch", e);
            return None;
        }
    }

    // Aligned hole: blocks [h0, h1).
    let h0 = 256u64;
    let h1 = (blocks / 2).max(h0 + 64);
    let off = h0 * BLK as u64;
    let len = (h1 - h0) * BLK as u64;
    let t = Instant::now();
    let r = punch(&f, off, len);
    let dt_ms = t.elapsed().as_secs_f64() * 1000.0;
    match r {
        Ok(()) => rep.pass("punch_aligned", format!("fallocate(PUNCH_HOLE|KEEP_SIZE, off={off}, len={len}) ok in {dt_ms:.3} ms")),
        Err(e) => {
            rep.unsupported("punch_aligned", format!("fallocate failed: {} ({dt_ms:.3} ms)", err_name(e)));
            return Some(path);
        }
    }
    let s1 = sizes(&path).unwrap();
    let freed = s0.alloc.saturating_sub(s1.alloc);
    if s1.logical == s0.logical {
        rep.pass("logical_size_kept", format!("st_size unchanged at {} (FALLOC_FL_KEEP_SIZE)", mb(s1.logical)));
    } else {
        rep.fail("logical_size_kept", format!("st_size changed {} -> {}", s0.logical, s1.logical));
    }
    if freed > 0 {
        rep.pass("physical_reclaimed", format!("st_blocks*512 {} -> {}: {freed} B freed of {} punched ({:.1}%)", mb(s0.alloc), mb(s1.alloc), mb(len), freed as f64 * 100.0 / len as f64));
    } else {
        rep.fail("physical_reclaimed", format!("allocated unchanged at {} after punching {}", mb(s1.alloc), mb(len)));
    }
    match verify_blocks(&mut f, blocks, &[(h0, h1)]) {
        Ok(()) => rep.pass("read_after_punch", format!("retained blocks intact; hole blocks {h0}..{h1} read as zeros")),
        Err(e) => rep.fail("read_after_punch", e),
    }
    // SEEK_HOLE / SEEK_DATA.
    let fd = f.as_raw_fd();
    let d0 = unsafe { libc::lseek(fd, 0, libc::SEEK_DATA) };
    let ho0 = unsafe { libc::lseek(fd, 0, libc::SEEK_HOLE) };
    let d1 = if ho0 >= 0 { unsafe { libc::lseek(fd, ho0, libc::SEEK_DATA) } } else { -1 };
    let exp_d = 0i64;
    let exp_h = off as i64;
    let exp_d2 = (h1 * BLK as u64) as i64;
    if d0 == exp_d && ho0 == exp_h && d1 == exp_d2 {
        rep.pass("seek_hole_data", format!("SEEK_DATA(0)={d0}, SEEK_HOLE(0)={ho0}, SEEK_DATA(hole)={d1} (expected {exp_d}/{exp_h}/{exp_d2})"));
    } else {
        rep.fail("seek_hole_data", format!("SEEK_DATA(0)={d0}, SEEK_HOLE(0)={ho0}, SEEK_DATA(hole)={d1} (expected {exp_d}/{exp_h}/{exp_d2})"));
    }
    // A second punch of the same range must be harmless (no error, no size change).
    match punch(&f, off, len) {
        Ok(()) => {
            let s2 = sizes(&path).unwrap();
            if s2.logical == s1.logical && s2.alloc <= s1.alloc {
                rep.pass("punch_twice", format!("second punch ok, logical {} alloc {}", mb(s2.logical), mb(s2.alloc)));
            } else {
                rep.fail("punch_twice", format!("logical {} alloc {} changed after re-punch", s2.logical, s2.alloc));
            }
        }
        Err(e) => rep.fail("punch_twice", format!("second punch failed: {}", err_name(e))),
    }
    let _ = f.sync_all();
    rep.info("reclaim_so_far", format!("allocated {} -> {} (freed {}; holes {} logical)", mb(s0.alloc), mb(sizes(&path).unwrap().alloc), mb(freed), mb(len)));
    Some(path)
}

/// B. Reopen persistence of the main file.
fn test_persist(rep: &mut Report, path: &Path, blocks: u64, holes: &[(u64, u64)]) {
    match OpenOptions::new().read(true).write(true).open(path) {
        Ok(mut f) => {
            let s = sizes(path).unwrap();
            let t = Instant::now();
            let r = verify_blocks(&mut f, blocks, holes);
            match r {
                Ok(()) => rep.pass("reopen_persistence", format!("reopened: logical {}, allocated {}; full re-read OK in {:.2} ms", mb(s.logical), mb(s.alloc), t.elapsed().as_secs_f64() * 1000.0)),
                Err(e) => rep.fail("reopen_persistence", e),
            }
        }
        Err(e) => rep.fail("reopen_persistence", format!("{e}")),
    }
}

/// C. Sub-block and unaligned punch semantics on fresh 1 MiB files.
fn test_alignment_cases(rep: &mut Report, dir: &Path) {
    let path = dir.join("punchtest-align.bin");
    let blocks = 256u64; // 1 MiB
    let size = blocks * BLK as u64;
    let cases: [(&str, i64, i64); 9] = [
        ("aligned 4096/65536", 4096, 65536),
        ("unaligned start (+123)", 4096 + 123, 65536),
        ("unaligned len (+456)", 4096, 65536 + 456),
        ("sub-block inside one block", 4096 + 1, 4096 - 1),
        ("single byte", 4096, 1),
        ("spanning block edges", 4096 - 1, 4096 + 2),
        ("last block", (size - 4096) as i64, 4096),
        ("past EOF (KEEP_SIZE)", (size - 4096) as i64, 8192),
        ("zero length", 4096, 0),
    ];
    for (name, off, len) in cases {
        let mut f = match create_pattern_file(&path, blocks) {
            Ok(f) => f,
            Err(e) => {
                rep.fail(name, format!("create: {e}"));
                continue;
            }
        };
        let s0 = sizes(&path).unwrap();
        let t = Instant::now();
        let r = punch(&f, off as u64, len as u64);
        let ms = t.elapsed().as_secs_f64() * 1000.0;
        match r {
            Ok(()) => {
                let s1 = sizes(&path).unwrap();
                let freed = s0.alloc.saturating_sub(s1.alloc);
                // classify each byte: inside [off, off+len) should be zero; outside must be pattern.
                let mut buf = [0u8; BLK];
                let (mut in_nz, mut out_bad) = (0u64, 0u64);
                let a = off.max(0) as u64;
                let b = (off + len).max(0) as u64;
                let mut read_ok = true;
                for i in 0..blocks {
                    if f.seek(SeekFrom::Start(i * BLK as u64)).is_err() || f.read_exact(&mut buf).is_err() {
                        read_ok = false;
                        break;
                    }
                    for j in 0..BLK {
                        let pos = i * BLK as u64 + j as u64;
                        if pos >= a && pos < b {
                            if buf[j] != 0 {
                                in_nz += 1;
                            }
                        } else if buf[j] != pat(i, j) {
                            out_bad += 1;
                        }
                    }
                }
                let size_kept = s1.logical == s0.logical;
                let ok = read_ok && size_kept && in_nz == 0 && out_bad == 0;
                let detail = format!(
                    "ok in {ms:.3} ms; freed {freed} B ({}); logical {}; hole region nonzero bytes {in_nz}; bytes changed outside the range {out_bad}; zero-length-noop {}",
                    mb(freed),
                    if size_kept { "size kept" } else { "SIZE CHANGED" },
                    len == 0 && freed == 0
                );
                if ok {
                    rep.pass(name, detail);
                } else {
                    rep.fail(name, detail);
                }
            }
            Err(e) => {
                // EINVAL for unaligned/sub-block is an acceptable kernel behaviour; report it.
                let s1 = sizes(&path).unwrap();
                let untouched = s1.logical == s0.logical && s1.alloc == s0.alloc;
                rep.info(name, format!("refused: {} in {ms:.3} ms; file untouched: {untouched}", err_name(e)));
            }
        }
    }
    let _ = fs::remove_file(&path);
}

/// D. Punch the whole file (KEEP_SIZE): allocated should drop to ~0, logical size stays.
fn test_whole_file(rep: &mut Report, dir: &Path) {
    let path = dir.join("punchtest-whole.bin");
    let blocks = 512u64; // 2 MiB
    let mut f = match create_pattern_file(&path, blocks) {
        Ok(f) => f,
        Err(e) => {
            rep.fail("punch_whole_file", format!("create: {e}"));
            return;
        }
    };
    let s0 = sizes(&path).unwrap();
    match punch(&f, 0, blocks * BLK as u64) {
        Ok(()) => {
            let s1 = sizes(&path).unwrap();
            let freed = s0.alloc.saturating_sub(s1.alloc);
            let v = verify_blocks(&mut f, blocks, &[(0, blocks)]);
            let k = s1.logical == s0.logical;
            let good = v.is_ok() && k && s1.alloc * 100 < s0.alloc;
            let detail = format!(
                "allocated {} -> {} (freed {}); logical {}; all-zero read {}",
                mb(s0.alloc), mb(s1.alloc), mb(freed),
                if k { "kept" } else { "CHANGED" },
                match &v { Ok(()) => "ok".to_string(), Err(e) => format!("FAILED: {e}") }
            );
            if good { rep.pass("punch_whole_file", detail) } else { rep.fail("punch_whole_file", detail) }
        }
        Err(e) => rep.unsupported("punch_whole_file", format!("fallocate: {}", err_name(e))),
    }
    drop(f);
    let _ = fs::remove_file(&path);
}

/// E. mmap compatibility: read holes/retained data through a mapping, write through it, re-punch.
fn test_mmap(rep: &mut Report, dir: &Path) {
    let path = dir.join("punchtest-mmap.bin");
    let blocks = 512u64; // 2 MiB
    let len = (blocks * BLK as u64) as usize;
    let f = match create_pattern_file(&path, blocks) {
        Ok(f) => f,
        Err(e) => {
            rep.fail("mmap", format!("create: {e}"));
            return;
        }
    };
    if let Err(e) = punch(&f, 256 * BLK as u64, 128 * BLK as u64) {
        rep.unsupported("mmap", format!("punch failed: {}", err_name(e)));
        return;
    }
    let ptr = unsafe { libc::mmap(std::ptr::null_mut(), len, libc::PROT_READ | libc::PROT_WRITE, libc::MAP_SHARED, f.as_raw_fd(), 0) };
    if ptr == libc::MAP_FAILED {
        rep.fail("mmap", format!("mmap failed: {}", err_name(last_err())));
        return;
    }
    let mut bad = 0u64;
    unsafe {
        let s = std::slice::from_raw_parts(ptr as *const u8, len);
        for blk in 0..blocks as usize {
            let hole = blk >= 256 && blk < 384;
            for j in 0..BLK {
                let got = s[blk * BLK + j];
                let exp = if hole { 0 } else { pat(blk as u64, j) };
                if got != exp {
                    bad += 1;
                }
            }
        }
    }
    if bad == 0 {
        rep.pass("mmap_read", format!("mapped {len} B: retained blocks match the pattern, hole blocks read zeros"));
    } else {
        rep.fail("mmap_read", format!("{bad} bytes differ from expectation through the mapping"));
    }
    // Write 0xEE over the hole through the mapping, msync, read through read(2).
    unsafe {
        let s = std::slice::from_raw_parts_mut(ptr as *mut u8, len);
        for b in &mut s[256 * BLK..384 * BLK] {
            *b = 0xEE;
        }
        let r = libc::msync(ptr, len, libc::MS_SYNC);
        if r != 0 {
            rep.fail("mmap_write", format!("msync failed: {}", err_name(last_err())));
        }
    }
    let mut ok_read = true;
    {
        let mut f2 = File::open(&path).unwrap();
        let mut buf = [0u8; BLK];
        'outer: for blk in 256..384u64 {
            f2.seek(SeekFrom::Start(blk * BLK as u64)).unwrap();
            f2.read_exact(&mut buf).unwrap();
            if buf.iter().any(|&x| x != 0xEE) {
                ok_read = false;
                break 'outer;
            }
        }
    }
    if ok_read {
        rep.pass("mmap_write", "bytes written through the mapping are visible to read(2) after msync");
    } else {
        rep.fail("mmap_write", "mapping write not visible after msync");
    }
    // Punch again over the mapped-written range: must read zeros again.
    match punch(&f, 256 * BLK as u64, 128 * BLK as u64) {
        Ok(()) => {
            let mut v = File::open(&path).unwrap();
            match verify_blocks(&mut v, blocks, &[(256, 384)]) {
                Ok(()) => rep.pass("mmap_then_punch", "re-punch of the mapped-written blocks reads zeros; other blocks intact"),
                Err(e) => rep.fail("mmap_then_punch", e),
            }
        }
        Err(e) => rep.fail("mmap_then_punch", format!("punch: {}", err_name(e))),
    }
    unsafe {
        libc::munmap(ptr, len);
    }
    drop(f);
    let _ = fs::remove_file(&path);
}

/// F. Concurrent reads while punching another region.
fn test_concurrent(rep: &mut Report, dir: &Path) {
    let path = dir.join("punchtest-conc.bin");
    let blocks = 1024u64; // 4 MiB
    let f = match create_pattern_file(&path, blocks) {
        Ok(f) => f,
        Err(e) => {
            rep.fail("concurrent", format!("create: {e}"));
            return;
        }
    };
    let punched = Arc::new(AtomicBool::new(false));
    let stop = Arc::new(AtomicBool::new(false));
    let bad = Arc::new(AtomicBool::new(false));
    let iters = Arc::new(AtomicBool::new(false)); // unused placeholder to keep types simple
    let _ = &iters;
    let p2 = path.clone();
    let punched_c = punched.clone();
    let stop_c = stop.clone();
    let bad_c = bad.clone();
    let reader = std::thread::spawn(move || -> u64 {
        let mut rf = match File::open(&p2) {
            Ok(f) => f,
            Err(_) => {
                bad_c.store(true, Ordering::Relaxed);
                return 0;
            }
        };
        let mut buf = [0u8; BLK];
        let mut exp = [0u8; BLK];
        let mut n = 0u64;
        while !stop_c.load(Ordering::Relaxed) {
            // retained half: must always be the pattern
            for blk in 0..512u64 {
                if rf.seek(SeekFrom::Start(blk * BLK as u64)).is_err() || rf.read_exact(&mut buf).is_err() {
                    bad_c.store(true, Ordering::Relaxed);
                    return n;
                }
                fill_block(blk, &mut exp);
                if buf != exp {
                    bad_c.store(true, Ordering::Relaxed);
                    return n;
                }
            }
            // punched half: old pattern before the punch is flagged, zeros after it
            let is_punched = punched_c.load(Ordering::Relaxed);
            for blk in 512..768u64 {
                if rf.seek(SeekFrom::Start(blk * BLK as u64)).is_err() || rf.read_exact(&mut buf).is_err() {
                    bad_c.store(true, Ordering::Relaxed);
                    return n;
                }
                fill_block(blk, &mut exp);
                let zero = buf.iter().all(|&x| x == 0);
                let ok = if is_punched { zero } else { zero || buf == exp };
                if !ok {
                    bad_c.store(true, Ordering::Relaxed);
                    return n;
                }
            }
            n += 1;
        }
        n
    });
    std::thread::sleep(Duration::from_millis(20));
    let t = Instant::now();
    let r = punch(&f, 512 * BLK as u64, 256 * BLK as u64);
    let ms = t.elapsed().as_secs_f64() * 1000.0;
    punched.store(true, Ordering::Relaxed);
    std::thread::sleep(Duration::from_millis(20));
    stop.store(true, Ordering::Relaxed);
    let reads = reader.join().unwrap_or(0);
    match r {
        Ok(()) => {
            if bad.load(Ordering::Relaxed) {
                rep.fail("concurrent_read_write", format!("reader saw inconsistent bytes ({reads} passes)"));
            } else {
                rep.pass("concurrent_read_write", format!("reader made {reads} verification passes while 1 MiB was punched in {ms:.3} ms; no torn reads"));
            }
        }
        Err(e) => rep.unsupported("concurrent_read_write", format!("punch failed: {}", err_name(e))),
    }
    drop(f);
    let _ = fs::remove_file(&path);
}

/// G. File locking: flock(LOCK_EX|LOCK_NB) exclusion between two descriptors, fcntl F_SETLK, unlock.
fn test_locking(rep: &mut Report, dir: &Path) {
    let path = dir.join("punchtest-lock.bin");
    let f = match create_pattern_file(&path, 16) {
        Ok(f) => f,
        Err(e) => {
            rep.fail("locking", format!("create: {e}"));
            return;
        }
    };
    let f2 = OpenOptions::new().read(true).write(true).open(&path).unwrap();
    // BSD locks (flock). NOTE: flock and fcntl record locks are independent on Linux; each is
    // tested against a second descriptor of its own kind.
    let r1 = unsafe { libc::flock(f.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) };
    let r2 = unsafe { libc::flock(f2.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) };
    let e2 = if r2 != 0 { last_err() } else { 0 };
    let r3 = unsafe { libc::flock(f.as_raw_fd(), libc::LOCK_UN) };
    let r4 = unsafe { libc::flock(f2.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) };
    let _ = unsafe { libc::flock(f2.as_raw_fd(), libc::LOCK_UN) };
    let flock_ok = r1 == 0 && r2 != 0 && e2 == libc::EWOULDBLOCK && r3 == 0 && r4 == 0;
    // POSIX record locks (fcntl F_SETLK) are per-process on Linux: two descriptors of one
    // process never conflict (the second call just replaces the first). Open file description
    // locks (F_OFD_SETLK = 37) do conflict between descriptors and are what is tested here.
    const F_OFD_SETLK: libc::c_int = 37;
    let mut fl: libc::flock = unsafe { std::mem::zeroed() };
    fl.l_type = libc::F_WRLCK as _;
    fl.l_whence = libc::SEEK_SET as _;
    let c1 = unsafe { libc::fcntl(f.as_raw_fd(), F_OFD_SETLK, &fl) };
    let e1 = if c1 != 0 { last_err() } else { 0 };
    let c2 = unsafe { libc::fcntl(f2.as_raw_fd(), F_OFD_SETLK, &fl) };
    let ec2 = if c2 != 0 { last_err() } else { 0 };
    let mut ul: libc::flock = unsafe { std::mem::zeroed() };
    ul.l_type = libc::F_UNLCK as _;
    ul.l_whence = libc::SEEK_SET as _;
    let c3 = unsafe { libc::fcntl(f.as_raw_fd(), F_OFD_SETLK, &ul) };
    let c4 = unsafe { libc::fcntl(f2.as_raw_fd(), F_OFD_SETLK, &fl) };
    let _ = unsafe { libc::fcntl(f2.as_raw_fd(), F_OFD_SETLK, &ul) };
    let ofd_ok = c1 == 0 && c2 != 0 && (ec2 == libc::EAGAIN || ec2 == libc::EACCES) && c3 == 0 && c4 == 0;
    let detail = format!(
        "flock: lock={r1}; second flock={r2} ({}); unlock={r3}; relock={r4} | OFD fcntl(F_OFD_SETLK): lock={c1} ({}); second={c2} ({}); unlock={c3}; relock={c4}",
        err_name(e2), err_name(e1), err_name(ec2)
    );
    if flock_ok && ofd_ok {
        rep.pass("file_locking", detail)
    } else {
        rep.fail("file_locking", detail)
    }
    drop(f);
    drop(f2);
    let _ = fs::remove_file(&path);
}

// ---- fork tests: children use only raw libc calls (no allocation, no Rust runtime) ----

unsafe fn child_write_blocks(fd: libc::c_int, from: u64, to: u64) -> bool {
    let mut buf = [0u8; BLK];
    for i in from..to {
        for (j, b) in buf.iter_mut().enumerate() {
            *b = ((i as u8).wrapping_mul(37)).wrapping_add((j as u8).wrapping_mul(13)) ^ 0x5A;
        }
        let mut off = 0usize;
        while off < BLK {
            let n = libc::write(fd, buf[off..].as_ptr() as *const libc::c_void, BLK - off);
            if n <= 0 {
                return false;
            }
            off += n as usize;
        }
    }
    true
}

fn spawn_child_a(path_c: CString) -> libc::pid_t {
    unsafe {
        let pid = libc::fork();
        if pid == 0 {
            let fd = libc::open(path_c.as_ptr(), libc::O_WRONLY | libc::O_CREAT | libc::O_TRUNC, 0o600);
            if fd < 0 {
                libc::_exit(11);
            }
            if !child_write_blocks(fd, 0, 1024) {
                libc::_exit(12);
            }
            libc::fsync(fd);
            let r = libc::fallocate(fd, libc::FALLOC_FL_PUNCH_HOLE | libc::FALLOC_FL_KEEP_SIZE, (256 * BLK) as libc::off_t, (256 * BLK) as libc::off_t);
            libc::fsync(fd);
            libc::close(fd);
            // exit code 0: punched; 13: punch refused; 14: punch ok but not reclaimed (checked below)
            libc::_exit(if r == 0 { 0 } else { 13 });
        }
        pid
    }
}

fn spawn_child_b(path_c: CString) -> libc::pid_t {
    unsafe {
        let pid = libc::fork();
        if pid == 0 {
            let fd = libc::open(path_c.as_ptr(), libc::O_WRONLY | libc::O_CREAT | libc::O_TRUNC, 0o600);
            if fd < 0 {
                libc::_exit(21);
            }
            // write blocks round and round (4096 blocks = 16 MiB ring) until SIGKILL
            let mut round = 0u64;
            loop {
                if !child_write_blocks(fd, 0, 4096) {
                    libc::_exit(22);
                }
                round += 1;
                libc::fsync(fd);
                if round > 1_000_000 {
                    libc::_exit(23);
                }
            }
        }
        pid
    }
}

/// H. Process termination: (a) child fsyncs a punched file then _exit(0); (b) child SIGKILLed mid-write.
fn test_fork(rep: &mut Report, dir: &Path) {
    // -- child A
    let pa = dir.join("punchtest-crash-a.bin");
    let ca = CString::new(pa.to_str().unwrap()).unwrap();
    let pid = spawn_child_a(ca);
    if pid < 0 {
        rep.fail("fork_child_a", format!("fork failed: {}", err_name(last_err())));
    } else {
        let mut status: libc::c_int = 0;
        unsafe { libc::waitpid(pid, &mut status, 0) };
        let code = if libc::WIFEXITED(status) { libc::WEXITSTATUS(status) } else { -1 };
        // child exit 0 = its fallocate punch returned 0 (the child's own memory is not visible here)
        let punched = code == 0;
        match OpenOptions::new().read(true).write(true).open(&pa) {
            Ok(mut f) => {
                let s = sizes(&pa).unwrap();
                let holes: &[(u64, u64)] = if punched { &[(256, 512)] } else { &[] };
                let v = verify_blocks(&mut f, 1024, holes);
                let expect_alloc = 1024 * BLK as u64;
                let good = code == 0 && s.logical == expect_alloc && v.is_ok() && s.alloc < expect_alloc - 512 * 1024;
                let detail = format!(
                    "child exit {code} (0 = punch ok); logical {}; allocated {}; verify {}",
                    mb(s.logical), mb(s.alloc),
                    match &v { Ok(()) => "ok".to_string(), Err(e) => format!("FAILED: {e}") }
                );
                if code == 13 {
                    rep.unsupported("fork_clean_exit_recovery", format!("child: fallocate punch refused; file system cannot punch holes ({detail})"));
                } else if good {
                    rep.pass("fork_clean_exit_recovery", detail)
                } else {
                    rep.fail("fork_clean_exit_recovery", detail)
                }
            }
            Err(e) => rep.fail("fork_clean_exit_recovery", format!("reopen: {e}")),
        }
        let _ = fs::remove_file(&pa);
    }

    // -- child B
    let pb = dir.join("punchtest-crash-b.bin");
    let cb = CString::new(pb.to_str().unwrap()).unwrap();
    let pid = spawn_child_b(cb);
    if pid < 0 {
        rep.fail("fork_kill_mid_write", format!("fork failed: {}", err_name(last_err())));
        return;
    }
    std::thread::sleep(Duration::from_millis(120));
    unsafe { libc::kill(pid, libc::SIGKILL) };
    let mut status: libc::c_int = 0;
    unsafe { libc::waitpid(pid, &mut status, 0) };
    let signaled = libc::WIFSIGNALED(status) && libc::WTERMSIG(status) == libc::SIGKILL;
    match OpenOptions::new().read(true).write(true).open(&pb) {
        Ok(mut f) => {
            let s = sizes(&pb).unwrap();
            // Every complete block in the file must match the ring pattern; the tail may be torn.
            let full = s.logical / BLK as u64;
            let mut bad = 0u64;
            let mut buf = [0u8; BLK];
            let mut exp = [0u8; BLK];
            for i in 0..full.min(8192) {
                let blk = i % 4096;
                if f.seek(SeekFrom::Start(i * BLK as u64)).is_err() || f.read_exact(&mut buf).is_err() {
                    bad += 1;
                    break;
                }
                fill_block(blk, &mut exp);
                if buf != exp {
                    bad += 1;
                }
            }
            let detail = format!("child killed by SIGKILL: {signaled}; file logical {} ({} full blocks + {} tail bytes); allocated {}; block pattern mismatches {bad}", mb(s.logical), full, s.logical % BLK as u64, mb(s.alloc));
            if signaled && bad == 0 && s.logical > 0 {
                rep.pass("fork_kill_mid_write", detail);
            } else {
                rep.fail("fork_kill_mid_write", detail);
            }
            // The file can still be written and punched after recovery.
            match punch(&f, 0, full.min(256) * BLK as u64) {
                Ok(()) => rep.pass("recover_after_kill", format!("file writable/punchable after the killed writer (punched {} blocks)", full.min(256))),
                Err(e) if e == libc::EOPNOTSUPP || e == libc::EINVAL => rep.unsupported("recover_after_kill", format!("reopen after kill OK; punch refused: {}", err_name(e))),
                Err(e) => rep.fail("recover_after_kill", format!("punch after kill: {}", err_name(e))),
            }
        }
        Err(e) => rep.fail("fork_kill_mid_write", format!("reopen: {e}")),
    }
    let _ = fs::remove_file(&pb);
}

// ----------------------------------------------------------------------------- main

fn run(dir: &Path, size_mb: u64) -> Report {
    let mut rep = Report::new();
    if let Err(e) = fs::create_dir_all(dir) {
        rep.fail("dir", format!("create_dir_all {}: {e}", dir.display()));
        return rep;
    }
    test_env(&mut rep, dir);

    let main_path = match test_aligned(&mut rep, dir, size_mb) {
        Some(p) => p,
        None => return rep,
    };
    let blocks = size_mb * 256;
    let h0 = 256u64;
    let h1 = (blocks / 2).max(h0 + 64);
    let punched_ok = rep.items.iter().any(|(n, s, _)| n == "punch_aligned" && s == "PASS");
    if punched_ok {
        test_persist(&mut rep, &main_path, blocks, &[(h0, h1)]);
    }
    test_alignment_cases(&mut rep, dir);
    if punched_ok {
        test_whole_file(&mut rep, dir);
        test_mmap(&mut rep, dir);
        test_concurrent(&mut rep, dir);
    }
    test_locking(&mut rep, dir);
    test_fork(&mut rep, dir);

    // final accounting on the main file
    match sizes(&main_path) {
        Ok(s) => rep.info("final_main_file", format!("logical {} allocated {} (holes {} logical)", mb(s.logical), mb(s.alloc), mb((h1 - h0) * BLK as u64))),
        Err(e) => rep.fail("final_main_file", e),
    }
    let _ = fs::remove_file(&main_path);
    let _ = fs::remove_dir(dir.join("punchtest-empty")); // nothing created; harmless
    rep
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let mut dir = PathBuf::from(".");
    let mut size_mb = 8u64;
    let mut json_out: Option<PathBuf> = None;
    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--dir" => {
                i += 1;
                if i < args.len() {
                    dir = PathBuf::from(&args[i]);
                }
            }
            "--size-mb" => {
                i += 1;
                if i < args.len() {
                    size_mb = args[i].parse().unwrap_or(8);
                }
            }
            "--json" => {
                i += 1;
                if i < args.len() {
                    json_out = Some(PathBuf::from(&args[i]));
                }
            }
            "--help" | "-h" => {
                println!("usage: punchtest [--dir DIR] [--size-mb N] [--json FILE]");
                return;
            }
            other => {
                eprintln!("unknown argument: {other}");
                std::process::exit(2);
            }
        }
        i += 1;
    }
    if size_mb < 2 {
        size_mb = 2;
    }
    println!("punchtest — filesystem hole punching test (dir {}, main file {} MiB)", dir.display(), size_mb);
    let t0 = Instant::now();
    let rep = run(&dir, size_mb);
    let verdict = rep.verdict();
    let secs = t0.elapsed().as_secs_f64();
    println!("==== RESULT: {verdict} (pass {}, fail {}, unsupported {}, {:.2} s) ====", rep.pass, rep.fail, rep.unsupported, secs);
    if let Some(out) = json_out {
        let fs = statfs_of(&dir).ok();
        let mut s = String::new();
        s.push_str("{\n");
        s.push_str(&format!("  \"tool\": \"punchtest\", \"verdict\": \"{verdict}\", \"pass\": {}, \"fail\": {}, \"unsupported\": {},\n", rep.pass, rep.fail, rep.unsupported));
        s.push_str(&format!("  \"epoch\": {}, \"seconds\": {:.3}, \"dir\": \"{}\",\n", SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0), secs, jesc(&dir.display().to_string())));
        match fs {
            Some(f) => s.push_str(&format!("  \"fs\": \"{}\", \"fs_magic\": \"{:#x}\", \"bsize\": {}, \"frsize\": {},\n", f.name, f.f_type, f.bsize, f.frsize)),
            None => s.push_str("  \"fs\": null,\n"),
        }
        s.push_str("  \"items\": [\n");
        for (k, (n, st, d)) in rep.items.iter().enumerate() {
            s.push_str(&format!("    {{\"name\": \"{}\", \"status\": \"{}\", \"detail\": \"{}\"}}{}\n", jesc(n), jesc(st), jesc(d), if k + 1 < rep.items.len() { "," } else { "" }));
        }
        s.push_str("  ]\n}\n");
        if let Err(e) = fs::write(&out, s) {
            eprintln!("json write failed: {e}");
        }
    }
    std::process::exit(match verdict {
        "PASS" => 0,
        "UNSUPPORTED" => 3,
        _ => 1,
    });
}
