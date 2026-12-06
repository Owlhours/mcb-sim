//! Getting about (the Java version's `Moves`): routes and walking them, doors, columns, pillars and bridges, leaning
//! over an edge, and the checks that keep the bot from going where it could not get out again.
use super::nav::{self, edge};
use super::state::{Bot, Stance};
use super::*;
use crate::kinds::Kind;
use crate::tables::*;
use crate::fasthash::FastMap;

/// MCSIM_EVMORE=1: the event log also gets every trap check (`W`) and every block change the bot is told of (`C`).
pub fn ev_more() -> bool {
    static V: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *V.get_or_init(|| std::env::var_os("MCSIM_EVMORE").is_some())
}

impl Bot {
    pub fn escape_from_half_floor(&mut self) -> bool {
        let tb = t();
        let (x, y, z) = (self.cx(), self.cy(), self.cz());
        if !self.c.on_ground() || self.g.stand16(x, y, z) <= 0 || self.count(self.scaffold_item) == 0 { return false; }
        for d in 0..4 {
            let (nx, nz) = (x + DXH[d], z + DZH[d]);
            if !self.g.inside(nx, y, nz) { continue; }
            let i = self.g.idx(nx, y, nz);
            let w = self.g.cur[i];
            if w == 0 || self.scaffold.contains(i as i32) || tb.interactive[w as usize] || tb.any_top[w as usize] > 9 { continue; }
            let bt = self.break_ticks(w);
            if !(0..=400).contains(&bt) { continue; }
            if !self.g.passable(nx, y + 1, nz) || !self.g.passable(nx, y + 2, nz) || !self.g.passable(x, y + 2, z) || !nav::flat_top(self.g.get(nx, y - 1, nz)) { continue; }
            let sp = self.spec(self.scaffold_state);
            self.settle();
            let e = self.c.eye();
            if !self.find_break(nx, y, nz, e[0], e[1], e[2]) { continue; }
            let cl = self.click.clone();
            if !self.break_block(nx, y, nz, cl.ax, cl.ay, cl.az, bt + 20) { continue; }
            self.escapes += 1;
            if self.g.tgt[i] != 0 { self.deferred.add(i as i32); }
            if !self.place_from_here(nx, y, nz, self.scaffold_state, &sp) { return false; }
            super::scafdiag::set_move("escape");
            self.add_scaffold(nx, y, nz);
            self.one = [nx, y + 1, nz];
            return self.follow_one();
        }
        false
    }

    /// Bits for the four sides by which the bot could leave cell (x,y,z); bit 4: head room to jump.
    pub fn exits(&self, x: i32, y: i32, z: i32) -> i32 {
        let mut h = self.g.stand16(x, y, z);
        if h < 0 { h = 0; }
        let head_up = self.g.passable(x, y + 2, z);
        let mut m = if head_up { 16 } else { 0 };
        for d in 0..4 {
            let (nx, nz) = (x + DXH[d], z + DZH[d]);
            let hl = self.g.stand16(nx, y, nz);
            if hl >= 0 { if hl - h <= 9 || (hl - h <= 19 && head_up) { m |= 1 << d; } continue; }
            let hu = if head_up { self.g.stand16(nx, y + 1, nz) } else { -1 };
            if hu >= 0 { if 16 + hu - h <= 19 { m |= 1 << d; } continue; }
            if self.g.passable(nx, y, nz) && self.g.passable(nx, y + 1, nz) { m |= 1 << d; }
        }
        m
    }

    /// Saves the route in hand around a search that is only a question (Java: the copies of nav.path / nav.move).
    fn keep_route(&self) -> (Vec<i32>, Vec<u8>, usize, i32, i32, i32) {
        let len = self.nav.length;
        (self.nav.path[..len * 3].to_vec(), self.nav.mv[..len].to_vec(), len, self.nav.goal_cost, self.nav.scaffold_moves, self.nav.tower_moves)
    }
    fn restore_route(&mut self, kept: (Vec<i32>, Vec<u8>, usize, i32, i32, i32)) {
        let (path, mv, len, cost, sm, tm) = kept;
        if self.nav.path.len() < path.len() { self.nav.path.resize(path.len(), 0); }
        if self.nav.mv.len() < mv.len() { self.nav.mv.resize(mv.len(), 0); }
        self.nav.path[..path.len()].copy_from_slice(&path);
        self.nav.mv[..mv.len()].copy_from_slice(&mv);
        self.nav.length = len; self.nav.goal_cost = cost; self.nav.scaffold_moves = sm; self.nav.tower_moves = tm;
    }

    /// (candidate `nostrand2`) Runs `f` - questions about ways out, in the world as it is or with blocks taken away in
    /// thought and put back - so that the bot is left as it was: no way found is remembered (`exit_nodes`, `exit_cells`,
    /// `exit_valid` and the number of that set), no dry pocket is looked up, stored or mended (and the notes the blocks
    /// taken away leave in the pockets go again), the route in hand, the search's counts and switches and the bot's
    /// counters (trap_checks, trap_searches, exitUnknown, exitJoined) are put back. What `f` finds counts only by what
    /// it returns. (Left as they come: the stamps of the nodes and a kept search of the planner put by - neither
    /// changes an answer.)
    pub fn quietly<R>(&mut self, f: impl FnOnce(&mut Bot) -> R) -> R {
        let nq = self.nav.quiet_keep();
        let notes = self.g.dry.notes_keep();
        let kept = (self.trap_checks, self.trap_searches, self.exit_unknown, self.exit_joined, self.towers_off, self.relax_next,
            self.witness_usable, self.witness_learn, self.exit_valid, self.g.dry.exit_gen, self.thought_learn, self.g.version);
        let sizes = (self.exit_nodes.len(), self.exit_cells.len(), self.thought_nodes.len(), self.thought_serial, self.thought_key);
        self.witness_learn = false;
        self.thought_learn = false;
        self.nav.dry_off = true;
        let r = f(self);
        self.nav.quiet_put_back(nq);
        self.g.dry.notes_put_back(notes);
        (self.trap_checks, self.trap_searches, self.exit_unknown, self.exit_joined, self.towers_off, self.relax_next,
            self.witness_usable, self.witness_learn, self.exit_valid, self.g.dry.exit_gen, self.thought_learn) =
            (kept.0, kept.1, kept.2, kept.3, kept.4, kept.5, kept.6, kept.7, kept.8, kept.9, kept.10);
        assert!(self.g.version == kept.11, "quietly: the picture was not put back");
        assert!(sizes == (self.exit_nodes.len(), self.exit_cells.len(), self.thought_nodes.len(), self.thought_serial, self.thought_key), "quietly: a way was remembered");
        r
    }

    /// Is there a way from cell (x,y,z) back to the supply chests (optionally breaking through the build)?
    pub fn way_out(&mut self, x: i32, y: i32, z: i32, breaking: bool) -> bool { let _tg = super::nav::tag("way_out");
        let rv = crate::rev::rev();
        self.trap_checks += 1;
        let (ax, ay, az) = (self.stand_x(&self.stock[0]), self.stand_y(&self.stock[0]), self.stand_z(&self.stock[0]));
        let kept = self.keep_route();
        self.nav.start_h = 0;
        let keep = self.nav.mine;
        self.nav.mine = false;
        // First with what stands (walking, dropping, the columns and ladders that are there): the usual case. Every
        // way found is remembered - the places on it, and every cell the body passes through - so that
        //  - a block that touches none of those cells needs no search at all (seals_in),
        //  - and a search from somewhere else only has to reach any remembered place, not the chests.
        // (Before 2d9a193 / without X_EXIT: "room for a hundred steps means not shut in".)
        let relax_was = self.relax_next;
        self.relax_next = rv.x_next;
        self.towers_off = true;
        let join = rv.x_exit && self.exit_valid && self.witness_usable && !self.exit_nodes.is_empty();
        self.nav.stop_at = join;
        if rv.a1 { self.nav.effort = 4; }
        self.nav.only_found = true;   // (`certain_no` is taken from the next search when this one finds nothing)
        let mut ok = if rv.x_exit { self.nav_ask(rv.pf_heur, x, y, z, ax, ay, az, 20000, false) } else {
            // (touch_limit: an exact early exit for a caller that reads only "found, or more than 96 expanded")
            self.nav.touch_limit = 97;
            let r = self.nav_search(x, y, z, ax, ay, az, 96, false) || self.nav.expanded > 96;
            self.nav.touch_limit = 0;
            r
        };
        self.nav.only_found = false;
        self.nav.stop_at = false;
        if rv.a1 { self.nav.effort = 1; }
        self.towers_off = false;
        let mut certain_no = !ok && self.nav.exhausted;
        if ok && rv.x_exit && self.witness_learn {
            self.g.dry.exit_gen += 1;
            if !join { self.exit_nodes.clear(); self.exit_cells.clear(); } else { self.exit_joined += 1; }
            for k in 0..self.nav.length {
                let (px, py, pz) = (self.nav.path[k * 3], self.nav.path[k * 3 + 1], self.nav.path[k * 3 + 2]);
                if !self.g.inside(px, py, pz) { continue; }
                self.exit_nodes.insert(self.g.idx(px, py, pz) as i32);
                let (mut lo, mut hi) = (py, py + 2);
                if k > 0 { lo = lo.min(self.nav.path[k * 3 - 2]); hi = hi.max(self.nav.path[k * 3 - 2] + 2); }
                for yy in lo..=hi {
                    if self.g.inside(px, yy, pz) { self.exit_cells.insert(self.g.idx(px, yy, pz) as i32); }
                    if k > 0 && self.g.inside(self.nav.path[k * 3 - 3], yy, self.nav.path[k * 3 - 1]) { self.exit_cells.insert(self.g.idx(self.nav.path[k * 3 - 3], yy, self.nav.path[k * 3 - 1]) as i32); }
                }
                // (GAP: the cells a jump passes through)
                if k > 0 && self.nav.mv[k] == nav::GAP { let mut v = Vec::new(); let p = self.nav.path.clone(); self.gap_cells(&p, k, &mut v); for c in v { self.exit_cells.insert(c); } }
            }
            self.exit_valid = true;
        }
        if !ok {
            self.trap_searches += 1;
            if rv.a1 { self.nav.effort = 4; }
            // (with `breaking` the next search has the last word on "shut in")
            ok = if breaking { self.nav_ask(rv.pf_heur, x, y, z, ax, ay, az, 30000, true) } else { self.nav_ask_last(rv.pf_heur, x, y, z, ax, ay, az, 30000, true) };
            if rv.a1 { self.nav.effort = 1; }
            certain_no = !ok && self.nav.exhausted;
        }
        self.cl.way_out_over = false;
        if !ok && breaking {
            self.nav.mine = true;
            self.nav.effort = 20;
            ok = self.nav_ask_last(rv.pf_heur, x, y, z, ax, ay, az, 60000, true);
            self.nav.effort = 1;
            certain_no = !ok && self.nav.exhausted;
            if ok && super::client::mine_budget() && !self.depot { self.cl.way_out_over = self.over_budget(); }
        }
        // (a search that ran out of budget has not shown that there is no way: only "every reachable place was looked
        // at and none is the way" counts as shut in)
        if !ok && !certain_no && rv.x_exit { self.exit_unknown += 1; ok = true; }
        self.nav.mine = keep;
        self.relax_next = relax_was;
        self.restore_route(kept);
        // (MCSIM_EVMORE: "W cell ok joined", as the Java side writes with MCB_EVENTS_MORE)
        if self.events.is_some() && ev_more() { let l = format!("{} W {} {} {}\n", self.ticks, self.rel(x, y, z), ok, join); self.ev_write(&l); }
        ok
    }

    /// A way from cell (x,y,z) to the supply chests that needs nothing new: walking, jumping, dropping, doors,
    /// ladders and the scaffolding columns that stand. (Searched in full: for the clean-up, where a room with a
    /// column in it must not pass for open.)
    pub fn plain_way_out(&mut self, x: i32, y: i32, z: i32) -> bool { let _tg = super::nav::tag("plain_way_out");
        self.trap_checks += 1;
        let (ax, ay, az) = (self.stand_x(&self.stock[0]), self.stand_y(&self.stock[0]), self.stand_z(&self.stock[0]));
        let kept = self.keep_route();
        self.nav.start_h = 0;
        let keep = self.nav.mine;
        self.nav.mine = false;
        let was_off = self.towers_off;
        self.towers_off = true;
        self.nav.effort = 8;
        // From `careful` on, in the clean-up: like way_out, the search only has to reach a place on the way that was
        // found last (it is a plain way too), and a way found is remembered. The careful clean-up asks this question
        // for every place it might stand to take a piece away - tens of thousands of times in a build; asked this
        // way, most of them are answered after a few steps.
        let rv = crate::rev::rev();
        let remembered = rv.careful_join && self.cleaning && rv.x_exit;
        let join = remembered && self.exit_valid && self.witness_usable && !self.exit_nodes.is_empty();
        self.nav.stop_at = join;
        self.nav.only_found = true;
        let ok = self.nav_search(x, y, z, ax, ay, az, 20000, false);
        self.nav.only_found = false;
        self.nav.stop_at = false;
        if remembered && ok && self.witness_learn {
            self.g.dry.exit_gen += 1;
            if !join { self.exit_nodes.clear(); self.exit_cells.clear(); } else { self.exit_joined += 1; }
            for k in 0..self.nav.length {
                let (px, py, pz) = (self.nav.path[k * 3], self.nav.path[k * 3 + 1], self.nav.path[k * 3 + 2]);
                if !self.g.inside(px, py, pz) { continue; }
                self.exit_nodes.insert(self.g.idx(px, py, pz) as i32);
                let (mut lo, mut hi) = (py, py + 2);
                if k > 0 { lo = lo.min(self.nav.path[k * 3 - 2]); hi = hi.max(self.nav.path[k * 3 - 2] + 2); }
                for yy in lo..=hi {
                    if self.g.inside(px, yy, pz) { self.exit_cells.insert(self.g.idx(px, yy, pz) as i32); }
                    if k > 0 && self.g.inside(self.nav.path[k * 3 - 3], yy, self.nav.path[k * 3 - 1]) { self.exit_cells.insert(self.g.idx(self.nav.path[k * 3 - 3], yy, self.nav.path[k * 3 - 1]) as i32); }
                }
                // (GAP: the cells a jump passes through)
                if k > 0 && self.nav.mv[k] == nav::GAP { let mut v = Vec::new(); let p = self.nav.path.clone(); self.gap_cells(&p, k, &mut v); for c in v { self.exit_cells.insert(c); } }
            }
            self.exit_valid = true;
        }
        if ok && self.thought_learn {
            // (safe_after_removal, revision "thoughtway": `exit_nodes` is the set kept for the world-in-thought here)
            let mut added = false;
            for k in 0..self.nav.length {
                let (px, py, pz) = (self.nav.path[k * 3], self.nav.path[k * 3 + 1], self.nav.path[k * 3 + 2]);
                if self.g.inside(px, py, pz) { added |= self.exit_nodes.insert(self.g.idx(px, py, pz) as i32); }
            }
            if added { self.thought_serial += 1; }
            if join { self.thought_joined += 1; }
        }
        self.towers_off = was_off; self.nav.effort = 1; self.nav.mine = keep;
        self.restore_route(kept);
        ok
    }

