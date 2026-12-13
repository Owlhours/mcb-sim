//! Trips to the supply chests (the Java version's `Supplies`).
use super::state::{content_item, Bot, Stock};
use super::*;
use crate::sim::CLICK_QUICK_MOVE;
use crate::tables::*;

/// Insertion-ordered item -> count map (LinkedHashMap<Item, Integer>).
#[derive(Default)]
struct Need(Vec<(u16, i32)>);
impl Bot {
    /// Supplies.aimContainer: CHEST_DIRECT (127c323d, MCB_CHESTDIRECT) clicks the container's own block as a forced hit,
    /// no turn; else the look at the container's fixed point (MCB_CHESTAIM, off, is refused).
    pub fn aim_container(&mut self, first: &Stock) {
        if crate::sw::sw().chest_direct && self.g.get(first.chest_x, first.chest_y, first.chest_z) != 0 {
            let e = self.c.eye();
            self.c.force_hit(direct_hit(first.chest_x, first.chest_y, first.chest_z, e[0], e[1], e[2]));
            return;
        }
        self.look_at(first.chest_x as f64 + 0.5, first.chest_y as f64 + 0.45, first.chest_z as f64 + 0.7);
    }

    /// Supplies.tempSlotsWanted: inventory slots the temporary blocks still to be taken on this trip need
    fn temp_slots_wanted(&self, need: &Need) -> i32 {
        let mut n = 0;
        for &(it, want) in need.0.iter() {
            if !(it == self.scaffold_item || it == self.tower_item) || self.in_depot(it) == 0 { continue; }
            let m = want - self.count(it);
            if m > 0 { n += (m.min(self.in_depot(it)) + 63) / 64; }
        }
        n
    }
}
impl Need {
    fn get(&self, it: u16) -> Option<i32> { self.0.iter().find(|e| e.0 == it).map(|e| e.1) }
    fn get_or0(&self, it: u16) -> i32 { self.get(it).unwrap_or(0) }
    fn contains(&self, it: u16) -> bool { self.0.iter().any(|e| e.0 == it) }
    fn put(&mut self, it: u16, v: i32) { if let Some(e) = self.0.iter_mut().find(|e| e.0 == it) { e.1 = v; } else { self.0.push((it, v)); } }
    fn merge(&mut self, it: u16, v: i32) { if let Some(e) = self.0.iter_mut().find(|e| e.0 == it) { e.1 += v; } else { self.0.push((it, v)); } }
    fn index_of(&self, it: u16) -> i32 { self.0.iter().position(|e| e.0 == it).map(|k| k as i32).unwrap_or(-1) }
}

fn triplog() -> bool { static V: std::sync::OnceLock<bool> = std::sync::OnceLock::new(); *V.get_or_init(|| std::env::var_os("MCSIM_TRIPLOG").is_some()) }

impl Bot {
    fn inv_line(&self) -> String {
        let mut m: Vec<(u16, i32)> = Vec::new();
        for iv in 0..36 { let st = self.c.pl.inv[iv]; if st.count == 0 { continue; } if let Some(e) = m.iter_mut().find(|e| e.0 == st.item) { e.1 += st.count as i32; } else { m.push((st.item, st.count as i32)); } }
        format!("free={} {}", self.free_slots(), m.iter().map(|e| format!("{}:{}", t().items[e.0 as usize].name, e.1)).collect::<Vec<_>>().join(","))
    }
    /// Goes to the chests and loads up for the cells still to do, lowest layers first.
    pub fn restock(&mut self, from_layer: i32) { let _ag = super::nav::act("restock trip");
        self.restocking = true;
        // (diagnostic MCSIM_TRIPLOG: one line per trip - where from, for what, what came of it; no change to the bot)
        let lg = triplog();
        let (t0, at0, inv0) = (self.ticks, self.rel(self.cx(), self.cy(), self.cz()), if lg { self.inv_line() } else { String::new() });
        let (mf, st0) = (self.must_fetch, self.stranded);
        self.fd_restock(true);
        self.restock0(from_layer);
        self.fd_restock(false);
        if lg { eprintln!("TRIP {} t={} placed={} took={} from={} act={} must={} depot={} stranded={}->{} at={} | {} => {}", self.trips, t0, self.cells_placed, self.ticks - t0, at0, super::nav::act_now(), if mf != 0 { t().items[mf as usize].name.clone() } else { "-".into() }, if mf != 0 { self.in_depot(mf) } else { -1 }, st0, self.stranded, self.rel(self.cx(), self.cy(), self.cz()), inv0, self.inv_line()); }
        self.restocking = false;
        // (354607e3 hugefix: STARVE, QUARRY, DROPWATCH after each trip; each is off before that revision)
        self.starve_check();
        self.quarry_check(0);
        self.drop_watch();
    }

