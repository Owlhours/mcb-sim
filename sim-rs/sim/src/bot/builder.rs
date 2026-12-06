//! The builder's order of work and main loop (the Java version's `Builder`).
use super::state::{same_family, same_kind, Bot, Spec};
use super::*;
use crate::kinds::Kind;
use crate::rules;
use crate::tables::*;

/// (candidate `powerorder`) a block of a redstone machine: what has a power state, and what gives or moves power
fn redstone_part(s: u16) -> bool {
    s != 0 && (rules::redstone::power_state_kind(s) || matches!(kind_of(s), Kind::ObserverBlock | Kind::PoweredBlock | Kind::LeverBlock | Kind::ButtonBlock
        | Kind::TargetBlock | Kind::DetectorRailBlock | Kind::PressurePlateBlock | Kind::WeightedPressurePlateBlock | Kind::DaylightDetectorBlock
        | Kind::TripWireHookBlock | Kind::PistonHeadBlock))
}
/// (candidate `powerorder`) why such a part is put off
const POWER_WHY: &str = "its power disagrees with its target state";
/// Parts of candidate `powerorder` for screening (MCSIM_POWERORDER, a mask; default 15 = 1+2+4+8): 1 the parts are
/// held, 2 redstone wire too, 4 only a part that would be on (out, lit, powered, carrying) where its target shows it
/// off - not one shown on that has no power yet, 8 only a part that agrees with the power of the finished build,
/// 16 (tried, off) no part of a machine with a part out of agreement in the finished build waits.
/// Screened: 3 = 12676678 PASS, 81f49223 FAIL, b2fd8aad shut in; 7 = 12676678 PASS, 81f49223 FAIL; 11 = the same;
/// 27 = 12676678 FAIL (its parts are all one machine with a door shown powered and closed).
fn power_bit(b: i64) -> bool {
    static M: std::sync::OnceLock<i64> = std::sync::OnceLock::new();
    *M.get_or_init(|| crate::cand::num("MCSIM_POWERORDER", 15)) & b != 0
}

/// (candidate `powerlast`) The step of a cell in the order of its section: 0 the rest of the build; 1 the parts that
/// move blocks or go off when powered - piston, sticky piston, dropper, dispenser, TNT, hopper; 2 the lines that carry
/// power on - redstone wire, repeater, comparator; 3 the power sources - redstone torch, lever, button, pressure plate
/// (weighted too), redstone block, observer, daylight detector, tripwire hook. (Not held: the parts whose end state
/// follows the power of the finished build whatever the order - door, trapdoor, fence gate, lamp, note block, rail,
/// bell, copper bulb - nor a source that gives power only when used - target, trapped chest, lectern, detector rail.)
/// MCSIM_POWERLAST=2: the lines go with the parts (two steps, as the owner put it).
pub fn pl_tier(s: u16) -> usize {
    if s == 0 { return 0; }
    match kind_of(s) {
        Kind::PistonBaseBlock | Kind::DispenserBlock | Kind::TntBlock | Kind::HopperBlock => 1,
        Kind::RedStoneWireBlock | Kind::RepeaterBlock | Kind::ComparatorBlock => if pl_bit(2) { 1 } else { 2 },
        Kind::RedstoneTorchBlock | Kind::RedstoneWallTorchBlock | Kind::LeverBlock | Kind::ButtonBlock | Kind::PressurePlateBlock
        | Kind::WeightedPressurePlateBlock | Kind::PoweredBlock | Kind::ObserverBlock | Kind::DaylightDetectorBlock | Kind::TripWireHookBlock => 3,
        _ => 0,
    }
}
/// (candidate `powerlast`) variants for screening (MCSIM_POWERLAST, a mask; default 1): 2 the lines go with the parts,
/// 4 only the power sources wait (for everything else in their section, the parts too) - the parts go in in the
/// usual order. Candidate `powersrc` is `powerlast` with 4: the parts held back from the rest of their section came
/// out walled in (16569420: 8 hoppers under the top layer, "no way to place"; c00b216b, 85962cbf the same), and
/// with no power source in yet a part put in early has nothing to fire it.
fn pl_bit(b: i64) -> bool {
    static M: std::sync::OnceLock<i64> = std::sync::OnceLock::new();
    *M.get_or_init(|| crate::cand::num("MCSIM_POWERLAST", 1) | if crate::cand::on("powersrc") { 4 } else { 0 }) & b != 0
}
/// (candidate `powerlast`) why such a cell is put off
const PL_WHY: &str = "waits for the rest of its section (powerlast)";
/// (candidate `powerlast`) One section of the judge (16 x 16 x 16 from the target's corner): its target cells by step,
/// and the highest step that may go in (it only rises).
#[derive(Default)]
pub struct PlSec { pub cells: [Vec<u32>; 4], pub open: usize, pub stamp: (u64, usize, usize) }