    /// How the bot could get from cell (x,y,z) to the chests: 2 = with nothing new (walking, the columns that stand,
    /// ladders, doors), 1 = only by putting up new scaffolding, 0 = not at all short of breaking through.
    pub fn exit_level(&mut self, x: i32, y: i32, z: i32) -> i32 { let _tg = super::nav::tag("exit_level");
        if self.plain_way_out(x, y, z) { return 2; }
        let (ax, ay, az) = (self.stand_x(&self.stock[0]), self.stand_y(&self.stock[0]), self.stand_z(&self.stock[0]));
        let kept = self.keep_route();
        self.nav.start_h = 0;
        let keep = self.nav.mine;
        self.nav.mine = false;
        self.nav.effort = 8;
        let relax_was = self.relax_next;
        self.relax_next = crate::rev::rev().x_next;
        let ok = self.nav_search(x, y, z, ax, ay, az, 60000, true);
        self.nav.effort = 1; self.nav.mine = keep; self.relax_next = relax_was;
        self.last_exit_expanded = self.nav.expanded;
        self.restore_route(kept);
        if ok { 1 } else { 0 }
    }

    /// With the cells in going_away gone: can the bot, standing at (sx,sy,sz) (or wherever it lands from there when
    /// what carries it is among them), still get back to the chests without putting up anything new?
    pub fn safe_after_removal(&mut self, sx: i32, sy: i32, sz: i32) -> bool { let _tg = super::nav::tag("safe_after_removal");
        let Some(going) = self.going_away.clone() else { return true };
        let was: Vec<u16> = going.iter().map(|&k| self.g.cur[k as usize]).collect();
        for &k in &going { self.g.put(k as usize, 0); }
        let mut ty = sy;
        while ty > self.g.y0 && self.g.stand16(sx, ty, sz) < 0 && self.g.passable(sx, ty, sz) { ty -= 1; }
        // (the remembered way counts only if it neither passes through nor stands on what is going away; and a way
        // found in this world-in-thought is not remembered)
        let (usable_was, learn_was) = (self.witness_usable, self.witness_learn);
        let layer = self.g.nx * self.g.nz;
        self.witness_usable = self.exit_valid && !going.iter().any(|&k| self.exit_cells.contains(&k) || self.exit_nodes.contains(&(k + layer)));
        self.witness_learn = false;
        // (revision "thoughtway": a way found in this world-in-thought is kept for as long as the same world is asked
        // about - the same pieces gone, nothing else changed, the same rules, the same remembered way - and the next
        // place asked from only has to reach a place on it, or on the remembered way where that counts. The planner
        // asks this for one candidate stand after another with the same pieces gone, and they lie side by side.)
        let rv = crate::rev::rev();
        let ok = if rv.thought_way && rv.careful_join && self.cleaning && rv.x_exit && self.g.stand16(sx, ty, sz) >= 0 {
            use std::hash::{Hash, Hasher};
            let usable = self.witness_usable && !self.exit_nodes.is_empty();
            let gen_was = self.g.dry.exit_gen;
            let mut h = crate::fasthash::Fx::default();
            (self.g.version, self.scaffold.len(), self.scaffold_placed, self.nav.blocked_edges.len(), self.relax_next, self.desperate, self.no_scaffold_nav, self.have_tower, self.have_scaffold, usable, if usable { gen_was } else { 0 }).hash(&mut h);
            let key = h.finish();
            if self.thought_key != key {
                self.thought_key = key;
                self.thought_serial += 1;
                self.thought_nodes.clear();
                if usable { let Bot { thought_nodes, exit_nodes, .. } = self; for &e in exit_nodes.iter() { thought_nodes.insert(e); } }
            }
            let have = !self.thought_nodes.is_empty();
            std::mem::swap(&mut self.exit_nodes, &mut self.thought_nodes);
            let valid_was = self.exit_valid;
            self.exit_valid = have; self.witness_usable = have;
            // (the dry pockets note for which set of remembered places they hold none: this set has its own number)
            self.g.dry.exit_gen = (1 << 48) + self.thought_serial;
            self.thought_learn = true;
            let ok = self.plain_way_out(sx, ty, sz);
            self.thought_learn = false;
            std::mem::swap(&mut self.exit_nodes, &mut self.thought_nodes);
            self.exit_valid = valid_was;
            self.g.dry.exit_gen = gen_was;
            ok
        } else { self.g.stand16(sx, ty, sz) >= 0 && self.plain_way_out(sx, ty, sz) };
        self.witness_usable = usable_was; self.witness_learn = learn_was;
        for (n, &k) in going.iter().enumerate() { self.g.put(k as usize, was[n]); }
        ok
    }

    /// way_out for the world as it is, with the helper block (if any) taken away in thought.
    fn way_out_plain_world(&mut self, x: i32, y: i32, z: i32) -> bool {
        let (usable_was, learn_was) = (self.witness_usable, self.witness_learn);
        self.witness_usable = self.helper_cell < 0;
        self.witness_learn = self.helper_cell < 0;
        let r = self.way_out(x, y, z, self.accept_traps);
        self.witness_usable = usable_was; self.witness_learn = learn_was;
        r
    }

    /// Would putting the block into (x,y,z) from where the bot stands close its own way out? (Java `sealsIn0`)
    pub fn seals_in(&mut self, x: i32, y: i32, z: i32, tg: u16) -> bool { let _tg = super::nav::tag("seals_in");
        let rv = crate::rev::rev();
        if crate::bot::surv::wt()[tg as usize] || !self.c.on_ground() { return false; }
        let (bx, by, bz) = (self.cx(), self.cy(), self.cz());
        // (whatever is being closed off may be some way off: a hatch in the ceiling of the room the bot stands in)
        if (x - bx).abs() > 6 || (z - bz).abs() > 6 || y < by - 4 || y > by + 6 || !self.g.inside(bx, by, bz) { return false; }
        let i = self.g.idx(x, y, z);
        // a block that takes the room the bot itself stands in (over its head while it sneaks on a fence or a slab:
        // the game allows that, and the bot could never stand up again)
        if rv.x_rel && self.g.stand16(bx, by, bz) >= 0 {
            let was = self.g.cur[i];
            self.g.put(i, tg);
            let wedged = self.g.stand16(bx, by, bz) < 0;
            self.g.put(i, was);
            if wedged { self.traps_avoided += 1; return true; }
        }
        // (the way out found last time still stands and this block is not in it)
        if self.exit_valid && !self.exit_cells.contains(&(i as i32)) && self.exit_nodes.contains(&(self.g.idx(bx, by, bz) as i32)) {
            self.trap_checks += 1;
            return false;
        }
        let old = self.g.cur[i];
        self.g.put(i, tg);
        // (a block lent for the click is about to go again: no way out may count on it)
        let hc = if rv.helper { self.helper_cell } else { -1 };
        let helper_gone = hc >= 0 && hc as usize != i;
        let mut helper_was = 0;
        if helper_gone { helper_was = self.g.cur[hc as usize]; self.g.put(hc as usize, 0); }
        let (usable_was, learn_was) = (self.witness_usable, self.witness_learn);
        self.witness_usable = self.exit_valid && !self.exit_cells.contains(&(i as i32)) && !helper_gone;
        self.witness_learn = !helper_gone;
        let mut trapped = !self.way_out(bx, by, bz, self.accept_traps);
        self.witness_usable = usable_was; self.witness_learn = learn_was;
        self.g.put(i, old);
        // (no way out without the block either - shut in already, or too far for the search: then it is not this
        // block that does it, and refusing everything from here on would only stop the work)
        if rv.x_rel && trapped && !self.way_out_plain_world(bx, by, bz) { trapped = false; self.already_shut += 1; }
        if helper_gone { self.g.put(hc as usize, helper_was); }
        if trapped { self.traps_avoided += 1; }
        trapped
    }

    fn start_h_now(&self) -> i32 {
        if self.c.on_ground() { (jround((self.c.y() - self.cy() as f64) * 16.0) as i32).clamp(0, 15) } else { -1 }
    }

    pub fn search(&mut self, x: i32, y: i32, z: i32, max_expand: i32) -> bool {
        self.care_hook();
        if crate::sw::sw().snow_dig { self.snow_escape(); }
        if !self.c.on_ground() { self.settle(); }
        self.nav.start_h = self.start_h_now();
        self.nav.towers_on = self.have_tower && !self.towers_off && !self.no_scaffold_nav;
        let thrifty = self.cleaning && self.force_mine;
        if thrifty { self.nav.mine = true; self.nav.tower_penalty = 120; self.nav.scaffold_penalty = 170; self.nav.effort = 4; }
        let mut ok = self.nav_search(self.cx(), self.cy(), self.cz(), x, y, z, max_expand, true);
        if thrifty { self.nav.mine = false; self.nav.tower_penalty = 3; self.nav.scaffold_penalty = 40; self.nav.effort = 1; }
        if !ok && self.nav.expanded <= 12 && !self.loose_blocked.is_empty() && !(self.cx() == x && self.cy() == y && self.cz() == z) {
            for e in self.loose_blocked.iter() { self.nav.blocked_edges.remove(e); }
            self.loose_blocked.clear();
            self.loose_fails.clear();
            self.unreachable.clear();
            if thrifty { self.nav.mine = true; self.nav.tower_penalty = 120; self.nav.scaffold_penalty = 170; self.nav.effort = 4; }
            ok = self.nav_search(self.cx(), self.cy(), self.cz(), x, y, z, max_expand, true);
            if thrifty { self.nav.mine = false; self.nav.tower_penalty = 3; self.nav.scaffold_penalty = 40; self.nav.effort = 1; }
        }
        let rv = crate::rev::rev();
        if !ok && rv.x_next && !self.relax_next && self.nav.expanded <= 400 && !(self.cx() == x && self.cy() == y && self.cz() == z) {
            // no route by the usual rules, and hardly anywhere to go from here (a bot that can roam fails to reach a
            // goal because of the goal, and searching twice only costs time): one more try with temporary blocks
            // allowed in a column's next cell
            self.relax_next = true;
            if thrifty { self.nav.mine = true; self.nav.tower_penalty = 120; self.nav.scaffold_penalty = 170; self.nav.effort = 4; }
            ok = self.nav_search(self.cx(), self.cy(), self.cz(), x, y, z, max_expand, true);
            self.relax_next = false;
            if thrifty { self.nav.mine = false; self.nav.tower_penalty = 3; self.nav.scaffold_penalty = 40; self.nav.effort = 1; }
            if ok { self.relaxed_routes += 1; }
        }
        self.boxed_expanded = self.nav.expanded;
        if !ok && self.nav.expanded <= (if rv.x_unstick { 3 } else { 1 }) && !(self.cx() == x && self.cy() == y && self.cz() == z) && self.unstick() {
            for k in self.nav.kept.iter_mut() { k.live = false; }   // (the world has changed)
            self.nav.start_h = self.start_h_now();
            ok = self.nav_search(self.cx(), self.cy(), self.cz(), x, y, z, max_expand, true);
        }
        ok
    }

    fn init_spares(&mut self) {
        if self.spares.is_some() { return; }
        let tb = t();
        let mut sp: FastMap<u16, i32> = FastMap::default();
        for i in 0..self.g.tgt.len() {
            let tg = self.g.tgt[i] as usize;
            if tg != 0 && tb.item_count[tg] > 0 { *sp.entry(tb.item[tg]).or_insert(0) += tb.item_count[tg] as i32; }
        }
        for v in sp.values_mut() { *v = 4.max(*v / 20) / 2; }
        self.spares = Some(sp);
    }

    /// How many more blocks of this kind the bot may break (and replace from the reserve in the chests).
    pub fn spare(&mut self, it: u16) -> i32 {
        self.init_spares();
        self.spares.as_ref().unwrap().get(&it).copied().unwrap_or(0)
    }

    /// A cell of the build the bot broke out itself to get through: to be put back by the mend.
    pub fn note_broken(&mut self, ci: usize) {
        self.deferred.add(ci as i32);
        self.broken_out.insert(ci as i32);
        if self.verbose { self.log(&format!("broke out {} {} ({})", self.rel(self.g.x_of(ci), self.g.y_of(ci), self.g.z_of(ci)), t().name(self.g.tgt[ci]), super::nav::act_now())); }
    }

    pub fn spent(&mut self, state: u16) {
        self.init_spares();
        if let Some(v) = self.spares.as_mut().unwrap().get_mut(&t().item[state as usize]) { *v -= 1; }
    }

