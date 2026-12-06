//! State and helpers that MCB Builder's own history (q-improve, q3c, the micro patches) added to the bot. Switches:
//! `crate::sw`. Kept apart from `state.rs` so that the covertour fields stay as they were.
use super::state::Bot;
use crate::fasthash::{FastMap, FastSet};
use crate::kinds::Kind;
use crate::tables::*;

pub struct Mi {
    /// Placing.aimDirs (GATE_FACE): the look directions a click may have (bit = 2D direction value; 0xF: any)
    pub aim_dirs: i32,
    /// BuildState.worldEdits: block changes the bot was told of
    pub world_edits: i64,
    /// Placing.sweepHere (SWEEP_ONCE)
    pub sweep_ticks: i64, pub sweep_edits: i64, pub sweep_cell: i64, pub sweep_none: bool,
    pub sweeps: i64, pub sweep_repeats: i64,
    pub aim_grid: i64,
    /// Builder.ROPE_LITTER
    pub undoing_rope: bool, pub litter_refused: i64,
    /// BuildState.lastTempGone (PICKUP)
    pub last_temp_gone: i64,
    /// Body.gateLoose (GATE_PLACE)
    pub gate_loose: FastSet<i32>,
    pub gate_strict_placed: i64, pub gate_close: i64, pub gate_loose_fallback: i64,
    /// Supplies.PICKUP
    pub pickup_latched: bool,
    pub last_collect: i64,
    pub scaffold_removed: i64, pub loose_out: i64, pub scaffold_peak: i64,
    pub keep_used: i64,
    /// Builder end game (q3c)
    pub no_face_as: FastMap<i32, u64>,
    pub sf2_skips: i64, pub eg_swept: i64,
    pub eg_best: i64, pub eg_in_rounds: bool,
    /// ANYFACE counters
    pub anyface_uses: i64, pub anyface_breaks: i64,
    /// Body.scafForced (ANYFACE: the scaffolding click found is sent as a forced hit)
    pub scaf_forced: bool,
    /// CLIMB_SWEEP (micro climb): a sweep from a level of a climb, and the cells it leaves alone
    pub climb_sweeping: bool, pub sweep_avoid: FastSet<i32>,
    /// STEP_OFF (sl)
    pub loose_switches: i64, pub step_off_tries: i64, pub step_offs: i64, pub step_off_falls: i64,
    /// Supplies.collectFailed, reclaimFailed, lastReclaim
    pub collect_failed: FastMap<i32, i64>, pub reclaim_failed: FastSet<i32>, pub last_reclaim: i64,
    pub n_stilts: i64, pub stilt_fails: i64,
    /// climb (m0)
    pub rope_stays: i64, pub safe_undos: i64, pub safe_undo_fails: i64,
}

impl Default for Mi {
    fn default() -> Self {
        Mi { aim_dirs: 0xF, world_edits: 0, sweep_ticks: -1, sweep_edits: -1, sweep_cell: -1, sweep_none: false, sweeps: 0, sweep_repeats: 0, aim_grid: 0,
            undoing_rope: false, litter_refused: 0, last_temp_gone: i64::MIN / 2, gate_loose: FastSet::default(), gate_strict_placed: 0, gate_close: 0, gate_loose_fallback: 0,
            pickup_latched: false, last_collect: i64::MIN / 2, scaffold_removed: 0, loose_out: 0, scaffold_peak: 0, keep_used: 0,
            no_face_as: FastMap::default(), sf2_skips: 0, eg_swept: 0, eg_best: i64::MAX, eg_in_rounds: false, anyface_uses: 0, anyface_breaks: 0, scaf_forced: false, climb_sweeping: false, sweep_avoid: FastSet::default(), loose_switches: 0, step_off_tries: 0, step_offs: 0, step_off_falls: 0, collect_failed: FastMap::default(), reclaim_failed: FastSet::default(), last_reclaim: 0, n_stilts: 0, stilt_fails: 0, rope_stays: 0, safe_undos: 0, safe_undo_fails: 0 }
    }
}