impl Bot {
    /// Runs the whole build; sets `status`.
    pub fn run(&mut self) {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| self.run_inner()));
        match r {
            Ok(()) => self.status = "done".to_string(),
            Err(e) => {
                if e.downcast_ref::<crate::sim::StackOverflow>().is_some() { std::panic::resume_unwind(e); }
                if e.downcast_ref::<OutOfTime>().is_some() {
                    self.status = if self.died { "died".to_string() } else if self.ticks >= self.max_ticks { "out of time".to_string() } else { "wall limit".to_string() };
                } else {
                    let msg = if let Some(s) = e.downcast_ref::<String>() { s.clone() } else if let Some(s) = e.downcast_ref::<&str>() { s.to_string() } else { "?".to_string() };
                    self.status = format!("crash: {msg}");
                }
            }
        }
        self.c.release_keys();
        self.c.hold_attack(false);
    }

    fn run_inner(&mut self) {
        let rv = crate::rev::rev();
        self.col_next = vec![NONE; (self.g.nx * self.g.nz) as usize];
        self.col_next_set = true;
        self.tiles_x = (self.g.sx + 7) >> 3;
        self.tiles_z = (self.g.sz + 7) >> 3;
        self.tile_pending = vec![0; (self.tiles_x * self.tiles_z) as usize];
        for z in self.g.oz..self.g.oz + self.g.sz { for x in self.g.ox..self.g.ox + self.g.sx { let y = self.scan_column(x, self.g.oy, z); self.set_next(x, z, y); } }
        self.restock(self.g.oy);
        self.main_loop();
        // (candidate `walkway`) the walkway comes down; if none of it is left hanging, the clean-up is the one it was
        if !self.wing_recs.is_empty() { self.undo_rope(); self.wings_down(); }
        if !self.wings_hang { self.set_hang_floor(false); }
        // (Java `noteMainDone`: the state of the run when the main building was over, for the result file)
        self.main_ticks_at = self.ticks;
        self.put_off_at_main = self.deferred.keys().iter().filter(|&&c| self.needs(c as usize)).count() as i64;
        self.scaffold_at_main = self.scaffold.len() as i64;
        self.main_done = true;
        self.hd_snap("main");
        self.late_too = false;
        self.deferred_pass(false);
        self.undo_rope();
        self.reconcile();
        self.layer_now = i32::MAX;
        self.late_too = true;
        self.deferred_pass(false);
        self.undo_rope();
        self.reconcile();
        if self.power_order() { self.power_release(); }
        if self.power_last() { self.pl_release(); }
        self.status = "built".to_string();
        self.build_ticks = self.ticks;
        self.end_game();
        if rv.repair && crate::ckpt::armed(self.ticks) { self.repair(); }
        // (revision "owndown") The last word on the scaffolding is had from the ground: the rounds above can end with
        // the bot up on the build, on what it put up to get there - and from up there it cannot take its own way
        // down away. It goes back to the chests, by whatever that takes, and takes down what can be had from there
        // with nothing new put up.
        if rv.own_down && super::scaffolds::od_final() && !self.scaffold.is_empty() && !self.time_short() {
            self.come_down();
            self.unreachable.clear();
            self.bad_stand.clear();
            self.no_scaffold_nav = true;
            self.cleanup();
            self.no_scaffold_nav = false;
            self.undo_rope();
        }
        // candidate `hugedone` (MCSIM_CAND=hugedone): the last sweep. The rounds above put up scaffolding to get at
        // pieces and cells they then fail on, and stop on a count of rounds - with what the last of them put up still
        // standing (14 pieces left became 84 in the last round of one huge build, 22 became 60 in another, with a
        // sixth and more of the time unused). Only in a build that fails by the bot's own picture, with scaffolding
        // standing and time left - a build that passes by that picture takes the same course as before.
        if crate::cand::on("hugedone") && crate::ckpt::armed(self.ticks) && !self.scaffold.is_empty() && !self.time_short() && !self.failing_sections().0.is_empty() {
            self.last_sweep();
        }
        for cell in self.deferred.keys() { if self.needs(cell as usize) { self.skip(cell as usize, "no way to place"); } }
    }

    /// (candidate `hugedone`) The last sweep, see `run_inner`: (1) the clean-up with nothing new put up (the count can
    /// only fall), the bot no longer keeping a way out for itself (it has nowhere left to go), and every piece given
    /// its try (the highest pieces are the ones out of reach from the ground, and the count of tries without progress
    /// would end the round before the low ones had theirs); if the build then still fails, (2) the clean-up with
    /// scaffolding, in which what a try puts up comes down again before the bot moves on (as in "owndown") and a piece
    /// climbed for twice in vain is left, and (1) again for what (2) left standing. Then what the bot broke on its way
    /// is put back, with nothing new put up. One round (MCSIM_HUGEDONE_ROUNDS; a second made one build worse:
    /// 456 -> 419 -> 451 pieces). MCSIM_HUGEDONE_OWN=0: without (2).
    fn last_sweep(&mut self) {
        let began = self.scaffold.len();
        let with_own = crate::cand::num("MCSIM_HUGEDONE_OWN", 1) != 0;
        for round in 0..crate::cand::num("MCSIM_HUGEDONE_ROUNDS", 1) {
            if self.scaffold.is_empty() || self.time_short() || self.failing_sections().0.is_empty() { break; }
            let before = self.scaffold.len();
            self.sweep_plain();
            let mid = self.scaffold.len();
            if with_own && !self.scaffold.is_empty() && !self.time_short() && !self.failing_sections().0.is_empty() {
                self.unreachable.clear();
                self.bad_stand.clear();
                self.sweep_mode = 2;
                self.accept_traps = crate::cand::num("MCSIM_HUGEDONE_CAREFUL", 0) == 0;
                // candidate `hdhigh`: this round does not end on a count of tries without progress (`no_cut` in
                // `cleanup`). The count runs while the bot takes down, block by block, the pillar it has just
                // climbed, and ended the round there: at 480 pieces of 456 in one huge build, 40 blocks of the
                // bot's own pillar left standing free and the pieces further down the list never tried. Every
                // piece now has its tries (two climbs in vain at most, three times taken and standing again at
                // most), and the round ends when time is short. (Tried and dropped: one more round in which the
                // bot may break through to the pieces walled in - 179 pieces became 194 and 363 cells were broken.)
                // Screened on the build it was written for: pieces left 418 -> 178, but the round broke 260 cells
                // of the build on its way to them and none was put back (the mend reaches them from nowhere, with
                // time to spare); cells missing 59 -> 260, still five failing sections. No pass; not taken up.
                self.cleanup();
                self.accept_traps = false;
                self.sweep_mode = 0;
                self.undo_rope();
                self.sweep_plain();
            }
            if self.verbose { self.log(&format!("last sweep {round}: scaffold blocks standing {before} -> {mid} -> {} (began with {began})", self.scaffold.len())); }
            if self.scaffold.len() >= before { break; }
        }
        if crate::rev::rev().mend && self.broken_to_mend() > 0 && !self.time_short() {
            let missing = self.broken_to_mend();
            self.unreachable.clear();
            self.bad_stand.clear();
            if crate::cand::on("hdmend") && crate::ckpt::armed(self.ticks) { self.mend_far_first(); } else {
            self.mend_only = true;
            self.no_scaffold_nav = true;
            self.deferred_pass(false);
            self.no_scaffold_nav = false;
            self.mend_only = false;
            }
            self.undo_rope();
            self.reconcile();
            self.mended += missing - self.broken_to_mend();
            if self.verbose { self.log(&format!("last sweep: {missing} cells the bot broke out to mend, {} still missing", self.broken_to_mend())); }
        }
    }

    /// (candidate `hdmend`, in the last sweep only) The mend of what the bot broke on its way, done so that it can
    /// work. The plain mend goes for the nearest broken cell first, with nothing put up and nothing broken - from
    /// wherever the sweep ended: a tunnel is then closed at its mouth with the rest of it left open behind (or the bot
    /// sits in the hole it dug last and gets nowhere), and a doorway cut twenty blocks up a wall is out of reach
    /// from the ground (2 of 64 cells put back in one build, 0 of 50 in another). Here: the broken cells are taken
    /// group by group (cells within two of each other), the group nearest the bot first; within a group the cell
    /// deepest in the build first - farthest from the open air around the build, counted in open cells - so that a
    /// tunnel is filled from its far end with the bot backing out of it; scaffolding may be put up for it, and what
    /// a group's tries put up comes down again before the next group (as in the sweep's own clean-up) - also when
    /// time is short (in one build the mend ended there with 600 pieces of its own standing). Still nothing is
    /// broken for it. Screened: the build dug out through its walls now passes with 19 cells missing, not 72;
    /// a second huge build passes with it (2 failing sections -> 0); one with 456 pieces left still fails (six
    /// failing sections, five with the last sweep alone).
    fn mend_far_first(&mut self) {
        self.mend_only = true;
        let stood = self.scaffold.len();
        let mut tried: crate::fasthash::FastSet<i32> = Default::default();
        let mut groups = 0;
        while !self.time_short() && groups < 400 {
            let left: Vec<i32> = self.deferred.keys().into_iter().filter(|c| self.broken_out.contains(c) && self.needs(*c as usize) && !tried.contains(c)).collect();
            if left.is_empty() { break; }
            groups += 1;
            let (bx, by, bz) = (self.cx(), self.cy(), self.cz());
            let pos = |g: &super::grid::Grid, c: i32| (g.x_of(c as usize), g.y_of(c as usize), g.z_of(c as usize));
            let first = *left.iter().min_by_key(|&&c| { let (x, y, z) = pos(&self.g, c); ((x - bx).abs() + (z - bz).abs() + 2 * (y - by).abs(), c) }).unwrap();
            let mut group = vec![first];
            let mut k = 0;
            while k < group.len() {
                let (x, y, z) = pos(&self.g, group[k]);
                for &c in &left { if !group.contains(&c) { let (x2, y2, z2) = pos(&self.g, c); if (x - x2).abs() <= 2 && (y - y2).abs() <= 2 && (z - z2).abs() <= 2 { group.push(c); } } }
                k += 1;
            }
            let depth = self.open_depth();
            group.sort_by_key(|&c| (std::cmp::Reverse(depth[c as usize]), c));
            let from = self.scaf_log.len();
            let had = self.broken_to_mend();
            for round in 0..3 {
                let mut placed = 0;
                let mut open = 0;
                for &c in &group {
                    if self.time_short() { break; }
                    if !self.needs(c as usize) { continue; }
                    self.unreachable.clear();
                    self.bad_stand.clear();
                    let r = self.do_cell(c as usize);
                    self.undo_rope();
                    if r != DEFER { self.deferred.remove(c); }
                    if r == PLACED { placed += 1; } else { open += 1; }
                    if self.verbose { let (x, y, z) = pos(&self.g, c); self.log(&format!("mend {} (depth {}) round {round}: {} {}", self.rel(x, y, z), depth[c as usize], if r == PLACED { "ok" } else { "FAILED" }, if r == PLACED { "" } else { self.defer_why })); }
                }
                if placed == 0 || open == 0 { break; }
            }
            for &c in &group { tried.insert(c); }
            self.reconcile();
            if self.scaf_log.len() > from { self.own_down_now(from); self.cleaning = false; }
            if self.verbose { self.log(&format!("mend: a group of {} cells, {} put back; scaffold blocks standing {}", group.len(), had - self.broken_to_mend(), self.scaffold.len())); }
        }
        // (what a group's pieces could not be taken down from where the bot then stood: once more, from where it is now)
        if self.scaffold.len() > stood { self.sweep_plain(); if self.verbose { self.log(&format!("mend: scaffold blocks standing {stood} before, {} after", self.scaffold.len())); } }
        self.mend_only = false;
    }

    /// (candidate `hdmend`) For every cell, how far it is from the open air around the build, counted in open cells
    /// (cells the bot can be in) from the edge of the bot's picture inwards; u32::MAX for a cell that is not open or
    /// that no chain of open cells leads to.
    fn open_depth(&self) -> Vec<u32> {
        let g = &self.g;
        let _tb = t();
        let n = (g.nx * g.ny * g.nz) as usize;
        let mut depth = vec![u32::MAX; n];
        let mut queue: std::collections::VecDeque<usize> = Default::default();
        for y in g.y0..g.y0 + g.ny { for z in g.z0..g.z0 + g.nz { for x in g.x0..g.x0 + g.nx {
            if !(x == g.x0 || x == g.x0 + g.nx - 1 || z == g.z0 || z == g.z0 + g.nz - 1 || y == g.y0 + g.ny - 1) { continue; }
            let i = g.idx(x, y, z);
            if crate::bot::surv::wt()[g.cur[i] as usize] { depth[i] = 0; queue.push_back(i); }
        } } }
        while let Some(i) = queue.pop_front() {
            let (x, y, z) = (g.x_of(i), g.y_of(i), g.z_of(i));
            for d in 0..6 {
                let (nx, ny, nz) = (x + DX[d], y + DY[d], z + DZ[d]);
                if !g.inside(nx, ny, nz) { continue; }
                let j = g.idx(nx, ny, nz);
                if depth[j] != u32::MAX || !crate::bot::surv::wt()[g.cur[j] as usize] { continue; }
                depth[j] = depth[i] + 1;
                queue.push_back(j);
            }
        }
        depth
    }

    fn sweep_plain(&mut self) {
        self.undo_rope();
        self.unreachable.clear();
        self.bad_stand.clear();
        self.no_scaffold_nav = true;
        self.accept_traps = true;
        self.sweep_mode = 1;
        self.cleanup();
        self.sweep_mode = 0;
        self.accept_traps = false;
        self.no_scaffold_nav = false;
        self.undo_rope();
        self.reconcile();
    }

    /// (revision "owndown") Back to the chests, unless the bot can simply walk there from where it is.
    pub fn come_down(&mut self) {
        if !self.c.on_ground() { self.settle(); }
        let (cx, cy, cz) = (self.cx(), self.cy(), self.cz());
        if self.g.inside(cx, cy, cz) && self.plain_way_out(cx, cy, cz) { return; }
        let st = super::state::Stance { x: self.stand_x(&self.stock[0]), y: self.stand_y(&self.stock[0]), z: self.stand_z(&self.stock[0]), lean: -1, ..Default::default() };
        let ok = self.go_to(&st);
        self.undo_rope();
        if self.verbose { self.log(&format!("came down to the chests for the last clean-up: {}", if ok { "ok" } else { "no way" })); }
    }

    /// Candidate `powerorder` (off by default; E's oracle study): a powered or lit part - piston, sticky piston,
    /// redstone torch, lamp, door, trapdoor, gate, dispenser, dropper, hopper, note block, bell, crafter, powered or
    /// activator rail, repeater, comparator, and redstone wire - is put off while the power it would get in the world
    /// as it stands (`rules::redstone::power_state`, read the way the block reads it on a neighbour change) would
    /// make it on where its target shows it off: put in early, a torch shown unlit burns, a wire shown dead carries
    /// its power on, a piston shown in goes out into a cell still to be filled and its head sits there to the end.
    /// Only a part whose target state agrees with the power of the finished build waits. It goes in once the power
    /// agrees - with the passes over the put-off cells - or last (`power_release`). (Wire held as well: 12676678
    /// FAIL with 22 piston heads left without it, PASS with it.) Not taken: a clocked machine shown at rest (81f49223)
    /// put in in agreement runs, and pushes its glass and eats its sand: PASS -> FAIL.
    pub fn power_order(&self) -> bool {
        static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        !self.power_over && *ON.get_or_init(|| crate::cand::on("powerorder")) && crate::ckpt::armed(self.ticks)
    }
    /// May the part in cell `i` wait for its power at all (candidate `powerorder`)? Its kind is held (wire: bit 2), and
    /// in the finished build - the whole target put into a copy of the world - its target state agrees with the power
    /// it gets there (bit 8 off: not asked). A target that shows a running machine caught mid-step (a wire on, the
    /// piston it powers still in) disagrees with itself: no order of work brings that part into agreement, and held
    /// to the end it is walled in and never goes in (81f49223 without this: 30 parts let go, 19 pistons missing).
    fn power_waits(&mut self, i: usize) -> bool {
        let tg = self.g.tgt[i];
        if !power_bit(if kind_of(tg) == Kind::RedStoneWireBlock { 2 } else { 1 }) { return false; }
        if !power_bit(8) { return true; }
        if self.power_whole.is_none() {
            let cw = &self.c.w;
            // (World::copy_cells: the same cells and outside rule - a terrain world has no flat ground outside)
            let mut w = cw.copy_cells();
            for j in 0..self.g.tgt.len() {
                let t = self.g.tgt[j];
                if t != 0 { w.put_raw(crate::geom::p(self.g.x_of(j), self.g.y_of(j), self.g.z_of(j)), t); }
            }
            let mut ok: crate::fasthash::FastSet<i32> = Default::default();
            let mut off: Vec<usize> = Vec::new();
            for j in 0..self.g.tgt.len() {
                let tj = self.g.tgt[j];
                if tj == 0 { continue; }
                if let Some((shown, there)) = rules::redstone::power_state(&w, tj, crate::geom::p(self.g.x_of(j), self.g.y_of(j), self.g.z_of(j))) {
                    if shown == there { ok.insert(j as i32); } else { off.push(j); }
                }
            }
            let agree = ok.len();
            // (bit 16) A part out of agreement in the finished build is a machine caught mid-step - a clock, a line
            // running: put in in agreement, such a machine runs (81f49223's eats its sand). No part of that machine
            // waits: the machine being the redstone parts linked to it, two parts linked when no more than two cells
            // apart on every axis (a block between them).
            let mut gated = 0;
            if power_bit(16) && !off.is_empty() {
                let g = &self.g;
                let mut seen = vec![false; g.tgt.len()];
                let mut queue: Vec<usize> = off.clone();
                for &j in &off { seen[j] = true; }
                while let Some(j) = queue.pop() {
                    if ok.remove(&(j as i32)) { gated += 1; }
                    let (x, y, z) = (g.x_of(j), g.y_of(j), g.z_of(j));
                    for dy in -2..=2 { for dz in -2..=2 { for dx in -2..=2 {
                        let (nx, ny, nz) = (x + dx, y + dy, z + dz);
                        if !g.inside(nx, ny, nz) { continue; }
                        let n = g.idx(nx, ny, nz);
                        if seen[n] || !redstone_part(g.tgt[n]) { continue; }
                        seen[n] = true;
                        queue.push(n);
                    } } }
                }
            }
            if self.verbose { self.log(&format!("powerorder: {agree} parts agree with the power of the finished build, {} do not{}; {gated} parts of machines with those do not wait", off.len(), off.iter().take(8).map(|&j| format!("; {} {}", self.rel(self.g.x_of(j), self.g.y_of(j), self.g.z_of(j)), t().name(self.g.tgt[j]))).collect::<String>())); }
            self.power_whole = Some(ok);
        }
        self.power_whole.as_ref().unwrap().contains(&(i as i32))
    }

    /// The end of the wait (candidate `powerorder`), after the late cells: passes over the parts still waiting alone,
    /// as long as one of them goes in; when none does, the one nearest the bot is let go (put in whatever the power)
    /// and the others are looked at again. Then the rule is over: what is broken and put back later is not held.
    fn power_release(&mut self) {
        let waiting = |b: &Bot| -> Vec<i32> {
            let mut v: Vec<i32> = b.power_wait.iter().copied().filter(|&c| b.needs(c as usize) && b.deferred.contains(c) && !b.power_forced.contains(&c)).collect();
            v.sort_unstable();
            v
        };
        let mut let_go = 0;
        let had = waiting(self).len();
        let mut just_forced = false;
        loop {
            if self.time_short() { break; }
            let left = waiting(self);
            if left.is_empty() && !just_forced { break; }
            just_forced = false;
            self.power_only = true;
            self.deferred_pass(false);
            self.power_only = false;
            self.undo_rope();
            self.reconcile();
            let now = waiting(self);
            if now.is_empty() { break; }
            if now.len() < left.len() { continue; }
            just_forced = true;
            let (bx, by, bz) = (self.cx(), self.cy(), self.cz());
            let g = &self.g;
            let c = *now.iter().min_by_key(|&&c| { let cu = c as usize; ((g.x_of(cu) - bx).abs() + (g.z_of(cu) - bz).abs() + 2 * (g.y_of(cu) - by).abs(), c) }).unwrap();
            self.power_forced.insert(c);
            let_go += 1;
        }
        if self.verbose { self.log(&format!("powerorder: {had} parts waited for their power after the late cells, {let_go} let go")); }
        self.power_over = true;
        // (the ones let go that did not go in in the passes above have the passes after the clean-up like any other)
    }

    /// Candidate `powerlast` (off by default; the owner's "power last" order): in a build with a power source, the
    /// machine parts of a section (the judge's 16 x 16 x 16 chunk) wait until the rest of it is in, the lines until
    /// the parts are in, and the power sources until the lines are in (`pl_tier`): a piston, dropper or TNT put in
    /// with no power about cannot fire into or blow up what is placed after it. "In" is placed, or put off for a
    /// reason of its own (a waiting part counts as not in; TNT, which waits for the late cells anyway, too). In the
    /// main pass the cells that wait go to the put-off cells at once (their column goes on) and back to their
    /// columns when their section lets them (`pl_ready`); after the late cells the ones still waiting have passes
    /// of their own, and then the rule is over (`pl_release`).
    pub fn power_last(&mut self) -> bool {
        static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        if self.pl_over || !*ON.get_or_init(|| crate::cand::on("powerlast") || crate::cand::on("powersrc")) || !crate::ckpt::armed(self.ticks) { return false; }
        if self.pl_secs.is_none() { self.pl_init(); }
        !self.pl_over
    }
    fn pl_init(&mut self) {
        let g = &self.g;
        let (nx, ny, nz) = (((g.sx + 15) >> 4) as usize, ((g.sy + 15) >> 4) as usize, ((g.sz + 15) >> 4) as usize);
        let mut secs: Vec<PlSec> = (0..nx * ny * nz).map(|_| PlSec { open: 3, ..Default::default() }).collect();
        let mut sources = 0;
        for y in g.oy..g.oy + g.sy { for z in g.oz..g.oz + g.sz { for x in g.ox..g.ox + g.sx {
            let i = g.idx(x, y, z);
            let tg = g.tgt[i];
            if tg == 0 { continue; }
            let k = pl_tier(tg);
            if k == 3 { sources += 1; }
            let s = &mut secs[self.pl_sid(i)];
            s.cells[k].push(i as u32);
        } } }
        let mut held = 0;
        for s in secs.iter_mut() {
            let n: usize = s.cells[1..].iter().map(|v| v.len()).sum();
            if n == 0 { s.cells[0] = Vec::new(); } else { s.open = 0; s.stamp = (u64::MAX, 0, 0); held += n; }
        }
        if self.verbose { self.log(&format!("powerlast: {sources} power sources, {held} cells wait for the rest of their section")); }
        // (no power source: nothing can power a part while the build goes on - the rule has nothing to do)
        if sources == 0 { self.pl_over = true; }
        self.pl_secs = Some(secs);
    }
    fn pl_sid(&self, i: usize) -> usize {
        let g = &self.g;
        let (nx, nz) = (((g.sx + 15) >> 4) as usize, ((g.sz + 15) >> 4) as usize);
        let (sx, sy, sz) = (((g.x_of(i) - g.ox) >> 4) as usize, ((g.y_of(i) - g.oy) >> 4) as usize, ((g.z_of(i) - g.oz) >> 4) as usize);
        (sy * nz + sz) * nx + sx
    }
    /// Is the cell not in yet (candidate `powerlast`): still to be placed, and not put off - unless it waits here
    /// itself, or is a late part (TNT) of a step above the rest.
    fn pl_pending(&self, c: usize, k: usize) -> bool {
        self.needs(c) && (!self.deferred.contains(c as i32) || self.pl_wait.contains(&(c as i32)) || (k > 0 && t().late[self.g.tgt[c] as usize]))
    }
    /// The highest step of section `sid` that may go in now (candidate `powerlast`).
    fn pl_open(&mut self, sid: usize) -> usize {
        let st = (self.g.version, self.deferred.len(), self.pl_wait.len());
        let secs = self.pl_secs.as_ref().unwrap();
        let s = &secs[sid];
        if s.open >= 3 || s.stamp == st { return s.open; }
        let mut m = 3;
        'all: for k in 0..3 { for &c in &s.cells[k] { if self.pl_pending(c as usize, k) { m = k; break 'all; } } }
        let s = &mut self.pl_secs.as_mut().unwrap()[sid];
        s.open = s.open.max(m);
        s.stamp = st;
        s.open
    }
    /// Must the cell wait (candidate `powerlast`)? Marks it waiting if so, clears the mark if not.
    pub fn pl_holds(&mut self, i: usize) -> bool {
        if !self.power_last() { return false; }
        let k = pl_tier(self.g.tgt[i]);
        if k == 0 || (k < 3 && pl_bit(4)) { return false; }
        let sid = self.pl_sid(i);
        if k > self.pl_open(sid) { self.pl_wait.insert(i as i32); return true; }
        self.pl_wait.remove(&(i as i32));
        false
    }
    /// In the main pass, after cell `i` was worked on (candidate `powerlast`): the cells of its section that may go
    /// in now go back to their columns.
    fn pl_ready(&mut self, i: usize) {
        if self.main_done || self.pl_wait.is_empty() || !self.power_last() { return; }
        let sid = self.pl_sid(i);
        let open = self.pl_open(sid);
        let mut go: Vec<usize> = Vec::new();
        {
            let s = &self.pl_secs.as_ref().unwrap()[sid];
            for k in 1..=open.min(3) { for &c in &s.cells[k] { if self.pl_wait.contains(&(c as i32)) { go.push(c as usize); } } }
        }
        for c in go {
            self.pl_wait.remove(&(c as i32));
            if !self.needs(c) || !self.deferred.contains(c as i32) || self.is_late(c) || self.waits_for_door(c) { continue; }
            self.deferred.remove(c as i32);
            let (x, y, z) = (self.g.x_of(c), self.g.y_of(c), self.g.z_of(c));
            let cur = self.col_next[self.col(x, z)];
            if cur == NONE || cur > y { self.set_next(x, z, y); }
        }
    }
    /// The end of the wait (candidate `powerlast`), after the late cells: passes over the cells still waiting alone,
    /// as long as one of them goes in; then the rule is over.
    fn pl_release(&mut self) {
        let left = |b: &Bot| b.pl_wait.iter().filter(|&&c| b.needs(c as usize)).count();
        let had = left(self);
        let mut passes = 0;
        while !self.time_short() && passes < 8 {
            let before = left(self);
            if before == 0 { break; }
            self.pl_only = true;
            self.deferred_pass(false);
            self.pl_only = false;
            self.undo_rope();
            self.reconcile();
            passes += 1;
            if left(self) >= before { break; }
        }
        if self.verbose { self.log(&format!("powerlast: {had} cells waited after the late cells, {} still wait after {passes} passes; the rule is over", left(self))); }
        self.pl_over = true;
        // (every cell still waiting is in the put-off cells: the passes after the clean-up have it like any other)
        let w: Vec<i32> = self.pl_wait.iter().copied().collect();
        for c in w { if self.needs(c as usize) { self.deferred.add(c); } }
        self.pl_wait.clear();
    }

    /// The main programme: the nearest allowed cell, again and again, until none is left or time is short.
    pub fn main_loop(&mut self) {
        let rv = crate::rev::rev();
        let mut guard = 0;
        loop {
            if self.time_short() { if let Some(c) = self.causes.as_mut() { c.time_cut = true; } break; }
            // (candidate `covertour`) the spot nearby that serves the most cells first (cover.rs)
            if self.cover_tour() { guard = 0; continue; }
            let i = self.pick_next();
            if i < 0 {
                if self.blocked.is_empty() { break; }
                let mut any = false;
                for cell in self.blocked.keys() {
                    self.blocked.remove(cell);
                    if !self.needs(cell as usize) { continue; }
                    // Before the cell is put off until everything else stands: one more try, with the helper block
                    // that may rest on a second helper (place_helper). By the time the passes after the main one get
                    // to it, an upright log that hangs in the air is walled in by its leaves, and every log of the
                    // trunk above it has waited in vain for the face of the one below. (Not in machines.)
                    if rv.orphan && !self.has_pistons() {
                        self.helper_chain_now = true;
                        let r = self.do_cell(cell as usize);
                        self.helper_chain_now = false;
                        self.reconcile();
                        if r != DEFER && r != SKIP && !self.needs(cell as usize) {
                            self.orphans += 1;
                            let (x, z) = (self.g.x_of(cell as usize), self.g.z_of(cell as usize));
                            let ny = self.scan_column(x, self.g.y_of(cell as usize) + 1, z);
                            self.set_next(x, z, ny);
                            any = true;
                            continue;
                        }
                        if r == SKIP { let (x, z) = (self.g.x_of(cell as usize), self.g.z_of(cell as usize)); let ny = self.scan_column(x, self.g.y_of(cell as usize) + 1, z); self.set_next(x, z, ny); any = true; continue; }
                    }
                    self.deferred.add(cell);
                    let (x, z) = (self.g.x_of(cell as usize), self.g.z_of(cell as usize));
                    let ny = self.scan_column(x, self.g.y_of(cell as usize) + 1, z);
                    self.set_next(x, z, ny);
                    self.pl_ready(cell as usize);
                    any = true;
                }
                if !any { guard += 1; if guard > 3 { break; } }
                continue;
            }
            guard = 0;
            self.work(i as usize);
            self.pl_ready(i as usize);
        }
    }

    /// Everything after the build proper: the clean-up rounds, the put-off cells in between, the rounds that may
    /// break through, and the mending of what they broke.
    pub fn end_game(&mut self) {
        let rv = crate::rev::rev();
        let sw = crate::sw::sw();
        self.hd_snap("pre");
        // (q3c EG_CAP) the best (cells to do + pieces standing) at the end of any stage of this end game
        self.mi.eg_best = i64::MAX;
        let m0 = if sw.stage >= 2 { self.eg_mark() } else { [0; 3] };
        self.cleanup();
        self.webs_too = true;
        self.deferred_pass(false);
        self.undo_rope();
        self.reconcile();
        self.cleanup();
        self.no_roofing = false;
        self.deferred_pass(false);
        self.deferred_pass(true);
        self.undo_rope();
        self.reconcile();
        self.cleanup();
        if sw.stage >= 2 { self.eg_stage_end(m0); }
        self.mi.eg_in_rounds = true;
        let mut round = 0;
        while round < 3 && (!self.scaffold.is_empty() || self.any_deferred()) && !self.time_short() {
            let mr = if sw.stage >= 2 { self.eg_mark() } else { [0; 3] };
            self.force_mine = true;
            self.accept_traps = true;
            self.unreachable.clear();
            self.bad_stand.clear();
            self.cleanup();
            self.force_mine = false;
            self.accept_traps = false;
            self.undo_rope();
            self.deferred_pass(false);
            if round > 0 { self.deferred_pass(true); }
            self.undo_rope();
            self.reconcile();
            self.cleanup();
            round += 1;
            if sw.stage >= 2 {
                let need_r = self.eg_need();
                let best_r = self.eg_stage_end(mr);
                // (leftovers, from sl on: not after a round that broke cells out and left no more pieces standing - the next
                // round mends them; MCB_EG_CAP=best: as first written)
                let broke_out = sw.stage >= 3 && need_r > mr[1] && self.scaffold.len() as i64 <= mr[2];
                if sw.eg_cap && !best_r && (sw.eg_cap_best || !broke_out) { break; }
            }
        }
        self.mi.eg_in_rounds = false;
        if !self.scaffold.is_empty() {
            self.force_mine = true;
            self.unreachable.clear();
            self.bad_stand.clear();
            self.cleanup();
            self.force_mine = false;
            self.undo_rope();
            self.deferred_pass(false);
            self.undo_rope();
            self.reconcile();
            self.cleanup();
            let mut turn = 0;
            while turn < 4 && !self.scaffold.is_empty() {
                let before = self.scaffold.len();
                let stood: crate::fasthash::FastSet<i32> = if rv.a1 { self.scaffold.keys().into_iter().collect() } else { Default::default() };
                self.force_mine = true;
                self.unreachable.clear();
                self.bad_stand.clear();
                self.cleanup();
                self.force_mine = false;
                self.undo_rope();
                if self.scaffold.is_empty() { break; }
                self.unreachable.clear();
                if !rv.a1 {
                    self.cleanup();
                    self.undo_rope();
                } else {
                    // (this late nothing new is put up to get at what is left: it would only have to come down again)
                    self.no_scaffold_nav = true;
                    self.cleanup();
                    self.no_scaffold_nav = false;
                    self.undo_rope();
                    // A round that breaks through gives up after a number of tries without getting below where it
                    // began - and what it put up on those tries stands where it stopped. Those pieces come down the
                    // ordinary way, with whatever that takes. The old pieces are left alone in this.
                    let put = self.scaffold.keys().iter().filter(|i| !stood.contains(i)).count() as i64;
                    if put > 0 {
                        self.forced_worse += 1;
                        self.unreachable.clear();
                        self.leave_alone = Some(stood.clone());
                        self.cleanup();
                        self.leave_alone = None;
                        self.undo_rope();
                        let still = self.scaffold.keys().iter().filter(|i| !stood.contains(i)).count() as i64;
                        self.tidied += put - still;
                        if self.verbose { self.log(&format!("end game: {put} pieces of the round's own were out of reach without scaffolding, {still} of them still standing, {} in all", self.scaffold.len())); }
                        self.unreachable.clear();
                            self.no_scaffold_nav = true;
                        self.cleanup();
                        self.no_scaffold_nav = false;
                        self.undo_rope();
                    }
                }
                if self.scaffold.len() >= before { break; }
                turn += 1;
            }
            // The turns above break through the build to get at what stands behind it, and nothing after them puts
            // back what they broke (four pieces fewer for thirteen blocks of a wall missing). So: one more pass,
            // over the cells the bot broke out itself and nothing else (what never went in has had its passes), and
            // with nothing new put up for it - scaffolding for this would stand at the end (tried: in three builds
            // one to five pieces left became 40 to 112).
            if rv.mend && self.broken_to_mend() > 0 && !self.time_short() {
                let missing = self.broken_to_mend();
                self.unreachable.clear();
                self.bad_stand.clear();
                self.mend_only = true;
                self.no_scaffold_nav = true;
                self.deferred_pass(false);
                self.no_scaffold_nav = false;
                self.mend_only = false;
                self.undo_rope();
                self.reconcile();
                self.mended += missing - self.broken_to_mend();
            }
        }
    }

    /// (revision "ropefar") Is the build behind its pace: at the rate so far, would placing every target cell alone take
    /// more than 60 % of the ticks allowed (MCSIM_ROPEPACE, in percent)? Asked once 2 % of the cells (300 at least)
    /// stand; a build found behind stays so.
    pub fn behind_pace(&mut self) -> bool {
        let sw = crate::sw::sw();
        // ROPE_LITTER (q-improve): while the rope is taken in, not behind once too many loose blocks already stand
        if self.mi.undoing_rope && self.rope_litter_high() { return false; }
        if self.behind { return true; }
        if self.cells_total < 0 { self.cells_total = self.g.tgt.iter().filter(|&&t| t != 0).count() as i64; }
        // CLIENT_PACE (client sites; MCB_CLIENT_PACE=off restores the old way): a client build counts as behind its pace from the start
        if !self.depot && super::client::client_pace() { self.behind = true; return true; }
        // DEPOT_PACE (q-improve): a depot build of DEPOT_PACE_MIN target cells or more counts as behind from the start
        if self.depot && sw.depot_pace && self.cells_total >= sw.depot_pace_min { self.behind = true; return true; }
        if self.cells_placed < 300.max(self.cells_total / 50) { return false; }
        static PCT: std::sync::OnceLock<i64> = std::sync::OnceLock::new();
        let pct = *PCT.get_or_init(|| std::env::var("MCSIM_ROPEPACE").ok().and_then(|v| v.parse().ok()).unwrap_or(60));
        self.behind = self.ticks as f64 * self.cells_total as f64 / self.cells_placed as f64 > self.max_ticks as f64 * pct as f64 / 100.0;
        self.behind
    }

    /// Builder.ropeLitterHigh (ROPE_LITTER, depot builds): more than n of the bot's loose blocks (not columns, not the
    /// rope itself) stand.
    fn rope_litter_high(&mut self) -> bool {
        let n0 = crate::sw::sw().rope_litter;
        if n0 < 0 || !self.depot || self.cleaning || self.main_done { return false; }
        let tb = t();
        let mut n = -(self.rope.len() as i64);
        for i in self.scaffold.keys() { if !tb.scaffolding[self.g.cur[i as usize] as usize] { n += 1; } }
        if n <= n0 as i64 { return false; }
        self.mi.litter_refused += 1;
        true
    }

    /// Builder.laterAttach (ATTACHFIRST): a cell of the build still to come below or beside (x,y,z)
    fn later_attach(&self, x: i32, y: i32, z: i32) -> bool {
        for d in 0..6 {
            if DY[d] > 0 { continue; }
            let (nx, ny, nz) = (x + DX[d], y + DY[d], z + DZ[d]);
            if !self.g.in_box(nx, ny, nz) { continue; }
            let n = self.g.idx(nx, ny, nz);
            if self.g.tgt[n] != 0 && self.needs(n) && !self.deferred.contains(n as i32) && !t().no_collision[self.g.tgt[n] as usize] { return true; }
        }
        false
    }

    /// Builder.egMark: ticks, target cells still to do, pieces standing
    pub fn eg_mark(&mut self) -> [i64; 3] { [self.ticks, self.eg_need(), self.scaffold.len() as i64] }
    /// Builder.egNeed: target cells still to do (by the bot's picture)
    pub fn eg_need(&self) -> i64 { (0..self.g.tgt.len()).filter(|&i| self.g.tgt[i] != 0 && self.needs(i)).count() as i64 }
    /// Builder.egStageEnd (the part that decides): did the stage since m leave fewer cells to do or fewer pieces
    /// standing, and (all but "pre") a new best of the two together?
    pub fn eg_stage_end(&mut self, m: [i64; 3]) -> bool {
        let need = self.eg_need();
        let sc = self.scaffold.len() as i64;
        let mut useful = need < m[1] || sc < m[2];
        if need + sc >= self.mi.eg_best { useful = false; } else { self.mi.eg_best = need + sc; }
        useful
    }

    /// True when the ticks left are about what taking down the standing scaffolding will need.
    pub fn time_short(&self) -> bool { self.max_ticks - self.ticks < 45 * self.scaffold.len() as i64 + 40000 }

    /// candidate `stalldefer` (MCSIM_CAND=stalldefer or MCB_STALLDEFER): once 35 % of the time allowed is gone
    /// (MCSIM_STALLPCT, in percent), a pass over the put-off cells after which no more target cells stand right than
    /// before, and more scaffolding, is the last one - the passes after it are left out, so that what is left of the
    /// time goes to taking the scaffolding down. A pass that took no time is not counted; the pass that only mends
    /// what the bot broke itself is neither counted nor left out.
    pub fn deferred_pass(&mut self, traps: bool) {
        let on = (crate::cand::on("stalldefer") || std::env::var_os("MCB_STALLDEFER").is_some()) && crate::ckpt::armed(self.ticks) && self.main_done && !self.mend_only;
        if on && self.stall_defer && self.ticks * 100 > self.max_ticks * crate::cand::num("MCSIM_STALLPCT", 35) { return; }
        let before = if on { self.standing_right() } else { 0 };
        let (t0, sc0) = (self.ticks, self.scaffold.len());
        self.deferred_pass_inner(traps);
        if on && self.ticks > t0 { self.stall_defer = self.standing_right() <= before && self.scaffold.len() > sc0; }
    }
    /// Target cells that hold their block now.
    fn standing_right(&self) -> i64 { (0..self.g.tgt.len()).filter(|&i| self.g.tgt[i] != 0 && self.matches(self.g.cur[i], self.g.tgt[i])).count() as i64 }
    fn deferred_pass_inner(&mut self, traps: bool) { let _ag = super::nav::act("put-off cells");
        if self.time_short() { if let Some(c) = self.causes.as_mut() { c.time_cut = true; } return; }
        // RETRY_SCAF (client sites): a cell skipped for the bot's own scaffolding in it is taken up again once that is gone
        if !self.cl.skip_scaffold.is_empty() {
            for i in self.cl.skip_scaffold.keys() {
                if self.scaffold.contains(i) { continue; }
                self.cl.skip_scaffold.remove(i);
                if !self.skipped[i as usize] { continue; }
                self.skipped[i as usize] = false; self.skipped_cells -= 1;
                if self.needs(i as usize) { self.deferred.add(i); self.cl.scaf_retried += 1; }
            }
        }
        if self.verbose { self.log(&format!("PHASE deferred cells{}: {} | scaffold blocks standing: {}", if traps { " (traps accepted)" } else { "" }, self.deferred.len(), self.scaffold.len())); }
        self.accept_traps = traps;
        // The original picks, again and again, the first of the nearest cells not yet visited (a quadratic scan).
        // Same choice here: while the bot stays where it is, the picks are the unvisited cells in order of
        // (distance, position in the list), so the second pick from one spot sorts them once and later picks read on.
        let cells = self.deferred.keys();
        let n = cells.len();
        let xs: Vec<i32> = cells.iter().map(|&c| self.g.x_of(c as usize)).collect();
        let ys: Vec<i32> = cells.iter().map(|&c| self.g.y_of(c as usize)).collect();
        let zs: Vec<i32> = cells.iter().map(|&c| self.g.z_of(c as usize)).collect();
        let mut done = vec![false; n];
        let mut last_pos = (i32::MIN, 0, 0);
        let mut sorted: Vec<(i32, u32)> = Vec::new();
        let mut sorted_at = 0;
        let mut sorted_pos = (i32::MIN, 0, 0);
        // (candidate `offstock`) the cells whose block the bot holds come first, nearest first as ever; a cell of a kind
        // it does not hold (which means a trip) is taken only when no cell is left that the load in hand serves. The
        // nearest cell regardless sent the bot to the chests for cactus, then for sand, then for cactus, each trip
        // swapping the whole load and placing nothing before the next.
        let offs = (crate::cand::on("offstock") || crate::cand::on("offstock_b")) && crate::ckpt::armed(self.ticks) && self.main_done;
        let (kind, kinds): (Vec<u16>, Vec<u16>) = if offs {
            let mut ks: Vec<u16> = Vec::new();
            let kd = cells.iter().map(|&c| { let it = t().item[self.g.tgt[c as usize] as usize]; match ks.iter().position(|&k| k == it) { Some(p) => p as u16, None => { ks.push(it); (ks.len() - 1) as u16 } } }).collect();
            (kd, ks)
        } else { (Vec::new(), Vec::new()) };
        for _ in 0..n {
            let pos = (self.cx(), self.cy(), self.cz());
            let (bx, by, bz) = pos;
            let dist = |j: usize| (xs[j] - bx).abs() + (zs[j] - bz).abs() + 2 * (ys[j] - by).abs();
            if sorted_pos != pos && last_pos == pos {
                sorted.clear();
                for j in 0..n { if !done[j] { sorted.push((dist(j), j as u32)); } }
                sorted.sort_unstable();
                sorted_at = 0;
                sorted_pos = pos;
            }
            last_pos = pos;
            let k = if offs {
                let held: Vec<bool> = kinds.iter().map(|&it| it == 0 || self.count(it) > 0).collect();
                if sorted_pos == pos {
                    while done[sorted[sorted_at].1 as usize] { sorted_at += 1; }
                    let mut p = sorted_at;
                    while p < sorted.len() && (done[sorted[p].1 as usize] || !held[kind[sorted[p].1 as usize] as usize]) { p += 1; }
                    // (none held: the nearest left, whatever its kind)
                    if p < sorted.len() { sorted[p].1 as usize } else { sorted[sorted_at].1 as usize }
                } else {
                    let (mut k, mut best, mut kh, mut besth) = (usize::MAX, i32::MAX, usize::MAX, i32::MAX);
                    for j in 0..n { if !done[j] { let d = dist(j); if d < best { best = d; k = j; } if d < besth && held[kind[j] as usize] { besth = d; kh = j; } } }
                    if kh != usize::MAX { kh } else { k }
                }
            } else if sorted_pos == pos {
                // (cells visited from elsewhere since the list was made are passed over; EG_SWEEP may have done them all)
                while sorted_at < sorted.len() && done[sorted[sorted_at].1 as usize] { sorted_at += 1; }
                if sorted_at >= sorted.len() { break; }
                sorted_at += 1;
                sorted[sorted_at - 1].1 as usize
            } else {
                let mut k = usize::MAX;
                let mut best = i32::MAX;
                for j in 0..n { if !done[j] { let d = dist(j); if d < best { best = d; k = j; } } }
                k
            };
            if k == usize::MAX { break; }   // (`if (k < 0) break;`)
            done[k] = true;
            let cell = cells[k];
            if self.time_short() { if let Some(c) = self.causes.as_mut() { c.time_cut = true; } break; }
            if !self.needs(cell as usize) { self.deferred.remove(cell); continue; }
            if !self.late_too && self.is_late(cell as usize) { continue; }
            // (revision "weblate") cobwebs wait until the first clean-up is over: the bot cannot move in them (it stood in
            // one of its own for three million ticks, every step, jump and block underfoot failing)
            if !self.webs_too && crate::rev::rev().web_late && crate::is_blk!(self.g.tgt[cell as usize], "cobweb") { continue; }
            if self.mend_only && !self.broken_out.contains(&cell) { continue; }
            if self.power_only && !self.power_wait.contains(&cell) { continue; }
            if self.pl_only && !self.pl_wait.contains(&cell) { continue; }
            if self.verbose { let cu = cell as usize; self.log(&format!("deferred cell {} {} (now {})", self.rel(self.g.x_of(cu), self.g.y_of(cu), self.g.z_of(cu)), t().name(self.g.tgt[cu]), t().name(self.g.cur[cu]))); }
            // (revision "samefail") in the repair pass (the build fails by the bot's own picture): a cell that failed under these rules with these surroundings
            // is not tried again until something within two cells of it has changed (scaffolding not counted)
            // (q3c EG_SF2: from the end of the main programme on, not only in the repair pass)
            let sw = crate::sw::sw();
            let sf = crate::rev::rev().same_fail && crate::ckpt::armed(self.ticks) && self.main_done && (self.in_repair || std::env::var_os("MCSIM_SF_ALL").is_some() || sw.eg_sf2);
            let mut sig = 0u64;
            if sf {
                sig = self.fail_sig(cell as usize, traps);
                if self.failed_as.get(&cell) == Some(&sig) { self.same_fails += 1; continue; }
                // (EG_SF2) found with no face to click from anywhere: under any rules, until something nearby changes
                if sw.eg_sf2 && !self.helper_chain_now {
                    if let Some(&nf) = self.mi.no_face_as.get(&cell) { if nf == self.fail_sig0(cell as usize, sw.eg_sf2_r) { self.mi.sf2_skips += 1; continue; } }
                }
            }
            let r = self.do_cell(cell as usize);
            if self.verbose && std::env::var_os("MCSIM_DRES").is_some() { self.log(&format!("DRES {} {}", r, self.defer_why)); }
            if sf { if r == PLACED { self.failed_as.remove(&cell); } else { let s2 = self.fail_sig(cell as usize, traps); let _ = sig; self.failed_as.insert(cell, s2); } }
            if sf && sw.eg_sf2 {
                if r == DEFER && self.defer_why == "no face to click from anywhere" && !self.helper_chain_now { let s0 = self.fail_sig0(cell as usize, sw.eg_sf2_r); self.mi.no_face_as.insert(cell, s0); } else { self.mi.no_face_as.remove(&cell); }
            }
            // (EG_SWEEP) from where the bot is now: the other put-off cells it can place without a step
            if sw.eg_sweep && self.main_done { self.eg_sweep(&cells, &mut done, traps); }
            if self.watch.is_some() { let cu = cell as usize; if self.watching(self.g.x_of(cu), self.g.y_of(cu), self.g.z_of(cu)) { self.wlog(&format!("deferred pass: doCell gave {r} (0 placed, 1 defer, 2 skip) why={} dbg stand/click/nav/pillar/pillarClick={}/{}/{}/{}/{}", self.defer_why, self.dbg_stand, self.dbg_click, self.dbg_nav, self.dbg_pillar, self.dbg_pillar_click)); } }
            if r != DEFER { self.deferred.remove(cell); }
        }
        self.accept_traps = false;
    }

    /// Builder.failSig0 (EG_SF2): the surroundings within r (scaffolding not counted) and whether the item is carried
    fn fail_sig0(&self, i: usize, r: i32) -> u64 {
        let mut h: u64 = 17;
        let (x, y, z) = (self.g.x_of(i), self.g.y_of(i), self.g.z_of(i));
        for dy in -r..=r { for dz in -r..=r { for dx in -r..=r {
            let (nx, ny, nz) = (x + dx, y + dy, z + dz);
            let v: u64 = if !self.g.inside(nx, ny, nz) { 0 } else { let n = self.g.idx(nx, ny, nz); if self.scaffold.contains(n as i32) { 0 } else { self.g.cur[n] as u64 } };
            h = h.wrapping_mul(1000003).wrapping_add(v);
        } } }
        h.wrapping_mul(31).wrapping_add(if self.count(t().item[self.g.tgt[i] as usize]) > 0 { 1 } else { 0 })
    }

    /// Builder.egSweep (q3c EG_SWEEP): after a put-off cell's try, the other put-off cells within reach of where the bot
    /// stands go in from here, with nothing new put up (plain blocks only).
    fn eg_sweep(&mut self, cells: &[i32], done: &mut [bool], _traps: bool) {
        if !self.c.on_ground() { return; }
        let tb = t();
        let mut again = true;
        let mut round = 0;
        while again && round < 8 {
            round += 1;
            again = false;
            let (bx, by, bz) = (self.cx(), self.cy(), self.cz());
            for j in 0..cells.len() {
                if done[j] { continue; }
                let i = cells[j] as usize;
                let (x, y, z) = (self.g.x_of(i), self.g.y_of(i), self.g.z_of(i));
                if (x - bx).abs() > 4 || (z - bz).abs() > 4 || y > by + 5 || y < by - 4 { continue; }
                if !self.needs(i) || self.g.cur[i] != 0 || self.body_in(x, y, z) { continue; }
                if self.mi.climb_sweeping && self.mi.sweep_avoid.contains(&(i as i32)) { continue; }
                if !self.late_too && self.is_late(i) { continue; }
                if !self.webs_too && crate::rev::rev().web_late && crate::is_blk!(self.g.tgt[i], "cobweb") { continue; }
                if self.mend_only && !self.broken_out.contains(&(i as i32)) { continue; }
                if self.waits_for_door(i) { continue; }
                let tg = self.g.tgt[i];
                let sp = self.spec(tg);
                if !sp.placeable || sp.multi || sp.content != 0 || tb.gravity[tg as usize] || tb.scaffolding[tg as usize] || kind_of(tg) == Kind::TntBlock { continue; }
                if self.count(sp.item) == 0 { continue; }
                if self.no_roofing && self.g.inside(x, y - 1, z) && self.scaffold.contains(self.g.idx(x, y - 1, z) as i32) { continue; }
                if self.place_from_here(x, y, z, tg, &sp) {
                    self.cells_placed += 1; self.mi.eg_swept += 1;
                    done[j] = true; self.deferred.remove(i as i32); self.failed_as.remove(&(i as i32)); self.mi.no_face_as.remove(&(i as i32));
                    again = true;
                }
            }
        }
    }

    fn fail_sig(&self, i: usize, traps: bool) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        (traps, self.no_roofing, self.helper_chain_now, self.force_mine, self.mend_only, self.no_scaffold_nav, self.late_too).hash(&mut h);
        let (x, y, z) = (self.g.x_of(i), self.g.y_of(i), self.g.z_of(i));
        for dy in -2..=2 { for dz in -2..=2 { for dx in -2..=2 {
            let (nx, ny, nz) = (x + dx, y + dy, z + dz);
            let v: u16 = if !self.g.inside(nx, ny, nz) { 0 } else { let n = self.g.idx(nx, ny, nz); if self.scaffold.contains(n as i32) { 0 } else { self.g.cur[n] } };
            v.hash(&mut h);
        } } }
        (self.count(t().item[self.g.tgt[i] as usize]) > 0).hash(&mut h);
        h.finish()
    }

    /// Cells the bot broke out of the build itself that are still missing.
    fn broken_to_mend(&self) -> i64 { self.deferred.keys().iter().filter(|&&c| self.broken_out.contains(&c) && self.needs(c as usize)).count() as i64 }

    fn any_deferred(&self) -> bool { self.deferred.keys().iter().any(|&c| self.needs(c as usize)) }

    pub fn scan_column(&mut self, x: i32, from_y: i32, z: i32) -> i32 {
        for y in from_y.max(self.g.oy)..self.g.oy + self.g.sy {
            let i = self.g.idx(x, y, z);
            if self.g.tgt[i] == 0 || !self.needs(i) || self.deferred.contains(i as i32) { continue; }
            if self.is_late(i) || self.waits_for_door(i) || self.pl_holds(i) { self.deferred.add(i as i32); continue; }
            return y;
        }
        NONE
    }

    pub fn eligible(&self, x: i32, z: i32) -> bool {
        let y = self.col_next[self.col(x, z)];
        if y == NONE { return false; }
        for dz in -1..=1 { for dx in -1..=1 {
            if dx == 0 && dz == 0 { continue; }
            let (nx, nz) = (x + dx, z + dz);
            if nx < self.g.ox || nz < self.g.oz || nx >= self.g.ox + self.g.sx || nz >= self.g.oz + self.g.sz { continue; }
            if self.col_next[self.col(nx, nz)] < y { return false; }
        } }
        true
    }

    pub fn set_next(&mut self, x: i32, z: i32, y: i32) {
        let c0 = self.col(x, z);
        let old = self.col_next[c0];
        self.col_next[c0] = y;
        if (old == NONE) != (y == NONE) {
            let ti = (((z - self.g.oz) >> 3) * self.tiles_x + ((x - self.g.ox) >> 3)) as usize;
            self.tile_pending[ti] += if y == NONE { -1 } else { 1 };
        }
    }

    /// The allowed cell nearest to the bot, or -1.
    fn pick_next(&mut self) -> i32 {
        let tb = t();
        let bx = self.g.ox.max((self.g.ox + self.g.sx - 1).min(self.cx()));
        let bz = self.g.oz.max((self.g.oz + self.g.sz - 1).min(self.cz()));
        let by = self.cy();
        let (btx, btz) = ((bx - self.g.ox) >> 3, (bz - self.g.oz) >> 3);
        let mut best: i32 = -1;
        let mut best_cost = f64::MAX;
        let mut any_cost = f64::MAX;
        let max_r = self.tiles_x.max(self.tiles_z);
        if let Some(wc) = self.watch {
            let (wx, wz) = (self.g.ox + wc[0], self.g.oz + wc[2]);
            if self.g.in_box(wx, self.g.oy, wz) {
                let cn = self.col_next[self.col(wx, wz)];
                let mut nb = String::new();
                for dz in -1..=1 { for dx in -1..=1 { let (nx, nz) = (wx + dx, wz + dz); if self.g.in_box(nx, self.g.oy, nz) { let v = self.col_next[self.col(nx, nz)]; nb += &format!(" {}", if v == NONE { "-".to_string() } else { (v - self.g.oy).to_string() }); } } }
                self.wlog(&format!("pickNext: watched column next={} neighbours:{} eligible={}", if cn == NONE { "-".to_string() } else { (cn - self.g.oy).to_string() }, nb, self.eligible(wx, wz)));
            }
        }
        self.carried.clear();
        for k in 0..36 { let st = self.c.pl.inv[k]; if st.count > 0 { self.carried.insert(st.item); } }
        for r in 0..=max_r {
            if best >= 0 && ((r - 1) * 8 + 1) as f64 > best_cost { break; }
            for dtz in -r..=r {
                let tz = btz + dtz;
                if tz < 0 || tz >= self.tiles_z { continue; }
                let step = if dtz == -r || dtz == r { 1 } else { 2 * r };
                let mut dtx = -r;
                while dtx <= r {
                    let tx = btx + dtx;
                    dtx += 1.max(step);
                    if tx < 0 || tx >= self.tiles_x || self.tile_pending[(tz * self.tiles_x + tx) as usize] == 0 { continue; }
                    let (x0, z0) = (self.g.ox + (tx << 3), self.g.oz + (tz << 3));
                    let (x1, z1) = ((x0 + 8).min(self.g.ox + self.g.sx), (z0 + 8).min(self.g.oz + self.g.sz));
                    for z in z0..z1 { for x in x0..x1 {
                        let y = self.col_next[self.col(x, z)];
                        if y == NONE || !self.eligible(x, z) { continue; }
                        let i = self.g.idx(x, y, z);
                        if self.blocked.contains(i as i32) && self.blocked.get(i as i32) == self.surroundings(i) { continue; }
                        let mut cost = (x - bx).abs().max((z - bz).abs()) as f64 + 0.4 * (y - by).abs() as f64;
                        let mut attached = false;
                        for d in 0..6 { if attached { break; } attached = self.g.get(x + DX[d], y + DY[d], z + DZ[d]) != 0; }
                        if !attached { cost += (60 + 2 * 0.max(y - by)) as f64; }
                        // ATTACHFIRST (m0, bridging): a cell with nothing to attach to but a cell of the build still to come
                        // beside or below it waits for that one
                        if !attached { let sw = crate::sw::sw(); if sw.attach_first && self.later_attach(x, y, z) { let ab = self.air_below(x, y, z); cost += if sw.attach_per > 0 { (sw.attach_per * ab) as f64 } else if ab >= sw.attach_minh { sw.attach_pen as f64 } else { 0.0 }; } }
                        if cost < any_cost { any_cost = cost; }
                        if !self.carried.contains(&tb.item[self.g.tgt[i] as usize]) { cost += 400.0; }
                        if cost < best_cost { best_cost = cost; best = i as i32; }
                    } }
                }
            }
        }
        if self.watch.is_some() && best >= 0 { let b = best as usize; self.wlog(&format!("pickNext -> {} {} cost {:.1}", self.rel(self.g.x_of(b), self.g.y_of(b), self.g.z_of(b)), t().name(self.g.tgt[b]), best_cost)); }
        self.sl_pick(best, best_cost, any_cost);
        best
    }

    fn work(&mut self, i: usize) {
        let (x, y, z) = (self.g.x_of(i), self.g.y_of(i), self.g.z_of(i));
        self.layer_now = y;
        if self.placed + self.broken != self.progress_mark { self.progress_mark = self.placed + self.broken; self.progress_tick = self.ticks; }
        if self.ticks - self.progress_tick > 4000 {
            self.progress_tick = self.ticks;
            self.skip(i, "stuck");
            let ny = self.scan_column(x, y + 1, z);
            self.set_next(x, z, ny);
            self.bad_stand.clear();
            return;
        }
        if self.watching(x, y, z) { self.wlog("work: doCell"); }
        if crate::rev::rev().a1 {
            self.monitor_exit();
            self.guard_health();
        }
        let mut r = self.do_cell(i);
        if self.watching(x, y, z) { self.wlog(&format!("work: doCell gave {r} (0 placed, 1 defer, 2 skip); plans={} planFails={} dbg stand/click/nav/pillar/pillarClick={}/{}/{}/{}/{}", self.plans, self.plan_fails, self.dbg_stand, self.dbg_click, self.dbg_nav, self.dbg_pillar, self.dbg_pillar_click)); }
        // (candidate `powerorder`) a part put off for its power goes to the put-off cells at once; its column goes on
        let power_wait = r == DEFER && (self.defer_why == POWER_WHY || self.defer_why == PL_WHY);
        self.reconcile();
        if r == PLACED && self.needs(i) { r = DEFER; }
        if r == DEFER {
            if power_wait || self.tries.add_to(i as i32, 1) >= 12 {
                self.deferred.add(i as i32);
                self.blocked.remove(i as i32);
                let ny = self.scan_column(x, y + 1, z);
                self.set_next(x, z, ny);
            } else {
                let s = self.surroundings(i);
                self.blocked.put(i as i32, s);
            }
            return;
        }
        self.blocked.remove(i as i32);
        let ny = self.scan_column(x, y + 1, z);
        self.set_next(x, z, ny);
        self.doors_ready();
        if r == PLACED && !self.deferred.is_empty() {
            for d in 0..6 {
                let (nx, ny, nz) = (x + DX[d], y + DY[d], z + DZ[d]);
                if !self.g.inside(nx, ny, nz) { continue; }
                let n = self.g.idx(nx, ny, nz);
                if self.deferred.contains(n as i32) && self.needs(n) && !self.is_late(n) && self.count(t().item[self.g.tgt[n] as usize]) > 0 && self.do_cell(n) != DEFER { self.deferred.remove(n as i32); }
            }
        }
    }

    fn doors_ready(&mut self) {
        while let Some(pc) = self.door_events.pop() {
            let Some(waiters) = self.door_waiters.get(&pc).cloned() else { continue };
            if self.needs(pc as usize) { continue; }
            for n in waiters {
                let nu = n as usize;
                if !self.deferred.contains(n) || !self.needs(nu) || self.is_late(nu) || self.waits_for_door(nu) { continue; }
                self.deferred.remove(n);
                let (wx, wz, wy) = (self.g.x_of(nu), self.g.z_of(nu), self.g.y_of(nu));
                let cur = self.col_next[self.col(wx, wz)];
                if cur == NONE || cur > wy { self.set_next(wx, wz, wy); }
            }
        }
    }

    /// The safety invariant, sampled: from where the bot stands there is a way back to the chests (2 = with what
    /// stands, 1 = with new scaffolding, 0 = none). Counts episodes of "none" and when the first began.
    fn monitor_exit(&mut self) {
        let (cx, cy, cz) = (self.cx(), self.cy(), self.cz());
        if !crate::rev::rev().monitor || self.ticks - self.last_monitor < 600 || !self.c.on_ground() || !self.g.inside(cx, cy, cz) || self.g.stand16(cx, cy, cz) < 0 { return; }
        self.last_monitor = self.ticks;
        let tc = self.trap_checks as i32;
        let level = self.exit_level(cx, cy, cz);
        self.trap_checks = tc as i64;
        self.exit_samples[level as usize] += 1;
        let shut = level == 0;
        if shut && !self.was_shut { self.shut_episodes += 1; if self.first_shut == 0 { self.first_shut = self.ticks; } }
        self.was_shut = shut;
    }

    /// Hurt (a magma floor, a brush with a campfire): get off whatever does it and wait until the damage has mended
    /// (the world is peaceful: health comes back by itself).
    pub(super) fn guard_health(&mut self) { let _tg = super::nav::tag("guard_health");
        { let sw = crate::sw::sw(); if sw.eat || sw.sleep || sw.hut_night || sw.torches { self.survival_care(); } }
        if crate::sw::sw().snow_dig && !self.c.dead() { self.snow_escape(); }
        if self.c.pl.health >= 10.0 || self.c.pl.health <= 0.0 { return; }
        self.retreats += 1;
        if self.verbose && self.retreats <= 5 { self.log(&format!("hurt (health {:?}): stepping aside to recover", self.c.pl.health)); }
        if !self.rope.is_empty() { self.undo_rope(); }
        let (bx, by, bz) = (self.cx(), self.cy(), self.cz());
        if !self.safe_spot(bx, by, bz) {
            let mut best: i32 = -1;
            let mut best_d = i32::MAX;
            for dy in -3..=3i32 { for dz in -8..=8i32 { for dx in -8..=8i32 {
                let (x, y, z) = (bx + dx, by + dy, bz + dz);
                if !self.g.inside(x, y, z) || !self.safe_spot(x, y, z) { continue; }
                let d = dx.abs() + dz.abs() + 2 * dy.abs();
                if d < best_d && (d < 6 || { let n = self.try_count; self.try_count += 1; n < 40 }) && self.search(x, y, z, 800) && self.nav.scaffold_moves == 0 && self.nav.tower_moves == 0 { best_d = d; best = self.g.idx(x, y, z) as i32; }
            } } }
            self.try_count = 0;
            if best >= 0 && { let b = best as usize; self.search(self.g.x_of(b), self.g.y_of(b), self.g.z_of(b), 800) } { self.travel(); }
        }
        // candidate magmasneak: no safe spot was reached and the bot still stands on the hot floor - crouch while it
        // waits (a sneaking player takes no harm from magma), instead of standing on it until the wait kills it
        let crouch = crate::rev::rev().magma_sneak && crate::ckpt::armed(self.ticks) && !self.hold_sneak
            && { let (x, y, z) = (self.cx(), self.cy(), self.cz()); hot(self.g.get(x, y - 1, z)) || hot(self.g.get(x, y, z)) };
        if crouch { self.c.sneak(true); }
        let mut n = 0;
        while n < 500 && self.c.pl.health < 18.0 && self.c.pl.health > 0.0 { self.tick(); n += 1; }
        if crouch { self.c.sneak(false); }
    }

    fn safe_spot(&self, x: i32, y: i32, z: i32) -> bool {
        if self.g.stand16(x, y, z) < 0 { return false; }
        !hot(self.g.get(x, y - 1, z)) && !hot(self.g.get(x, y, z))
    }

    pub fn surroundings(&self, i: usize) -> i32 {
        let (x, y, z) = (self.g.x_of(i), self.g.y_of(i), self.g.z_of(i));
        let mut h: i32 = 17;
        let g = &self.g;
        if x > g.x0 && x < g.x0 + g.nx - 1 && y > g.y0 && y < g.y0 + g.ny - 1 && z > g.z0 && z < g.z0 + g.nz - 1 {
            // all 27 cells are inside: read the grid and the scaffold bit of the mirror directly
            let pi = g.pidx(x, y, z) as isize;
            let (sy, sz) = ((g.nx * g.nz) as isize, g.nx as isize);
            for dy in -1..=1isize { for dz in -1..=1isize {
                let row = (i as isize + dy * sy + dz * sz) as usize;
                let prow = pi + dy * g.pys as isize + dz * g.pzs as isize;
                for dx in -1..=1isize {
                    let v = if g.nv((prow + dx * g.pxs as isize) as usize) & super::grid::N_SCAF != 0 { 0 } else { g.cur[(row as isize + dx) as usize] as i32 };
                    h = h.wrapping_mul(31).wrapping_add(v);
                }
            } }
            return h;
        }
        for dy in -1..=1 { for dz in -1..=1 { for dx in -1..=1 {
            let (nx, ny, nz) = (x + dx, y + dy, z + dz);
            let v = if self.g.inside(nx, ny, nz) && self.scaffold.contains(self.g.idx(nx, ny, nz) as i32) { 0 } else { self.g.get(nx, ny, nz) as i32 };
            h = h.wrapping_mul(31).wrapping_add(v);
        } } }
        h
    }

    pub fn do_cell(&mut self, i: usize) -> i32 {
        self.hang_retry = self.hang_seen.contains(&(i as i32));
        self.sd_cell_begin(i);
        self.sl_cell(i);
        self.fd_cell(i, true, false);
        let r = self.do_cell_inner(i);
        self.fd_cell(i, false, r == PLACED);
        self.sd_cell_end(r == PLACED);
        self.hang_retry = false;
        if r == PLACED { self.cells_placed += 1; self.sl_placed(i, 'd'); }
        if self.causes.is_some() {
            let (why, ticks) = (self.defer_why, self.ticks);
            let c = self.causes.as_mut().unwrap();
            if r == DEFER { c.defer.insert(i as i32, why); c.first.entry(i as i32).or_insert(ticks); } else if r == PLACED { c.placed.insert(i as i32); }
        }
        r
    }
    fn do_cell_inner(&mut self, i: usize) -> i32 {
        let tb = t();
        if self.waits_for_door(i) { self.defer_why = "door order"; return DEFER; }
        if self.pl_holds(i) { self.defer_why = PL_WHY; return DEFER; }
        self.check_scaffold();
        let (x, y, z) = (self.g.x_of(i), self.g.y_of(i), self.g.z_of(i));
        // (q-improve/q3c: drops are picked up only where the supply is finite)
        if crate::sw::sw().stage >= 1 { self.reclaim_loose(); self.collect_drops(0, false); }
        self.ask_for_loose(y);
        let tg = self.g.tgt[i];
        let sp = self.spec(tg);
        if !sp.placeable { self.skip(i, &format!("cannot be placed by hand: {}", tb.binfo(tg).name)); return SKIP; }
        // FLOOD_SEAL: water in the cell under a cell of the bottom layer (a dip below the floor the water ran into) is
        // filled with a loose block first: the bottom layer needs a face there, and the bot a floor (it stays: outside the box)
        let flood_seal = crate::sw::sw().flood_seal;
        if flood_seal && y == self.g.oy && self.g.inside(x, y - 1, z) && super::surv::water(self.g.get(x, y - 1, z)) && self.count(self.scaffold_item) > 0 && self.cl.fill_tried.insert(self.g.idx(x, y - 1, z) as i32) {
            // (the ground changed: a way to the chests may be there now)
            let ss = self.scaffold_state;
            let ssp = self.spec(ss);
            if self.attempt(x, y - 1, z, ss, &ssp, false) == PLACED { self.cl.flood_fills += 1; self.stranded = false; if self.verbose { self.log(&format!("flood fill {}", self.rel(x, y - 1, z))); } }
            else { self.cl.flood_fill_fails += 1; }
        }
        let w = self.g.cur[i];
        if w != 0 && !(flood_seal && super::surv::water(w)) {
            if self.scaffold.contains(i as i32) {
                let kept = self.kept_for_exit;
                if !self.remove_scaffold(i) {
                    if self.kept_for_exit > kept { self.defer_why = "own way out stands in the cell"; return DEFER; }
                    self.skip(i, "scaffold in the way"); if !self.depot && super::client::retry_scaf() { self.cl.skip_scaffold.add(i as i32); } return SKIP;
                }
            }
            else if sp.multi && same_block(w, tg) { self.defer_why = "top-up failed"; return if self.top_up(x, y, z, tg, &sp) { PLACED } else { DEFER }; }
            else if sp.content != 0 && w == sp.first {
                // (candidate "pots") the pot stands empty and the bot has no plant for it: a trip for the plant
                if crate::cand::on("pots") && crate::ckpt::armed(self.ticks) && self.count(sp.content) == 0 && self.in_depot(sp.content) > 0 && !self.stranded {
                    self.must_fetch = sp.content; self.fetch_few = true;
                    self.restock(y);
                    self.must_fetch = 0; self.fetch_few = false;
                }
                self.fill_pot(x, y, z, tg, &sp); if self.matches(self.g.get(x, y, z), tg) { return PLACED; } self.skip(i, "pot could not be filled"); return SKIP; }
            else if tb.loose[w as usize] == tb.loose[tg as usize] {
                let mut attempt = 0;
                while attempt < 4 && !self.matches(self.g.get(x, y, z), tg) {
                    attempt += 1;
                    if !self.c.on_ground() { self.settle(); }
                    if !self.aim_gate(x, y, z, tg) {
                        // (GATE_FACE: the stance is planned with the gate's look directions)
                        self.mi.aim_dirs = super::mi::gate_dirs(self.g.get(x, y, z), tg);
                        let st = self.plan_stance(x, y, z, None, true);
                        self.mi.aim_dirs = 0xF;
                        let Some(st) = st else { break };
                        if !self.go_to(&st) { break; }
                        if !self.aim_gate(x, y, z, tg) { self.bad_stand.insert(self.g.idx_raw(st.x, st.y, st.z)); continue; }
                    }
                    self.adjust(x, y, z, tg);
                }
                if self.matches(self.g.get(x, y, z), tg) { return PLACED; }
                self.skip(i, "could not be set right"); return SKIP;
            }
            // (CELLCLEAR) a target cell held by a block that can be broken by hand in reasonable time: cleared, placed below
            else if crate::sw::sw().cell_clear && cell_clearable(w) && self.clear_cell(i) && self.g.cur[i] == 0 { self.cl.cell_cleared += 1; }
            else { self.skip(i, "occupied by another block"); return SKIP; }
        }
        if self.power_order() && !self.power_forced.contains(&(i as i32)) && self.power_waits(i)
            && rules::redstone::power_state(&self.c.w, tg, crate::geom::p(x, y, z)).is_some_and(|(shown, now)| shown != now && (now || !power_bit(4))) {
            self.power_wait.insert(i as i32);
            self.defer_why = POWER_WHY; return DEFER;
        }
        // (LOOSE_ALL: the loose blocks carried are all kinds together; one kind on a depot site)
        let loose_now = if super::client::loose_all() { self.loose_carried() } else { self.count(self.scaffold_item) };
        let qi = crate::sw::sw().stage >= 1;
        if qi && loose_now < 12 && !self.stranded { let _ = self.loose_in_stock(); }   // (askLow: no one to ask; looseInStock may latch PICKUP)
        if self.count(sp.item) == 0 || (loose_now < 12 && !self.stranded && (!qi || self.loose_in_stock())) {
            // (FLOOD_SEAL: stuck in water - drained, the way is tried again at once)
            if flood_seal && self.stranded && self.count(sp.item) == 0 && self.unstrand_due() { self.cl.last_unstrand = Some(self.ticks); self.unstrand(); }
            if self.stranded && self.count(sp.item) == 0 && self.ticks - self.stranded_tick < 1200 { self.defer_why = "stranded"; return DEFER; }
            // (candidate "trips", rule a) the chests are known to hold none of it and the bot has none: no trip for it
            if (crate::cand::on("trips") || crate::cand::on("trips_a")) && crate::ckpt::armed(self.ticks) && self.count(sp.item) == 0 && self.in_depot(sp.item) == 0
                && (self.stranded || self.count(self.scaffold_item) >= 12 || self.in_depot(self.scaffold_item) == 0) {
                self.skip(i, "out of stock"); return SKIP;
            }
            self.must_fetch = sp.item;
            // (candidate "pots") a trip for a pot brings its plant as well
            if crate::cand::on("pots") && crate::ckpt::armed(self.ticks) { self.must_fetch_extra = sp.content; }
            self.restock(y);
            self.must_fetch = 0;
            self.must_fetch_extra = 0;
            if qi && self.count(sp.item) == 0 && !self.stranded { self.mi.last_collect = self.mi.last_collect.min(self.ticks - 100); self.collect_drops(sp.item, false); }
            if self.count(sp.item) == 0 {
                self.skip(i, if self.stranded { "stranded without material" } else { "out of stock" }); return SKIP;
            }
        }
        if !self.clear_below(x, y, z) && self.no_roofing { self.defer_why = "scaffold below"; return DEFER; }
        if tb.scaffolding[tg as usize] {
            let mut held = false;
            let below = self.g.get(x, y - 1, z) as usize;
            let mine_below = self.g.inside(x, y - 1, z) && self.scaffold.contains(self.g.idx(x, y - 1, z) as i32);
            if !mine_below && (tb.scaffolding[below] || tb.sturdy_top[below]) { held = true; }
            for d in 0..4 {
                if held { break; }
                let (nx, nz) = (x + DXH[d], z + DZH[d]);
                held = self.g.is_tower(nx, y, nz) && !self.scaffold.contains(self.g.idx_raw(nx, y, nz));
            }
            if !held { self.defer_why = "target scaffolding unsupported"; return DEFER; }
        }
        if kind_of(tg) == Kind::TntBlock && rules::has_neighbor_signal(&self.c.w, crate::geom::p(x, y, z)) {
            self.skip(i, "would be set off"); return SKIP;
        }
        if tb.gravity[tg as usize] {
            let below = self.g.get(x, y - 1, z) as usize;
            // (candidate `gravfree`, E's oracle study: the game holds a falling block on anything that is not air, fire, a
            // fluid or replaceable - `FallingBlock.isFree` - so a walk-through block such as string or a rail holds it too)
            if below == 0 || (crate::bot::surv::wt()[below] && !(crate::cand::on("gravfree") && crate::ckpt::armed(self.ticks))) || tb.replaceable[below] || (self.g.inside(x, y - 1, z) && self.scaffold.contains(self.g.idx(x, y - 1, z) as i32)) { self.defer_why = "gravity block without support"; return DEFER; }
        }
        // GATE_PLACE (q3c): an open fence gate goes in already facing the target's way
        let gate_cell = crate::sw::sw().gate_place && super::mi::fence_gate(tg) && !tb.closed_gate[tg as usize] && super::mi::gate_dir(tg) >= 0 && !self.mi.gate_loose.contains(&(i as i32));
        let mut r = self.attempt(x, y, z, tg, &sp, true);
        if r == DEFER && self.defer_why == "no face to click from anywhere" { self.hang_seen.insert(i as i32); }
        if gate_cell && r == DEFER {
            // (from beside a gate against a wall only a spot off the middle of a block will do)
            if self.place_close(x, y, z, tg, &sp) { self.from_close += 1; self.mi.gate_close += 1; r = PLACED; }
            else if !self.main_done { self.defer_why = "gate: no click that gives its facing yet"; return DEFER; }
        }
        // (the last resorts below wait until everything else stands: see place_helper)
        let no_face = crate::rev::rev().a1 && self.main_done && r == DEFER && self.defer_why == "no face to click from anywhere";
        if r == DEFER {
            // no face to click that gives the wanted state: lend it one with a temporary block, then take that away
            // From `close` on, once everything else stands (no_face): with the helper in place also the fine search
            // of place_close - spots off the middle of a block, sneaking or not - and if this helper gives nothing,
            // the next side of the cell gets one. (An observer whose back is built up: only a helper on one
            // particular side, seen from one particular spot, gives the click that makes it look the right way.)
            let wide = crate::rev::rev().close;
            self.helper_skip = 0;
            loop {
                let helper = self.place_helper(x, y, z, &sp);
                if helper < 0 { break; }
                let base = self.helper_base;
                let dir = self.helper_dir;
                self.helper_cell = helper;
                r = self.attempt(x, y, z, tg, &sp, false);
                if wide && no_face && r == DEFER {
                    self.close_failed.remove(&(i as i32));
                    if self.place_close(x, y, z, tg, &sp) { self.from_close += 1; self.helped_close += 1; r = PLACED; }
                }
                self.helper_cell = -1;
                self.must_remove = true;
                self.remove_scaffold(helper as usize);
                if base >= 0 { self.remove_scaffold(base as usize); }
                self.must_remove = false;
                if r == PLACED { self.helped += 1; if base >= 0 { self.chained += 1; } }
                if !(wide && no_face) || r != DEFER || dir < 0 { break; }
                self.helper_skip |= 1 << dir;
            }
            self.helper_skip = 0;
        }
        // still nowhere to click from: from inside the cell itself, if the thing is thin enough to stand beside
        if r == DEFER && no_face && self.place_from_inside(x, y, z, tg, &sp) { self.from_inside += 1; r = PLACED; }
        // ... or from right beside it, off the middle of the block and sneaking (things that want a steep view)
        if r == DEFER && no_face && self.place_close(x, y, z, tg, &sp) { self.from_close += 1; r = PLACED; }
        if gate_cell && r == PLACED { self.mi.gate_strict_placed += 1; }
        if gate_cell && r != PLACED && self.main_done {
            // nowhere to give it its facing from: either way round, as before
            self.mi.gate_loose.insert(i as i32);
            self.mi.gate_loose_fallback += 1;
            r = self.attempt(x, y, z, tg, &sp, true);
        }
        r
    }

    /// Tries to place the cell from here or from a planned stance.
    pub fn attempt(&mut self, x: i32, y: i32, z: i32, tg: u16, sp: &Spec, may_escape: bool) -> i32 {
        self.want_held = sp.item;
        self.seal_refused = false;
        // (FLOOD_SEAL) the cell is where the bot wades in water it cannot jump out of: placing it from inside (a jump and a
        // block under the feet) fails there - the water is drained first
        if crate::sw::sw().flood_seal && self.body_in(x, y, z) && super::surv::wade_deep(self.g.get(self.cx(), self.cy(), self.cz())) && self.unstrand_due() { self.cl.last_unstrand = Some(self.ticks); self.unstrand(); }
        if self.body_in(x, y, z) {
            if self.self_place(x, y, z, tg, sp) { return PLACED; }
        } else if self.place_from_here(x, y, z, tg, sp) { return PLACED; }
        let r = self.attempt_stances(x, y, z, tg, sp, may_escape);
        self.avoid_seal = 0;
        r
    }

    fn attempt_stances(&mut self, x: i32, y: i32, z: i32, tg: u16, sp: &Spec, may_escape: bool) -> i32 {
        for _attempt in 0..3 {
            self.avoid_seal = if self.seal_refused && !self.accept_traps { sp.first } else { 0 };
            let mut st = self.plan_stance(x, y, z, Some(sp), false);
            if may_escape && st.is_none() && self.dbg_click + self.dbg_pillar_click > 0 && self.dbg_nav == 0 && self.g.stand16(self.cx(), self.cy(), self.cz()) > 0 && { let b = self.escape_budget; self.escape_budget -= 1; b > 0 } && self.escape_from_half_floor() {
                self.unreachable.clear();
                st = self.plan_stance(x, y, z, Some(sp), false);
            }
            // candidate `hdfar` (in the repair pass): no place to stand sees a face for the cell, and every column
            // that could have been put up near it would have stood on a carpet - a lamp hung on a fence arm over a
            // carpeted floor, thirteen cells of a sixteen-cell section waiting on the first of them. The carpet
            // comes out (as a cell the bot broke: a column may stand in its place, and it is put back with the
            // other put-off cells once the column is gone), and the plan is made again. Only a carpet without
            // which there is a plan (asked first, in thought), and of which the chests hold one in reserve - the
            // first run took out 22 for cells that had no face either way and could put back 4. Of the three
            // nearest columns. Screened: the build it was written for passes (missing 28 -> 17).
            if st.is_none() && !self.thin_floor.is_empty() && self.in_repair && !self.mend_only && crate::cand::on("hdfar") && crate::ckpt::armed(self.ticks) {
                let floors = std::mem::take(&mut self.thin_floor);
                for &c in floors.iter().take(3) {
                    let cu = c as usize;
                    let w = self.g.cur[cu];
                    if w == 0 || self.g.tgt[cu] != w || self.scaffold.contains(c) || self.spare(t().item[w as usize]) <= 0 { continue; }
                    let was_broken = self.broken_out.contains(&c);
                    self.g.put(cu, 0);
                    self.broken_out.insert(c);
                    self.unreachable.clear();
                    let would = self.plan_stance(x, y, z, Some(sp), false).is_some();
                    self.g.put(cu, w);
                    if !was_broken { self.broken_out.remove(&c); }
                    self.unreachable.clear();
                    if !would { continue; }
                    let gone = self.take_out(cu);
                    self.undo_rope();
                    if self.verbose { self.log(&format!("thin floor {} {} taken out for a column to {}: {}", self.rel(self.g.x_of(cu), self.g.y_of(cu), self.g.z_of(cu)), t().name(w), self.rel(x, y, z), if gone { "ok" } else { "FAILED" })); }
                    if !gone { continue; }
                    self.spent(w);
                    self.note_broken(cu);
                    self.unreachable.clear();
                    self.bad_stand.clear();
                    self.want_held = sp.item;
                    st = self.plan_stance(x, y, z, Some(sp), false);
                    if st.is_some() { break; }
                }
            }
            if may_escape && st.is_none() && self.dbg_click + self.dbg_pillar_click > 0 && self.dbg_nav == 0 {
                self.shut_in += 1;
                if self.shut_in == 3 { self.unreachable.clear(); st = self.plan_stance(x, y, z, Some(sp), false); }
            } else if st.is_some() { self.shut_in = 0; }
            // (FLOOD_SEAL) in water with no way anywhere: drained, the stance is looked for again
            if st.is_none() && crate::sw::sw().flood_seal && self.unstrand_due() && super::surv::water(self.g.get(self.cx(), self.cy(), self.cz())) {
                self.cl.last_unstrand = Some(self.ticks);
                if self.unstrand() { st = self.plan_stance(x, y, z, Some(sp), false); }
            }
            let Some(st) = st else {
                self.plan_fails += 1;
                self.defer_why = if self.seal_refused { "would shut the bot in" } else if self.dbg_click + self.dbg_pillar_click == 0 { "no face to click from anywhere" } else if self.dbg_cut > 0 { "no way to a spot (a search was cut short)" } else if self.dbg_unsafe > 0 && self.dbg_dry == 0 { "no way to a spot (unsafe)" } else { "no way to a spot (all searches ran dry)" };
                return DEFER;
            };
            let gone = !self.go_to(&st);
            // (m0 CLIMB_SWEEP, finite supply only: placed on the way up)
            let sw = crate::sw::sw();
            if sw.climb_sweep && (self.finite_supply() || sw.climb_sweep_depot) && self.matches(self.g.get(x, y, z), tg) { self.bad_stand.clear(); self.end_lean(); return PLACED; }
            if gone { self.replans += 1; self.bad_stand.insert(self.g.idx_raw(st.x, st.y, st.z)); self.defer_why = "could not get to the spot"; continue; }
            if self.body_in(x, y, z) { if self.self_place(x, y, z, tg, sp) { self.bad_stand.clear(); return PLACED; } }
            else if self.place_from_here(x, y, z, tg, sp) { self.bad_stand.clear(); self.end_lean(); return PLACED; }
            self.end_lean();
            self.bad_stand.insert(self.g.idx_raw(st.x, st.y, st.z) ^ (if st.lean >= 0 { (st.lean + 1) << 28 } else { 0 }));
            self.defer_why = if self.seal_refused { "would shut the bot in" } else { "click failed at the spot" };
        }
        DEFER
    }

    /// Anything that turned up where it does not belong and is not known scaffolding is treated like scaffolding from now on.
    pub fn reconcile(&mut self) {
        let tb = t();
        if !self.changed_again.is_empty() {
            let ca = std::mem::take(&mut self.changed_again);
            for &i in &ca { if self.needs(i as usize) && !self.skipped[i as usize] { self.deferred.add(i); } }
        }
        if self.appeared.is_empty() { return; }
        let ap = std::mem::take(&mut self.appeared);
        for &i in &ap {
            let iu = i as usize;
            let w = self.g.cur[iu];
            if w == 0 || self.scaffold.contains(i) { continue; }
            let (x, y, z) = (self.g.x_of(iu), self.g.y_of(iu), self.g.z_of(iu));
            if y < self.g.oy { continue; }
            // (survival) STRAY_BOX: outside the box a change the bot did not make is the world's own (leaves updating
            // their distance, vines growing, snow): not the bot's to take down
            if crate::sw::sw().stray_box && !self.g.in_box(x, y, z) { continue; }
            let tg = self.g.tgt[iu];
            let wrong = !tb.technical[w as usize] && !tb.secondary[w as usize]
                && (if tg == 0 { !self.is_supply_chest(x, y, z) } else { !same_kind(w, tg) && !same_family(w, tg) && w != self.spec(tg).first });
            if !wrong { continue; }
            self.strays += 1;
            if self.verbose && self.strays < 20 { self.log(&format!("STRAY {} at {} (target {})", tb.name(w), self.rel(x, y, z), tb.name(tg))); }
            self.scaffold.add(i);
            self.g.set_nav_flag(iu, super::grid::N_SCAF, true);
            let c = self.col(x, z);
            self.scaffold_in_column[c] += 1;
        }
    }
}