    pub fn unstick(&mut self) -> bool {
        let tb = t();
        if self.ticks - self.last_unstick < 200 { return false; }
        self.last_unstick = self.ticks;
        let (x0, y0, z0) = (self.cx(), self.cy(), self.cz());
        for dy in 0..=1 { for dz in -1..=1 { for dx in -1..=1 {
            let (qx, qy, qz) = (x0 + dx, y0 + dy, z0 + dz);
            if !self.g.inside(qx, qy, qz) || !self.body_in(qx, qy, qz) { continue; }
            let st = self.g.get(qx, qy, qz) as usize;
            if st == 0 || crate::bot::surv::wt()[st] && tb.door_edges[st] == 0 { continue; }
            let opens = tb.hand_door[st] || (kind_of(st as u16) == Kind::TrapDoorBlock && !crate::is_blk!(st as u16, "iron_trapdoor"));
            if opens && self.toggle(qx, qy, qz) {
                self.settle();
                self.nav.blocked_edges.clear();
                self.unreachable.clear();
                self.unstuck += 1;
                return true;
            }
        } } }
        // redstone dust, a torch, a flower ... in the cell the bot stands in (or at head height): nothing can be put
        // there while it is, so no column, no way up - out it comes (and is put back later)
        if crate::rev::rev().x_unstick && self.c.on_ground() && self.count(self.scaffold_item) > 0 {
            for dy in 0..=1 {
                if !self.g.inside(x0, y0 + dy, z0) { continue; }
                let st = self.g.get(x0, y0 + dy, z0);
                let ci = self.g.idx(x0, y0 + dy, z0);
                if st == 0 || !tb.no_collision[st as usize] || self.scaffold.contains(ci as i32) || tb.door_edges[st as usize] != 0 { continue; }
                let bt = self.break_ticks(st);
                if bt < 0 || bt > 200 { continue; }
                let e = self.c.eye();
                if !self.find_break(x0, y0 + dy, z0, e[0], e[1], e[2]) { continue; }
                let cl = self.click.clone();
                if !self.break_block(x0, y0 + dy, z0, cl.ax, cl.ay, cl.az, bt + 40) { continue; }
                self.spent(st);
                if self.g.tgt[ci] != 0 { self.note_broken(ci); }
                self.settle();
                self.nav.blocked_edges.clear();
                self.unreachable.clear();
                self.unstuck += 1;
                if self.verbose { self.log(&format!("unstuck: took {} out of the bot's own cell at {}", tb.name(st), self.rel(x0, y0 + dy, z0))); }
                return true;
            }
        }
        let h0 = if self.g.inside(x0, y0, z0) { self.g.stand16(x0, y0, z0) } else { -1 };
        if h0 < 0 && self.c.on_ground() {
            for dy in 0..=1 {
                let st = self.g.get(x0, y0 + dy, z0);
                if st == 0 || crate::bot::surv::wt()[st as usize] || !self.g.inside(x0, y0 + dy, z0) { continue; }
                let bt = self.break_ticks(st);
                if bt < 0 || bt > 1500 || tb.full_cube[st as usize] { continue; }
                let e = self.c.eye();
                if !self.find_break(x0, y0 + dy, z0, e[0], e[1], e[2]) { continue; }
                let cl = self.click.clone();
                if !self.break_block(x0, y0 + dy, z0, cl.ax, cl.ay, cl.az, bt + 40) { continue; }
                let ci = self.g.idx(x0, y0 + dy, z0);
                if !self.scaffold.contains(ci as i32) {
                    self.mined += 1; self.spent(st);
                    if self.g.tgt[ci] != 0 { self.note_broken(ci); }
                }
                self.settle();
                self.middle(x0, z0);
                self.nav.blocked_edges.clear();
                self.unreachable.clear();
                self.unstuck += 1;
                return true;
            }
        }
        let own = self.g.get(x0, y0, z0);
        if h0 > 0 && h0 < 16 && own != 0 && !self.scaffold.contains(self.g.idx(x0, y0, z0) as i32) && self.break_ticks(own) >= 0 && self.break_ticks(own) <= 1500 {
            if self.break_block(x0, y0, z0, x0 as f64 + 0.5, y0 as f64 + h0 as f64 / 16.0, z0 as f64 + 0.5, self.break_ticks(own) + 40) {
                self.mined += 1;
                self.spent(own);
                let ci = self.g.idx(x0, y0, z0);
                if self.g.tgt[ci] != 0 { self.note_broken(ci); }
                self.settle();
                self.nav.blocked_edges.clear();
                self.unreachable.clear();
                self.unstuck += 1;
                return true;
            }
        }
        if crate::rev::rev().a1 && self.boxed_expanded > 1 { return false; }   // (the rest is for a bot that cannot take a single step)
        // (candidate `nostand`, part 2) From a place with footing, not a push towards a side where there is none - not
        // level, not a step up, not a step down: that way lie a hopper's rim and the shaft behind it, and the bot that
        // went there had no move left at all. (A bot that already has no footing is pushed as before.)
        let keep_footing = crate::rev::rev().no_stand;
        for round in 0..2 {
            for d in 0..4 {
                if keep_footing {
                    let (px, py, pz) = (self.cx(), self.cy(), self.cz());
                    if self.g.inside(px, py, pz) && self.g.stand16(px, py, pz) >= 0 && !(-1..=1).any(|dy| self.g.stand16(px + DXH[d], py + dy, pz + DZH[d]) >= 0) {
                        if shutstat() && round == 0 { eprintln!("nostand t={} at={} no push to side {}", self.ticks, self.rel(px, py, pz), d); }
                        continue;
                    }
                }
                self.c.look(yaw_to(DXH[d] as f64, DZH[d] as f64), 0.0);
                for n in 0..10 { self.c.keys(true, false, false, false, round == 1 || n > 3, false, false); self.tick(); }
                self.c.release_keys();
                self.settle();
                if (self.cx() != x0 || self.cy() != y0 || self.cz() != z0) && self.g.stand16(self.cx(), self.cy(), self.cz()) >= 0 {
                    self.unstuck += 1;
                    self.nav.blocked_edges.clear();
                    self.unreachable.clear();
                    return true;
                }
            }
        }
        self.nav.blocked_edges.clear();
        self.unreachable.clear();
        true
    }

    /// After a failed search that may break through: is the bot enclosed? (Every place it can get to was looked
    /// at, there are 64 of them at most, and none is the way.)
    pub fn enclosed(&self) -> bool { crate::rev::rev().escape && self.nav.exhausted && self.nav.expanded <= 64 }

    /// How long the block takes to break by hand, or -1 if the bot must not break it.
    pub fn mine_ticks(&mut self, x: i32, y: i32, z: i32) -> i32 {
        let tb = t();
        if !self.g.inside(x, y, z) || y < self.g.oy { return -1; }
        if !self.may_break(x, y, z) { return -1; }   // (Rules.ownBlocksOnly: nothing outside the box but the bot's own blocks)
        let w = self.g.get(x, y, z);
        if w == 0 { return 0; }
        if tb.gravity[self.g.get(x, y + 1, z) as usize] { return -1; }
        if crate::is_blk!(w, "ice") { return -1; }
        if !self.desperate && self.spare(tb.item[w as usize]) <= 0 { return -1; }
        for d in 0..6 {
            let n = self.g.get(x + DX[d], y + DY[d], z + DZ[d]);
            if n != 0 && d != 0 && !tb.scaffolding[n as usize] && !self.oracle.floats(n) {
                // An enclosed bot on its last try (`pocket`, from `escape` on): only what would really come off with
                // this block forbids it - a carpet beside a wall lies on the floor, not on the wall. (A bot that has
                // put an iron door into the one doorway of a carpeted room stood there to the end, with thousands
                // of temporary blocks left standing outside.)
                // (revision "lastbreak": and when that search fails as well, a last one in which the block is broken
                // whatever comes off with it - a torch on a wall is one cell, a bot that never moves again is the
                // rest of the build)
                if !(self.desperate && self.pocket) || !(self.reckless || self.oracle.survives_without(&self.c.w, crate::geom::p(x + DX[d], y + DY[d], z + DZ[d]), crate::geom::p(x, y, z))) { return -1; }
            }
        }
        if z < self.g.oz - 2 && kind_of(w) == Kind::ChestBlock { return -1; }
        let tk = self.break_ticks(w);
        if tk < 0 || tk > (if self.desperate { 6000 } else { 1500 }) { return -1; }
        // (candidate "dearbreak") the last-resort searches may break anything; a finished block of the build whose
        // kind has nothing spare left (it could only be put back from what other cells still need) counts as the
        // breaking of many - a way through what there is plenty of, or through more of it, is taken first. Not on
        // the way to the foot of a scaffolding tower: that brings the whole column down, worth a wall block or two.
        if self.desperate && !FOR_TOWER.with(|f| f.get()) && crate::rev::rev().dear_break {
            let tg = self.g.tgt[self.g.idx(x, y, z)];
            if tg != 0 && tb.item[tg as usize] == tb.item[w as usize] && self.spare(tb.item[w as usize]) <= 0 { return tk + crate::cand::num("MCSIM_DEARBREAK", 4000) as i32; }
        }
        tk
    }

    pub fn route(&mut self, x: i32, y: i32, z: i32, max_expand: i32) -> bool {
        let here = if self.g.inside(self.cx(), self.cy(), self.cz()) { self.g.idx(self.cx(), self.cy(), self.cz()) as i32 } else { -1 };
        if here != self.unreachable_from || self.placed - self.unreachable_at > 30 { self.unreachable.clear(); self.unreachable_from = here; self.unreachable_at = self.placed; }
        let goal = self.g.idx_raw(x, y, z);
        // (the label of a failed route - all searches ran dry, or one was cut short - is the one its search had, not
        // whatever the last search left in `nav.exhausted`: E's oracle study, 2026-11-20)
        if self.unreachable.contains(&goal) { self.route_dry = !self.unreachable_cut.contains(&goal); return false; }
        if self.search(x, y, z, max_expand) { return true; }
        // (MCB_SNOWDIG=last) no way without digging powder snow: once more with it
        if crate::sw::sw().snow_last && !self.nav.snow_on { self.nav.snow_on = true; let ok = self.search(x, y, z, max_expand); self.nav.snow_on = false; if ok { return true; } }
        // (not while mending what was broken out: breaking out again to get somewhere would undo it)
        if (self.shut_in >= 3 || self.force_mine) && !self.mend_only {
            self.nav.mine = true;
            let mut ok = self.search(x, y, z, max_expand);
            if !ok { self.pocket = self.enclosed(); if shutstat() { eprintln!("shutstat t={} at={} expanded={} exhausted={} pocket={}", self.ticks, self.rel(self.cx(), self.cy(), self.cz()), self.nav.expanded, self.nav.exhausted, self.pocket); } self.desperate = true; ok = self.search(x, y, z, max_expand); if !ok && self.pocket && crate::rev::rev().last_break && crate::ckpt::armed(self.ticks) { self.reckless = true; ok = self.search(x, y, z, max_expand); self.reckless = false; if ok { self.reckless_ways += 1; } } self.desperate = false; if ok && self.pocket { self.pocket_ways += 1; } self.pocket = false; }
            self.nav.mine = false;
            if ok { return true; }
        }
        self.unreachable.insert(goal);
        self.route_dry = self.nav.exhausted;
        if self.nav.exhausted { self.unreachable_cut.remove(&goal); } else { self.unreachable_cut.insert(goal); }
        false
    }

    /// `route` for a column or hung-block candidate of the stance planner (steps 3 and 4). From `plankeep` on: the
    /// questions of one plan all start from the bot's cell in the same world, so the first one's search is kept
    /// (`nav_search_kept`; one for each of the two rule sets, loose-block columns only or not) and each later
    /// candidate is first put to it, continued. "Not reached" is the answer no. "Reached" is only a sign that there
    /// may be a route: the search from zero is asked, as before - so the planner's answers and routes are those of
    /// `route`, except where the continued search says no and the search from zero would have found a way.
    /// Left to `route`: a bot that may break out (the search then differs from try to try) and one that can hardly
    /// move (the special cases of `search`).
    pub fn route_plan(&mut self, x: i32, y: i32, z: i32, max_expand: i32) -> bool {
        if !crate::rev::rev().plan_keep || ((self.shut_in >= 3 || self.force_mine) && !self.mend_only) || (self.cleaning && self.force_mine) { return self.route(x, y, z, max_expand); }
        let here = if self.g.inside(self.cx(), self.cy(), self.cz()) { self.g.idx(self.cx(), self.cy(), self.cz()) as i32 } else { -1 };
        if here != self.unreachable_from || self.placed - self.unreachable_at > 30 { self.unreachable.clear(); self.unreachable_from = here; self.unreachable_at = self.placed; }
        let goal = self.g.idx_raw(x, y, z);
        // (the label of a failed route - all searches ran dry, or one was cut short - is the one its search had, not
        // whatever the last search left in `nav.exhausted`: E's oracle study, 2026-11-20)
        if self.unreachable.contains(&goal) { self.route_dry = !self.unreachable_cut.contains(&goal); return false; }
        self.nav.key_here = here;
        if !self.c.on_ground() { self.settle(); }
        self.nav.start_h = self.start_h_now();
        self.nav.towers_on = self.have_tower && !self.towers_off && !self.no_scaffold_nav;
        let shadow = if nav::plan_shadow() { let _tg = nav::tag("SHADOW"); let o = self.nav_search(self.cx(), self.cy(), self.cz(), x, y, z, max_expand, true); Some((o, self.nav.expanded, self.nav.exhausted)) } else { None };
        let ok = self.nav_search_kept(self.towers_off as usize, self.cx(), self.cy(), self.cz(), x, y, z, max_expand);
        if let Some((o, oe, ox)) = shadow {
            let k = format!("{} old={} new={}", if !self.nav.k_was_resumed { "first  " } else { "resumed" }, if o { "found" } else if ox { "dry" } else { "budget" }, if ok { "found" } else if self.nav.exhausted { "dry" } else { "budget" });
            nav::SHADOW.with(|m| { let mut m = m.borrow_mut(); let e = m.entry(k).or_insert((0, 0, 0)); e.0 += 1; e.1 += oe as u64; e.2 += self.nav.new_expanded as u64; });
        }
        if nav::plan_check() > 0 && !self.nav.k_was_resumed {
            // self-check: the question that starts a kept search must be answered exactly as the plain search answers it
            let (e, len, gc, sm, tm, ex, rc) = (self.nav.expanded, self.nav.length, self.nav.goal_cost, self.nav.scaffold_moves, self.nav.tower_moves, self.nav.exhausted, self.nav.reached);
            let (path, mv) = (self.nav.path[..len * 3].to_vec(), self.nav.mv[..len].to_vec());
            let (se, te) = (self.nav.searches, self.nav.total_expanded);
            let o = { let _tg = nav::tag("CHECK"); self.nav_search(self.cx(), self.cy(), self.cz(), x, y, z, max_expand, true) };
            let same = o == ok && e == self.nav.expanded && len == self.nav.length && ex == self.nav.exhausted && rc == self.nav.reached && (!ok || (gc == self.nav.goal_cost && sm == self.nav.scaffold_moves && tm == self.nav.tower_moves && path[..] == self.nav.path[..len * 3] && mv[..] == self.nav.mv[..len]));
            if !same { panic!("kept search mismatch on a first question: goal ({x},{y},{z}) budget {max_expand}: {ok}/{e}/{len}/{gc}/{ex} vs {o}/{}/{}/{}/{}", self.nav.expanded, self.nav.length, self.nav.goal_cost, self.nav.exhausted); }
            self.nav.searches = se; self.nav.total_expanded = te;
        }
        // (check mode 2: every continued question is answered by `route`)
        if nav::plan_check() > 1 && self.nav.k_was_resumed { let _tg = nav::tag("CHECK"); return self.route(x, y, z, max_expand); }
        if ok && self.nav.k_was_resumed { let _tg = nav::tag("verify"); return self.route(x, y, z, max_expand); }
        if !ok && self.nav.expanded <= 400 { for k in self.nav.kept.iter_mut() { k.live = false; } return self.route(x, y, z, max_expand); }
        if !ok && crate::sw::sw().snow_last { return self.route(x, y, z, max_expand); }
        self.boxed_expanded = self.nav.expanded;
        if !ok { self.unreachable.insert(goal); self.route_dry = self.nav.exhausted; if self.nav.exhausted { self.unreachable_cut.remove(&goal); } else { self.unreachable_cut.insert(goal); } }
        ok
    }