    /// (candidate "pots") How many of this plant the pots still to fill take (one stack at most).
    fn plants_wanted(&self, plant: u16) -> i32 {
        let mut n = 0i32;
        for i in 0..self.g.tgt.len() { let tg = self.g.tgt[i]; if tg != 0 && self.g.cur[i] != tg && content_item(tg) == plant && !self.matches(self.g.cur[i], tg) { n += 1; } }
        n.clamp(1, t().items[plant as usize].stack as i32)
    }

    fn restock0(&mut self, _from_layer: i32) {
        let tb = t();
        self.loose_fails.clear();
        self.loose_blocked.clear();
        self.nav.blocked_edges.clear();
        self.end_lean();
        if !self.rope.is_empty() { self.undo_rope(); }
        if !self.wing_recs.is_empty() { self.wings_down(); }
        self.trips += 1;
        if self.events.is_some() { let l = format!("{} T {}\n", self.ticks, self.trips); self.ev_write(&l); }
        let mut need = Need::default();
        let mut slots_used = 0i32;
        if self.must_fetch != 0 { need.put(self.must_fetch, if self.fetch_few { self.plants_wanted(self.must_fetch) } else { tb.items[self.must_fetch as usize].stack as i32 }); slots_used += 1; }
        if self.must_fetch_extra != 0 { need.merge(self.must_fetch_extra, self.plants_wanted(self.must_fetch_extra)); slots_used += 1; }
        let pots = crate::cand::on("pots") && crate::ckpt::armed(self.ticks);
        let mut want_loose = (64 * 4).min(64 + 64 * self.scaffold_trips);
        let mut want_tower = (64 * 6).min(128 + 64 * self.tower_trips);
        // (1885a4b7, huge round 2) RS_LOOSE / RS_TOWER (MCB_RS_LOOSE=n, MCB_RS_TOWER=n stacks; armed from a checkpoint's tick)
        if crate::ckpt::armed(self.ticks) { let sw = crate::sw::sw(); if sw.rs_loose >= 0 { want_loose = want_loose.min(64 * sw.rs_loose); } if sw.rs_tower >= 0 { want_tower = want_tower.min(64 * sw.rs_tower); } }
        need.merge(self.scaffold_item, want_loose);
        if self.count(self.scaffold_item) < 16 { self.scaffold_trips += 1; }
        need.merge(self.tower_item, want_tower);
        if self.count(self.tower_item) < 16 { self.tower_trips += 1; }
        let reserved = (want_loose + 63) / 64 + (want_tower + 63) / 64;
        for cell in self.deferred.keys() {
            let cu = cell as usize;
            if !self.main_done || !self.needs(cu) || slots_used >= 16 { continue; }
            if !self.late_too && self.is_late(cu) { continue; }
            let tg = self.g.tgt[cu] as usize;
            let it = tb.item[tg];
            if it == 0 || tb.item_count[tg] == 0 { continue; }
            let now = need.get_or0(it);
            if now == 0 { slots_used += 1; }
            need.put(it, now + tb.item_count[tg] as i32);
            // (candidate "pots") the put-off pots' plants are on the list too
            if pots { let extra = content_item(tg as u16); if extra != 0 { if !need.contains(extra) { slots_used += 1; } need.merge(extra, 1); } }
        }
        let capacity = 35 - reserved;
        let bx = self.g.ox.max((self.g.ox + self.g.sx - 1).min(self.cx()));
        let bz = self.g.oz.max((self.g.oz + self.g.sz - 1).min(self.cz()));
        let max_r = self.g.sx.max(self.g.sz);
        let mut budget: i64 = 36 * 64 * 3;
        let top_y = self.g.oy + self.g.sy;
        if self.col_next_set {
            'outer: for pass in 0..4 {
                let from = if pass < 2 { 0 } else if pass == 2 { 1 } else { 4 };
                let to = if pass < 2 { 1 } else if pass == 2 { 4 } else { 10 };
                if slots_used >= capacity && pass >= 2 { break; }
                for r in 0..=max_r {
                    for dz in -r..=r {
                        let z = bz + dz;
                        if z < self.g.oz || z >= self.g.oz + self.g.sz { continue; }
                        let step = if dz == -r || dz == r { 1 } else { 2 * r };
                        let mut dx = -r;
                        while dx <= r {
                            let x = bx + dx;
                            dx += 1.max(step);
                            if x < self.g.ox || x >= self.g.ox + self.g.sx { continue; }
                            let y0 = self.col_next[self.col(x, z)];
                            if y0 == NONE { continue; }
                            if pass == 0 && !self.eligible(x, z) { continue; }
                            if pass == 1 && self.eligible(x, z) { continue; }
                            let mut y = y0 + from;
                            while y < (y0 + to).min(top_y) {
                                let yy = y;
                                y += 1;
                                let i = self.g.idx(x, yy, z);
                                if !self.needs(i) || self.deferred.contains(i as i32) { continue; }
                                if self.blocked.contains(i as i32) && self.blocked.get(i as i32) == self.surroundings(i) { continue; }
                                let tg = self.g.tgt[i];
                                let it = tb.item[tg as usize];
                                if it == 0 || tb.item_count[tg as usize] == 0 || self.is_late(i) || !self.spec(tg).placeable { continue; }
                                let max = tb.items[it as usize].stack as i32;
                                let now = need.get_or0(it);
                                let add = tb.item_count[tg as usize] as i32;
                                // (Java integer division truncates toward zero: (now - 1) / max is 0 for now = 0)
                                if now == 0 || (now + add - 1) / max != (now - 1) / max {
                                    if slots_used + 1 > capacity { continue; }
                                    slots_used += 1;
                                }
                                need.put(it, now + add);
                                let extra = content_item(tg);
                                if extra != 0 { if !need.contains(extra) { slots_used += 1; } need.merge(extra, 1); }
                                budget -= 1;
                                if budget < 0 { break 'outer; }
                            }
                        }
                    }
                }
            }
        }
        // (candidate "trips", rule b) after the main pass the list is the sum of ALL put-off cells: with thousands of
        // cells of two or three materials the first one on the list took every slot (the others were put back to make
        // room, stack for stack, at every chest slot of it), and the next cell of another material sent the bot back to
        // swap the whole load again. Each material gets an equal share of the slots instead.
        if self.main_done && (crate::cand::on("trips") || crate::cand::on("trips_b")) && crate::ckpt::armed(self.ticks) {
            let kinds = need.0.iter().filter(|e| e.0 != self.scaffold_item && e.0 != self.tower_item).count() as i32;
            if kinds > 0 {
                let share = (capacity / kinds).max(1);
                let (si, ti) = (self.scaffold_item, self.tower_item);
                for e in need.0.iter_mut() { if e.0 != si && e.0 != ti { e.1 = e.1.min(share * tb.items[e.0 as usize].stack as i32); } }
            }
        }
        // (candidate `offstock`) after the main pass the list is the sum of all put-off cells, and that does not fit: a
        // farm of 18,000 cactus, 17,000 sand and 15,000 string asked for all of each, so the first kind on the list took
        // every slot (the others put back stack by stack), the next cell of another kind sent the bot back to swap the
        // whole load again - 77 of 83 trips placed nothing before the next, 18,500 ticks each - and with a full load
        // of the one kind there is (quartz) it went round every chest that holds more, bringing nothing. The load is
        // planned by slots instead: what the bot is sent for and the kinds it holds first, one slot each, then the
        // slots left in proportion to what each kind's cells still take; nothing beyond its share is "missing".
        if self.main_done && (crate::cand::on("offstock") || crate::cand::on("offstock_a")) && crate::ckpt::armed(self.ticks) {
            let (si, ti, mf) = (self.scaffold_item, self.tower_item, self.must_fetch);
            let st = |it: u16| tb.items[it as usize].stack as i32;
            let mut kinds: Vec<(u16, i32)> = need.0.iter().filter(|e| e.0 != si && e.0 != ti && e.1 > 0).map(|e| (e.0, (e.1 + st(e.0) - 1) / st(e.0))).collect();
            let total: i32 = kinds.iter().map(|k| k.1).sum();
            if total > capacity && capacity > 0 {
                // order: the kind the trip is for, kinds held (most first), the rest as listed
                let held: Vec<i32> = kinds.iter().map(|k| self.count(k.0)).collect();
                let mut order: Vec<usize> = (0..kinds.len()).collect();
                order.sort_by_key(|&i| (kinds[i].0 != mf, held[i] == 0, -held[i]));
                let mut alloc = vec![0i32; kinds.len()];
                let mut left = capacity;
                for &i in &order { if left == 0 { break; } alloc[i] = 1; left -= 1; }
                let rest: i64 = order.iter().filter(|&&i| alloc[i] == 1).map(|&i| (kinds[i].1 - 1) as i64).sum();
                if rest > 0 && left > 0 {
                    let pool = left as i64;
                    for &i in &order { if alloc[i] == 1 { let add = (pool * (kinds[i].1 - 1) as i64 / rest) as i32; alloc[i] += add; left -= add; } }
                    for &i in &order { if left == 0 { break; } if alloc[i] > 0 && alloc[i] < kinds[i].1 { alloc[i] += 1; left -= 1; } }
                }
                for (i, k) in kinds.iter_mut().enumerate() { k.1 = alloc[i]; }
                for k in &kinds { let cap = k.1 * st(k.0); if let Some(e) = need.0.iter_mut().find(|e| e.0 == k.0) { e.1 = e.1.min(cap); } }
            }
        }
        let mut missing = Need::default();
        for &(it, v) in &need.0 { let m = v - self.count(it); if m > 0 { missing.put(it, m); } }
        if missing.0.is_empty() { return; }
        let mut todo: Vec<usize> = Vec::new();
        for (k, s) in self.stock.iter().enumerate() {
            if s.count <= 0 { continue; }
            let Some(m) = missing.get(s.item) else { continue };
            if m <= 0 { continue; }
            todo.push(k);
            missing.put(s.item, m - s.count);
        }
        if todo.is_empty() { return; }
        if triplog() { eprintln!("  NEED t={} main_done={} deferred={} need=[{}] todo={}", self.ticks, self.main_done, self.deferred.len(), need.0.iter().map(|e| format!("{}:{}", tb.items[e.0 as usize].name, e.1)).collect::<Vec<_>>().join(","), todo.len()); }
        todo.sort_by_key(|&k| need.index_of(self.stock[k].item));
        // (candidate `stockswap`) what each slot on the list was listed for. Making room puts things back into the
        // chest, and the chest's slots are then read again: a slot the bot has just emptied may now hold what it put
        // back. Taking that again was a loop - with a full inventory of shulker boxes (one to a slot) the bot put a
        // stack of composters back to take the next box, found the composters in the box's slot, took them, and put
        // them back again, for the remaining 3.4M ticks of the build. A slot that now holds something else is passed.
        let swap = crate::cand::on("stockswap") && crate::ckpt::armed(self.ticks);
        let listed: Vec<u16> = if swap { todo.iter().map(|&j| self.stock[j].item).collect() } else { Vec::new() };
        let mut tidied = false;
        let mut k = 0usize;
        let (mut rounds_k, mut last_k) = (0i32, usize::MAX);
        while k < todo.len() {
            let first = self.stock[todo[k]].clone();
            if first.count <= 0 { k += 1; continue; }
            if swap && first.item != listed[k] { k += 1; continue; }
            // RESTOCK_GUARD (m0, bridging): after 20 rounds at the same stack the bot goes on with what it has
            if k == last_k { rounds_k += 1; if rounds_k > 20 && crate::sw::sw().restock_guard { k += 1; continue; } } else { last_k = k; rounds_k = 0; }
            let (ax, ay, az) = (first.chest_x, self.g.oy, first.chest_z + 1);
            if !(self.cx() == ax && self.cy() == ay && self.cz() == az) {
                let mut ok = false;
                let mut attempt = 0;
                while attempt < 2 && !ok {
                    ok = self.search(ax, ay, az, 200000);
                    if ok && self.short_of_scaffold() { self.no_scaffold_nav = true; ok = self.search(ax, ay, az, 200000); self.no_scaffold_nav = false; }
                    ok = ok && self.travel();
                    attempt += 1;
                }
                let mut attempt = 0;
                while attempt < 2 && !ok && !self.mend_only {
                    self.nav.mine = true;
                    self.nav.effort = 20;
                    ok = self.search(ax, ay, az, 200000);
                    if (ok && self.short_of_scaffold()) || (!ok && attempt == 1) { self.no_scaffold_nav = true; ok = self.search(ax, ay, az, 400000); self.no_scaffold_nav = false; }
                    if !ok && attempt == 1 { self.pocket = self.enclosed(); if super::moves::shutstat() { eprintln!("shutstat t={} at={} expanded={} exhausted={} pocket={}", self.ticks, self.rel(self.cx(), self.cy(), self.cz()), self.nav.expanded, self.nav.exhausted, self.pocket); } self.desperate = true; ok = self.search(ax, ay, az, 400000); if !ok && self.pocket && crate::rev::rev().last_break && crate::ckpt::armed(self.ticks) { self.reckless = true; ok = self.search(ax, ay, az, 400000); self.reckless = false; if ok { self.reckless_ways += 1; } } self.desperate = false; if ok && self.pocket { self.pocket_ways += 1; } self.pocket = false; }
                    self.nav.mine = false;
                    self.nav.effort = 1;
                    ok = ok && self.travel();
                    attempt += 1;
                }
                if !ok { self.stranded = true; self.stranded_tick = self.ticks; return; }
                self.stranded = false;
            }
            self.settle();
            self.aim_container(&first);
            self.c.click_use();
            self.tick();
            if !self.c.container_open() { self.tick(); if !self.c.container_open() { k += 1; continue; } }
            // make room: put back what this load does not call for, and whole stacks beyond what it calls for
            let mut deposited = false;
            let mut inv = 0usize;
            while inv < 36 && !tidied {
                let iv = inv;
                inv += 1;
                let st = self.c.pl.inv[iv];
                if st.count == 0 { continue; }
                if let Some(want) = need.get(st.item) { if self.count(st.item) - (st.count as i32) < want { continue; } }
                let menu_slot = if iv < 9 { 81 + iv } else { 54 + (iv - 9) };
                if menu_slot >= self.c.menu_slots() { break; }
                let before = st.count;
                self.c.click_slot(menu_slot as i32, 0, CLICK_QUICK_MOVE);
                self.tick();
                if self.c.pl.inv[iv].count == 0 || self.c.pl.inv[iv].count != before { deposited = true; }
            }
            let mut unneeded = 0;
            for iv in 0..36 { let st = self.c.pl.inv[iv]; if st.count > 0 && !need.contains(st.item) { unneeded += 1; } }
            tidied = unneeded == 0 || self.free_slots() >= 6;
            // everything on the list that this chest holds
            for j in k..todo.len() {
                let sj = todo[j];
                let s: Stock = self.stock[sj].clone();
                if s.count <= 0 || s.chest_x != first.chest_x || s.chest_y != first.chest_y || s.chest_z != first.chest_z { continue; }
                if j != k && need.get(s.item).map(|n| n - self.count(s.item)).unwrap_or(0) <= 0 { continue; }
                if swap && s.item != listed[j] { continue; }
                let in_slot = self.c.menu_slot(s.slot);
                if in_slot.count == 0 || in_slot.item != s.item {
                    self.stock[sj].count = 0;
                    continue;
                }
                // (q3c, finite supply only) build material does not take the slots still wanted for temporary blocks, nor
                // (PICK_ROOM) the last free slots
                if crate::sw::sw().stage >= 2 {
                    let loose_or_tower = s.item == self.scaffold_item || s.item == self.tower_item;
                    if self.finite_supply() && s.item != self.must_fetch && !loose_or_tower && self.free_slots() <= self.temp_slots_wanted(&need) { if j == k { self.stock[sj].count = -self.stock[sj].count - 1; } continue; }
                    let pr = crate::sw::sw().pick_room;
                    if pr > 0 && self.pickup_mode() && s.item != self.must_fetch && !loose_or_tower && self.free_slots() <= pr { if j == k { self.stock[sj].count = -self.stock[sj].count - 1; } continue; }
                }
                let before = self.count(s.item);
                if self.free_slots() == 0 && need.index_of(s.item) < 8 {
                    let mut victim: i32 = -1;
                    let mut worst = need.index_of(s.item);
                    for iv in 0..36 {
                        let st = self.c.pl.inv[iv];
                        if st.count == 0 || st.item == self.scaffold_item || st.item == self.tower_item { continue; }
                        let mut pr = need.index_of(st.item);
                        if pr < 0 { pr = i32::MAX; }
                        if pr > worst { worst = pr; victim = iv as i32; }
                    }
                    if victim >= 0 {
                        let v = victim as usize;
                        let menu_slot = if v < 9 { 81 + v } else { 54 + (v - 9) };
                        if menu_slot < self.c.menu_slots() { self.c.click_slot(menu_slot as i32, 0, CLICK_QUICK_MOVE); self.tick(); deposited = true; }
                    }
                }
                // (SWAP_IN, finite supply, inventory full: a swap through the cursor - not modelled)
                if crate::sw::sw().stage >= 2 && self.finite_supply() && self.free_slots() == 0 && (s.item == self.scaffold_item || s.item == self.tower_item) { self.c.w.unmodelled += 1; }
                self.c.click_slot(s.slot as i32, 0, CLICK_QUICK_MOVE);
                self.tick();
                self.stock[sj].count = self.c.menu_slot(s.slot).count as i32;
                if self.count(s.item) == before && j == k { self.stock[sj].count = -self.stock[sj].count - 1; }
            }
            // (a stack that would not come - no room - is left for the next trip)
            let fk = todo[k];
            if self.stock[fk].count < 0 { self.stock[fk].count = -self.stock[fk].count - 1; k += 1; }
            if deposited && self.c.menu_slots() >= 54 {
                for s in self.stock.iter_mut() { if s.chest_x == first.chest_x && s.chest_y == first.chest_y && s.chest_z == first.chest_z { s.count = 0; } }
                for slot in 0..54 {
                    let st = self.c.menu_slot(slot);
                    if st.count == 0 { continue; }
                    let found = self.stock.iter().position(|s| s.chest_x == first.chest_x && s.chest_y == first.chest_y && s.chest_z == first.chest_z && s.slot == slot);
                    match found {
                        None => self.stock.push(Stock { item: st.item, count: st.count as i32, chest_x: first.chest_x, chest_y: first.chest_y, chest_z: first.chest_z, slot }),
                        Some(f) => { self.stock[f].item = st.item; self.stock[f].count = st.count as i32; }
                    }
                }
            }
            self.c.close_screen();
            self.tick();
        }
    }
}