// ------------------------------------------------------------------ (survival) eating, tools, the night (7255be7)
impl Bot {
    /// (survival) Builder.careNow: what the runner calls after a respawn - eat / sleep if due.
    pub fn care_now(&mut self) { let sw = crate::sw::sw(); if sw.eat || sw.sleep { self.survival_care(); } }

    /// (SLEEP) Builder.careHook (BuildState.careHook, empty there): from every route search - at nightfall, once a night,
    /// when standing on the ground and not on a rope of temporary blocks, the trip to the bed.
    pub fn care_hook(&mut self) {
        let sw = crate::sw::sw();
        // (surv2 FLEE: hurt with hostiles near, into the walled hut)
        if sw.flee && !self.cl.in_care && self.cl.bed.is_some() && self.cl.hut.is_some() && self.flee_due() { self.cl.in_care = true; self.hide_in_hut(false); self.cl.in_care = false; return; }
        if !(sw.sleep || sw.hut_night) || self.cl.in_care || self.cl.bed.is_none() { return; }
        if !self.night() { self.cl.night_done = false; return; }
        if self.cl.night_done || !self.c.on_ground() || !self.rope.is_empty() { return; }
        self.survival_care();
    }

    /// Builder.survivalCare (an OutOfTime inside leaves `in_care` set: the run's segment is over then, and its bot with it)
    pub fn survival_care(&mut self) {
        if self.c.dead() || self.cl.in_care { return; }
        self.cl.in_care = true;
        self.survival_care0();
        self.cl.in_care = false;
    }
    fn survival_care0(&mut self) {
        let sw = crate::sw::sw();
        if sw.eat && !self.cl.foods.is_empty() && (self.c.food() <= 14 || (self.c.food() < 20 && self.c.health() < 14.0)) { self.eat(); }
        if sw.torches && self.cl.torch_item.is_some() { self.torch_here(); }
        if sw.flee && self.cl.bed.is_some() && self.cl.hut.is_some() && self.flee_due() { self.hide_in_hut(false); }
        if sw.sleep && self.cl.bed.is_some() && self.night() && !self.cl.night_done { self.cl.night_done = true; self.sleep_trip(); }
        else if sw.hut_night && self.cl.bed.is_some() && self.cl.hut.is_some() && self.night() && !self.cl.night_done { self.cl.night_done = true; self.hut_night(); }
        if (sw.sleep || sw.hut_night) && !self.night() { self.cl.night_done = false; }
    }

