//! The planner's paths for registered-container sites (the client mod; the survival env runs the bot so) and the
//! survival round's state: what Java's `Rules` (fall damage, own blocks only, world re-read, timed climb) and
//! `depot == false` change in Body / BuildState, and the counters that come with them. The methods are Java's, by
//! class: Body.refreshFromWorld / readCells / nearTouch / mayBreak / dangerousBreak / holdTool, BuildState.standX ..
//! lookZ / switchLoose. With `Rules::headless` and a depot site none of this acts.
use super::state::Bot;
use crate::geom::p;
use crate::tables::*;

/// Client-sites and survival state of the classes (fields of Body .. Builder in Java).
#[derive(Default)]
pub struct Cl {
    /// a runner's hook called after every client tick (Java BotClient.afterTick: SurvivalRun's statistics)
    pub after_tick: Option<Box<dyn FnMut(&crate::sim::Sim)>>,
    // ---- Body
    /// Body.refusedBreaks, fallBreaksRefused (Rules.ownBlocksOnly / fallDamage), reconciled (Rules.readWorld), climbGaps (Rules.timedClimb)
    pub refused_breaks: i64, pub fall_breaks_refused: i64, pub reconciled: i64, pub climb_gaps: i64,
    /// (survival, MCB_TOOLS) Body.tools: item ids of the pickaxe, axe, shovel, hoe and shears (index = tool - 1); None = none
    pub tools: Option<Vec<u16>>,
    pub tool_swaps: i64,
    /// (SWIM) Body.surfaceTicks, Moves.swimSteps / swimTicks
    pub surface_ticks: i64, pub swim_steps: i64, pub swim_ticks: i64,
    // ---- BuildState
    /// BuildState.fallSlack16 (STEP_OFF: more fall allowed for one break)
    pub fall_slack16: i32,
    /// (MCB_REPLAY) BuildState.lastSkipWhy
    pub last_skip_why: String,
    // ---- Supplies
    /// (survival env) Supplies.keep: items the bot carries for itself (tools, food, the kit), never put back into a chest
    pub keep: crate::fasthash::FastSet<u16>,
    /// Supplies.hangGuards (HANG_GUARD)
    pub hang_guards: i64,
    // ---- Builder
    /// (MINE_BUDGET) Moves.wayOutOver: the last way_out with breaking found only a way that breaks more of some kind
    /// than is spare; Moves.selfDeclined
    pub way_out_over: bool, pub self_declined: i64,
    /// Scaffolds.ropeOutClimbs, ropeOutBack (ROPE_OUT)
    pub rope_out_climbs: i64, pub rope_out_back: i64,
    /// Supplies.surveyFailures
    pub survey_failures: Vec<String>,
    /// Moves.ropeKept (ROPE_KEEP)
    pub rope_kept: i64,
    /// Builder.skipScaffold, scafRetried (RETRY_SCAF)
    pub skip_scaffold: crate::fastutil::IntSet, pub scaf_retried: i64,
    /// Builder.looseAsked, lowAsked (askForLoose / askLow; `shortage` is null in every runner the simulator follows)
    pub loose_asked: bool, pub low_asked: bool,
    /// (survival) Builder.foods, bed (head cell x,y,z and the cell to stand in beside it)
    pub foods: Vec<u16>,
    pub bed: Option<[i32; 6]>,
    pub meals: i64, pub sleeps: i64, pub night_waits: i64, pub night_ticks: i64,
    pub in_care: bool, pub night_done: bool,
    // ---- survival round 2 (8322467)
    /// (HUTNIGHT / FLEE) Builder.bed[6..12]: the hut's cell just inside the door, the cell behind it to stand in (Java:
    /// `bed.length >= 12`; SurvivalRun.care sets it from round 2 on)
    pub hut: Option<[i32; 6]>,
    /// Builder.hutNights, hutTicks; flees, fleeTicks (FLEE); torchItem (TORCHES; None = -1), torchesPlaced
    pub hut_nights: i64, pub hut_ticks: i64, pub flees: i64, pub flee_ticks: i64,
    pub torch_item: Option<u16>, pub torches_placed: i64,
    /// (SNOWDIG) Moves.snowDug, snowEscapes
    pub snow_dug: i64, pub snow_escapes: i64,
    /// (FLOOD_SEAL) Builder.floodSeals, floodSealFails, floodFills, floodFillFails, fillTried, sealCells, sealing,
    /// outSeals, unstranding, unstrands, unstrandFails, lastUnstrand (None = Java's initial -1000)
    pub flood_seals: i64, pub flood_seal_fails: i64, pub flood_fills: i64, pub flood_fill_fails: i64,
    pub fill_tried: crate::fasthash::FastSet<i32>, pub seal_cells: crate::fasthash::FastSet<i32>, pub sealing: bool,
    pub out_seals: crate::fasthash::FastSet<i32>, pub unstranding: bool, pub unstrands: i64, pub unstrand_fails: i64,
    pub last_unstrand: Option<i64>,
    /// (CELLCLEAR) Builder.cellCleared
    pub cell_cleared: i64,
    /// (RECOVER) Supplies.fetchOnly: restock0 fetches exactly this (pickUpAroundClimbing)
    pub fetch_only: Option<Vec<(u16, i32)>>,
}