// ------------------------------------------------------------------ 354607e3: hugefix supply upkeep (Supplies.java)
// Each acts only with a finite supply (`finite_supply`, which latches: asked exactly where Java asks it) and from the
// checkpoint tick on (Ckpt.cand = armed && the switch). On a depot site looseStates is empty: one loose kind, the
// scaffold item (Supplies.isLoose, looseCarried).
impl Bot {
    /// Supplies.isLoose (depot: the one loose kind)
    fn is_loose(&self, it: u16) -> bool { it == self.scaffold_item }

    /// Supplies.undoPick (UNDO_PICK): before the bot leaves a level by a pillar of its rope, it walks (no new blocks) for
    /// its own drops lying on that level within UNDO_PICK_R.
    pub fn undo_pick(&mut self) {
        if !self.finite_supply() || !self.c.on_ground() || self.cy() - self.g.oy < 3 { return; }
        let sw = crate::sw::sw();
        let carried = |b: &Bot| b.loose_carried() + b.count(b.tower_item);
        let before = carried(self);
        let _ag = super::nav::act("collecting drops");
        let nsn = self.no_scaffold_nav;
        self.no_scaffold_nav = true;
        for _round in 0..12 {
            let li = self.c.lying_items(sw.undo_pick_r);
            let mut best: Option<usize> = None;
            let mut bd = f64::MAX;
            for (k, e) in li.iter().enumerate() {
                let it = e[3] as u16;
                if !self.is_loose(it) && it != self.tower_item { continue; }
                let (x, y, z) = (e[0], e[1], e[2]);
                if !self.g.inside(x, y, z) || (y - self.cy()).abs() > 2 || (self.cx() == x && self.cy() == y && self.cz() == z) { continue; }
                let key = self.g.idx(x, y, z) as i32;
                if self.ticks - self.mi.collect_failed.get(&key).copied().unwrap_or(i64::MIN / 2) < 1200 { continue; }
                let (dx, dz) = (x as f64 + 0.5 - self.c.x(), z as f64 + 0.5 - self.c.z());
                let d = dx * dx + dz * dz;
                if d < bd { bd = d; best = Some(k); }
            }
            let Some(k) = best else { break };
            let (x, y, z) = (li[k][0], li[k][1], li[k][2]);
            let had = carried(self);
            let ok = self.search(x, y, z, 6000) && self.travel();
            for _ in 0..3 { self.tick(); }
            if !ok || carried(self) <= had { let key = self.g.idx(x, y, z) as i32; self.mi.collect_failed.insert(key, self.ticks); }
        }
        self.no_scaffold_nav = nsn;
        let got = carried(self) - before;
        if got > 0 { self.check_scaffold(); }
    }

