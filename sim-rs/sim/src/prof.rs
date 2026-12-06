//! A tiny sampling profiler (no tools are installed here): MCSIM_PROF=<file> samples the program counter on a CPU
//! timer and writes the offsets into the executable; `tools/prof.py` turns them into a per-function table.
use std::sync::atomic::{AtomicUsize, Ordering};

const MAX: usize = 1 << 20;
static mut SAMPLES: [usize; MAX] = [0; MAX];
static N: AtomicUsize = AtomicUsize::new(0);

#[repr(C)]
struct Timeval { sec: i64, usec: i64 }
#[repr(C)]
struct Itimerval { interval: Timeval, value: Timeval }
#[repr(C)]
struct Sigaction { handler: usize, flags: u64, restorer: usize, mask: [u64; 16] }

extern "C" {
    fn setitimer(which: i32, new: *const Itimerval, old: *mut Itimerval) -> i32;
    fn sigaction(sig: i32, act: *const Sigaction, old: *mut Sigaction) -> i32;
}

extern "C" fn on_prof(_sig: i32, _info: *const u8, ctx: *const u8) {
    // x86-64 Linux: ucontext_t.uc_mcontext.gregs[REG_RIP] is at byte offset 168
    let rip = unsafe { *(ctx.add(168) as *const usize) };
    let k = N.fetch_add(1, Ordering::Relaxed);
    if k < MAX { unsafe { SAMPLES[k] = rip; } }
}

pub fn start() {
    let act = Sigaction { handler: on_prof as *const () as usize, flags: 4 | 0x10000000, restorer: 0, mask: [0; 16] }; // SA_SIGINFO | SA_RESTART
    let tv = Itimerval { interval: Timeval { sec: 0, usec: 500 }, value: Timeval { sec: 0, usec: 500 } };
    unsafe {
        sigaction(27, &act, std::ptr::null_mut()); // SIGPROF
        setitimer(2, &tv, std::ptr::null_mut()); // ITIMER_PROF
    }
}

pub fn finish(path: &str) {
    let zero = Itimerval { interval: Timeval { sec: 0, usec: 0 }, value: Timeval { sec: 0, usec: 0 } };
    unsafe { setitimer(2, &zero, std::ptr::null_mut()); }
    // load address of the executable: first mapping in /proc/self/maps
    let maps = std::fs::read_to_string("/proc/self/maps").unwrap_or_default();
    let base = maps.lines().next().and_then(|l| l.split('-').next()).and_then(|a| usize::from_str_radix(a, 16).ok()).unwrap_or(0);
    let n = N.load(Ordering::Relaxed).min(MAX);
    let mut out = String::with_capacity(n * 10);
    for k in 0..n { let a = unsafe { SAMPLES[k] }; out.push_str(&format!("{:x}\n", a.wrapping_sub(base))); }
    let _ = std::fs::write(path, out);
}

// MCSIM_SEGVTRACE=1: on SIGSEGV (a stack overflow), scan the stack above the faulting stack pointer for words that
// point into the executable and write their offsets to stderr (one per line, "segv <hex>"): `tools/prof.py`'s
// symbol table names them. Replaces the runtime's overflow message; for debugging only.
static mut EXE: (usize, usize) = (0, 0);
extern "C" { fn write(fd: i32, buf: *const std::ffi::c_void, n: usize) -> isize; fn _exit(code: i32) -> !; fn sigaltstack(ss: *const StackT, old: *mut StackT) -> i32; }
#[repr(C)]
struct StackT { sp: usize, flags: i32, size: usize }
extern "C" fn on_segv(_sig: i32, _info: *const u8, ctx: *const u8) {
    unsafe {
        let rip = *(ctx.add(168) as *const usize);
        let rsp = *(ctx.add(160) as *const usize);
        let (lo, hi) = EXE;
        let mut buf = [0u8; 32];
        let mut put = |a: usize| {
            let mut n = 0; buf[n..n + 5].copy_from_slice(b"segv "); n += 5;
            let v = a - lo; let mut d = [0u8; 16]; let mut k = 0; let mut x = v;
            loop { d[k] = b"0123456789abcdef"[x & 15]; k += 1; x >>= 4; if x == 0 { break; } }
            while k > 0 { k -= 1; buf[n] = d[k]; n += 1; } buf[n] = b'\n'; n += 1;
            write(2, buf.as_ptr() as *const std::ffi::c_void, n);
        };
        if rip >= lo && rip < hi { put(rip); }
        // the stack grows down: frames of the recursion are above rsp (the guard page is below)
        let mut p = rsp + 4096;
        for _ in 0..(256 << 10) / 8 { let w = *(p as *const usize); if w >= lo && w < hi { put(w); } p += 8; }
        _exit(134);
    }
}
pub fn segv_trace() {
    let maps = std::fs::read_to_string("/proc/self/maps").unwrap_or_default();
    let exe = std::fs::read_link("/proc/self/exe").map(|p| p.display().to_string()).unwrap_or_default();
    let mut lo = usize::MAX; let mut hi = 0;
    for l in maps.lines().filter(|l| l.ends_with(&exe)) {
        let r = l.split_whitespace().next().unwrap_or("");
        if let Some((a, b)) = r.split_once('-') { lo = lo.min(usize::from_str_radix(a, 16).unwrap_or(lo)); hi = hi.max(usize::from_str_radix(b, 16).unwrap_or(hi)); }
    }
    unsafe { EXE = (lo, hi); }
    let alt: &'static mut [u8] = Box::leak(vec![0u8; 1 << 20].into_boxed_slice());
    let ss = StackT { sp: alt.as_mut_ptr() as usize, flags: 0, size: alt.len() };
    unsafe { sigaltstack(&ss, std::ptr::null_mut()); }
    // (glibc's struct sigaction: handler, mask, flags, restorer)
    #[repr(C)]
    struct GlibcSigaction { handler: usize, mask: [u64; 16], flags: i32, restorer: usize }
    let act = GlibcSigaction { handler: on_segv as *const () as usize, mask: [0; 16], flags: 4 | 0x08000000, restorer: 0 }; // SA_SIGINFO | SA_ONSTACK
    unsafe { let f = sigaction as unsafe extern "C" fn(i32, *const Sigaction, *mut Sigaction) -> i32; let f: unsafe extern "C" fn(i32, *const GlibcSigaction, *mut u8) -> i32 = std::mem::transmute(f); f(11, &act, std::ptr::null_mut()); f(7, &act, std::ptr::null_mut()); }
}