    /// Builder.night: dark outside (day time 12542 .. 23459) or thundering.
    pub fn night(&self) -> bool { let t = self.c.day_time(); (12542..23460).contains(&t) || self.c.thunder() }

    /// (EAT) Builder.eat: the first food carried, in hand, eaten looking straight up (the use click hits no block).
    pub fn eat(&mut self) {
        let mut food: i32 = -1;
        let mut i = 0;
        while i < 36 && food < 0 { let s = self.c.pl.inv[i]; if s.count > 0 && self.cl.foods.contains(&s.item) { food = s.item as i32; } i += 1; }
        if food < 0 || !self.c.on_ground() || !self.hold(food as u16) { return; }
        self.cl.meals += 1;
        let before = self.c.food();
        self.c.release_keys();
        self.c.allow_item_use(true);
        let yaw = self.c.yaw();
        self.c.look(yaw, -90.0);
        self.c.hold_use(true);
        let mut t = 0;
        while t < 45 && self.c.food() <= before && !self.c.dead() { self.tick(); t += 1; }
        self.c.hold_use(false);
        self.tick();
        self.c.allow_item_use(false);
    }

    /// (SLEEP) Builder.sleepTrip: to the bed (after taking its own way down); sleeps, or waits beside it until morning.
    pub fn sleep_trip(&mut self) {
        if !self.rope.is_empty() { self.undo_rope(); }
        let bed = self.cl.bed.unwrap();
        let (sx, sy, sz) = (bed[3], bed[4], bed[5]);
        let t0 = self.ticks;
        if !(self.cx() == sx && self.cy() == sy && self.cz() == sz) && !(self.search(sx, sy, sz, 20000) && self.travel()) {
            if self.verbose { self.log("night: no way to the bed"); }
            return;
        }
        let mut tries = 0;
        while self.night() && !self.c.dead() && tries < 200 {
            if !self.c.sleeping() {
                self.look_at(bed[0] as f64 + 0.5, bed[1] as f64 + 0.3, bed[2] as f64 + 0.5);
                self.tick();
                self.c.click_use();
                self.tick();
            }
            if self.c.sleeping() { self.cl.sleeps += 1; while self.c.sleeping() && !self.c.dead() { self.tick(); } }
            else { let mut w = 0; while w < 100 && self.night() { self.tick(); w += 1; } self.cl.night_waits += 1; }
            if crate::sw::sw().eat && !self.cl.foods.is_empty() && self.c.food() <= 14 { self.eat(); }
            tries += 1;
        }
        self.cl.night_ticks += self.ticks - t0;
    }
}