/// Placing.gateDir: the facing of a fence gate state (2D value: 0 south, 1 west, 2 north, 3 east), -1 if none.
pub fn gate_dir(s: u16) -> i32 {
    static TAB: std::sync::OnceLock<Vec<i8>> = std::sync::OnceLock::new();
    let tab = TAB.get_or_init(|| {
        let tb = t();
        (0..tb.n).map(|s| {
            let s = s as u16;
            if tb.kind(s) != Kind::FenceGateBlock { return -1; }
            let n = tb.name(s);
            if n.contains("facing=south") { 0 } else if n.contains("facing=west") { 1 } else if n.contains("facing=north") { 2 } else if n.contains("facing=east") { 3 } else { -1 }
        }).collect()
    });
    tab[s as usize] as i32
}

pub fn fence_gate(s: u16) -> bool { s != 0 && t().kind(s) == Kind::FenceGateBlock }

/// Placing.gateDirs: the look directions a click on `now` may have on the way to `tg` (0xF: any).
pub fn gate_dirs(now: u16, tg: u16) -> i32 {
    if !crate::sw::sw().gate_face || !fence_gate(now) || !fence_gate(tg) { return 0xF; }
    let tb = t();
    if !tb.closed_gate[now as usize] || tb.closed_gate[tg as usize] { return 0xF; }
    let (ft, fn_) = (gate_dir(tg), gate_dir(now));
    if ft < 0 || fn_ < 0 { return 0xF; }
    if fn_ == ft { return 0xF & !(1 << ((ft + 2) & 3)); }
    if fn_ == ((ft + 2) & 3) { return 1 << ft; }
    0xF
}

/// Placing.dirOfYaw
pub fn dir_of_yaw(yaw: f64) -> i32 { ((yaw / 90.0 + 0.5).floor() as i64 & 3) as i32 }

impl Bot {
    /// Placing.yawOk: the look keeps clear of the boundary between two directions by a degree.
    pub fn yaw_ok(&self, yaw: f64) -> bool { (self.mi.aim_dirs >> dir_of_yaw(yaw - 1.0) & 1) != 0 && (self.mi.aim_dirs >> dir_of_yaw(yaw + 1.0) & 1) != 0 }

    /// Placing.stanceDirOk: could a look from (ex, ez) at the middle of cell (x, z) be allowed?
    pub fn stance_dir_ok(&self, x: i32, z: i32, ex: f64, ez: f64) -> bool {
        if self.mi.aim_dirs == 0xF { return true; }
        let (dx, dz) = (x as f64 + 0.5 - ex, z as f64 + 0.5 - ez);
        dx.abs() + dz.abs() < 1e-6 || self.yaw_ok(super::yaw_to(dx, dz) as f64)
    }

    /// Placing.aimGate: aimAtBlock for a click that is to turn (x,y,z) into `tg`.
    pub fn aim_gate(&mut self, x: i32, y: i32, z: i32, tg: u16) -> bool {
        self.mi.aim_dirs = gate_dirs(self.g.get(x, y, z), tg);
        let r = self.aim_at_block(x, y, z);
        self.mi.aim_dirs = 0xF;
        r
    }

    /// Body.gateOk (GATE_PLACE): may the click that gives state `st` go into cell (x,y,z) on the way to `want`?
    pub fn gate_ok(&self, st: u16, want: u16, x: i32, y: i32, z: i32) -> bool {
        let tb = t();
        if !crate::sw::sw().gate_place || !fence_gate(want) || tb.closed_gate[want as usize] || !fence_gate(st) { return true; }
        let fw = gate_dir(want);
        fw < 0 || gate_dir(st) == fw || (self.g.inside(x, y, z) && self.mi.gate_loose.contains(&(self.g.idx(x, y, z) as i32)))
    }
}