    /// Supplies.idlePiece (BOUND_IDLE): no cell still to be built within BOUND_IDLE_D across and 8 below to 2 above.
    fn idle_piece(&self, x: i32, y: i32, z: i32) -> bool {
        let d = crate::sw::sw().bound_idle_d;
        let g = &self.g;
        for yy in g.oy.max(y - 8)..=(g.oy + g.sy - 1).min(y + 2) {
            for zz in g.oz.max(z - d)..=(g.oz + g.sz - 1).min(z + d) {
                for xx in g.ox.max(x - d)..=(g.ox + g.sx - 1).min(x + d) {
                    if self.needs(g.idx(xx, yy, zz)) { return false; }
                }
            }
        }
        true
    }

    /// Supplies.boundCheck (BOUND): with more than BOUND_FRAC of all its temporary blocks standing, the bot takes down
    /// its own pieces within BOUND_R, nothing new put up, until BOUND_LOW of them stand or none near is left.
    pub fn bound_check(&mut self) {
        let sw = crate::sw::sw();
        if self.mi.bounding || self.cleaning || self.mi.starving || self.mi.quarrying || self.restocking || !(sw.bound && (sw.upkeep_unarmed || crate::ckpt::armed(self.ticks))) || !self.finite_supply() || self.ticks - self.mi.last_bound < sw.bound_gap { return; }
        self.mi.last_bound = self.ticks;
        let mut carried = (self.loose_carried() + self.count(self.tower_item)) as i64;
        carried += self.in_depot(self.scaffold_item) as i64;   // (looseStates is empty)
        carried += self.in_depot(self.tower_item) as i64;
        let total = self.scaffold.len() as i64 + carried;
        if self.mi.bound_total < 0 || total > self.mi.bound_total { self.mi.bound_total = total; }
        if self.scaffold.len() as f64 <= sw.bound_frac * self.mi.bound_total as f64 || !self.c.on_ground() { return; }
        self.mi.bounding = true;
        let _ag = super::nav::act("bound");
        let nsn = self.no_scaffold_nav;
        self.no_scaffold_nav = true;
        if !self.rope.is_empty() { self.undo_rope(); }
        let mut tried: crate::fasthash::FastSet<i32> = Default::default();
        let mut k = 0;
        while k < 400 && self.scaffold.len() as f64 > sw.bound_low * self.mi.bound_total as f64 {
            let mut best: i32 = -1; let mut best_d = i64::MAX;
            let (bx, bz) = (self.cx(), self.cz());
            for i in self.scaffold.keys() {
                if tried.contains(&i) { continue; }
                let iu = i as usize;
                let (x, y, z) = (self.g.x_of(iu), self.g.y_of(iu), self.g.z_of(iu));
                let dh = (x - bx).abs().max((z - bz).abs());
                if dh > sw.bound_r { continue; }
                if sw.bound_idle && !self.idle_piece(x, y, z) { continue; }
                // highest first within a column, then nearest
                let d = dh as i64 * 1000 - y as i64;
                if d < best_d { best_d = d; best = i; }
            }
            if best < 0 { break; }
            tried.insert(best);
            self.remove_scaffold(best as usize);
            k += 1;
        }
        self.no_scaffold_nav = nsn;
        self.mi.bounding = false;
    }