/// (CELLCLEAR) Builder.cellClearable: a block that can be broken by hand in reasonable time (hardness 0..3, no fluid,
/// technical or secondary block)
fn cell_clearable(w: u16) -> bool {
    let tb = t();
    if tb.fluid[w as usize] || tb.technical[w as usize] || tb.secondary[w as usize] { return false; }
    let h = tb.destroy_time[w as usize];
    (0.0..=3.0f32).contains(&h)
}

// ------------------------------------------------------------------ (survival round 2, 8322467) the hut at night, flight,
// torches, FLOOD_SEAL
impl Bot {
    /// (MCB_RECOVER, the survival runner after a death) Builder.walkTo: walks to (x, y, z) without temporary blocks; true if there.
    pub fn walk_to(&mut self, x: i32, y: i32, z: i32, max_expand: i32) -> bool {
        if self.cx() == x && self.cy() == y && self.cz() == z { return true; }
        let old = self.no_scaffold_nav;
        self.no_scaffold_nav = true;
        let ok = self.search(x, y, z, max_expand) && self.travel();
        self.no_scaffold_nav = old;
        ok
    }

    /// (MCB_RECOVER) Builder.idle: stands still for n ticks (eats if due).
    pub fn idle(&mut self, n: i32) {
        self.c.release_keys();
        let mut i = 0;
        while i < n && !self.c.dead() { self.tick(); i += 1; }
        if crate::sw::sw().eat && !self.cl.foods.is_empty() && self.c.food() <= 14 { self.eat(); }
    }

