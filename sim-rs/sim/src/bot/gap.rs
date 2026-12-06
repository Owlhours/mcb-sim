//! GAP (MCB Builder `Gap.java`, gaps experiment; on by default from `micro` 4f45fa8): a jump straight across open
//! columns onto ground at most one block higher, at the same height or lower, as a route move (`nav::GAP`). The route
//! move is `gap_moves` (Nav.gapMoves), the jump `gap_jump` (Moves.gapJump).
//!
//! Ported: GAP, MCB_GAP_WALK, MCB_GAP_NODOWN, MCB_GAP_MAX, MCB_GAP_COST, MCB_GAP_DOWNMAX, MCB_GAP_OFFTEMP, MCB_GAP_CLEAN,
//! MCB_GAP_MAIN, and the fall-damage limits of a jump (`maxFall16` < NO_FALL_LIMIT: client rules; MCB_GAP_RISKY). Not
//! ported (the simulator refuses them): MCB_GAP_BACK, MCB_GAP_RUN, MCB_GAP_PROBE, MCB_PLAN*.
use super::nav::*;
use super::state::Bot;
use crate::tables::*;

pub struct GapSw { pub risky: bool, pub on: bool, pub walk_only: bool, pub down: bool, pub off_temp: bool, pub clean: bool, pub main_only: bool, pub max: i32, pub cost: i32, pub max_down: i32 }

pub fn gsw() -> &'static GapSw {
    static G: std::sync::OnceLock<GapSw> = std::sync::OnceLock::new();
    G.get_or_init(|| {
        let st = crate::sw::sw().stage;
        let e = |n: &str| if st >= 4 { crate::sw::env_at(n, st) } else { None };
        let num = |n: &str, d: i32| e(n).and_then(|v| v.parse().ok()).unwrap_or(d);
        for n in ["MCB_GAP_BACK", "MCB_GAP_RUN", "MCB_GAP_PROBE", "MCB_PLAN", "MCB_PLAN_EXIT"] {
            if e(n).is_some() { eprintln!("{n} is not ported to the simulator"); std::process::exit(2); }
        }
        GapSw { risky: e("MCB_GAP_RISKY").is_some(), on: e("MCB_GAP").is_some(), walk_only: e("MCB_GAP_WALK").is_some(), down: e("MCB_GAP_NODOWN").is_none(), off_temp: e("MCB_GAP_OFFTEMP").is_some(),
            clean: e("MCB_GAP_CLEAN").is_some(), main_only: e("MCB_GAP_MAIN").is_some(), max: num("MCB_GAP_MAX", 4), cost: num("MCB_GAP_COST", 8), max_down: num("MCB_GAP_DOWNMAX", 6) }
    })
}

/// Largest gap (open columns) by rise: index 0 = +1, 1 = 0, 2 = -1 ... 7 = -6 (and lower).
const SPRINT: [i32; 8] = [2, 3, 3, 3, 4, 4, 5, 5];
const WALK: [i32; 8] = [1, 2, 2, 2, 3, 3, 3, 3];
pub fn walk_max(dy: i32) -> i32 { WALK[7.min(1 - 1.min(dy)) as usize] }
pub fn sprint_max(dy: i32) -> i32 { SPRINT[7.min(1 - 1.min(dy)) as usize] }
pub fn max_gap(dy: i32) -> i32 { if dy > 1 { return 0; } gsw().max.min(if gsw().walk_only { walk_max(dy) } else { sprint_max(dy) }) }
pub fn cost(gap: i32, dy: i32) -> i32 { 10 + 3 * (gap + 1) + (if dy < 0 { -dy / 2 } else { 0 }) + gsw().cost }

/// Gap.jumpNow: on the ground before the jump, press jump now?
pub fn jump_now(u: f64, v: f64, sprint: bool) -> bool { u + v + (if sprint { 0.13 } else { 0.1 }) * 0.98 > 0.78 }

const G: f64 = 0.08;
const DRAG_Y: f64 = 0.98;
const AIR: f64 = 0.91;

/// Gap.fly
fn fly(mut u: f64, mut v: f64, mut y: f64, mut vy: f64, input: i32, sprint: bool, l: i32) -> [f64; 2] {
    let a = if input > 0 { (if sprint { 0.026 } else { 0.02 }) * 0.98 } else if input < 0 { -0.02 * 0.98 } else { 0.0 };
    let (near, far) = (l as f64 - 0.8, l as f64 + 0.8);
    let mut side = false;
    for _ in 0..120 {
        v += a;
        let nu = u + v; let ny = y + vy;
        v *= AIR;
        vy = (vy - G) * DRAG_Y;
        if u <= near && nu > near && ny < -1e-6 { side = true; }
        if ny <= 0.0 && vy < 0.0 { return [if side || nu < near || nu > far { f64::NAN } else { nu }, nu]; }
        u = nu; y = ny;
    }
    [f64::NAN, u]
}