/// Body.nearTouch: vanilla vertical motion in a scaffolding column whose cells below to_y are climbable, from feet y,
/// velocity v, with jump held this tick if `jump_now` and afterwards while the feet are below to_y (the climb policy).
/// True if the way out of the top ends a tick airborne within 0.002 of the top.
pub fn near_touch(mut y: f64, mut v: f64, mut ground: bool, jump_now: bool, to_y: i32) -> bool {
    const G: f64 = 0.08;
    let d: f64 = 0.98f32 as f64;
    let ty = to_y as f64;
    let mut first = true;
    for _ in 0..80 {
        let climbable = y.floor() < ty;
        let jump = if first { jump_now } else { y < ty };
        first = false;
        let mut mv: f64;
        if ground && jump { mv = 0.42f32 as f64; ground = false; } else { mv = if climbable { v.max(-0.15) } else { v }; }
        if ground && mv < 0.0 { mv = 0.0; }
        let ny = y + mv;
        if !climbable && mv < 0.0 && ny <= ty {
            // lands on the top of the column this tick; the tick before it ended at y
            return y - ty > 0.0 && y - ty < 0.002;
        }
        if climbable && ny < ty - 1.0 + 1e-9 && mv < 0.0 { return false; }   // (slid back to the floor inside: no landing on top)
        y = ny;
        v = (if jump && climbable { 0.2 } else { mv }) - G;
        v *= d;
    }
    false
}

/// Builder.CLIENT_PACE (MCB_CLIENT_PACE=off turns it off)
pub fn client_pace() -> bool { static V: std::sync::OnceLock<bool> = std::sync::OnceLock::new(); *V.get_or_init(|| std::env::var("MCB_CLIENT_PACE").ok().as_deref() != Some("off")) }
/// Builder.RETRY_SCAF (MCB_NO_RETRYSCAF turns it off)
pub fn retry_scaf() -> bool { static V: std::sync::OnceLock<bool> = std::sync::OnceLock::new(); *V.get_or_init(|| std::env::var_os("MCB_NO_RETRYSCAF").is_none()) }
/// Supplies.LOOSE_ALL (MCB_NO_LOOSEALL turns it off)
pub fn loose_all() -> bool { static V: std::sync::OnceLock<bool> = std::sync::OnceLock::new(); *V.get_or_init(|| std::env::var_os("MCB_NO_LOOSEALL").is_none()) }

/// Moves.MINE_BUDGET (MCB_NO_MINEBUDGET turns it off)
pub fn mine_budget() -> bool { static V: std::sync::OnceLock<bool> = std::sync::OnceLock::new(); *V.get_or_init(|| std::env::var_os("MCB_NO_MINEBUDGET").is_none()) }