    /// (FLEE) Builder.fleeDue: hurt below 12 with a hostile mob within 6 blocks (`Sim::hostiles_near`: the mob model).
    fn flee_due(&mut self) -> bool { self.c.health() < 12.0 && !self.c.dead() && self.c.hostiles_near(6.0) > 0 }

    /// (HUTNIGHT) Builder.hutNight
    fn hut_night(&mut self) { self.hide_in_hut(true); }

    /// (HUTNIGHT / FLEE) Builder.hideInHut: into the hut, doorway walled; night: until morning; flee: until healed and
    /// no hostile near (or 3000 ticks).
    fn hide_in_hut(&mut self, mut for_night: bool) {
        if !for_night { self.cl.flees += 1; }
        let f0 = self.ticks;
        if !self.rope.is_empty() { self.undo_rope(); }
        let h = self.cl.hut.unwrap();
        let (dx, dy, dz, sx, sy, sz) = (h[0], h[1], h[2], h[3], h[4], h[5]);
        let t0 = self.ticks;
        if !(self.cx() == sx && self.cy() == sy && self.cz() == sz) && !(self.search(sx, sy, sz, 20000) && self.travel()) { if self.verbose { self.log("night: no way into the hut"); } return; }
        if for_night { self.cl.hut_nights += 1; }
        let mut put = [false; 2];
        if self.count(self.scaffold_item) >= 2 { for k in 0..2 { put[k] = self.put_temp(dx, dy + k as i32, dz); } }
        let w0 = self.ticks;
        let sw = crate::sw::sw();
        while !self.c.dead() && (if for_night { self.night() } else { self.ticks - w0 < 3000 && (self.c.health() < 18.0 || self.c.hostiles_near(16.0) > 0) }) {
            let mut w = 0;
            while w < 100 && !self.c.dead() && (if for_night { self.night() } else { true }) { self.tick(); w += 1; }
            if sw.eat && !self.cl.foods.is_empty() && (self.c.food() <= 14 || (self.c.food() < 20 && self.c.health() < 14.0)) { self.eat(); }
            if !for_night && sw.hut_night && self.night() { for_night = true; }   // (a flight that runs into the night: stay)
        }
        for k in (0..2).rev() {
            if put[k] && self.g.get(dx, dy + k as i32, dz) != 0 {
                let e = self.c.eye();
                if self.find_break(dx, dy + k as i32, dz, e[0], e[1], e[2]) {
                    let cl = self.click.clone();
                    let bt = 40.max(self.break_ticks(self.g.get(dx, dy + k as i32, dz)) * 2);
                    self.break_block(dx, dy + k as i32, dz, cl.ax, cl.ay, cl.az, bt);
                }
            }
        }
        if for_night { self.cl.hut_ticks += self.ticks - t0; } else { self.cl.flee_ticks += self.ticks - f0; }
    }