    /// Supplies.dropWatch (DROPWATCH): every DW_GAP ticks, its own temporary drops within DW_R are collected.
    pub fn drop_watch(&mut self) {
        let sw = crate::sw::sw();
        if self.mi.dw_busy || self.cleaning || self.restocking || !(sw.dropwatch && (sw.upkeep_unarmed || crate::ckpt::armed(self.ticks))) || !self.finite_supply() || self.ticks - self.mi.last_dw < sw.dw_gap || !self.rope.is_empty() || !self.c.on_ground() { return; }
        self.mi.last_dw = self.ticks;
        let li = self.c.lying_items(sw.dw_r);
        let mut n = 0;
        for e in &li { if self.is_loose(e[3] as u16) || e[3] as u16 == self.tower_item { n += e[4]; } }
        if n == 0 { return; }
        self.mi.dw_busy = true;
        self.mi.collect_r = sw.dw_r;
        self.collect_drops(0, true);
        self.mi.collect_r = 12.0;
        self.mi.dw_busy = false;
    }

    /// Supplies.quarryItem: dirt, if it is a loose kind here (the capped env's QUARRY_DIRT site)
    fn quarry_item(&self) -> u16 {
        let tb = t();
        let it = tb.item[tb.default_of("dirt") as usize];
        if self.is_loose(it) { it } else { 0 }
    }