// ------------------------------------------------------------------ Supplies: PICKUP, THRIFT (q-improve, q3c)
// The bot picks up its own drops only where the temporary-block supply is finite (a capped depot, the client). Item
// entities are not modelled: c.lyingItems() is empty here, as it is in the Java depot (block drops off). A run in which
// the bot would look for drops counts `unmodelled`.
impl Bot {
    /// Supplies.looseCarried (a depot site has one loose kind; a client site every kind of `loose_states`)
    pub fn loose_carried(&self) -> i32 {
        if self.loose_states.is_empty() { return self.count(self.scaffold_item); }
        let mut n = 0;
        for &st in &self.loose_states { n += self.count(t().item[st as usize]); }
        n
    }

    /// Supplies.isLoose
    pub fn is_loose(&self, it: u16) -> bool {
        if it == self.scaffold_item { return true; }
        self.loose_states.iter().any(|&st| t().item[st as usize] == it)
    }

    /// Supplies.finiteSupply: are the temporary blocks to be had few enough to count? (latched) Client sites: always.
    pub fn finite_supply(&mut self) -> bool {
        if !self.depot { return true; }
        let sw = crate::sw::sw();
        if !sw.pickup { return false; }
        if self.mi.pickup_latched { return true; }
        let n = self.loose_carried() as i64 + self.in_depot(self.scaffold_item) as i64 + self.count(self.tower_item) as i64 + self.in_depot(self.tower_item) as i64;
        self.mi.pickup_latched = n < sw.pickup_min;
        self.mi.pickup_latched
    }

    pub fn pickup_mode(&mut self) -> bool { crate::sw::sw().pickup && self.finite_supply() && self.free_slots() > 0 }

    /// Supplies.looseInStock
    pub fn loose_in_stock(&mut self) -> bool {
        if !self.finite_supply() || self.in_depot(self.scaffold_item) > 0 { return true; }
        for k in 0..self.loose_states.len() { if self.in_depot(t().item[self.loose_states[k] as usize]) > 0 { return true; } }
        false
    }

    /// Supplies.thrifty
    pub fn thrifty(&mut self) -> bool {
        let sw = crate::sw::sw();
        if !sw.thrift || !self.finite_supply() { return false; }
        let mut n = self.loose_carried();
        if self.loose_states.is_empty() { n += self.in_depot(self.scaffold_item); }
        else {
            for k in 0..self.loose_states.len() {
                let it = t().item[self.loose_states[k] as usize];
                let seen = (0..k).any(|j| t().item[self.loose_states[j] as usize] == it);
                if !seen { n += self.in_depot(it); }
            }
        }
        n < sw.thrift_min
    }