    /// (TORCHES) Builder.torchHere: where the bot stands outside the box on a full floor that is not its own and the block
    /// light is under 8, a torch at its feet.
    fn torch_here(&mut self) {
        let Some(torch) = self.cl.torch_item else { return };
        if !self.c.on_ground() || self.count(torch) == 0 { return; }
        let (x, y, z) = (self.cx(), self.cy(), self.cz());
        if self.g.in_box(x, y, z) || !self.g.inside(x, y - 1, z) || self.g.get(x, y, z) != 0 || self.c.block_light(x, y, z) >= 8 { return; }
        let f = self.g.get(x, y - 1, z);
        let tb = t();
        if !tb.full_cube[f as usize] || self.scaffold.contains(self.g.idx(x, y - 1, z) as i32) || self.is_supply_chest(x, y - 1, z) || tb.interactive[f as usize] { return; }
        if !self.hold(torch) { return; }
        let yaw = self.c.yaw();
        self.c.look(yaw, 90.0);
        self.c.force_hit(crate::physics::Hit { pos: crate::geom::p(x, y - 1, z), face: 1, loc: [x as f64 + 0.5, y as f64, z as f64 + 0.5], inside: false });
        self.c.click_use();
        self.tick();
        if self.g.get(x, y, z) != 0 { self.cl.torches_placed += 1; }
    }