    pub fn go_to(&mut self, st: &Stance) -> bool { let _tg = super::nav::tag("go_to"); let _ag = super::nav::act("walking / climbing to a stand");
        if self.watch.is_some() { self.wlog(&format!("goTo {} lean={} cap={} column={} moss={}", self.rel(st.x, st.y, st.z), st.lean, st.cap, st.column, st.moss)); }
        self.end_lean();
        let mut gy = if st.cap { st.y - 1 } else { st.y };
        if st.cap && self.cx() == st.x && self.cy() == st.y && self.cz() == st.z && self.c.on_ground() && self.scaffold.contains(self.g.idx(st.x, st.y - 1, st.z) as i32) && !self.g.is_tower(st.x, st.y - 1, st.z) { gy = st.y; }
        let mut plain_only = false;   // (ROPE_STAY: the rope was kept for a plain way - the way taken must be that one)
        if !(self.cx() == st.x && self.cy() == gy && self.cz() == st.z && self.c.on_ground()) {
            self.sweep_here();
            self.sl_depart();
            self.fd_depart();
            self.sl_census();
            self.sl_cover();
            if !self.rope.is_empty() {
                let top = self.rope[self.rope.len() - 1];
                let mut keep = !st.cap && top[0] == nav::PILLAR as i32 && st.x == top[4] && st.z == top[6] && st.y > top[5] && self.cx() == top[4] && self.cz() == top[6];
                // KEEP_NEAR (q3c, MCB_KEEP2; finite supply only): the next stance is close to where the bot stands now
                // and not below it: the rope stays and the way goes on from here
                // ROPE_KEEP (client sites; MCB_NO_ROPEKEEP): the next stance is close by at about the height of the rope's
                // end, where the bot stands: the rope stays and the way goes on from its end (EG_KEEP, the same on depot
                // sites, is not ported: refused in sw.rs)
                if !keep && super::client::rope_keep() && !self.depot && !st.cap && (self.cx() - top[4]).abs() + (self.cz() - top[6]).abs() <= 2 && self.cy() == top[5] && self.c.on_ground()
                    && st.y >= top[5] - 1 && (st.x - top[4]).abs() + (st.z - top[6]).abs() <= super::client::rope_keep_d()
                    && (self.rope.len() as i32) < super::client::rope_keep_max() && self.count(self.scaffold_item) >= 8 + (st.x - top[4]).abs() + (st.z - top[6]).abs() { keep = true; self.cl.rope_kept += 1; }
                let sw = crate::sw::sw();
                // (m0 ROPE_STAY: no rope is kept under a new column somewhere else)
                let new_col = sw.rope_stay && st.column > 0 && st.moss && !(st.x == top[4] && st.z == top[6]);
                if !keep && !new_col && sw.keep_near && self.pickup_mode() && !st.cap && self.c.on_ground() && st.y >= self.cy() - 1
                    && (st.x - self.cx()).abs().max((st.z - self.cz()).abs()) <= sw.keep_near_d && (self.rope.len() as i32) < sw.keep_max
                    && self.count(self.scaffold_item) >= 8 + (st.x - self.cx()).abs() + (st.z - self.cz()).abs() + 0.max(st.y - self.cy()) { keep = true; self.mi.keep_used += 1; }
                // ROPE_STAY (m0, climb; finite supply only): the next stance can be walked to from here without a temporary
                // block: the rope stays standing as the way down for later
                if !keep && !self.keep_rope && !new_col && sw.rope_stay && (self.finite_supply() || sw.rope_stay_depot) && !self.cleaning && !self.main_done && self.c.on_ground() && self.rope.len() < 96
                    && { let lc = if self.depot && !self.pickup_mode() { i32::MAX } else { self.count(self.scaffold_item) }; lc >= 24 } && gy <= top[5] + 1000 && self.cy() <= top[5] + 1000
                    && self.plain_way(st.x, gy, st.z, top[5] - 1000)
                    && self.plain_way_from(st.x, gy, st.z, top[4], top[5], top[6]) { keep = true; self.mi.rope_stays += 1; plain_only = true; }
                if !keep && !self.keep_rope { self.undo_rope(); }
            }

            // (candidate `walkway` + `walkdown`) The next stand is away from the walkway - more than 6 blocks from every
            // piece of it, or more than 4 levels off: the walkway comes down now, while the bot is still at it. And a way
            // that leads further than 8 blocks is made without walkway pieces: they would only be left behind.
            if self.walk_down() && !self.cleaning {
                let leave = !self.wing_recs.is_empty() && self.wing_recs.iter().all(|&c| { let cu = c as usize; (self.g.x_of(cu) - st.x).abs().max((self.g.z_of(cu) - st.z).abs()) > 6 || (self.g.y_of(cu) + 1 - st.y).abs() > 4 });
                self.no_wings = leave || (st.x - self.cx()).abs().max((st.z - self.cz()).abs()) > 8 || (st.y - self.cy()).abs() > 4;
                if leave { self.wings_down(); }
            }
            self.towers_off = st.moss;
            self.nav.extra_effort = st.column * 400;
            let nsn_was = self.no_scaffold_nav;
            if plain_only { self.no_scaffold_nav = true; }
            let r = self.go_to_travel(st, gy);
            self.no_scaffold_nav = nsn_was;
            self.no_wings = false;
            self.sl_arrive(st, r);
            self.fd_arrive(r);
            self.towers_off = false;
            self.nav.extra_effort = 0;
            if !r { return false; }
        }
        if st.cap && self.cy() == st.y - 1 {
            // (candidate `hang`: the way there need not have gone up the climbing column the plan had in mind - beside
            // a column that stands already it bridges across and pillars up on loose blocks instead, and arrives on
            // one of those. The last block goes on top of that just the same.)
            let on_own_pillar = self.hang(1) && self.hang_free && self.g.inside(st.x, st.y - 2, st.z) && self.scaffold.contains(self.g.idx(st.x, st.y - 2, st.z) as i32) && !self.g.is_tower(st.x, st.y - 2, st.z);
            if self.count(self.scaffold_item) == 0 || self.g.get(st.x, st.y - 1, st.z) != 0 || !(self.g.is_tower(st.x, st.y - 2, st.z) || on_own_pillar) { return false; }
            if !self.pillar(st.x, st.y - 1, st.z) { return false; }
            self.rope.push([nav::PILLAR as i32, st.x, st.y - 1, st.z, st.x, st.y, st.z, self.g.idx(st.x, st.y - 1, st.z) as i32]);
        }
        if st.lean >= 0 {
            if self.want_held != 0 && !self.hold(self.want_held) { return false; }
            return self.lean(st.x, st.y, st.z, st.lean as usize);
        }
        true
    }

    /// Moves.plainWay (ROPE_STAY): a way from here to (x,y,z) with no temporary block put up, never lower than min_y
    fn plain_way(&mut self, x: i32, y: i32, z: i32, min_y: i32) -> bool {
        let (on, mine_was) = (self.nav.towers_on, self.nav.mine);
        self.nav.towers_on = false; self.nav.mine = false;
        self.nav.start_h = if self.c.on_ground() { (super::jround((self.c.y() - self.cy() as f64) * 16.0) as i32).clamp(0, 15) } else { -1 };
        let mut ok = self.nav_search(self.cx(), self.cy(), self.cz(), x, y, z, 6000, false);
        if ok { for k in 0..self.nav.length { if self.nav.path[3 * k + 1] < min_y { ok = false; break; } } }
        self.nav.towers_on = on; self.nav.mine = mine_was;
        ok
    }
    /// Moves.plainWayFrom (ROPE_STAY_BACK)
    fn plain_way_from(&mut self, sx: i32, sy: i32, sz: i32, x: i32, y: i32, z: i32) -> bool {
        let (on, mine_was) = (self.nav.towers_on, self.nav.mine);
        self.nav.towers_on = false; self.nav.mine = false;
        self.nav.start_h = 0;
        let ok = self.nav_search(sx, sy, sz, x, y, z, 6000, false);
        self.nav.towers_on = on; self.nav.mine = mine_was;
        ok
    }

    fn go_to_travel(&mut self, st: &Stance, gy: i32) -> bool {
        if !self.route(st.x, gy, st.z, 20000) { return false; }
        // (candidate `walkway`) The bot leaves its walkway - the way to the next stand goes more than 2 levels down:
        // first it goes back onto the column the walkway hangs on and breaks the piece next to it, and the whole
        // run falls. Nothing hanging is left for the clean-up.
        if !self.wing_recs.is_empty() && !self.cleaning {
            let y0 = self.cy();
            if (1..self.nav.length).any(|k| self.nav.path[k * 3 + 1] < y0 - 2) {
                self.wings_down();
                self.no_wings = true;
                if !self.route(st.x, gy, st.z, 20000) { return false; }
            }
        }
        if ((self.nav.scaffold_moves > 0 && self.count(self.scaffold_item) < self.nav.scaffold_moves + 4) || self.nav.tower_moves > self.count(self.tower_item)) && !self.stranded && self.restock_worthwhile() {
            let layer = if self.layer_now == i32::MAX { self.g.oy + self.g.sy } else { self.layer_now };
            self.restock(layer);
            if !self.route(st.x, gy, st.z, 20000) { return false; }
        }
        if !self.restocking {
            let mut one_way = false;
            let mut k = 1;
            while k < self.nav.length && !one_way {
                let m = self.nav.mv[k];
                one_way = m == nav::DROP || m == nav::SLIDE || m == nav::GAP || ((m == nav::WALK || m == nav::LADDER || m == nav::SNOW) && self.nav.path[k * 3 + 1] < self.nav.path[k * 3 - 2]);
                k += 1;
            }
            if one_way && !self.way_out(st.x, gy, st.z, self.accept_traps) { self.traps_avoided += 1; return false; }
        }
        self.travel()
    }

    pub fn restock_worthwhile(&self) -> bool {
        for st in &self.stock {
            if st.count > 0 && ((st.item == self.scaffold_item && self.nav.scaffold_moves > 0 && self.count(self.scaffold_item) < self.nav.scaffold_moves + 4) || (st.item == self.tower_item && self.nav.tower_moves > self.count(self.tower_item))) { return true; }
        }
        false
    }

    /// Sneaks to the edge of the block stood on, in the given direction, and stays there (sneak held).
    pub fn lean(&mut self, x: i32, y: i32, z: i32, dir: usize) -> bool {
        let tb = t();
        let (bx, bz) = (x + DXH[dir], z + DZH[dir]);
        if !self.g.passable(bx, y, bz) || !self.g.passable(bx, y + 1, bz) || tb.any_top[self.g.get(bx, y - 1, bz) as usize] > 6 || tb.any_top[self.g.get(bx, y - 2, bz) as usize] > 22 { return false; }
        if self.g.is_tower(x, y - 1, z) { return false; }
        if !self.centre(x, y, z) || self.on_tower() { return false; }
        let (mut last_x, mut last_z) = (f64::NAN, f64::NAN);
        for n in 0..40 {
            let pitch = self.c.pitch();
            self.c.look(yaw_to(DXH[dir] as f64, DZH[dir] as f64), pitch);
            self.c.keys(true, false, false, false, false, true, false);
            self.tick();
            if (self.c.x() - last_x).abs() + (self.c.z() - last_z).abs() < 1e-4 && n > 3 { break; }
            last_x = self.c.x(); last_z = self.c.z();
        }
        self.c.keys(false, false, false, false, false, true, false);
        self.tick();
        self.leaning = true;
        self.hold_sneak = true;
        self.c.on_ground() && self.cy() == y
    }

    pub fn end_lean(&mut self) {
        if !self.leaning { return; }
        self.leaning = false;
        self.hold_sneak = false;
        let (mut x, y, mut z) = (self.cx(), self.cy(), self.cz());
        if self.g.stand16(x, y, z) < 0 {
            for d in 0..4 {
                if self.g.stand16(x + DXH[d], y, z + DZH[d]) >= 0 && (self.c.x() - (x + DXH[d]) as f64 - 0.5).abs() < 0.85 && (self.c.z() - (z + DZH[d]) as f64 - 0.5).abs() < 0.85 { x += DXH[d]; z += DZH[d]; break; }
            }
        }
        for _ in 0..30 {
            let (dx, dz) = (x as f64 + 0.5 - self.c.x(), z as f64 + 0.5 - self.c.z());
            if dx * dx + dz * dz < 0.04 { break; }
            let pitch = self.c.pitch();
            self.c.look(yaw_to(dx, dz), pitch);
            self.c.keys(true, false, false, false, false, true, false);
            self.tick();
        }
        self.c.release_keys();
        self.tick();
    }