/// Moves.ROPE_KEEP (MCB_NO_ROPEKEEP turns it off), ROPE_KEEP_D (MCB_ROPEKEEP_D, 4), ROPE_KEEP_MAX (MCB_ROPEKEEP_MAX, 32)
pub fn rope_keep() -> bool { static V: std::sync::OnceLock<bool> = std::sync::OnceLock::new(); *V.get_or_init(|| std::env::var_os("MCB_NO_ROPEKEEP").is_none()) }
pub fn rope_keep_d() -> i32 { env_int("MCB_ROPEKEEP_D", 4) }
pub fn rope_keep_max() -> i32 { env_int("MCB_ROPEKEEP_MAX", 32) }
/// Moves.STALE_CHECK (MCB_NO_STALECHECK), Scaffolds.CLEAN_CHECK (MCB_NO_CLEANCHECK), ROPE_OUT (MCB_NO_ROPEOUT)
pub fn stale_check() -> bool { std::env::var_os("MCB_NO_STALECHECK").is_none() }
pub fn clean_check() -> bool { std::env::var_os("MCB_NO_CLEANCHECK").is_none() }
pub fn rope_out() -> bool { std::env::var_os("MCB_NO_ROPEOUT").is_none() }
/// Scaffolds.ROPE_OUT_D (1000), ROPE_OUT_FARTOO (MCB_NO_ROPEOUTFARTOO), ROPE_OUT_CLIMB (MCB_NO_ROPEOUTCLIMB), ROPE_OUT_H (8), ROPE_OUT_N (1)
pub fn rope_out_d() -> i32 { env_int("MCB_ROPEOUT_D", 1000) }
pub fn rope_out_fartoo() -> bool { std::env::var_os("MCB_NO_ROPEOUTFARTOO").is_none() }
pub fn rope_out_climb() -> bool { std::env::var_os("MCB_NO_ROPEOUTCLIMB").is_none() }
pub fn rope_out_h() -> i32 { env_int("MCB_ROPEOUT_H", 8) }
pub fn rope_out_n() -> i32 { env_int("MCB_ROPEOUT_N", 1) }
/// System.getenv().getOrDefault(name, d) parsed as Integer.parseInt (a value that does not parse is an error in Java)
pub fn env_int(name: &str, d: i32) -> i32 { match std::env::var(name) { Ok(v) => v.parse().unwrap_or_else(|_| panic!("{name}={v}: not a number")), Err(_) => d } }

/// Body.CLIMB_SIM (MCB_NO_CLIMBSIM turns it off)
pub fn climb_sim() -> bool { static V: std::sync::OnceLock<bool> = std::sync::OnceLock::new(); *V.get_or_init(|| std::env::var_os("MCB_NO_CLIMBSIM").is_none()) }

impl Bot {
    /// Builder.askForLoose (the client mod): no loose blocks carried and none to be had - the owner is asked (Builder.shortage).
    /// No runner the simulator follows has anyone to ask (`shortage` null): it returns at once, as Java's does.
    pub fn ask_for_loose(&mut self, _y: i32) {}

    /// Builder.askLow: the same for "loose blocks low" (`shortage` null: returns at once).
    pub fn ask_low(&mut self) {}

    /// (MINE_BUDGET) Moves.overBudget, as "is any kind over": the route in `nav` breaks more finished build blocks of
    /// some kind than are spare.
    pub fn over_budget(&mut self) -> bool {
        let mut n: crate::fasthash::FastMap<u16, i32> = Default::default();
        let mut over = false;
        for k in 1..self.nav.length {
            if self.nav.mv[k] != super::nav::MINE { continue; }
            let (px, py, pz) = (self.nav.path[k * 3 - 3], self.nav.path[k * 3 - 2], self.nav.path[k * 3 - 1]);
            let (x, y, z) = (self.nav.path[k * 3], self.nav.path[k * 3 + 1], self.nav.path[k * 3 + 2]);
            if x == px && z == pz {
                let yy = if self.g.stand16(px, py, pz) > 0 && !self.g.passable(px, py, pz) { py } else { py - 1 };
                over |= self.count_built(&mut n, px, yy, pz);
            } else { for yy in y..=y + 1 { if !self.g.passable(x, yy, z) { over |= self.count_built(&mut n, x, yy, z); } } }
        }
        over
    }
    /// Moves.countBuilt: true where this block puts its kind over what is spare
    fn count_built(&mut self, n: &mut crate::fasthash::FastMap<u16, i32>, x: i32, y: i32, z: i32) -> bool {
        if !self.g.inside(x, y, z) { return false; }
        let (w, tg) = (self.g.get(x, y, z), self.g.tgt[self.g.idx(x, y, z)]);
        let tb = t();
        if w == 0 || tg == 0 || tb.item[tg as usize] != tb.item[w as usize] { return false; }
        let it = tb.item[w as usize];
        let c = n.entry(it).or_insert(0);
        *c += 1;
        let v = *c;
        v > self.spare(it)
    }