    /// (HUTNIGHT / FLEE) Builder.putTemp: a temporary (loose) block into cell (x,y,z) from where the bot stands; true if it went in.
    fn put_temp(&mut self, x: i32, y: i32, z: i32) -> bool {
        if self.g.get(x, y, z) != 0 || !self.hold(self.scaffold_item) { return false; }
        let e = self.c.eye();
        if !self.find_click(x, y, z, self.scaffold_state, None, e[0], e[1], e[2], false, 63) { return false; }
        let cl = self.click.clone();
        self.c.look(cl.yaw, cl.pitch);
        if cl.forced { self.c.force_hit(crate::physics::Hit { pos: crate::geom::p(cl.nx, cl.ny, cl.nz), face: cl.face as u8, loc: [cl.ax, cl.ay, cl.az], inside: false }); }
        self.c.click_use();
        self.tick();
        if self.g.get(x, y, z) == 0 { self.tick(); if self.g.get(x, y, z) == 0 { return false; } }
        self.placed += 1;
        self.ev_placed(x, y, z);
        self.add_scaffold(x, y, z);
        true
    }

    /// (FLOOD_SEAL) Builder.beforeBreak (Body.beforeBreak is empty): water beside or above a block of the box about to be
    /// broken gets a loose block each. (Only blocks of the box hold water back from it: outside, the bot breaks nothing but
    /// its own pieces, most of them put into water - taking them away gives the water back its cell.)
    pub(super) fn before_break(&mut self, x: i32, y: i32, z: i32, _before: u16) {
        if self.cl.sealing || !self.g.in_box(x, y, z) || self.cl.flood_seals > 600 { return; }
        let own_seal = self.cl.seal_cells.contains(&(self.g.idx(x, y, z) as i32));
        self.cl.sealing = true;
        for d in 0..6 {
            if super::DY[d] < 0 { continue; }   // (water does not rise into the cell from below)
            let (nx, ny, nz) = (x + super::DX[d], y + super::DY[d], z + super::DZ[d]);
            if !self.g.inside(nx, ny, nz) || !super::surv::water(self.g.get(nx, ny, nz)) { continue; }
            let in_box = self.g.in_box(nx, ny, nz);
            // (taking one of its own seals in the box away: only the water outside the box is shut off again)
            if own_seal && in_box { continue; }
            if self.seal_water(nx, ny, nz, in_box) { self.cl.flood_seals += 1; } else { self.cl.flood_seal_fails += 1; }
        }
        self.cl.sealing = false;
    }

    /// (FLOOD_SEAL) Builder.sealWater: a loose block into the water cell (x,y,z) from where the bot stands.
    fn seal_water(&mut self, x: i32, y: i32, z: i32, in_box: bool) -> bool {
        if self.count(self.scaffold_item) == 0 || self.body_in(x, y, z) { return false; }
        let ss = self.scaffold_state;
        let sp = self.spec(ss);
        if !self.try_place(x, y, z, ss, &sp) { return false; }
        if self.verbose { self.log(&format!("flood seal {}{}", self.rel(x, y, z), if in_box { " (in the box)" } else { "" })); }
        let i = self.g.idx(x, y, z) as i32;
        if in_box { self.add_scaffold(x, y, z); self.cl.seal_cells.insert(i); } else { self.cl.out_seals.insert(i); }
        true
    }

    /// (FLOOD_SEAL) `ticks - lastUnstrand > 200`
    pub(super) fn unstrand_due(&self) -> bool { self.ticks - self.cl.last_unstrand.unwrap_or(-1000) > 200 }

    /// (FLOOD_SEAL) Builder.unstrand (Supplies.unstrand returns false): the bot stands in water and cannot get to where it
    /// must (a 26.2 player does not climb a block out of water). Every water cell in reach at the feet and head level but
    /// its own gets a loose block; flowing water in its own cell then drains. A source there: a filled cell beside it is
    /// opened again, the bot steps into it and fills its old cell. True if the feet are dry at the end.
    pub fn unstrand(&mut self) -> bool {
        if !crate::sw::sw().flood_seal { return false; }
        let (x, y, z) = (self.cx(), self.cy(), self.cz());
        if !super::surv::water(self.g.get(x, y, z)) || self.count(self.scaffold_item) == 0 { return false; }
        if super::surv::water(self.g.get(x, y - 1, z)) || !self.g.inside(x, y, z) { return false; }   // (deep water: swimming)
        if self.verbose { self.log(&format!("unstrand: in water at {}", self.rel(x, y, z))); }
        self.cl.unstranding = true;
        let r = self.unstrand0(x, y, z);
        self.cl.unstranding = false;
        r
    }

    fn unstrand0(&mut self, mut x: i32, y: i32, mut z: i32) -> bool {
        use super::surv::{water, wt};
        let tb = t();
        for _round in 0..3 {
            for dy in [1, 0] { for dz in -3..=3 { for dx in -3..=3 {
                let (nx, ny, nz) = (x + dx, y + dy, z + dz);
                if (dx == 0 && dz == 0) || !self.g.inside(nx, ny, nz) || !water(self.g.get(nx, ny, nz)) { continue; }
                let ib = self.g.in_box(nx, ny, nz);
                if self.seal_water(nx, ny, nz, ib) { self.cl.flood_seals += 1; }
            } } }
            let mut k = 0;
            while k < 40 && water(self.g.get(x, y, z)) { self.tick(); k += 1; }
            if !water(self.g.get(x, y, z)) { self.cl.unstrands += 1; self.stranded = false; self.settle(); return true; }
            // a source under the bot: step aside into a neighbour it opens, then fill the old cell
            // (Java walks d = 0..3 of Body's six directions and skips the vertical ones: only z-1 and z+1 are tried)
            let mut moved = false;
            let mut d = 0;
            while d < 4 && !moved {
                let dd = d;
                d += 1;
                let (nx, nz) = (x + super::DX[dd], z + super::DZ[dd]);
                if super::DY[dd] != 0 { continue; }
                let (w, h) = (self.g.get(nx, y, nz), self.g.get(nx, y + 1, nz));
                if !wt()[h as usize] || self.g.stand16(nx, y, nz) != 0 && !(w != 0 && !wt()[w as usize]) { continue; }
                if w != 0 && !wt()[w as usize] {
                    // (only a loose block of its own, put there just now or before)
                    if tb.loose[w as usize] != tb.loose[self.scaffold_state as usize] { continue; }
                    let e = self.c.eye();
                    if !self.find_break(nx, y, nz, e[0], e[1], e[2]) { continue; }
                    let cl = self.click.clone();
                    if !self.break_block(nx, y, nz, cl.ax, cl.ay, cl.az, 80) { continue; }
                    if self.g.inside(nx, y, nz) { let i = self.g.idx(nx, y, nz); self.unmark_stray(i); self.cl.seal_cells.remove(&(i as i32)); self.cl.out_seals.remove(&(i as i32)); }
                }
                if self.g.stand16(nx, y, nz) < 0 { continue; }
                let mut k = 0;
                while k < 30 && !(self.cx() == nx && self.cz() == nz && (self.c.x() - nx as f64 - 0.5).abs() < 0.3 && (self.c.z() - nz as f64 - 0.5).abs() < 0.3) {
                    self.c.look(super::yaw_to(nx as f64 + 0.5 - self.c.x(), nz as f64 + 0.5 - self.c.z()), 30.0);
                    self.c.keys(true, false, false, false, false, false, false);
                    self.tick();
                    k += 1;
                }
                self.c.release_keys();
                self.tick();
                moved = self.cx() == nx && self.cz() == nz;
            }
            if !moved { break; }
            let (ox, oz) = (x, z);
            x = self.cx(); z = self.cz();
            if water(self.g.get(ox, y, oz)) { let ib = self.g.in_box(ox, y, oz); if self.seal_water(ox, y, oz, ib) { self.cl.flood_seals += 1; } }
        }
        self.cl.unstrand_fails += 1;
        if self.verbose { self.log(&format!("unstrand failed at {}", self.rel(self.cx(), self.cy(), self.cz()))); }
        !water(self.g.get(self.cx(), self.cy(), self.cz()))
    }
}