    /// Executes the route last found by nav.
    pub fn travel(&mut self) -> bool {
        self.t_step = -1;
        let ok = self.travel_impl();
        if !ok && self.t_step >= 1 && (self.t_step as usize) * 3 + 2 < self.t_path.len() {
            let ts = self.t_step as usize;
            let m = self.t_move[ts];
            let loose = (m == nav::BRIDGE || m == nav::PILLAR) && self.count(self.scaffold_item) > 0;
            if loose || m == nav::WING || m == nav::STILT || m == nav::MINE || m == nav::CLEAR || m == nav::DIG || m == nav::SNOW {
                let (a, b) = (ts * 3 - 3, ts * 3);
                let tp = &self.t_path;
                if self.g.inside(tp[a], tp[a + 1], tp[a + 2]) && self.g.inside(tp[b], tp[b + 1], tp[b + 2]) {
                    let e = edge(self.g.idx(tp[a], tp[a + 1], tp[a + 2]) as i32, self.g.idx(tp[b], tp[b + 1], tp[b + 2]) as i32);
                    let old = *self.loose_fails.get(&e).unwrap_or(&0);
                    self.loose_fails.insert(e, old + 1);
                    if old >= 1 { self.nav.blocked_edges.insert(e); self.loose_blocked.insert(e); self.unreachable.clear(); }
                }
            }
        }
        ok
    }

    fn travel_impl(&mut self) -> bool {
        let tb = t();
        let n = self.nav.length;
        let path: Vec<i32> = self.nav.path[..n * 3].to_vec();
        let mv: Vec<u8> = self.nav.mv[..n].to_vec();
        self.t_path = path.clone();
        self.t_move = mv.clone();
        if let Some((a, b)) = super::body::cell_log() { if self.ticks >= a && self.ticks <= b {
            let mut sb = format!("ROUTE t={}:", self.ticks);
            for k in 0..n { sb += &format!(" {}{}", if k == 0 { String::new() } else { format!("{}>", "WJDPBdcMCSTGLHKXRGwn".as_bytes()[mv[k] as usize] as char) }, self.rel(path[k * 3], path[k * 3 + 1], path[k * 3 + 2])); }
            eprintln!("{sb}");
        } }
        if self.watch.is_some() {
            let mut sb = String::from("route:");
            for k in 0..n { sb += &format!(" {}{}", if k == 0 { String::new() } else { format!("{}>", "WJDPBdcMCSTGLHKXRGwn".as_bytes()[mv[k] as usize] as char) }, self.rel(path[k * 3], path[k * 3 + 1], path[k * 3 + 2])); }
            self.wlog(&sb);
        }
        let mut i = 1usize;
        while i < n {
            let m = mv[i];
            self.t_step = i as i32;
            if m == nav::PILLAR {
                let (x, y, z) = (path[i * 3], path[i * 3 + 1] - 1, path[i * 3 + 2]);
                let p_ok = self.pillar(x, y, z);
                if p_ok { self.rope.push([nav::PILLAR as i32, x, y, z, x, y + 1, z, self.g.idx(x, y, z) as i32]); }
                // CLIMB_SWEEP (m0, climb; finite supply only): on each level of the climb, what can be placed from there goes now
                let sw = crate::sw::sw();
                if p_ok && sw.climb_sweep && !self.restocking && (self.finite_supply() || sw.climb_sweep_depot) { self.climb_sweep_at(&path, i, n); }
                if !p_ok && super::client::stale_check() && !self.depot && self.count(self.scaffold_item) == 0 { self.check_scaffold(); }
                if !p_ok { return self.fail("pillar"); }
                i += 1;
            } else if m == nav::BRIDGE {
                // (SNOWDIG) a bridge over powder snow: the powder snow in the floor cell (and at feet and head height) goes first
                if crate::sw::sw().snow_dig && !self.snow_dig(path[i * 3], path[(i - 1) * 3 + 1] - 1, path[(i - 1) * 3 + 1] + 1, path[i * 3 + 2]) { return self.fail("snow before bridge"); }
                let b_ok = self.bridge(path[(i - 1) * 3], path[(i - 1) * 3 + 1], path[(i - 1) * 3 + 2], path[i * 3], path[i * 3 + 2]);
                if b_ok { self.rope.push([nav::BRIDGE as i32, path[(i - 1) * 3], path[(i - 1) * 3 + 1], path[(i - 1) * 3 + 2], path[i * 3], path[i * 3 + 1], path[i * 3 + 2], self.g.idx(path[i * 3], path[i * 3 + 1] - 1, path[i * 3 + 2]) as i32]); }
                if !b_ok { return self.fail("bridge"); }
                i += 1;
            } else if m == nav::CLEAR {
                let (x, y, z) = (path[i * 3], path[i * 3 + 1], path[i * 3 + 2]);
                let mut c_ok = true;
                let mut yy = y + 1;
                while yy >= y && c_ok {
                    if self.scaffold.contains(self.g.idx(x, yy, z) as i32) {
                        self.settle();
                        let e = self.c.eye();
                        c_ok = self.find_break(x, yy, z, e[0], e[1], e[2]) && { let cl = self.click.clone(); let bt = 80.max(self.break_ticks(self.g.get(x, yy, z))); self.break_block(x, yy, z, cl.ax, cl.ay, cl.az, bt) };
                    }
                    yy -= 1;
                }
                if !c_ok { return self.fail("clear scaffold"); }
                self.one = [x, y, z];
                if !self.follow_one() { return self.fail("walk after clearing"); }
                i += 1;
            } else if m == nav::MINE && path[i * 3] == path[i * 3 - 3] && path[i * 3 + 2] == path[i * 3 - 1] {
                // straight down: break the block underfoot and fall
                let (x, mut y, z) = (path[i * 3 - 3], path[i * 3 - 2], path[i * 3 - 1]);
                // standing on something low in the own cell: that is what goes (on a post below: the post)
                if self.g.stand16(x, y, z) > 0 && (!(crate::rev::rev().a1 && self.g.passable(x, y, z)) || (crate::sw::sw().mine_fix && self.g.get(x, y, z) != 0)) { y += 1; }   // (m0 MINE_FIX: also when that something is passable)
                let w = self.g.get(x, y - 1, z);
                if !self.centre(x, y - if self.g.stand16(x, y - 1, z) > 0 { 1 } else { 0 }, z) { return self.fail("centre before mining down"); }
                let on_top = self.g.get(x, y, z);
                if on_top != 0 && tb.no_collision[on_top as usize] { let bt = 40.max(self.break_ticks(on_top)); self.break_block(x, y, z, x as f64 + 0.5, y as f64 + 0.03, z as f64 + 0.5, bt); }
                let bt = 80.max(self.break_ticks(w) + 20);
                if !self.break_block(x, y - 1, z, x as f64 + 0.5, (y - 1) as f64 + 1.max(tb.any_top[w as usize] as i32) as f64 / 16.0, z as f64 + 0.5, bt) { return self.fail("mine down"); }
                self.mined += 1;
                self.spent(w);
                let ci = self.g.idx(x, y - 1, z);
                if self.g.tgt[ci] != 0 { self.note_broken(ci); }
                let mut n2 = 0;
                while n2 < 200 && !(self.c.on_ground() && self.cy() <= path[i * 3 + 1]) { self.tick(); n2 += 1; }
                self.settle();
                if self.cy() != path[i * 3 + 1] { return self.fail("fall after mining down"); }
                i += 1;
            } else if m == nav::MINE {
                let (x, y, z) = (path[i * 3], path[i * 3 + 1], path[i * 3 + 2]);
                let mut m_ok = true;
                let mut yy = y + 1;
                while yy >= y && m_ok {
                    let w = self.g.get(x, yy, z);
                    if !(w == 0 || tb.no_collision[w as usize]) {
                        self.settle();
                        let e = self.c.eye();
                        m_ok = self.find_break(x, yy, z, e[0], e[1], e[2]) && { let cl = self.click.clone(); let bt = 80.max(self.break_ticks(w) + 20); self.break_block(x, yy, z, cl.ax, cl.ay, cl.az, bt) };
                        if m_ok {
                            self.mined += 1;
                            self.spent(w);
                            let ci = self.g.idx(x, yy, z);
                            if self.g.tgt[ci] != 0 && !self.scaffold.contains(ci as i32) { self.note_broken(ci); }
                        }
                    }
                    yy -= 1;
                }
                if !m_ok { return self.fail("mine"); }
                self.one = [x, y, z];
                if !self.follow_one() { return self.fail("walk after mining"); }
                i += 1;
            } else if m == nav::SNOW {
                // (SNOWDIG) powder snow broken in the column ahead, from the head down to the cell stepped into; then the step
                let (x, y, z) = (path[i * 3], path[i * 3 + 1], path[i * 3 + 2]);
                let fy = path[(i - 1) * 3 + 1];
                // (up one: the head room over the own cell first)
                if y > fy && !self.snow_dig(path[(i - 1) * 3], fy + 2, fy + 2, path[(i - 1) * 3 + 2]) { return self.fail("snow dig over the head"); }
                if !self.snow_dig(x, y, y.max(fy) + 1, z) { return self.fail("snow dig"); }
                self.one = [x, y, z];
                if !self.follow_one() { return self.fail("walk after digging snow"); }
                i += 1;
            } else if m == nav::CLIMB || m == nav::TOWER {
                let (x, z) = (path[i * 3], path[i * 3 + 2]);
                let mut j = i;
                while j < n && (mv[j] == nav::CLIMB || mv[j] == nav::TOWER) && path[j * 3] == x && path[j * 3 + 2] == z { j += 1; }
                let to_y = path[(j - 1) * 3 + 1];
                if self.cleaning { self.behind_x = x; self.behind_z = z; self.step_off = true; }
                let t_ok = self.tower(x, path[(i - 1) * 3 + 1], z, to_y);
                if !t_ok && super::client::stale_check() && !self.depot && self.count(self.tower_item) == 0 { self.check_scaffold(); }
                if !t_ok { return self.fail("tower"); }
                i = j;
            } else if m == nav::GAP {
                let (a, b) = (i * 3 - 3, i * 3);
                if !self.gap_jump(path[a], path[a + 1], path[a + 2], path[b], path[b + 1], path[b + 2]) {
                    if self.g.inside(path[a], path[a + 1], path[a + 2]) && self.g.inside(path[b], path[b + 1], path[b + 2]) {
                        let e = nav::edge(self.g.idx(path[a], path[a + 1], path[a + 2]) as i32, self.g.idx(path[b], path[b + 1], path[b + 2]) as i32);
                        self.nav.blocked_edges.insert(e);
                    }
                    self.unreachable.clear();
                    return self.fail("gap jump");
                }
                i += 1;
            } else if m == nav::WING || m == nav::STILT {
                if m == nav::STILT && !self.stilt(path[i * 3 - 3], path[i * 3 - 2], path[i * 3 - 1]) { return self.fail("stilt"); }
                if !self.wing(path[i * 3 - 3], path[i * 3 - 2], path[i * 3 - 1], path[i * 3], path[i * 3 + 2]) { return self.fail("walkway piece"); }
                i += 1;
            } else if m == nav::DESCEND {
                let (x, z) = (path[i * 3], path[i * 3 + 2]);
                let mut j = i;
                while j < n && mv[j] == nav::DESCEND && path[j * 3] == x && path[j * 3 + 2] == z { j += 1; }
                let to_y = path[(j - 1) * 3 + 1];
                let d_ok = self.centre(x, path[(i - 1) * 3 + 1], z) && self.middle(x, z) && self.descend(x, to_y, z);
                if !d_ok { return self.fail("sink"); }
                i = j;
            } else if m == nav::LADDER {
                let mut j = i;
                while j < n && mv[j] == nav::LADDER { j += 1; }
                let l_ok = self.ladder(&path, i, j);
                if !l_ok {
                    let k = 1.max((n as i32 - 1).min(self.failed_step)) as usize;
                    self.nav.blocked_edges.insert(edge(self.g.idx(path[k * 3 - 3], path[k * 3 - 2], path[k * 3 - 1]) as i32, self.g.idx(path[k * 3], path[k * 3 + 1], path[k * 3 + 2]) as i32));
                    self.unreachable.clear();
                    return self.fail("ladder");
                }
                self.ladders_used += 1;
                i = j;
            } else if m == nav::GATE {
                if !self.pass_gate(path[i * 3 - 3], path[i * 3 - 2], path[i * 3 - 1], path[i * 3], path[i * 3 + 1], path[i * 3 + 2]) {
                    self.nav.blocked_edges.insert(edge(self.g.idx(path[i * 3 - 3], path[i * 3 - 2], path[i * 3 - 1]) as i32, self.g.idx(path[i * 3], path[i * 3 + 1], path[i * 3 + 2]) as i32));
                    return self.fail("door");
                }
                i += 1;
            } else if m == nav::SWIM {
                // (survival, SWIM) the cells reached by swimming, in one go
                let mut j = i;
                while j < n && mv[j] == nav::SWIM { j += 1; }
                let s_ok = self.swim(&path, i, j);
                self.c.release_keys();
                if !s_ok {
                    let k = 1.max((n as i32 - 1).min(self.failed_step)) as usize;
                    if self.g.inside(path[k * 3 - 3], path[k * 3 - 2], path[k * 3 - 1]) && self.g.inside(path[k * 3], path[k * 3 + 1], path[k * 3 + 2]) {
                        self.nav.blocked_edges.insert(edge(self.g.idx(path[k * 3 - 3], path[k * 3 - 2], path[k * 3 - 1]) as i32, self.g.idx(path[k * 3], path[k * 3 + 1], path[k * 3 + 2]) as i32));
                    }
                    self.unreachable.clear();
                    return self.fail("swim");
                }
                self.cl.swim_steps += (j - i) as i64;
                i = j;
            } else if m == nav::DIG {
                if !self.dig_down(path[(i - 1) * 3], path[(i - 1) * 3 + 1], path[(i - 1) * 3 + 2], path[i * 3 + 1]) { return self.fail("dig"); }
                i += 1;
            } else {
                let mut j = i;
                while j < n && mv[j] <= nav::DROP { j += 1; }
                let off = self.step_off && (path[i * 3] != self.behind_x || path[i * 3 + 2] != self.behind_z);
                if off { j = i + 1; }
                if !self.pending_close.is_empty() { j = i + 1; }
                if !self.follow(&path, i, j) {
                    let k = 1.max(self.failed_step) as usize;
                    if k < n && self.g.inside(path[k * 3 - 3], path[k * 3 - 2], path[k * 3 - 1]) && self.g.inside(path[k * 3], path[k * 3 + 1], path[k * 3 + 2]) {
                        self.nav.blocked_edges.insert(edge(self.g.idx(path[k * 3 - 3], path[k * 3 - 2], path[k * 3 - 1]) as i32, self.g.idx(path[k * 3], path[k * 3 + 1], path[k * 3 + 2]) as i32));
                    }
                    self.unreachable.clear();
                    self.step_off = false;
                    return self.fail("walk");
                }
                if off { self.step_off = false; let (bx, bz) = (self.behind_x, self.behind_z); self.take_down_behind(bx, bz); }
                self.close_pending();
                i = j;
            }
        }
        self.step_off = false;
        self.t_step = -1;
        if super::hungdiag::on() && self.cleaning && !self.rope.is_empty() {
            let top = self.rope[self.rope.len() - 1];
            let dy = top[5] - self.cy();
            let dh = (top[4] - self.cx()).abs() + (top[6] - self.cz()).abs();
            super::hungdiag::count(if dy == 0 && dh == 0 { "route_end_at_rope" } else if dy <= 0 { "route_end_level_or_up" } else if dy <= 2 { "route_end_below1_2" } else { "route_end_below3+" }, 1);
        }
        true
    }