    /// (MINE_BUDGET, client sites) Placing.selfWayDown: the bot that puts the block of cell (x,y,z) under its own feet
    /// stands on top of it - only with a way back to the chests from up there, or one that breaks no more than is spare.
    pub fn self_way_down(&mut self, x: i32, y: i32, z: i32) -> bool {
        let ti = self.g.idx(x, y, z);
        let was = self.g.cur[ti];
        let tg = self.g.tgt[ti];
        self.g.put(ti, tg);
        let usable_was = self.witness_usable;
        self.witness_usable = self.exit_valid && !self.exit_cells.contains(&(ti as i32));
        let open = self.way_out(x, y + 1, z, false) || (self.way_out(x, y + 1, z, true) && !self.cl.way_out_over);
        self.witness_usable = usable_was;
        self.g.put(ti, was);
        if !open { self.cl.self_declined += 1; }
        open
    }

    /// (ROPE_OUT) Scaffolds.ropeOutside: at least ROPE_OUT_N pieces of the bot's way stand outside the box, ROPE_OUT_H or
    /// more above the floor.
    pub fn rope_outside(&self) -> bool {
        let mut n = 0;
        for r in &self.rope {
            let c = r[7] as usize;
            if self.scaffold.contains(r[7]) && self.g.y_of(c) - self.g.oy >= rope_out_h() && !self.g.in_box(self.g.x_of(c), self.g.y_of(c), self.g.z_of(c)) { n += 1; }
        }
        n >= rope_out_n()
    }

    /// (HANGGUARD, client sites) Scaffolds.hangsNear: is the bot on a hanging scaffolding piece (nothing solid under its
    /// own column) within 7 of the column at x,z, above the broken block, with more than 3 levels of air below it?
    pub fn hangs_near(&self, x: i32, y: i32, z: i32) -> bool {
        let tb = t();
        let g = &self.g;
        let hang_piece = |s: u16| tb.scaffolding[s as usize] && val(s, crate::props::P_DISTANCE) != 0 && is_true(s, crate::props::P_BOTTOM);
        let (fx, mut fy, fz) = (self.cx(), self.cy() - 1, self.cz());
        if g.inside(fx, fy + 1, fz) && hang_piece(g.get(fx, fy + 1, fz)) { fy += 1; }   // (inside a hanging piece, on its bottom)
        if !g.inside(fx, fy, fz) || !tb.scaffolding[g.get(fx, fy, fz) as usize] { return false; }
        if fx == x && fz == z { return false; }   // (on the column itself: safe_after_removal's case)
        if (fx - x).abs().max((fz - z).abs()) > 7 || fy < y { return false; }
        let mut yy = fy;
        while g.inside(fx, yy - 1, fz) && tb.scaffolding[g.get(fx, yy - 1, fz) as usize] { yy -= 1; }
        if !g.inside(fx, yy - 1, fz) || g.get(fx, yy - 1, fz) != 0 { return false; }   // (own column stands on something)
        let mut air = 0;
        while g.inside(fx, yy - 1 - air, fz) && g.passable(fx, yy - 1 - air, fz) && air < 5 { air += 1; }
        air > 3
    }

    /// Body.refreshFromWorld (Rules.readWorld): chunks that arrived are read again (the simulated client has no chunk
    /// loading: the survival site is loaded whole before the bot joins and stays loaded, so none arrive); and every 128
    /// ticks the cells around the bot are compared with the world (a change the bot was not told of is taken over).
    pub fn refresh_from_world(&mut self) {
        if (self.ticks & 127) == 0 {
            let g = &self.g;
            let (x0, x1) = (g.x0.max(self.cx() - 6), (g.x0 + g.nx - 1).min(self.cx() + 6));
            let (y0, y1) = (g.y0.max(self.cy() - 4), (g.y0 + g.ny - 1).min(self.cy() + 6));
            let (z0, z1) = (g.z0.max(self.cz() - 6), (g.z0 + g.nz - 1).min(self.cz() + 6));
            self.read_cells(x0, x1, y0, y1, z0, z1);
        }
    }

    /// Body.readCells (every column of the site is loaded: `c.loaded` holds)
    fn read_cells(&mut self, x0: i32, x1: i32, y0: i32, y1: i32, z0: i32, z1: i32) {
        if x0 > x1 || z0 > z1 || y0 > y1 { return; }
        let tb = t();
        for y in y0..=y1 { for z in z0..=z1 { for x in x0..=x1 {
            let id = self.c.w.get(p(x, y, z));
            let have = self.g.cur[self.g.idx(x, y, z)];
            if have != (if tb.air[id as usize] { 0 } else { id }) { self.cl.reconciled += 1; self.on_block_change(x, y, z, id); }
        } } }
    }