    /// Supplies.collectDrops(want, fresh): walks to its own drops lying about (item entities: the capped env) and picks
    /// them up, nearest first.
    pub fn collect_drops(&mut self, want: u16, fresh: bool) -> bool {
        let sw = crate::sw::sw();
        if sw.stage < 1 { return false; }
        let pick = self.pickup_mode();
        let on_rope = !self.rope.is_empty();
        if !self.finite_supply() || sw.no_collect { return false; }
        if !fresh && self.ticks - self.mi.last_collect < 100 { return false; }
        if on_rope && !(pick && sw.pick_rope) { return false; }
        if !self.c.on_ground() { return false; }
        let want_loose = (self.loose_carried() < 16 && !self.loose_in_stock()) || (self.thrifty() && self.free_slots() > 0) || pick;
        let want_tower = (self.count(self.tower_item) < 8 && self.in_depot(self.tower_item) == 0) || pick;
        let want_item = want != 0 && self.count(want) == 0 && self.in_depot(want) == 0;
        if !want_loose && !want_tower && !want_item { return false; }
        self.mi.last_collect = self.ticks;
        let _ag = super::nav::act("collecting drops");
        let carried = |b: &Bot| b.loose_carried() + b.count(b.tower_item) + if want_item { b.count(want) } else { 0 };
        let before = carried(self);
        if pick { let mut w = 0; while w < 16 && self.ticks - self.mi.last_temp_gone < 16 { self.tick(); w += 1; } }
        let rounds = if pick { sw.pick_rounds } else { 8 };
        for _round in 0..rounds {
            let li = self.c.lying_items(if on_rope { 8.0 } else { 12.0 });
            let mut best: Option<usize> = None;
            let mut bd = f64::MAX;
            for (k, e) in li.iter().enumerate() {
                let it = e[3] as u16;
                if !((want_loose && self.is_loose(it)) || (want_tower && it == self.tower_item) || (want_item && it == want)) { continue; }
                let (x, y, z) = (e[0], e[1], e[2]);
                if !self.g.inside(x, y, z) || (self.cx() == x && self.cy() == y && self.cz() == z) { continue; }
                if on_rope && (y - self.cy()).abs() > 1 { continue; }
                let key = self.g.idx(x, y, z) as i32;
                if self.ticks - self.mi.collect_failed.get(&key).copied().unwrap_or(i64::MIN / 2) < 1200 { continue; }
                let (dx, dy, dz) = (x as f64 + 0.5 - self.c.x(), y as f64 - self.c.y(), z as f64 + 0.5 - self.c.z());
                let d = dx * dx + dy * dy * 4.0 + dz * dz;
                if d < bd { bd = d; best = Some(k); }
            }
            let Some(k) = best else { break };
            let (x, y, z) = (li[k][0], li[k][1], li[k][2]);
            let had = carried(self);
            self.no_scaffold_nav = true;
            let mut ok = self.search(x, y, z, 20000);
            // PICK_CLIMB: a heap of its own drops up on the build is climbed to with the usual ways
            if !ok && pick && sw.pick_climb && !on_rope && self.loose_carried() >= 16 {
                let at: i32 = li.iter().filter(|e| (self.is_loose(e[3] as u16) || e[3] as u16 == self.tower_item) && e[1] == y && (e[0] - x).abs() <= 2 && (e[2] - z).abs() <= 2).map(|e| e[4]).sum();
                if at >= sw.pick_climb_min { self.no_scaffold_nav = false; ok = self.search(x, y, z, 20000); }
            }
            ok = ok && self.travel();
            self.no_scaffold_nav = false;
            for _ in 0..3 { self.tick(); }
            if !ok || carried(self) <= had { let key = self.g.idx(x, y, z) as i32; self.mi.collect_failed.insert(key, self.ticks); }
            if want_item && self.count(want) > 0 { break; }
        }
        let got = carried(self) - before;
        if got > 0 { self.check_scaffold(); }
        got > 0
    }

    /// Supplies.collectFresh
    pub fn collect_fresh(&mut self) -> bool { let f = crate::sw::sw().pick_fresh; self.pickup_mode() && self.collect_drops(0, f) }