/// Gap.steer
pub fn steer(u: f64, v: f64, y: f64, vy: f64, sprint: bool, l: i32) -> i32 {
    let (mut pick, mut pick_f) = (1, 1);
    let (mut best, mut best_f) = (f64::NAN, f64::NAN);
    let lf = l as f64;
    let mut inp = 1;
    while inp >= -1 {
        let r = fly(u, v, y, vy, inp, sprint && inp > 0, l);
        if !r[0].is_nan() && (best.is_nan() || (r[0] - lf).abs() < (best - lf).abs() - 1e-9) { best = r[0]; pick = inp; }
        if best_f.is_nan() || (r[1] - lf).abs() < (best_f - lf).abs() - 1e-9 { best_f = r[1]; pick_f = inp; }
        inp -= 1;
    }
    if best.is_nan() { pick_f } else { pick }
}

pub fn machine(s: u16) -> bool {
    use crate::kinds::Kind;
    matches!(kind_of(s), Kind::PistonBaseBlock | Kind::PistonHeadBlock | Kind::ObserverBlock) || crate::is_blk!(s, "slime_block") || crate::is_blk!(s, "honey_block")
}
pub fn ice(s: u16) -> bool { crate::is_blk!(s, "ice") }

impl Bot {
    /// Nav.clear: nothing in the cell that would stop, catch, slow or hurt a player flying through it.
    pub fn gap_clear(&self, x: i32, y: i32, z: i32) -> bool {
        if !self.g.inside(x, y, z) && y >= self.g.y0 { return self.g.get(x, y, z) == 0; }
        let s = self.g.get(x, y, z);
        let tb = t();
        let su = s as usize;
        crate::bot::surv::wt()[su] && !tb.scaffolding[su] && !tb.climbable[su] && !crate::is_blk!(s, "cobweb") && !tb.fluid[su] && !crate::bot::surv::haz(s) && tb.door_edges[su] == 0 && !tb.closed_gate[su] && tb.rung[su] == 0
            && !(self.g.inside(x, y, z) && self.scaffold.contains(self.g.idx(x, y, z) as i32) && !self.g.is_tower(x, y, z))
    }

    /// Nav.gapMoves: the jumps from (x,y,z) (standing on a full floor, head room for a jump), relaxed into the search.
    pub(crate) fn gap_moves<const F: bool>(&mut self, fc: (u16, bool, bool), ii: i32, x: i32, y: i32, z: i32, c: i32, virtual_stand: bool) {
        let floor = self.g.get(x, y - 1, z);
        if ice(floor) || machine(floor) { return; }
        if !virtual_stand && !flat_top(floor) && !t().scaffolding[floor as usize] { return; }
        let gs = gsw();
        let mut max_down = if gs.down { gs.max_down } else { 0 };
        let mf = self.nav.max_fall16;
        if mf < NO_FALL_LIMIT { max_down = max_down.min(0.max((mf - 20) / 16)); }   // the jump adds 1.25 to the fall
        for d in 0..4usize {
            let (dx, dz) = (DXH4[d], DZH4[d]);
            let mut lowest = y - max_down;
            for l in 2..=gs.max + 1 {
                let (jx, jz) = (x + dx * (l - 1), z + dz * (l - 1));
                if !self.gap_clear(jx, y + 3, jz) || !self.gap_clear(jx, y + 2, jz) || !self.gap_clear(jx, y + 1, jz) || self.g.stand16(jx, y + 1, jz) >= 0 { break; }
                let mut b = y + 1;
                while b - 1 >= lowest && self.gap_clear(jx, b - 1, jz) && self.g.stand16(jx, b - 1, jz) < 0 { b -= 1; }
                if b > y { break; }
                // with fall damage on: a missed jump into this column must not hurt (its floor within a harmless fall)
                if mf < NO_FALL_LIMIT && !gs.risky {
                    let land = self.landing(jx, b - 1, jz);
                    let fy = land >> 2;
                    if (land & 3) == L_NONE || (y - fy) * 16 + 20 > mf { break; }
                }
                lowest = lowest.max(b);
                let (lx, lz) = (x + dx * l, z + dz * l);
                if !self.g.inside(lx, y, lz) && !self.g.inside(lx, y + 1, lz) { continue; }
                if !self.gap_clear(lx, y + 3, lz) || !self.gap_clear(lx, y + 2, lz) { continue; }
                let mut ty = i32::MIN;
                let mut yy = y + 1;
                while yy >= lowest {
                    let sh = self.g.stand16(lx, yy, lz);
                    if sh == 0 { ty = yy; break; }
                    if sh > 0 || !self.gap_clear(lx, yy, lz) { break; }
                    yy -= 1;
                }
                if ty == i32::MIN || !self.g.inside(lx, ty, lz) || !self.gap_clear(lx, ty + 1, lz) || !self.gap_clear(lx, ty, lz) { continue; }
                let dy = ty - y;
                if l - 1 > max_gap(dy) { continue; }
                // with fall damage on: overshooting the landing block must not hurt either (the column beyond it)
                if mf < NO_FALL_LIMIT && !gs.risky {
                    let (ox, oz) = (lx + dx, lz + dz);
                    let land = self.landing(ox, ty + 1, oz);
                    let fy = land >> 2;
                    if (land & 3) == L_NONE || (y - fy) * 16 + 20 > mf { continue; }
                }
                let lf = self.g.get(lx, ty - 1, lz);
                if ice(lf) || machine(lf) || crate::bot::surv::haz(lf) || !(flat_top(lf) || t().scaffolding[lf as usize]) { continue; }
                let pi = if F { self.g.pidx(lx, ty, lz) } else { 0 };
                self.rx_pub::<F>(fc, ii, pi, lx, ty, lz, c + cost(l - 1, dy), GAP);
            }
        }
    }