    /// BuildState.mayBreak (Rules.ownBlocksOnly): inside the build box (never a supply container), or one of the bot's
    /// own temporary blocks.
    /// (Builder.mayBreak overrides it from round 2 on: FLOOD_SEAL's unstrand may also take its own seal blocks outside
    /// the box away again)
    pub fn may_break(&self, x: i32, y: i32, z: i32) -> bool {
        self.may_break0(x, y, z) || (self.cl.unstranding && self.g.inside(x, y, z) && self.cl.out_seals.contains(&(self.g.idx(x, y, z) as i32)))
    }
    fn may_break0(&self, x: i32, y: i32, z: i32) -> bool {
        if !self.rules.own_blocks_only { return true; }
        if self.is_supply_chest(x, y, z) { return false; }
        if self.g.in_box(x, y, z) { return true; }
        // (SNOWDIG) powder snow in the way may be broken anywhere (it drops nothing; the judge looks only at the box)
        if crate::sw::sw().snow_dig && super::surv::powder(self.g.get(x, y, z)) { return true; }
        self.g.inside(x, y, z) && self.scaffold.contains(self.g.idx(x, y, z) as i32)
    }

    /// BuildState.dangerousBreak (Rules.fallDamage): would breaking (x,y,z) - with a scaffolding column, everything of
    /// it above too - take away all that carries the bot, over a drop that hurts?
    pub fn dangerous_break(&self, x: i32, y: i32, z: i32) -> bool {
        if !self.rules.fall_damage { return false; }
        if !self.c.on_ground() { return false; }
        let tb = t();
        let (fx, fy, fz) = (self.cx(), self.cy(), self.cz());
        let tower = tb.scaffolding[self.g.get(x, y, z) as usize];
        let mut top = y;
        if tower { while top < fy + 2 && self.g.is_tower(x, top + 1, z) { top += 1; } }
        let gone_at = |yy: i32| yy == y || (tower && yy > y && yy <= top);
        let (px, pz) = (self.c.x(), self.c.z());
        let (mut touched, mut kept) = (false, false);
        let mut bx = (px - 0.3).floor() as i32;
        while bx <= (px + 0.3).floor() as i32 {
            let mut bz = (pz - 0.3).floor() as i32;
            while bz <= (pz + 0.3).floor() as i32 {
                for yy in fy - 1..=fy {
                    let s = self.g.get(bx, yy, bz) as usize;
                    if s == 0 || (crate::bot::surv::wt()[s] && !tb.scaffolding[s]) { continue; }
                    if yy == fy && tb.col_top[s] <= 0 { continue; }
                    if bx == x && bz == z && gone_at(yy) { touched = true; } else { kept = true; }
                }
                bz += 1;
            }
            bx += 1;
        }
        if !touched || kept { return false; }
        let mut ty = fy - 1;
        while ty > fy - 40 {
            let s = self.g.get(fx, ty, fz) as usize;
            let gone = fx == x && fz == z && gone_at(ty);
            if !gone && s != 0 && tb.rung[s] != 0 { return false; }   // (caught on the way by a ladder)
            // (scaffolding is no catch: a player falling onto it from above lands on its top and takes the damage)
            if !gone && s != 0 && (!crate::bot::surv::wt()[s] || tb.scaffolding[s]) { break; }
            ty -= 1;
        }
        (fy - (ty + 1)) * 16 > self.nav.max_fall16 + self.cl.fall_slack16
    }

    // Where the bot stands to open a supply container, and the point on it that it looks at. The depot's chests are
    // reached from the aisle in front of them, on the ground; registered containers carry their own (Stock.ax ..).
    pub fn stand_x(&self, s: &super::state::Stock) -> i32 { if self.depot { s.chest_x } else { s.ax } }
    pub fn stand_y(&self, s: &super::state::Stock) -> i32 { if self.depot { self.g.oy } else { s.ay } }
    pub fn stand_z(&self, s: &super::state::Stock) -> i32 { if self.depot { s.chest_z + 1 } else { s.az } }
    pub fn look_x(&self, s: &super::state::Stock) -> f64 { if self.depot { s.chest_x as f64 + 0.5 } else { s.px } }
    pub fn look_y(&self, s: &super::state::Stock) -> f64 { if self.depot { s.chest_y as f64 + 0.45 } else { s.py } }
    pub fn look_z(&self, s: &super::state::Stock) -> f64 { if self.depot { s.chest_z as f64 + 0.7 } else { s.pz } }