    /// Supplies.reclaimLoose: short of loose blocks with none in the chests, the bot takes back its own loose blocks that
    /// stand about - within reach first, else the nearest it can walk to - except one its way back needs.
    pub fn reclaim_loose(&mut self) -> bool {
        let sw = crate::sw::sw();
        if sw.stage < 1 || !self.finite_supply() || !sw.reclaim || self.ticks - self.mi.last_reclaim < 200 || !self.rope.is_empty() || !self.c.on_ground() || self.cleaning { return false; }
        if self.loose_carried() >= 16 || self.loose_in_stock() { return false; }
        self.mi.last_reclaim = self.ticks;
        let _ag = super::nav::act("reclaiming loose blocks");
        let tb = t();
        let mut got = 0;
        let open = self.way_out(self.cx(), self.cy(), self.cz(), false);
        let (x, y, z) = (self.cx(), self.cy(), self.cz());
        let mut e = self.c.eye();
        for dy in (-4..=5).rev() { for dz in -4..=4 { for dx in -4..=4 {
            let (tx, ty, tz) = (x + dx, y + dy, z + dz);
            if !self.g.inside(tx, ty, tz) || (dx == 0 && dz == 0 && dy <= -1) { continue; }
            let si = self.g.idx(tx, ty, tz);
            let cur = self.g.cur[si];
            if !self.scaffold.contains(si as i32) || tb.scaffolding[cur as usize] || !self.is_loose(tb.item[cur as usize]) { continue; }
            if open && self.cuts_off(si) { continue; }
            if self.find_break(tx, ty, tz, e[0], e[1], e[2]) {
                let cl = self.click.clone();
                let bt = 80.max(self.break_ticks(self.g.get(tx, ty, tz)));
                if self.break_block(tx, ty, tz, cl.ax, cl.ay, cl.az, bt) { got += 1; if !self.c.on_ground() { self.settle(); } e = self.c.eye(); }
            }
        } } }
        if got == 0 {
            let mut best: i32 = -1; let mut bd = i64::MAX;
            for i in self.scaffold.keys() {
                let cur = self.g.cur[i as usize];
                if tb.scaffolding[cur as usize] || !self.is_loose(tb.item[cur as usize]) || self.mi.reclaim_failed.contains(&i) { continue; }
                let iu = i as usize;
                let d = (self.g.x_of(iu) - x).abs() as i64 + (self.g.y_of(iu) - y).abs() as i64 * 2 + (self.g.z_of(iu) - z).abs() as i64;
                if d < bd && d <= 48 { bd = d; best = i; }
            }
            if best >= 0 {
                self.no_scaffold_nav = true;
                let ok = self.remove_scaffold(best as usize);
                self.no_scaffold_nav = false;
                if ok { got += 1; } else { self.mi.reclaim_failed.insert(best); }
            }
        }
        if got > 0 { self.mi.last_collect = 0; self.collect_drops(0, false); }
        got > 0
    }

    /// Supplies.cutsOff: would the bot, with the block in cell gone, have no way back to the chests from where it stands?
    fn cuts_off(&mut self, cell: usize) -> bool {
        let was = self.g.cur[cell];
        self.g.put(cell, 0);
        let (uw, lw) = (self.witness_usable, self.witness_learn);
        self.witness_usable = false; self.witness_learn = false;
        let r = !self.way_out(self.cx(), self.cy(), self.cz(), false);
        self.witness_usable = uw; self.witness_learn = lw;
        self.g.put(cell, was);
        r
    }
}

impl Bot {
    /// Moves.climbSweepAt (CLIMB_SWEEP): from a level of a climb, the main pass's sweep (the cells of the rest of the way
    /// and of the bot's own column left alone). After the main pass (Builder.climbSweep: egSweep over the pass's put-off
    /// cells) not modelled: counted.
    pub fn climb_sweep_at(&mut self, path: &[i32], i: usize, n: usize) {
        self.mi.sweep_avoid.clear();
        for k in i..n { for dy in -1..=2 { let (px, py, pz) = (path[k * 3], path[k * 3 + 1] + dy, path[k * 3 + 2]); if self.g.inside(px, py, pz) { self.mi.sweep_avoid.insert(self.g.idx(px, py, pz) as i32); } } }
        let (cx, cz) = (self.cx(), self.cz());
        for yy in self.g.y0..self.g.y0 + self.g.ny { if self.g.inside(cx, yy, cz) { self.mi.sweep_avoid.insert(self.g.idx(cx, yy, cz) as i32); } }
        self.mi.climb_sweeping = true;
        if !self.c.on_ground() { self.settle(); }
        if !self.main_done { self.sweep_here(); }
        else if !self.cleaning { self.c.w.unmodelled += 1; }
        self.mi.climb_sweeping = false;
        self.mi.sweep_avoid.clear();
    }
}
