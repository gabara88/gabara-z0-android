use std::fs::OpenOptions;
use std::os::unix::io::AsRawFd;
extern "C" { fn flock(fd: i32, operation: i32) -> i32; }
const LOCK_EX: i32 = 2; const LOCK_NB: i32 = 4; const LOCK_UN: i32 = 8;
fn main() {
    if std::env::args().nth(1).as_deref() == Some("child") {
        let p = std::env::args().nth(2).unwrap();
        let g = OpenOptions::new().read(true).write(true).open(&p).unwrap();
        let r = unsafe { flock(g.as_raw_fd(), LOCK_EX | LOCK_NB) };
        println!("child flock -> {r} errno={:?}", std::io::Error::last_os_error());
        return;
    }
    let path = std::env::args().nth(1).unwrap_or("/data/local/tmp/z0/scratch/locktest.lock".to_string());
    let f = OpenOptions::new().read(true).write(true).create(true).truncate(false).open(&path).unwrap();
    let r1 = unsafe { flock(f.as_raw_fd(), LOCK_EX | LOCK_NB) };
    println!("libc flock fd1 LOCK_EX|LOCK_NB -> {r1} errno={:?}", std::io::Error::last_os_error());
    let f2 = OpenOptions::new().read(true).write(true).create(true).truncate(false).open(&path).unwrap();
    let r2 = unsafe { flock(f2.as_raw_fd(), LOCK_EX | LOCK_NB) };
    println!("libc flock fd2 (same proc) -> {r2} errno={:?}", std::io::Error::last_os_error());
    let r3 = unsafe { flock(f.as_raw_fd(), LOCK_UN) };
    println!("libc flock fd1 LOCK_UN -> {r3}");
    let r4 = unsafe { flock(f2.as_raw_fd(), LOCK_EX | LOCK_NB) };
    println!("libc flock fd2 after unlock -> {r4} errno={:?}", std::io::Error::last_os_error());
    // cross-process check: hold f2 lock, spawn child that tries
    let exe = std::env::current_exe().unwrap();
    let out = std::process::Command::new(exe).arg("child").arg(&path).output().unwrap();
    println!("child (should fail to lock) says: {}", String::from_utf8_lossy(&out.stdout).trim());
    
}