    /// Supplies.quarryCheck(need) (QUARRY): down to fewer than max(QUARRY_MIN, need) temporary blocks, the bot digs ground
    /// blocks of the grid's margin. True if it dug (the bot has moved).
    pub fn quarry_check(&mut self, need: i32) -> bool {
        let sw = crate::sw::sw();
        if self.mi.quarrying || self.cleaning || !(sw.quarry && (sw.upkeep_unarmed || crate::ckpt::armed(self.ticks))) || !self.finite_supply() || self.ticks - self.mi.last_quarry < sw.quarry_gap { return false; }
        let qi = self.quarry_item();
        if qi == 0 { return false; }
        let mut have = (self.loose_carried() + self.count(self.tower_item)) as i64;
        have += (self.in_depot(self.scaffold_item) + self.in_depot(self.tower_item)) as i64;   // (looseStates is empty)
        if have >= sw.quarry_min.max(need) as i64 || self.free_slots() < 2 { return false; }
        self.mi.last_quarry = self.ticks;
        self.mi.quarrying = true;
        let dug = { let _ag = super::nav::act("quarry"); self.quarry(qi) };
        self.mi.quarrying = false;
        // (going on with the dug kind: only with several loose kinds, looseStates - none on a depot site)
        dug > 0
    }

    /// Supplies.quarry: digs the nearest diggable ground cells (grass, dirt; clear of the box and the containers),
    /// standing on each and breaking it underfoot; returns how many it dug.
    fn quarry(&mut self, _qi: u16) -> i32 {
        let tb = t();
        let sw = crate::sw::sw();
        let y = self.g.oy - 1;
        if !self.g.inside(self.g.ox, y, self.g.oz) { return 0; }
        let (grass, dirt_b) = (tb.block[tb.default_of("grass_block") as usize], tb.block[tb.default_of("dirt") as usize]);
        let (mut bx, mut bz) = (self.cx(), self.cz());
        let mut dug = 0;
        let mut round = 0;
        while round < sw.quarry_n && self.free_slots() > 1 {
            round += 1;
            let mut best: i64 = -1; let mut best_d = i64::MAX;
            let g = &self.g;
            for z in g.z0 + 1..g.z0 + g.nz - 1 { for x in g.x0 + 1..g.x0 + g.nx - 1 {
                if x >= g.ox - 2 && x < g.ox + g.sx + 2 && z >= g.oz - 2 && z < g.oz + g.sz + 2 { continue; }   // clear of the box
                let i = g.idx(x, y, z);
                if self.mi.quarry_bad.contains(&(i as i32)) { continue; }
                let w = g.cur[i];
                if w == 0 || (tb.block[w as usize] != grass && tb.block[w as usize] != dirt_b) { continue; }
                if g.cur[g.idx(x, y + 1, z)] != 0 || g.cur[g.idx(x, y + 2, z)] != 0 { continue; }
                let mut near_chest = false;
                'n: for dz in -2..=2 { for dx in -2..=2 { for dy in 0..=2 { if self.is_supply_chest(x + dx, y + dy, z + dz) { near_chest = true; break 'n; } } } }
                if near_chest { self.mi.quarry_bad.insert(i as i32); continue; }
                let d = (x - bx).abs() as i64 + (z - bz).abs() as i64;
                if d < best_d { best_d = d; best = i as i64; }
            } }
            if best < 0 { return dug; }
            let bu = best as usize;
            let (x, z) = (self.g.x_of(bu), self.g.z_of(bu));
            let mut ok = false;
            // (QUARRYWALK acts only where falls hurt: here route() only plans, and break_underfoot centres from where the bot is)
            if self.route(x, y + 1, z, 6000) {
                ok = self.break_underfoot(x, y + 1, z, x, y, z);
                if ok { for _ in 0..10 { self.tick(); } self.collect_fresh(); }
            }
            if ok { dug += 1; bx = x; bz = z; } else { self.mi.quarry_bad.insert(best as i32); }
        }
        dug
    }

    /// Supplies.starveCheck (STARVE, off): a finite supply run out while many of its own pieces stand: the clean-up now.
    pub fn starve_check(&mut self) {
        let sw = crate::sw::sw();
        if self.mi.starving || self.cleaning || !(sw.starve && crate::ckpt::armed(self.ticks)) || !self.finite_supply() { return; }
        let have = (self.loose_carried() + self.count(self.tower_item) + self.in_depot(self.scaffold_item) + self.in_depot(self.tower_item)) as i64;
        if have >= sw.starve_min || self.scaffold.len() < sw.starve_stand || self.ticks - self.mi.last_starve < sw.starve_gap { return; }
        self.mi.starving = true;
        self.mi.last_starve = self.ticks;
        if !self.rope.is_empty() { self.undo_rope(); }
        self.cleanup();
        self.collect_drops(0, false);
        self.mi.starving = false;
    }
}