    /// (survival, MCB_TOOLS) Body.holdTool: the kit tool that fits the block in hand, when it is carried.
    pub fn hold_tool(&mut self, state: u16) {
        let mut k = super::surv::tool(state) as usize;
        let n = self.cl.tools.as_ref().map(|t| t.len()).unwrap_or(0);
        // (FLOOD_SEAL) ice with the silk-touch axe: it drops itself and leaves no water behind
        if crate::sw::sw().flood_seal && super::surv::ice(state) && n > 1 { k = 2; }
        if k == 0 || k > n { return; }
        let item = self.cl.tools.as_ref().unwrap()[k - 1];
        if self.held_item() == item || self.count(item) == 0 { return; }
        let gentle = !self.c.sneaking() && self.c.on_ground();
        if self.hold2(item, gentle) { self.cl.tool_swaps += 1; }
    }
}

// ------------------------------------------------------------------ Supplies (registered containers)
impl Bot {
    /// (The client mod) Supplies.survey: reads every registered container once - walks there, opens it, writes down what
    /// is in it.
    pub fn survey(&mut self) {
        let was = self.restocking;
        self.restocking = true;
        self.survey_impl();
        self.restocking = was;
    }
    fn survey_impl(&mut self) {
        let mut keys: Vec<super::state::Stock> = Vec::new();
        let mut seen: crate::fasthash::FastSet<i64> = Default::default();
        for s in &self.stock { if seen.insert(super::state::pos_pack(s.chest_x, s.chest_y, s.chest_z)) { keys.push(s.clone()); } }
        for first in keys {
            let (ax, ay, az) = (self.stand_x(&first), self.stand_y(&first), self.stand_z(&first));
            let ok = (self.cx() == ax && self.cy() == ay && self.cz() == az) || (self.search(ax, ay, az, 200000) && self.travel());
            if !ok { self.cl.survey_failures.push(format!("{} {} {}: no way there", first.chest_x, first.chest_y, first.chest_z)); continue; }
            self.settle();
            self.look_at(self.look_x(&first), self.look_y(&first), self.look_z(&first));
            self.c.click_use();
            self.tick();
            // (c.waitingForServer is false for the headless client: no wait)
            if !self.c.container_open() { self.cl.survey_failures.push(format!("{} {} {}: did not open", first.chest_x, first.chest_y, first.chest_z)); continue; }
            for _ in 0..5 { self.tick(); }   // (the contents come just after the screen)
            let n_slots = self.c.menu_slots() - 36;
            self.stock.retain(|s| !(s.chest_x == first.chest_x && s.chest_y == first.chest_y && s.chest_z == first.chest_z));
            let mut any = false;
            for slot in 0..n_slots {
                let st = self.c.menu_slot(slot);
                if st.count == 0 { continue; }
                let mut ns = super::state::Stock::depot(st.item, st.count as i32, first.chest_x, first.chest_y, first.chest_z, slot);
                ns.set_access(&first);
                self.stock.push(ns);
                any = true;
            }
            if !any { let mut ns = super::state::Stock::depot(0, 0, first.chest_x, first.chest_y, first.chest_z, 0); ns.set_access(&first); self.stock.push(ns); }
            self.c.close_screen();
            self.tick();
        }
        // the anchor (stock[0]) stays a real container
    }

    /// (The client mod, after a death) Supplies.pickUpAround(x, y, z, r, maxTicks): picks up what lies within r of
    /// (x, y, z), where the player died - everything there is its own. Walks to each item it sees, nearest first,
    /// without new temporary blocks; if it sees none, it first walks to the ground under the spot and looks again.
    /// Gives up on an item it cannot get to, and stops after max_ticks. Returns the number of items picked up.
    pub fn pick_up_around(&mut self, x: i32, y: i32, z: i32, r: f64, max_ticks: i64) -> i32 { self.pick_up_around_c(x, y, z, r, max_ticks, false) }

