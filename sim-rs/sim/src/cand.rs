//! Candidates: changes to the bot that are being screened. Each sits behind a switch that is OFF by default, so one
//! binary holds many and one batch runs them against the same base rows (the development repository's candidates queue).
//!
//!   if crate::cand::on("NAME") && crate::ckpt::armed(self.ticks) { ... }
//!
//! On when the name is in MCSIM_CAND (comma-separated: `MCSIM_CAND=a,b`), or in `FORCED` below - which
//! a remote runner's script set in a copy of the tree, since that runner passed no environment. A candidate that is taken becomes
//! a revision in rev.rs (on by default, MCB_NO_<NAME>) with its Java hunk; one that is not is deleted.
use std::sync::OnceLock;

/// (set in a tree copy for a runner that passes no environment; empty in the repository)
pub const FORCED: &str = "";

fn list() -> &'static Vec<String> {
    static V: OnceLock<Vec<String>> = OnceLock::new();
    V.get_or_init(|| {
        let env = std::env::var("MCSIM_CAND").unwrap_or_default();
        FORCED.split(',').chain(env.split(',')).map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect()
    })
}

/// Is candidate `name` switched on in this run?
pub fn on(name: &str) -> bool { list().iter().any(|n| n == name) }

/// A numeric setting of a candidate: MCSIM_<NAME> if set and a number, else the default.
pub fn num(var: &str, default: i64) -> i64 { std::env::var(var).ok().and_then(|v| v.parse().ok()).unwrap_or(default) }

/// (reach experiment, MCB Builder 127c323d) The Java switches MCB_SWEEPBACK / MCB_LOWCOL / MCB_AIMX / MCB_FREELOOK /
/// MCB_SEALGROUND: Sw.env at the chosen revision (127c323d bakes in SWEEPBACK=1, SEALGROUND, FREELOOK=5). They exist
/// from stage 9 on; before it they are off whatever is set.
fn env_val(var: &str) -> Option<String> { let st = crate::rev::rev().stage; if st >= 9 { crate::sw::env_at(var, st) } else { None } }
pub fn sweep_back() -> u8 {
    static V: OnceLock<u8> = OnceLock::new();
    *V.get_or_init(|| match env_val("MCB_SWEEPBACK") { None => 0, Some(v) if v == "2" => 2, Some(v) if v == "3" => 3, Some(v) if v == "4" => 4, Some(_) => 1 })
}
pub fn low_col() -> bool { static V: OnceLock<bool> = OnceLock::new(); *V.get_or_init(|| env_val("MCB_LOWCOL").is_some()) }
pub fn aim_x() -> bool { static V: OnceLock<bool> = OnceLock::new(); *V.get_or_init(|| env_val("MCB_AIMX").is_some()) }

/// (reach experiment) MCB_FREELOOK (Placing.FREE_LOOK): 0 off, 1 parts whose state the look's pitch decides, 2 any look-decided state,
/// 3 = 1 but only as a last resort: after the main pass (real looks first); 4 = 1 but pistons only after the main pass; 5 = 1 but pistons only after the end game (one more put-off pass then).
pub fn free_look() -> u8 {
    static V: OnceLock<u8> = OnceLock::new();
    *V.get_or_init(|| match env_val("MCB_FREELOOK") { None => 0, Some(v) if v == "2" => 2, Some(v) if v == "3" => 3, Some(v) if v == "4" => 4, Some(v) if v == "5" => 5, Some(_) => 1 })
}
/// Body.freeLook: set by Builder.attempt while a click may be paired with any look (one bot per process).
pub static FREE_NOW: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
pub fn free_now() -> bool { FREE_NOW.load(std::sync::atomic::Ordering::Relaxed) }
/// Placing.lookDecides: 0 the face alone decides the state, 1 the look does, 2 its pitch does.
pub fn look_decides(first: u16, want_canon: u16, loose: &[u16], table: &[u16]) -> u8 {
    thread_local! { static M: std::cell::RefCell<std::collections::HashMap<u16, u8>> = std::cell::RefCell::new(std::collections::HashMap::new()); }
    if let Some(v) = M.with(|m| m.borrow().get(&first).copied()) { return v; }
    let mut dec = 0u8;
    'o: for f in 0..6 { for q in 0..4 { for sn in 0..2 {
        let (mut yes, mut no) = (0, 0);
        for yc in 0..crate::oracle::NYAW {
            let (mut py, mut pn) = (0, 0);
            for pc in 0..crate::oracle::NPITCH { let e = table[crate::oracle::index(f, q, yc, pc, sn == 1)]; if e != 0 && loose[e as usize] == want_canon { py += 1; } else { pn += 1; } }
            yes += py; no += pn;
            if py > 0 && pn > 0 { dec = 2; break 'o; }
        }
        if yes > 0 && no > 0 { dec = 1; }
    } } }
    M.with(|m| m.borrow_mut().insert(first, dec));
    dec
}
pub fn seal_ground() -> bool { static V: OnceLock<bool> = OnceLock::new(); *V.get_or_init(|| env_val("MCB_SEALGROUND").is_some()) }