    /// Ladder moves path[from..n).
    fn ladder(&mut self, path: &[i32], from: usize, n: usize) -> bool {
        self.c.hold_attack(false);
        let mut opened: Vec<i32> = Vec::new();
        let mut ok = true;
        let mut i = from;
        while i < n && ok {
            self.failed_step = i as i32;
            let (wx, wy, wz) = (path[i * 3], path[i * 3 + 1], path[i * 3 + 2]);
            if self.g.rung(wx, wy, wz) == 3 {
                if !self.click_hatch(wx, wy, wz) { ok = false; break; }
                opened.push(self.g.idx(wx, wy, wz) as i32);
            }
            let feet = self.feet_of(wx, wy, wz);
            let hang = feet.is_nan();
            if hang && !self.g.hang(wx, wy, wz) { ok = false; break; }
            let ty = if hang { wy as f64 } else { feet };
            let mut budget = 80 + 20 * (wy - self.cy()).abs();
            loop {
                let (dx, dz) = (wx as f64 + 0.5 - self.c.x(), wz as f64 + 0.5 - self.c.z());
                let dist = (dx * dx + dz * dz).sqrt();
                let in_col = self.cx() == wx && self.cz() == wz;
                if if hang { in_col && dist < 0.2 && self.c.y() >= ty - 0.05 && self.c.y() < ty + 0.6 } else { in_col && self.c.on_ground() && self.at_feet(feet) } { break; }
                budget -= 1;
                if budget < 0 { ok = false; break; }
                let on_rung = self.g.rung(self.cx(), self.cy(), self.cz()) != 0;
                let jump = self.c.y() < ty + 0.02 && (!self.c.on_ground() || on_rung);
                if dist > 1e-3 { let pitch = self.c.pitch(); self.c.look(yaw_to(dx, dz), pitch); }
                self.c.keys(dist > 0.06, false, false, false, jump, false, false);
                self.tick();
            }
            if ok { self.close_hatches(&mut opened); }
            i += 1;
        }
        self.c.release_keys();
        if ok && self.g.stand16(path[n * 3 - 3], path[n * 3 - 2], path[n * 3 - 1]) >= 0 {
            self.one = [path[n * 3 - 3], path[n * 3 - 2], path[n * 3 - 1]];
            ok = self.follow_one();
            self.close_hatches(&mut opened);
        }
        ok
    }

    /// One click on a trapdoor from wherever the bot is; true if it changed.
    fn click_hatch(&mut self, x: i32, y: i32, z: i32) -> bool {
        self.c.release_keys();
        if self.c.on_ground() && self.hspeed() > 0.003 { self.settle(); }
        let before = self.g.get(x, y, z);
        if before == 0 || !self.aim_at_block(x, y, z) { return false; }
        self.c.click_use();
        self.tick();
        if self.g.get(x, y, z) == before { self.tick(); }
        self.g.get(x, y, z) != before
    }

    fn close_hatches(&mut self, opened: &mut Vec<i32>) {
        let mut k = opened.len() as i32 - 1;
        while k >= 0 {
            let ku = k as usize;
            k -= 1;
            let cell = opened[ku] as usize;
            let (x, y, z) = (self.g.x_of(cell), self.g.y_of(cell), self.g.z_of(cell));
            if t().rung[self.g.cur[cell] as usize] != 2 { opened.remove(ku); continue; }
            let above = self.c.y() >= y as f64 + 0.99;
            let mut below = self.c.y() <= y as f64 - 0.99 && self.c.y() > y as f64 - 3.0;
            if !above && !below && self.c.y() < y as f64 && self.c.y() > y as f64 - 1.6 && !self.c.on_ground() {
                self.c.release_keys();
                let mut tk = 0;
                while tk < 12 && self.c.y() > y as f64 - 0.99 && !self.c.on_ground() { self.tick(); tk += 1; }
                below = self.c.y() <= y as f64 - 0.99;
            }
            if !above && !below { continue; }
            if above && !self.c.on_ground() { continue; }
            opened.remove(ku);
            if self.g.tgt[cell] != 0 && self.matches(self.g.cur[cell], self.g.tgt[cell]) { continue; }
            self.click_hatch(x, y, z);
        }
    }

    /// Walks from cell a to the neighbouring cell b through a door or gate.
    fn pass_gate(&mut self, ax: i32, ay: i32, az: i32, bx: i32, by: i32, bz: i32) -> bool {
        let tb = t();
        let d: usize = if bx > ax { 0 } else if bx < ax { 1 } else if bz > az { 2 } else { 3 };
        self.close_pending();
        if !self.centre(ax, ay, az) || !self.middle(ax, az) { return false; }
        let mut opened: Vec<usize> = Vec::new();
        for k in 0..4 {
            let (x, y, z) = (if k < 2 { ax } else { bx }, (if k < 2 { ay } else { by }) + (k & 1), if k < 2 { az } else { bz });
            let st = self.g.get(x, y, z) as usize;
            let blocks = (tb.door_edges[st] >> (if k < 2 { d } else { d ^ 1 }) & 1) != 0 || (k == 2 && tb.closed_gate[st]);
            if !blocks { continue; }
            if !tb.hand_door[st] || !self.toggle(x, y, z) {
                for &o in &opened.clone() { let (ox, oy, oz) = (self.g.x_of(o), self.g.y_of(o), self.g.z_of(o)); self.toggle(ox, oy, oz); }
                return false;
            }
            opened.push(self.g.idx(x, y, z));
        }
        self.one = [bx, by, bz];
        let ok = self.follow_one();
        if ok { self.middle(bx, bz); }
        for &cell in &opened {
            if self.g.tgt[cell] != 0 && self.matches(self.g.cur[cell], self.g.tgt[cell]) { continue; }
            let (cx, cy, cz) = (self.g.x_of(cell), self.g.y_of(cell), self.g.z_of(cell));
            let fills_cell = kind_of(self.g.cur[cell]) == Kind::FenceGateBlock;
            if fills_cell && (self.body_in(cx, cy, cz) || self.body_in(cx, cy - 1, cz)) { self.pending_close.push(cell as i32); continue; }
            if !self.toggle(cx, cy, cz) { self.pending_close.push(cell as i32); }
        }
        if ok { self.gates_passed += 1; }
        ok
    }

    /// Closes the gates left open behind as soon as the bot is out of them.
    pub fn close_pending(&mut self) {
        if self.pending_close.is_empty() { return; }
        let mut k = self.pending_close.len() as i32 - 1;
        while k >= 0 {
            let ku = k as usize;
            k -= 1;
            let cell = self.pending_close[ku] as usize;
            let (x, y, z) = (self.g.x_of(cell), self.g.y_of(cell), self.g.z_of(cell));
            if self.body_in(x, y, z) || self.body_in(x, y - 1, z) { continue; }
            self.pending_close.remove(ku);
            if self.g.tgt[cell] != 0 && self.g.cur[cell] != 0 && !self.matches(self.g.cur[cell], self.g.tgt[cell]) && t().hand_door[self.g.cur[cell] as usize] { self.toggle(x, y, z); }
        }
    }

    /// One click on a door or gate; true if it changed.
    pub fn toggle(&mut self, x: i32, y: i32, z: i32) -> bool {
        if !self.c.on_ground() || self.hspeed() > 0.003 { self.settle(); }
        let before = self.g.get(x, y, z);
        if before == 0 || !self.aim_at_block(x, y, z) { return false; }
        self.c.click_use();
        self.tick();
        if self.g.get(x, y, z) == before { self.tick(); }
        self.g.get(x, y, z) != before
    }

    /// During the final clean-up: having stepped off a scaffolding column, break as much of it as can be reached from here.
    fn take_down_behind(&mut self, x: i32, z: i32) {
        if !self.c.on_ground() { self.settle(); }
        let e = self.c.eye();
        let cy = self.cy();
        for y in cy - 5..=cy + 2 {
            if !self.g.inside(x, y, z) { continue; }
            let i = self.g.idx(x, y, z);
            if !self.scaffold.contains(i as i32) || !self.g.is_tower(x, y, z) { continue; }
            if !self.find_break(x, y, z, e[0], e[1], e[2]) { continue; }
            let mut top = y;
            while self.g.is_tower(x, top + 1, z) { top += 1; }
            let cl = self.click.clone();
            if self.break_block(x, y, z, cl.ax, cl.ay, cl.az, 40) {
                let mut n = 0;
                while n < 30 + 3 * (top - y) && self.g.is_tower(x, top, z) && top > y { self.tick(); n += 1; }
                if !self.c.on_ground() { self.settle(); }
            }
            return;
        }
    }

    pub fn centre(&mut self, x: i32, y: i32, z: i32) -> bool {
        if self.cx() == x && self.cz() == z && (self.c.x() - x as f64 - 0.5).abs() < 0.2 && (self.c.z() - z as f64 - 0.5).abs() < 0.2 && self.c.on_ground() { return true; }
        self.one = [x, y, z];
        self.follow_one()
    }

    /// Standing in column (x,z) at level y: makes sure a scaffolding column carries the bot up to level to_y, and climbs there.
    pub fn tower(&mut self, x: i32, y: i32, z: i32, to_y: i32) -> bool { let _ag = super::nav::act("move: putting up a column");
        let tb = t();
        if !self.centre(x, y, z) || !self.middle(x, z) { return false; }
        let fast_tower = crate::sw::sw().fast_tower;
        let mut last_pitch = f32::NAN;
        for _guard in 0..800 {
            if !self.c.on_ground() { self.settle(); }
            if self.cx() != x || self.cz() != z { return false; }
            if (self.c.y() - self.cy() as f64).abs() > 0.02 && !self.middle(x, z) { return false; }
            let f = self.cy();
            let mut top = if self.g.is_tower(x, f, z) { f } else { f - 1 };
            let any = self.g.is_tower(x, top, z);
            if any { while self.g.is_tower(x, top + 1, z) { top += 1; } }
            if any && top >= to_y - 1 { break; }
            let next = if any { top + 1 } else { f };
            let there = self.g.get(x, next, z);
            if there != 0 && !tb.replaceable[there as usize] { return self.fail("tower: in the way"); }
            if self.count(self.tower_item) == 0 || !self.hold(self.tower_item) { return false; }
            let (s_here, s_below) = (self.g.is_tower(x, f, z), self.g.is_tower(x, f - 1, z));
            let pitch: f32;
            let mut sneak = false;
            if self.g.is_tower(x, (self.c.y() + 1.62).floor() as i32, z) { pitch = -90.0; }
            else if s_here && !s_below { pitch = 90.0; sneak = true; }
            else if !s_here && !s_below { pitch = 90.0; sneak = tb.interactive[self.g.get(x, f - 1, z) as usize]; }
            else { if !self.descend(x, f - 1, z) { return self.fail("tower: could not get into the column"); } continue; }
            // FASTTOWER (sl): from inside the column the next pieces go up one per tick, without the look tick and the waits
            let fast = fast_tower && !sneak && pitch == -90.0 && last_pitch == -90.0 && self.c.pitch() == -90.0;
            if sneak { self.c.keys(false, false, false, false, false, true, false); self.tick(); self.tick(); }
            let yaw = self.c.yaw();
            self.c.look(yaw, pitch);
            if !fast { self.tick(); }
            let hit = self.c.pick(self.c.yaw(), pitch);
            let mut ok = false;
            if let Some(h) = hit {
                let pred = self.oracle.predict(&self.c.w, self.tower_item, h.pos, h.face, h.loc, h.inside, self.c.yaw(), pitch, sneak);
                let pa = self.oracle.placed_at;
                ok = pred != 0 && tb.scaffolding[pred as usize] && pa.x == x && pa.y == next && pa.z == z;
            }
            if ok { self.c.click_use(); self.tick(); }
            if sneak { self.c.release_keys(); self.tick(); }
            if ok && !self.g.is_tower(x, next, z) { self.tick(); }
            if !ok || !self.g.is_tower(x, next, z) { return self.fail("tower: no block"); }
            self.placed += 1; self.n_tower_blocks += 1;
            self.ev_placed(x, next, z);
            super::scafdiag::set_move("tower");
            self.add_scaffold(x, next, z);
            last_pitch = pitch;
            if !fast_tower || pitch != -90.0 { self.tick(); self.tick(); }
        }
        if self.cy() == to_y && self.c.on_ground() { return true; }
        if self.cy() > to_y { self.descend(x, to_y, z) } else { self.climb(x, to_y, z) }
    }