/// Supplies.directHit: the hit on block (x,y,z) seen from the eye - the face whose normal points most toward the eye
/// (3D data value) and the eye's nearest point on that face.
pub fn direct_hit(x: i32, y: i32, z: i32, ex: f64, ey: f64, ez: f64) -> crate::physics::Hit {
    let (dx, dy, dz) = (ex - (x as f64 + 0.5), ey - (y as f64 + 0.5), ez - (z as f64 + 0.5));
    let (ax, ay, az) = (dx.abs(), dy.abs(), dz.abs());
    let (mut px, mut py, mut pz) = ((x as f64 + 0.05).max((x as f64 + 0.95).min(ex)), (y as f64 + 0.05).max((y as f64 + 0.95).min(ey)), (z as f64 + 0.05).max((z as f64 + 0.95).min(ez)));
    let face: u8;
    if ay >= ax && ay >= az { face = if dy < 0.0 { 0 } else { 1 }; py = if dy < 0.0 { y as f64 } else { y as f64 + 1.0 }; }
    else if az >= ax { face = if dz < 0.0 { 2 } else { 3 }; pz = if dz < 0.0 { z as f64 } else { z as f64 + 1.0 }; }
    else { face = if dx < 0.0 { 4 } else { 5 }; px = if dx < 0.0 { x as f64 } else { x as f64 + 1.0 }; }
    crate::physics::Hit { pos: crate::geom::p(x, y, z), face, loc: [px, py, pz], inside: false }
}
