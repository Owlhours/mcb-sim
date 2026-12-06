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
    /// Builder.looseAsked, lowAsked (askForLoose / askLow; `shortage` is null in every runner the simulator follows)
    pub loose_asked: bool, pub low_asked: bool,
    /// (survival) Builder.foods, bed (head cell x,y,z and the cell to stand in beside it)
    pub foods: Vec<u16>,
    pub bed: Option<[i32; 6]>,
    pub meals: i64, pub sleeps: i64, pub night_waits: i64, pub night_ticks: i64,
    pub in_care: bool, pub night_done: bool,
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

/// Body.CLIMB_SIM (MCB_NO_CLIMBSIM turns it off)
pub fn climb_sim() -> bool { static V: std::sync::OnceLock<bool> = std::sync::OnceLock::new(); *V.get_or_init(|| std::env::var_os("MCB_NO_CLIMBSIM").is_none()) }

impl Bot {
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
    pub fn may_break(&self, x: i32, y: i32, z: i32) -> bool {
        if !self.rules.own_blocks_only { return true; }
        if self.is_supply_chest(x, y, z) { return false; }
        if self.g.in_box(x, y, z) { return true; }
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
    pub fn stand_x(&self, k: usize) -> i32 { let s = &self.stock[k]; if self.depot { s.chest_x } else { s.ax } }
    pub fn stand_y(&self, k: usize) -> i32 { let s = &self.stock[k]; if self.depot { self.g.oy } else { s.ay } }
    pub fn stand_z(&self, k: usize) -> i32 { let s = &self.stock[k]; if self.depot { s.chest_z + 1 } else { s.az } }
    pub fn look_x(&self, k: usize) -> f64 { let s = &self.stock[k]; if self.depot { s.chest_x as f64 + 0.5 } else { s.px } }
    pub fn look_y(&self, k: usize) -> f64 { let s = &self.stock[k]; if self.depot { s.chest_y as f64 + 0.45 } else { s.py } }
    pub fn look_z(&self, k: usize) -> f64 { let s = &self.stock[k]; if self.depot { s.chest_z as f64 + 0.7 } else { s.pz } }

    /// (survival, MCB_TOOLS) Body.holdTool: the kit tool that fits the block in hand, when it is carried.
    pub fn hold_tool(&mut self, state: u16) {
        let k = super::surv::tool(state) as usize;
        let n = self.cl.tools.as_ref().map(|t| t.len()).unwrap_or(0);
        if k == 0 || k > n { return; }
        let item = self.cl.tools.as_ref().unwrap()[k - 1];
        if self.held_item() == item || self.count(item) == 0 { return; }
        let gentle = !self.c.sneaking() && self.c.on_ground();
        if self.hold2(item, gentle) { self.cl.tool_swaps += 1; }
    }
}