    /// STILT (sl): standing in cell (px,py,pz) on a walkway piece at its limit, put a loose block under that piece by
    /// clicking the piece's bottom face (a forced hit). The walkway counts from 0 again once the game has re-read it.
    pub fn stilt(&mut self, px: i32, py: i32, pz: i32) -> bool { let _ag = super::nav::act("move: putting up a column");
        if self.count(self.scaffold_item) == 0 || !self.hold(self.scaffold_item) { return false; }
        if !self.centre(px, py, pz) || !self.middle(px, pz) { return false; }
        if !self.c.on_ground() { self.settle(); }
        let sy = py - 2;
        if self.cx() != px || self.cy() != py || self.cz() != pz || !self.g.is_tower(px, py - 1, pz) || self.g.get(px, sy, pz) != 0 { return false; }
        let hit = crate::physics::Hit { pos: crate::geom::p(px, py - 1, pz), face: 0, loc: [px as f64 + 0.5, (py - 1) as f64, pz as f64 + 0.5], inside: false };
        let pred = self.oracle.predict(&self.c.w, self.scaffold_item, hit.pos, hit.face, hit.loc, hit.inside, self.c.yaw(), 90.0, false);
        let pa = self.oracle.placed_at;
        if pred == 0 || pa.x != px || pa.y != sy || pa.z != pz { self.mi.stilt_fails += 1; return false; }
        let yaw = self.c.yaw();
        self.c.look(yaw, 90.0);
        self.c.force_hit(hit);
        self.c.click_use();
        self.tick();
        if self.g.get(px, sy, pz) == 0 { self.tick(); }
        if self.g.get(px, sy, pz) == 0 { self.mi.stilt_fails += 1; return false; }
        self.placed += 1; self.mi.n_stilts += 1;
        self.ev_placed(px, sy, pz);
        self.add_scaffold(px, sy, pz);
        self.tick(); self.tick();
        true
    }

    /// (candidate `walkway`) Standing in cell (px,py,pz) on the top piece of a scaffolding column: put a piece of
    /// scaffolding beside that piece towards (x,z) - looking straight down at the piece underfoot, facing that way,
    /// one click - and step onto it.
    pub fn wing(&mut self, px: i32, py: i32, pz: i32, x: i32, z: i32) -> bool {
        let tb = t();
        if self.count(self.tower_item) == 0 || !self.hold(self.tower_item) { return false; }
        if !self.centre(px, py, pz) || !self.middle(px, pz) { return false; }
        if !self.c.on_ground() { self.settle(); }
        if self.cx() != px || self.cy() != py || self.cz() != pz || !self.g.is_tower(px, py - 1, pz) || self.g.get(x, py - 1, z) != 0 { return false; }
        let yaw = yaw_to((x - px) as f64, (z - pz) as f64);
        self.c.look(yaw, 90.0);
        self.tick();
        let hit = self.c.pick(self.c.yaw(), 90.0);
        let mut ok = false;
        if let Some(h) = hit {
            let pred = self.oracle.predict(&self.c.w, self.tower_item, h.pos, h.face, h.loc, h.inside, self.c.yaw(), 90.0, false);
            let pa = self.oracle.placed_at;
            ok = pred != 0 && tb.scaffolding[pred as usize] && pa.x == x && pa.y == py - 1 && pa.z == z && val(pred, crate::props::P_DISTANCE) < 7;
        }
        if ok { self.c.click_use(); self.tick(); }
        if ok && !self.g.is_tower(x, py - 1, z) { self.tick(); }
        if !ok || !self.g.is_tower(x, py - 1, z) {
            if self.verbose { let pa = self.oracle.placed_at; let m = format!("walkway piece from {} to {}: hit {:?} predicted at {},{},{} ok={ok} underfoot {} there {} pos {:.2},{:.2},{:.2}", self.rel(px, py, pz), self.rel(x, py, z), hit.as_ref().map(|h| (h.pos.x, h.pos.y, h.pos.z, h.face)), pa.x, pa.y, pa.z, t().name(self.g.get(px, py - 1, pz)), t().name(self.g.get(x, py - 1, z)), self.c.x(), self.c.y(), self.c.z()); self.log(&m); }
            return self.fail("walkway piece: no block");
        }
        self.placed += 1; self.n_tower_blocks += 1; self.n_wings += 1;
        self.ev_placed(x, py - 1, z);
        self.add_scaffold(x, py - 1, z);
        // (with `walkdown` the bot takes the run down itself on leaving it; without, the run stays for the clean-up)
        if self.walk_down() { self.wing_recs.push(self.g.idx(x, py - 1, z) as i32); } else { self.wings_hang = true; }
        self.set_hang_floor(true);
        self.one = [x, py, z];
        self.follow_one()
    }

    /// (candidate `walkway`) Takes down the walkway pieces the bot has put out: for each piece that hangs directly on a
    /// column standing on something, the bot gets onto that column's top (no new blocks for the way) and breaks the
    /// piece - what hangs on it falls with it. What it cannot get at is left to the clean-up.
    pub fn wings_down(&mut self) { let _ag = super::nav::act("taking the walkway down");
        let tb = t();
        self.end_lean();
        let mut failed: Vec<i32> = Vec::new();
        let n0 = self.wing_recs.len();
        let (t0, at0) = (self.ticks, self.rel(self.cx(), self.cy(), self.cz()));
        for _guard in 0..200 {
            let (g, sc) = (&self.g, &self.scaffold);
            self.wing_recs.retain(|&c| sc.contains(c) && tb.scaffolding[g.cur[c as usize] as usize]);
            // the nearest piece that hangs directly on a standing column
            let (bx, by, bz) = (self.cx(), self.cy(), self.cz());
            let mut best: Option<(i32, [i32; 3], [i32; 3])> = None;
            let mut best_d = i32::MAX;
            for &c in &self.wing_recs {
                if failed.contains(&c) { continue; }
                let cu = c as usize;
                let (x, y, z) = (self.g.x_of(cu), self.g.y_of(cu), self.g.z_of(cu));
                if val(self.g.cur[cu], crate::props::P_DISTANCE) != 1 || self.g.is_tower(x, y - 1, z) { continue; }
                for d in 0..4 {
                    let (nx, nz) = (x + DXH[d], z + DZH[d]);
                    if !self.g.inside(nx, y, nz) { continue; }
                    let ns = self.g.get(nx, y, nz);
                    if !tb.scaffolding[ns as usize] || val(ns, crate::props::P_DISTANCE) != 0 { continue; }
                    let dd = (nx - bx).abs() + (nz - bz).abs() + (y + 1 - by).abs();
                    if dd < best_d { best_d = dd; best = Some((c, [x, y, z], [nx, y + 1, nz])); }
                }
            }
            let Some((c, p, s)) = best else { break; };
            // (a column the bot has gone far from is not walked back to: its walkway is left to the clean-up)
            if best_d > 12 { break; }
            let mut there = self.cx() == s[0] && self.cy() == s[1] && self.cz() == s[2] && self.c.on_ground();
            if !there {
                if !self.c.on_ground() { self.settle(); }
                self.nav.start_h = self.start_h_now();
                self.towers_off = true;
                there = self.nav_search(self.cx(), self.cy(), self.cz(), s[0], s[1], s[2], 3000, false) && self.travel();
                self.towers_off = false;
            }
            let mut ok = false;
            if there {
                if !self.c.on_ground() { self.settle(); }
                let e = self.c.eye();
                if self.find_break(p[0], p[1], p[2], e[0], e[1], e[2]) {
                    let cl = self.click.clone();
                    ok = self.break_block(p[0], p[1], p[2], cl.ax, cl.ay, cl.az, 40);
                    // the run falls piece by piece: wait until none has gone for 6 ticks
                    let (mut last, mut still, mut n) = (usize::MAX, 0, 0);
                    while ok && n < 60 && still < 6 {
                        self.tick(); n += 1;
                        let k = self.wing_recs.iter().filter(|&&q| tb.scaffolding[self.g.cur[q as usize] as usize]).count();
                        if k == last { still += 1; } else { still = 0; last = k; }
                    }
                    if !self.c.on_ground() { self.settle(); }
                }
            }
            if !ok || tb.scaffolding[self.g.cur[c as usize] as usize] { failed.push(c); }
        }
        let (g, sc) = (&self.g, &self.scaffold);
        self.wing_recs.retain(|&c| sc.contains(c) && tb.scaffolding[g.cur[c as usize] as usize]);
        let left = self.wing_recs.len();
        self.wings_dropped += (n0 - left.min(n0)) as i64;
        self.wings_left += left as i64;
        if left > 0 { self.wings_hang = true; }
        if super::nav::acts_on() && std::env::var_os("MCSIM_CLIMBLOG").is_some() { eprintln!("WINGSDOWN t={} ticks={} pieces={} left={} failed={} from {} to {}", self.ticks, self.ticks - t0, n0, left, failed.len(), at0, self.rel(self.cx(), self.cy(), self.cz())); }
        self.wing_recs.clear();
    }

    /// Standing in cell (x,y,z) on a full block: jump and put a loose block into that cell, ending on top of it.
    pub fn pillar(&mut self, x: i32, y: i32, z: i32) -> bool { let _ag = super::nav::act("move: pillar");
        if self.count(self.scaffold_item) == 0 { return false; }
        if !self.hold(self.scaffold_item) || !self.centre(x, y, z) { return false; }
        self.settle();
        // (candidate `nostand2`) On a hopper: out of the bowl onto the rim first. From the bowl a jump ends 1/16 short
        // of the height at which a block fits under the feet; from the rim it is a jump like on any full block.
        if self.in_bowl() && !self.onto_rim(x, z) { return self.fail("pillar: no way onto the hopper's rim"); }
        let y0 = self.c.y();
        let yaw = self.c.yaw();
        self.c.look(yaw, 90.0);
        let sneak = t().interactive[self.g.get(x, y - 1, z) as usize];
        if sneak { self.c.keys(false, false, false, false, false, true, false); self.tick(); }
        self.c.keys(false, false, false, false, true, sneak, false);
        let mut ok = false;
        for n in 0..14 {
            // (y0 is y, or half a block more on a fence)
            if !ok && self.c.y() >= (if crate::rev::rev().a1 { y as f64 } else { y0 }) + 1.0 && self.g.get(x, y, z) == 0 { self.c.click_use(); }
            self.tick();
            if n == 0 { self.c.keys(false, false, false, false, false, sneak, false); }
            if self.g.get(x, y, z) != 0 { ok = true; }
            if self.c.on_ground() && n > 2 { break; }
        }
        self.c.release_keys();
        if ok { self.placed += 1; self.ev_placed(x, y, z); super::scafdiag::set_move("pillar"); self.add_scaffold(x, y, z); self.n_pillar_moves += 1; } else { self.fail("pillar: no block appeared"); }
        self.settle();
        ok
    }

    /// (candidate `nostand2`) In the bowl of the hopper in column (x,z): a few sneaking steps off the middle, until the
    /// feet are on the rim (the body is 0.6 wide, the bowl 0.75), and a step back against the momentum, so that the
    /// body stays inside the column - beside it the ceiling may be lower, and the jump would end under it.
    pub fn onto_rim(&mut self, x: i32, z: i32) -> bool {
        let top = self.c.y().floor() + 1.0;
        // (the way the bot is off the middle already; sneaking first, so that the first step is a sneaking one)
        let (ox, oz) = (self.c.x() - x as f64 - 0.5, self.c.z() - z as f64 - 0.5);
        let (ax, az) = if ox.abs() >= oz.abs() { (if ox < 0.0 { -1.0 } else { 1.0 }, 0.0) } else { (0.0, if oz < 0.0 { -1.0 } else { 1.0 }) };
        let pitch = self.c.pitch();
        self.c.look(yaw_to(ax, az), pitch);
        self.c.keys(false, false, false, false, false, true, false);
        self.tick(); self.tick();
        let mut n = 0;
        // (0.075 off the middle the body touches the rim; a little further, so that it does not slide back in)
        while n < 30 && !(self.c.on_ground() && (self.c.y() - top).abs() < 1e-3 && (self.c.x() - x as f64 - 0.5).abs().max((self.c.z() - z as f64 - 0.5).abs()) >= 0.09) {
            self.c.keys(true, false, false, false, false, true, false);
            self.tick();
            n += 1;
        }
        if self.hspeed() > 0.035 { self.c.keys(false, true, false, false, false, true, false); self.tick(); }
        self.c.keys(false, false, false, false, false, true, false);
        let mut i = 0;
        while i < 20 && !(self.c.on_ground() && self.hspeed() < 0.003) { self.tick(); i += 1; }
        self.c.release_keys();
        self.tick();
        self.c.on_ground() && (self.c.y() - top).abs() < 1e-3 && self.cx() == x && self.cz() == z
            && (self.c.x() - x as f64 - 0.5).abs() < 0.2 && (self.c.z() - z as f64 - 0.5).abs() < 0.2
    }

    /// From cell (px,py,pz), standing on a full block, put a loose block beside that block towards (x,z) and step onto it.
    /// (SNOWDIG) Moves.snowDig: breaks the powder snow in column (x,z) from y1 down to y0 (top first) from where the bot stands.
    pub fn snow_dig(&mut self, x: i32, y0: i32, y1: i32, z: i32) -> bool {
        let mut yy = y1;
        while yy >= y0 {
            let w = self.g.get(x, yy, z);
            if !super::surv::powder(w) { yy -= 1; continue; }
            self.settle();
            let e = self.c.eye();
            if !self.find_break(x, yy, z, e[0], e[1], e[2]) || { let cl = self.click.clone(); let bt = 40.max(self.break_ticks(w) + 20); !self.break_block(x, yy, z, cl.ax, cl.ay, cl.az, bt) } {
                if self.verbose { self.log(&format!("snow dig failed at {}", self.rel(x, yy, z))); }
                return false;
            }
            self.cl.snow_dug += 1;
            yy -= 1;
        }
        true
    }