    /// Moves.gapJump: from standing at (x0,y0,z0), a jump straight across to (x1,y1,z1).
    pub fn gap_jump(&mut self, x0: i32, y0: i32, z0: i32, x1: i32, y1: i32, z1: i32) -> bool { let _ag = super::nav::act("gap jump");
        self.c.hold_attack(false);
        let (ax, az) = ((x1 - x0).signum(), (z1 - z0).signum());
        if !self.centre(x0, y0, z0) || !self.middle(x0, z0) { return self.fail("gap: take-off"); }
        self.settle();
        let l = (x1 - x0).abs() + (z1 - z0).abs();
        let dy = y1 - y0;
        let sprint = !gsw().walk_only && l - 1 > walk_max(dy);
        let (ox, oz) = (x0 as f64 + 0.5, z0 as f64 + 0.5);
        let mut air = false;
        let limit = 50 + 6 * 0.max(-dy);
        for _n in 0..limit {
            let u = (self.c.x() - ox) * ax as f64 + (self.c.z() - oz) * az as f64;
            let vel = self.c.pl.vel;
            let v = vel[0] * ax as f64 + vel[2] * az as f64;
            let (mut fwd, mut back, mut jump) = (true, false, false);
            if self.c.on_ground() && air { break; }
            if self.c.on_ground() {
                if u > 0.95 { break; }
                jump = jump_now(u, v, sprint);
            } else {
                air = true;
                let pick = steer(u, v, self.c.y() - y1 as f64, vel[1], sprint, l);
                fwd = pick > 0; back = pick < 0;
            }
            let side = if ax != 0 { z1 as f64 + 0.5 - self.c.z() } else { x1 as f64 + 0.5 - self.c.x() };
            let yaw = super::yaw_to((ax * 3) as f64 + if ax == 0 { side } else { 0.0 }, (az * 3) as f64 + if az == 0 { side } else { 0.0 });
            let pitch = self.c.pitch();
            self.c.look(yaw, pitch);
            self.c.keys(fwd, back, false, false, jump, false, sprint && fwd);
            self.tick();
        }
        self.c.release_keys();
        self.settle();
        if !(self.c.on_ground() && self.cy() == y1 && self.cx() == x1 && self.cz() == z1) {
            let near = self.c.on_ground() && self.cy() == y1 && (self.c.x() - x1 as f64 - 0.5).abs() < 0.8 && (self.c.z() - z1 as f64 - 0.5).abs() < 0.8;
            if !near { return self.fail("gap: landed elsewhere"); }
        }
        self.centre(x1, y1, z1)
    }

    /// Moves.gapCells: the cells a gap jump from path[k-1] to path[k] passes through (for the remembered way out).
    pub fn gap_cells(&self, path: &[i32], k: usize, out: &mut Vec<i32>) {
        let (x0, y0, z0, x1, y1, z1) = (path[k * 3 - 3], path[k * 3 - 2], path[k * 3 - 1], path[k * 3], path[k * 3 + 1], path[k * 3 + 2]);
        let (ax, az, l) = ((x1 - x0).signum(), (z1 - z0).signum(), (x1 - x0).abs() + (z1 - z0).abs());
        for j in 0..=l { for yy in y0.min(y1)..=y0.max(y1) + 3 {
            let (x, z) = (x0 + ax * j, z0 + az * j);
            if self.g.inside(x, yy, z) { out.push(self.g.idx(x, yy, z) as i32); }
        } }
    }
}

/// Nav.DX/DZ (the order of the Java search: 0 +x, 1 -x, 2 +z, 3 -z)
const DXH4: [i32; 4] = [1, -1, 0, 0];
const DZH4: [i32; 4] = [0, 0, 1, -1];