    /// Supplies.pickUpAroundClimbing (MCB_RECOVER's third round): with temporary blocks, a load of them fetched first if
    /// short; its way taken down afterwards. Returns the items no longer lying within r.
    pub fn pick_up_around_climbing(&mut self, x: i32, y: i32, z: i32, r: f64, max_ticks: i64) -> i32 {
        let start = self.ticks;
        let before = self.lying_around(x, y, z, r);
        if before == 0 { return 0; }
        if self.loose_carried() < 32 && self.loose_in_stock() {
            self.cl.fetch_only = Some(vec![(self.scaffold_item, 64)]);
            self.restock0(0);
            self.cl.fetch_only = None;
            self.check_scaffold();
        }
        self.pick_up_around_c(x, y, z, r, 1.max(max_ticks - (self.ticks - start)), true);
        if !self.rope.is_empty() { self.undo_rope(); }
        // (what it put up on the way and could not take down with the rope: the build that follows does not know it)
        if !self.scaffold.is_empty() { self.cleanup(); }
        0.max(before - self.lying_around(x, y, z, r))
    }

    fn pick_up_around_c(&mut self, x: i32, y: i32, z: i32, r: f64, max_ticks: i64, climb: bool) -> i32 {
        let start = self.ticks;
        let before = self.carried_items();
        self.no_scaffold_nav = !climb;
        let mut failed = crate::fastutil::IntMap::new();
        let mut walked_there = false;
        let mut round = 0;
        while round < 200 && self.ticks - start < max_ticks {
            round += 1;
            let mut li = self.c.lying_items(96.0);
            let mut best: i32 = -1;
            let mut bd = f64::MAX;
            for k in 0..li.len() {
                let (mut ix, iy, mut iz) = (li[k][0], li[k][1], li[k][2]);
                let (sx, sy, sz) = ((ix - x) as f64, (iy - y) as f64, (iz - z) as f64);
                if sx * sx + sy * sy + sz * sz > r * r { continue; }
                // (one cell outside the grid: picked up from the edge cell beside it - the reach is a block)
                let jx = self.g.x0.max((self.g.x0 + self.g.nx - 1).min(ix));
                let jz = self.g.z0.max((self.g.z0 + self.g.nz - 1).min(iz));
                if (jx - ix).abs() > 1 || (jz - iz).abs() > 1 || !self.g.inside(jx, iy, jz) || failed.get(self.g.idx(jx, iy, jz) as i32) >= 2 { continue; }
                li[k][0] = jx; li[k][2] = jz; ix = jx; iz = jz;
                let (dx, dy, dz) = (ix as f64 + 0.5 - self.c.x(), iy as f64 - self.c.y(), iz as f64 + 0.5 - self.c.z());
                let d = dx * dx + dy * dy * 4.0 + dz * dz;
                if d < bd { bd = d; best = k as i32; }
            }
            if best < 0 {
                if walked_there { break; }
                walked_there = true;
                let gy = self.ground_under(x, y, z);
                if gy != i32::MIN && !(self.cx() == x && self.cy() == gy && self.cz() == z) && self.search(x, gy, z, 200000) { self.travel(); }
                for _ in 0..10 { self.tick(); }
                continue;
            }
            let b = best as usize;
            let (ix, iy, iz) = (li[b][0], li[b][1], li[b][2]);
            let had = self.carried_items();
            let ok = (self.cx() == ix && self.cy() == iy && self.cz() == iz) || (self.search(ix, iy, iz, 100000) && self.travel());
            let mut w = 0;
            while w < 12 && ok && self.carried_items() <= had { self.tick(); w += 1; }   // (an item can be picked up only after a moment)
            if !ok || self.carried_items() <= had { failed.add_to(self.g.idx(ix, iy, iz) as i32, if ok { 1 } else { 2 }); }
        }
        self.no_scaffold_nav = false;
        0.max(self.carried_items() - before)
    }

    /// Supplies.lyingAround: the items lying within r of (x, y, z).
    pub fn lying_around(&self, x: i32, y: i32, z: i32, r: f64) -> i32 {
        let mut n = 0;
        for e in self.c.lying_items(96.0) {
            let (sx, sy, sz) = ((e[0] - x) as f64, (e[1] - y) as f64, (e[2] - z) as f64);
            if sx * sx + sy * sy + sz * sz <= r * r { n += e[4]; }
        }
        n
    }

    /// Supplies.groundUnder: the first cell at or below (x, y, z) the bot could stand in - two free cells over a solid one.
    pub fn ground_under(&self, x: i32, y: i32, z: i32) -> i32 {
        let g = &self.g;
        let mut yy = y.min(g.y0 + g.ny - 2);
        while yy > g.y0 {
            if !g.inside(x, yy, z) { return i32::MIN; }
            if g.get(x, yy, z) == 0 && g.get(x, yy + 1, z) == 0 && g.get(x, yy - 1, z) != 0 { return yy; }
            yy -= 1;
        }
        i32::MIN
    }