    /// (SNOWDIG) Moves.snowEscape: the bot is in powder snow (knocked or slipped in; it sinks and freezes there, and no
    /// stand around it counts as one to start from): the powder snow at its feet and head goes first.
    pub fn snow_escape(&mut self) {
        let mut any = false;
        let (x0, x1, z0, z1) = ((self.c.x() - 0.31).floor() as i32, (self.c.x() + 0.31).floor() as i32, (self.c.z() - 0.31).floor() as i32, (self.c.z() + 0.31).floor() as i32);
        let (y0, y1) = ((self.c.y() + 0.01).floor() as i32, (self.c.y() + 1.79).floor() as i32);
        for x in x0..=x1 { for z in z0..=z1 {
            let mut yy = y1;
            while yy >= y0 {
                let w = self.g.get(x, yy, z);
                if !super::surv::powder(w) { yy -= 1; continue; }
                any = true;
                let e = self.c.eye();
                let (mut ax, mut ay, mut az) = (x as f64 + 0.5, yy as f64 + 0.5, z as f64 + 0.5);
                if self.find_break(x, yy, z, e[0], e[1], e[2]) { ax = self.click.ax; ay = self.click.ay; az = self.click.az; }
                let bt = 40.max(self.break_ticks(w) + 20);
                if self.break_block(x, yy, z, ax, ay, az, bt) { self.cl.snow_dug += 1; }
                else if self.verbose { self.log(&format!("snow escape failed at {}", self.rel(x, yy, z))); }
                yy -= 1;
            }
        } }
        if any { self.cl.snow_escapes += 1; self.settle(); }
    }

    pub fn bridge(&mut self, px: i32, py: i32, pz: i32, x: i32, z: i32) -> bool { let _ag = super::nav::act("move: bridge");
        if self.count(self.scaffold_item) == 0 { return false; }
        let dir: usize = if x > px { 0 } else if x < px { 1 } else if z > pz { 2 } else { 3 };
        if !self.hold(self.scaffold_item) || !self.lean(px, py, pz, dir) { self.fail("bridge: lean failed"); self.end_lean(); return false; }
        let e = self.c.eye();
        let mut ok = false;
        let mask = 1 << (if dir == 0 { 4 } else if dir == 1 { 5 } else if dir == 2 { 2 } else { 3 });
        if self.find_click(x, py - 1, z, self.scaffold_state, None, e[0], e[1], e[2], true, mask) {
            let cl = self.click.clone();
            self.c.look(cl.yaw, cl.pitch);
            self.c.click_use();
            self.c.keys(false, false, false, false, false, true, false);
            self.tick();
            ok = self.g.get(x, py - 1, z) != 0 && !(crate::sw::sw().flood_seal && super::surv::water(self.g.get(x, py - 1, z)));
        }
        self.leaning = false;
        self.hold_sneak = false;
        self.c.release_keys();
        if !ok { self.tick(); return false; }
        self.placed += 1;
        self.ev_placed(x, py - 1, z);
        self.n_bridge_moves += 1;
        super::scafdiag::set_move("bridge");
        self.add_scaffold(x, py - 1, z);
        self.one = [x, py, z];
        self.follow_one()
    }

    /// Standing on a scaffold block in cell (x,y,z): break it (and any directly under it down to target_y) and sink.
    pub fn dig_down(&mut self, x: i32, y: i32, z: i32, target_y: i32) -> bool {
        self.n_dig_moves += 1;
        if !self.centre(x, y, z) { return false; }
        let mut yy = y - 1;
        while yy >= target_y {
            if self.g.get(x, yy, z) != 0 {
                if !self.scaffold.contains(self.g.idx(x, yy, z) as i32) { break; }
                let on_top = self.g.get(x, yy + 1, z);
                if on_top != 0 && t().no_collision[on_top as usize] { let bt = 40.max(self.break_ticks(on_top)); self.break_block(x, yy + 1, z, x as f64 + 0.5, yy as f64 + 1.03, z as f64 + 0.5, bt); }
                let bt = 80.max(self.break_ticks(self.g.get(x, yy, z)));
                if !self.break_block(x, yy, z, x as f64 + 0.5, yy as f64 + 1.0, z as f64 + 0.5, bt) { return false; }
            }
            yy -= 1;
        }
        let mut n = 0;
        while n < 200 && !(self.c.on_ground() && self.cy() <= target_y) { self.tick(); n += 1; }
        self.settle();
        self.cy() == target_y
    }

    /// Gets next to a walled-in cell by breaking a way to it through the build.
    pub fn tunnel_to(&mut self, x: i32, y: i32, z: i32) -> bool { let _tg = super::nav::tag("tunnel_to");
        self.undo_rope();
        // (MCSIM_PFTUNCHECK: the loop below runs all the same, and a way it finds after "no way to any" is reported)
        let hopeless = crate::rev::rev().pf_tun && self.tunnel_hopeless(x, y, z);
        if hopeless && !super::nav::pftun_check() { return false; }
        for dy in [0, -1] { for d in 0..4 {
            let (nx, ny, nz) = (x + DXH[d], y + dy, z + DZH[d]);
            if !self.g.inside(nx, ny, nz) || ny < self.g.oy { continue; }
            self.nav.mine = true;
            self.nav.effort = 20;
            let mut ok = self.search(nx, ny, nz, 60000);
            if !ok { self.pocket = self.enclosed(); if shutstat() { eprintln!("shutstat t={} at={} expanded={} exhausted={} pocket={}", self.ticks, self.rel(self.cx(), self.cy(), self.cz()), self.nav.expanded, self.nav.exhausted, self.pocket); } self.desperate = true; ok = self.search(nx, ny, nz, 60000); if !ok && self.pocket && crate::rev::rev().last_break && crate::ckpt::armed(self.ticks) { self.reckless = true; ok = self.search(nx, ny, nz, 60000); self.reckless = false; if ok { self.reckless_ways += 1; } } self.desperate = false; if ok && self.pocket { self.pocket_ways += 1; } self.pocket = false; }
            self.nav.mine = false;
            self.nav.effort = 1;
            if ok && hopeless { eprintln!("pftun MISS: a way to {} though none to any neighbour of {}", self.rel(nx, ny, nz), self.rel(x, y, z)); }
            let mined_was = self.mined;
            if ok && self.travel() { return true; }
            // (candidate "reuse") the bot broke a way open and then could not step into it from where it stood: the
            // way that is open now is tried once more, without breaking anything, before another side is broken open
            if ok && self.mined > mined_was && crate::rev::rev().dear_break {
                self.unreachable.clear(); self.bad_stand.clear();
                if !self.c.on_ground() { self.settle(); }
                if self.search(nx, ny, nz, 60000) && self.travel() { return true; }
            }
        } }
        false
    }

    /// Before `tunnel_to` asks for a way to each of the eight places next to the cell in turn (twice each: by the
    /// usual rules, then by the last-resort ones): one question for a way to any of them, with the same rules, from
    /// the same spot, with no less budget. No way to any (and not for want of room around the bot, which is what the
    /// second tries of `search` are for): then there is taken to be none to each, and up to sixteen searches are not
    /// made. (Not a proof: each of those searches heads for its own place. MCSIM_PFTUNCHECK reports the misses.)
    fn tunnel_hopeless(&mut self, x: i32, y: i32, z: i32) -> bool {
        if !self.g.inside(x, y, z) { return false; }
        let mut cells: Vec<i32> = Vec::new();
        let mut xyz: Vec<(i32, i32, i32)> = Vec::new();
        for dy in [0, -1] { for d in 0..4 {
            let (nx, ny, nz) = (x + DXH[d], y + dy, z + DZH[d]);
            if self.g.inside(nx, ny, nz) && ny >= self.g.oy { cells.push(self.g.idx(nx, ny, nz) as i32); xyz.push((nx, ny, nz)); }
        } }
        if cells.is_empty() { return false; }
        // (a bot that is not standing: `search` waits for it first, every time - this question must cost no time)
        if !self.c.on_ground() || !self.g.inside(self.cx(), self.cy(), self.cz()) { return false; }
        // (the rules of `search` as `tunnel_to` calls it)
        self.nav.start_h = self.start_h_now();
        self.nav.towers_on = self.have_tower && !self.towers_off && !self.no_scaffold_nav;
        let thrifty = self.cleaning && self.force_mine;
        let was = (self.nav.mine, self.nav.effort, self.nav.tower_penalty, self.nav.scaffold_penalty, self.nav.extra_effort, self.desperate);
        self.nav.mine = true;
        self.nav.effort = if thrifty { 4 } else { 20 };
        if thrifty { self.nav.tower_penalty = 120; self.nav.scaffold_penalty = 170; }
        // (a neighbour is at most one step and one level further from the bot than the cell is)
        // Twice the budget of one of those searches: the nearest of the eight places draws this search first, and
        // that need not be the one with a way to it (with the budget of one search, 3 answers "none" were wrong
        // on the tunnelling builds of the dev sets; with twice, none).
        let d = (x - self.cx()).abs() + (z - self.cz()).abs() + 3 * (y - self.cy()).abs();
        self.nav.extra_effort += self.nav.effort * 80 * 4 + self.nav.effort * (400 + 80 * (d + 4));
        let _tg = super::nav::tag("tun_any");
        self.nav.goal_any = cells;
        self.nav.goal_xyz = xyz;
        let mut hopeless = true;
        for desperate in [false, true] {
            self.desperate = desperate;
            let ok = self.nav_search(self.cx(), self.cy(), self.cz(), x, y, z, 60000, true);
            if ok || self.nav.expanded <= 400 { hopeless = false; break; }
        }
        self.nav.goal_any.clear();
        self.nav.goal_xyz.clear();
        (self.nav.mine, self.nav.effort, self.nav.tower_penalty, self.nav.scaffold_penalty, self.nav.extra_effort, self.desperate) = was;
        hopeless
    }
}

/// MCSIM_SHUTSTAT: one line on stderr for every last-resort search (where the bot is, how many places it could get to).
pub fn losses() -> bool { static V: std::sync::OnceLock<bool> = std::sync::OnceLock::new(); *V.get_or_init(|| std::env::var_os("MCSIM_LOSSES").is_some()) }
// (candidate "dearbreak") set while `tunnel_to` heads for the foot of a scaffolding tower
thread_local! { static FOR_TOWER: std::cell::Cell<bool> = const { std::cell::Cell::new(false) }; }
pub struct TowerGuard(bool);
pub fn for_tower() -> TowerGuard { TowerGuard(FOR_TOWER.with(|f| f.replace(true))) }
impl Drop for TowerGuard { fn drop(&mut self) { let was = self.0; FOR_TOWER.with(|f| f.set(was)); } }
/// (MCSIM_LOSSES) the bot's own functions on the stack where a block went away, innermost first
pub fn loss_path() -> String {
    let bt = std::backtrace::Backtrace::force_capture().to_string();
    let mut out: Vec<String> = Vec::new();
    for l in bt.lines() {
        let l = l.trim();
        let Some(p) = l.find("mcsim::bot::") else { continue };
        let name = l[p + "mcsim::bot::".len()..].trim_end_matches(|c: char| c == '}' || c == '{').replace("<impl mcsim::bot::state::Bot>::", "");
        let name = name.split("::{{closure}}").next().unwrap_or("").to_string();
        let short = name.rsplit("::").next().unwrap_or("").to_string();
        if short.is_empty() || matches!(short.as_str(), "on_block_change" | "loss_path" | "break_block" | "tick" | "sync" | "body_tick" | "travel_impl" | "travel" | "go_to_travel") { continue; }
        if out.last() != Some(&short) { out.push(short); }
        if out.len() >= 8 { break; }
    }
    out.join("<")
}
pub fn shutstat() -> bool {
    static V: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *V.get_or_init(|| std::env::var_os("MCSIM_SHUTSTAT").is_some())
}

impl Bot {
    /// (SWIM) Moves.swim: through route cells from..to-1 that the planner reached by swimming - forward with jump held
    /// (it keeps the head at the surface and lifts the player out over a bank one block up), no sprint; a water cell
    /// counts as reached when the body is near its middle, a bank cell when standing in it.
    pub fn swim(&mut self, path: &[i32], from: usize, to: usize) -> bool {
        let t0 = self.ticks;
        let r = self.swim0(path, from, to);
        self.cl.swim_ticks += self.ticks - t0;
        r
    }
    fn swim0(&mut self, path: &[i32], from: usize, to: usize) -> bool {
        for i in from..to {
            let (wx, wy, wz) = (path[i * 3], path[i * 3 + 1], path[i * 3 + 2]);
            self.failed_step = i as i32;
            let water = self.g.swim_cell(wx, wy, wz);
            let last_water = water && i == to - 1;
            let mut budget = 80 + 20 * 0.max((self.cy() - wy).abs());
            let mut stuck = 0;
            let (mut lx, mut lz) = (self.c.x(), self.c.z());
            loop {
                let (dx, dz) = (wx as f64 + 0.5 - self.c.x(), wz as f64 + 0.5 - self.c.z());
                let dist = (dx * dx + dz * dz).sqrt();
                if water && !last_water && self.cx() == wx && self.cz() == wz && dist < 0.45 { break; }
                if water && last_water && self.cx() == wx && self.cz() == wz && dist < 0.3 { break; }
                if !water && self.c.on_ground() && self.cx() == wx && self.cz() == wz && (self.c.y() - (wy as f64 + 0.max(self.g.stand16(wx, wy, wz)) as f64 / 16.0)).abs() < 0.05 { break; }
                budget -= 1;
                if budget < 0 || self.c.dead() { return false; }
                self.c.look(super::yaw_to(dx, dz), 0.0);
                let fwd = dist > if water { 0.15 } else { 0.1 };
                self.c.keys(fwd, false, false, false, true, false, false);
                self.tick();
                let mv = (self.c.x() - lx).abs() + (self.c.z() - lz).abs();
                if mv < 1e-3 { stuck += 1; if stuck > 40 { return false; } } else { stuck = 0; }
                lx = self.c.x(); lz = self.c.z();
            }
        }
        // on the bank at the end: let the body come to rest
        self.c.release_keys();
        let mut k = 0;
        while k < 10 && self.c.on_ground() && self.hspeed() > 0.01 { self.tick(); k += 1; }
        true
    }
}