    /// Supplies.carriedItems: every item in the 36 slots.
    pub fn carried_items(&self) -> i32 { (0..36).map(|i| self.c.pl.inv[i].count as i32).sum() }
}

// ------------------------------------------------------------------ Builder (the client mod: clearing the box)
impl Bot {
    /// (The client mod) Builder.clearBox: clears the build box of what is in the way before building - every block in a
    /// cell where the target has nothing, or something else, top layer first and the nearest first. Only cells
    /// `allowed` lets through (the caller leaves out what cannot be broken by hand in reasonable time). Returns the
    /// cells that could not be cleared (x, y, z, state).
    pub fn clear_box(&mut self, allowed: &dyn Fn(&Bot, usize) -> bool) -> Vec<[i32; 4]> {
        let mut left = Vec::new();
        let g = (self.g.ox, self.g.oy, self.g.oz, self.g.sx, self.g.sy, self.g.sz);
        // (survival) CLEAR_STOCK: a trip to the containers first, so that the clearing (which digs into natural terrain)
        // is done with temporary blocks at hand to climb back out
        if crate::sw::sw().clear_stock {
            let mut any = false;
            'scan: for y in g.1..g.1 + g.4 { for z in g.2..g.2 + g.5 { for x in g.0..g.0 + g.3 {
                let i = self.g.idx(x, y, z);
                if self.clear_wanted(i) && allowed(self, i) { any = true; break 'scan; }
            } } }
            if any { self.col_next = vec![super::NONE; (self.g.nx * self.g.nz) as usize]; self.col_next_set = true; self.restock(self.g.oy); }
        }
        let mut y = g.1 + g.4 - 1;
        while y >= g.1 {
            let mut layer: Vec<usize> = Vec::new();
            for z in g.2..g.2 + g.5 { for x in g.0..g.0 + g.3 {
                let i = self.g.idx(x, y, z);
                if self.clear_wanted(i) && allowed(self, i) { layer.push(i); }
            } }
            let mut guard = 0;
            while !layer.is_empty() && { let v = guard; guard += 1; v < 100000 } {
                // the nearest first
                let mut best = 0usize; let mut bd = f64::MAX;
                for (k, &i) in layer.iter().enumerate() {
                    let (dx, dy, dz) = (self.g.x_of(i) as f64 + 0.5 - self.c.x(), self.g.y_of(i) as f64 - self.c.y(), self.g.z_of(i) as f64 + 0.5 - self.c.z());
                    let d = dx * dx + dy * dy * 2.0 + dz * dz;
                    if d < bd { bd = d; best = k; }
                }
                let i = layer.remove(best);
                if !self.clear_wanted(i) { continue; }
                if !self.clear_cell(i) { left.push([self.g.x_of(i), self.g.y_of(i), self.g.z_of(i), self.g.cur[i] as i32]); }
            }
            y -= 1;
        }
        self.undo_rope();
        left
    }

    /// Builder.clearWanted: a block where the target has nothing or something of another kind.
    pub fn clear_wanted(&self, i: usize) -> bool {
        let w = self.g.cur[i];
        if w == 0 || self.scaffold.contains(i as i32) { return false; }
        let tg = self.g.tgt[i];
        if tg != 0 && (self.matches(w, tg) || t().loose[w as usize] == t().loose[tg as usize]) { return false; }
        true
    }

    /// Builder.clearCell
    pub(super) fn clear_cell(&mut self, i: usize) -> bool {
        let (x, y, z) = (self.g.x_of(i), self.g.y_of(i), self.g.z_of(i));
        for _attempt in 0..3 {
            if !self.clear_wanted(i) { return true; }
            if !self.c.on_ground() { self.settle(); }
            let e = self.c.eye();
            if self.find_break(x, y, z, e[0], e[1], e[2]) {
                let cl = self.click.clone();
                let bt = 80.max(self.break_ticks(self.g.get(x, y, z)) * 2);
                if self.break_block(x, y, z, cl.ax, cl.ay, cl.az, bt) { self.settle(); return true; }
            }
            let Some(st) = self.plan_stance(x, y, z, None, true) else { return false };
            if !self.go_to(&st) { self.bad_stand.insert(self.g.idx_raw(st.x, st.y, st.z)); self.replans += 1; }
        }
        !self.clear_wanted(i)
    }
}
