//! The world the bot builds in: block states in a box around the site, the game's block-update machinery
//! (Level.setBlock, shape updates, the collecting neighbour updater, scheduled ticks, block events), containers,
//! and the list of changes to report to the client.
#![allow(dead_code)]
use crate::geom::*;
use crate::rules;
use crate::tables::*;
use crate::fasthash::{FastMap, FastSet};
use std::collections::{BTreeSet, VecDeque};

pub const F_NEIGHBORS: u32 = 1;
pub const F_CLIENTS: u32 = 2;
pub const F_KNOWN_SHAPE: u32 = 16;
pub const F_NO_DROPS: u32 = 32;
pub const F_MOVED_BY_PISTON: u32 = 64;
pub const F_SKIP_WIRE_SHAPE: u32 = 128;
pub const F_SKIP_SIDE_EFFECTS: u32 = 256;
pub const F_SKIP_ON_PLACE: u32 = 512;
pub const F_ALL: u32 = 3;

#[derive(Clone, Debug)]
enum Update {
    Shape { dir: Dir, nstate: S, pos: P, npos: P, flags: u32, limit: i32 },
    Simple { pos: P, block: u16 },
    Full { state: S, pos: P, block: u16, moved: bool },
    Multi { src: P, block: u16, skip: Option<Dir>, idx: usize },
}

/// What the rules can see of the player (and other entities) without owning them.
#[derive(Clone, Debug)]
pub struct EntityView {
    pub bb: Aabb,
    pub pos: [f64; 3],
    pub is_player: bool,
}

#[derive(Clone, Debug)]
pub struct FallingBlock {
    pub state: S,
    pub pos: [f64; 3],
    pub vel: [f64; 3],
    pub time: i32,
    pub on_ground: bool,
    pub cancel_drop: bool,
    pub removed: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Stack {
    pub item: u16,
    pub count: u8,
}

pub struct World {
    pub x0: i32, pub y0: i32, pub z0: i32,
    pub nx: i32, pub ny: i32, pub nz: i32,
    pub cells: Vec<S>,
    pub ground_top: i32,
    pub max_y: i32,
    pub game_time: i64,
    grass: S, dirt: S, bedrock: S,
    // scheduled ticks: (trigger, priority, order, pos, block)
    sched: BTreeSet<(i64, i8, u64, i32, i32, i32, u16)>,
    sched_set: FastSet<(P, u16)>,
    sched_order: u64,
    /// (survival) ServerLevel.fluidTicks: (trigger, priority, order, pos, fluid type: rules::fluid::WATER ..)
    fsched: BTreeSet<(i64, i8, u64, i32, i32, i32, u8)>,
    fsched_set: FastSet<(P, u8)>,
    block_events: VecDeque<(P, u16, u8, u8)>,
    block_event_set: FastSet<(P, u16, u8, u8)>,
    // neighbour updater
    stack: Vec<Update>,
    added: Vec<Update>,
    upd_count: i64,
    // changes to tell the client: chunk (insertion order) -> section -> positions
    changed: Vec<P>,
    changed_set: FastSet<P>,
    pub falling: Vec<FallingBlock>,
    pub entities: Vec<EntityView>,
    pub containers: FastMap<P, Vec<Stack>>,
    rng: u64,
    /// set by block rules when a click opens a container or other screen: (position, number of container slots; 0 = no slots of interest)
    pub opened_menu: Option<(P, u16)>,
    /// counters for diagnostics
    pub n_set: u64, pub n_shape: u64, pub n_neighbor: u64, pub n_ticks: u64,
    /// set when something the model does not cover happened (explosions and the like); the run notes it
    pub unmodelled: u64,
    /// (capped env, items.rs) item entities, whether broken blocks drop, DetRandHook's random, the entity counter
    pub items: Vec<crate::items::ItemEnt>, pub drops_on: bool, pub drop_rng: crate::items::LegacyRandom, pub next_entity_id: i32,
    /// number of registered game event listeners (sculk sensor block entities, rules::vibrations)
    pub vib_listeners: u32,
    /// the player died during this build (reported in the run log)
    pub player_died: bool,
    /// draws from the game's Level.random (clock-seeded in the Java run: what depends on them differs between Java runs)
    pub rand_draws: u64,
    /// the Java run's ServerLevel.getGameTime: advances only in complete server ticks (the Java `Env` skips idle
    /// ones; `game_time` advances every tick). Read by the vibration selector.
    pub level_time: i64,
    /// (survival) the survival env is on: hard difficulty, hunger, clock, weather, random ticks, fall damage
    pub survival: bool,
    /// (survival) the overworld clock's total ticks (day time = day_ticks % 24000); advances every server tick
    pub day_ticks: i64,
    /// (survival) weather (ServerLevel weather data)
    pub raining: bool, pub thundering: bool,
    pub rain_time: i32, pub thunder_time: i32, pub clear_weather_time: i32,
    /// (survival) a terrain world (`World::from_terrain`): absolute coordinates, no virtual flat ground outside the box
    /// (see `get`); `stone` is what lies below it
    pub terrain: bool,
    stone: S,
    /// (survival) Level.rainLevel / thunderLevel (0..1, 0.01 a tick towards the weather), skyDarken
    pub rain_level: f32, pub thunder_level: f32, pub sky_darken: i32,
    /// (survival) Level.randValue (the random-tick position LCG) and the level random (weather draws)
    pub rand_value: i32, pub level_rng: crate::items::LegacyRandom,
    /// (survival) set by BedBlock.useWithoutItem: the bed head the clicking player tries to sleep in (Sim takes it)
    pub bed_click: Option<P>,
    /// (survival) random-tick and light bookkeeping (rules/randomtick.rs); None in every other world
    pub rt: Option<Box<crate::rules::randomtick::Rt>>,
    /// (survival, MCSIM_MOBS=1) the statistical mob model (mobs.rs); None otherwise
    pub mobs: Option<Box<crate::mobs::Mobs>>,
    /// (surv2, MCB_HUTNIGHT / MCB_FLEE) the two cells of the hut's doorway the bot walls from inside, and the mob model's
    /// in-hut hit multiplier with both shut (`hit.hutmult_walled` of the params, 0.0 if absent: it replaces
    /// `reach.<type>[0]`, or the legacy `hit.hutmult` without reach params) and the multipliers as loaded: `Sim::tick` sets the model's value from the cells before each mob tick
    pub hut_wall: Option<([crate::geom::P; 2], f64, Option<Vec<f64>>)>,
    /// (mobs.rs) a monster is near: beds refuse sleep (BedBlock: monsters within 8 blocks)
    pub monsters_near_bed: bool,
}

impl World {
    pub fn new(x0: i32, y0: i32, z0: i32, nx: i32, ny: i32, nz: i32, ground_top: i32, max_y: i32) -> World {
        let tb = t();
        let grass = tb.default_of("grass_block");
        let mut w = World {
            x0, y0, z0, nx, ny, nz,
            cells: vec![0; (nx as usize) * (ny as usize) * (nz as usize)],
            ground_top, max_y, game_time: 0,
            grass, dirt: tb.default_of("dirt"), bedrock: tb.default_of("bedrock"),
            sched: BTreeSet::new(), sched_set: FastSet::default(), sched_order: 0, fsched: BTreeSet::new(), fsched_set: FastSet::default(),
            block_events: VecDeque::new(), block_event_set: FastSet::default(),
            stack: Vec::new(), added: Vec::new(), upd_count: 0,
            changed: Vec::new(), changed_set: FastSet::default(),
            falling: Vec::new(), entities: Vec::new(), containers: FastMap::default(),
            rng: 0x5DEECE66D, opened_menu: None,
            n_set: 0, n_shape: 0, n_neighbor: 0, n_ticks: 0, unmodelled: 0, items: Vec::new(), drops_on: false, drop_rng: crate::items::LegacyRandom::new(1), next_entity_id: 1000, vib_listeners: 0, player_died: false, rand_draws: 0, level_time: 0, survival: false, day_ticks: 0, raining: false, thundering: false, rain_time: 0, thunder_time: 0, clear_weather_time: 0,
            terrain: false, stone: tb.default_of("stone"),
            rain_level: 0.0, thunder_level: 0.0, sky_darken: 0, rand_value: 0, level_rng: crate::items::LegacyRandom::new(0), bed_click: None, rt: None, mobs: None, hut_wall: None, monsters_near_bed: false,
        };
        // the ground layer inside the box
        if ground_top >= y0 && ground_top < y0 + ny {
            for z in 0..nz { for x in 0..nx { let i = w.idx(p(x0 + x, ground_top, z0 + z)); w.cells[i] = grass; } }
        }
        w
    }

    /// (survival) A world over a terrain snapshot (`survival::SurvSite::load`): `cells` in the World's order (x fastest,
    /// then z, then y), Java state ids. Outside the box nothing is virtual ground: below it lies stone, above it air, and
    /// beside it the nearest column of the box goes on (the Java world is real there; the snapshot is box +- reach, so the
    /// bot's grid is always well inside). Falling blocks are dropped below the world's floor (`ground_top - 4` = -64).
    pub fn from_terrain(x0: i32, y0: i32, z0: i32, nx: i32, ny: i32, nz: i32, cells: Vec<S>, max_y: i32) -> World {
        assert_eq!(cells.len(), nx as usize * ny as usize * nz as usize);
        let mut w = World::new(x0, y0, z0, 0, 0, 0, -60, max_y);
        w.nx = nx; w.ny = ny; w.nz = nz;
        w.cells = cells;
        w.terrain = true;
        w
    }
    /// The same world (cells, kind, outside rule) without any of its pending machinery: for a scratch copy.
    pub fn copy_cells(&self) -> World {
        let mut w = World::new(self.x0, self.y0, self.z0, 0, 0, 0, self.ground_top, self.max_y);
        w.nx = self.nx; w.ny = self.ny; w.nz = self.nz;
        w.cells = self.cells.clone();
        w.terrain = self.terrain;
        w
    }

    #[inline]
    pub fn inside(&self, q: P) -> bool {
        q.x >= self.x0 && q.x < self.x0 + self.nx && q.y >= self.y0 && q.y < self.y0 + self.ny && q.z >= self.z0 && q.z < self.z0 + self.nz
    }
    #[inline]
    pub fn idx(&self, q: P) -> usize {
        (((q.y - self.y0) as usize * self.nz as usize) + (q.z - self.z0) as usize) * self.nx as usize + (q.x - self.x0) as usize
    }
    /// Block state at a position (Level.getBlockState).
    #[inline]
    pub fn get(&self, q: P) -> S {
        if self.inside(q) { return self.cells[self.idx(q)]; }
        if self.terrain { return self.get_outside_terrain(q); }
        if q.y > self.ground_top { 0 } else if q.y == self.ground_top { self.grass } else if q.y >= self.ground_top - 2 { self.dirt } else if q.y == self.ground_top - 3 { self.bedrock } else { 0 }
    }
    #[cold]
    fn get_outside_terrain(&self, q: P) -> S {
        if q.y < self.y0 { return self.stone; }
        if q.y >= self.y0 + self.ny || self.nx == 0 { return 0; }
        let c = p(q.x.clamp(self.x0, self.x0 + self.nx - 1), q.y, q.z.clamp(self.z0, self.z0 + self.nz - 1));
        self.cells[self.idx(c)]
    }
    /// Writes a cell without any of the game's side effects (site setup).
    pub fn put_raw(&mut self, q: P, s: S) {
        if self.inside(q) {
            let i = self.idx(q);
            let old = self.cells[i];
            self.cells[i] = s;
            if self.rt.is_some() { rules::randomtick::cell_changed(self, q, old, s); }
        }
    }

    pub fn rand_u32(&mut self) -> u32 {
        self.rand_draws += 1;
        self.rng = self.rng.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (self.rng >> 33) as u32
    }
    pub fn rand_f32(&mut self) -> f32 { (self.rand_u32() >> 8) as f32 / (1u32 << 24) as f32 }
    pub fn rand_int(&mut self, bound: u32) -> u32 { self.rand_u32() % bound.max(1) }

    // ------------------------------------------------------------------ changes for the client
    fn mark_changed(&mut self, q: P) { if self.changed_set.insert(q) { self.changed.push(q); } }
    /// Level.sendBlockUpdated: the position is reported to the client with the next broadcast.
    pub fn send_block_updated(&mut self, q: P) { self.mark_changed(q); }
    /// Takes the positions changed since the last call (in the order chunks were first touched; within a chunk in order of change).
    pub fn take_changes(&mut self) -> Vec<P> {
        self.changed_set.clear();
        let ch = std::mem::take(&mut self.changed);
        if ch.len() <= 1 { return ch; }
        // ChunkHolder.broadcastChanges: per chunk, sections from the
        // bottom up, and within a section the iteration order of the ShortOpenHashSet of packed positions
        let mut chunks: Vec<(i32, i32)> = Vec::new();
        for q in &ch { let c = (q.x >> 4, q.z >> 4); if !chunks.contains(&c) { chunks.push(c); } }
        // The game keeps the chunks with changes in an identity-hash set: their order is fixed for a pair of chunks
        // within one run and arbitrary between runs. A fixed order stands in for it (see docs/architecture.md).
        chunks.sort_by(|a, b| b.cmp(a));
        let mut out = Vec::with_capacity(ch.len());
        for c in chunks {
            let mut secs: Vec<i32> = ch.iter().filter(|q| (q.x >> 4, q.z >> 4) == c).map(|q| q.y >> 4).collect();
            secs.sort();
            secs.dedup();
            for sy in secs {
                let mut set = crate::fastutil::IntSet::new();
                for q in ch.iter().filter(|q| (q.x >> 4, q.z >> 4) == c && q.y >> 4 == sy) { set.add(((q.x & 15) << 8) | ((q.z & 15) << 4) | (q.y & 15)); }
                for k in set.keys() { out.push(p((c.0 << 4) | (k >> 8 & 15), (sy << 4) | (k & 15), (c.1 << 4) | (k >> 4 & 15))); }
            }
        }
        out
    }
    pub fn has_pending_changes(&self) -> bool { !self.changed.is_empty() }

    // ------------------------------------------------------------------ Level.setBlock
    pub fn set_block(&mut self, q: P, s: S, flags: u32) -> bool { self.set_block_limit(q, s, flags, 512) }

    pub fn set_block_limit(&mut self, q: P, s: S, flags: u32, limit: i32) -> bool {
        if !self.inside(q) || q.y > self.max_y { return false; }
        let i = self.idx(q);
        let old = self.cells[i];
        if old == s { return false; }
        self.n_set += 1;
        self.cells[i] = s;
        if self.rt.is_some() { rules::randomtick::cell_changed(self, q, old, s); }
        let tb = t();
        let block_changed = tb.block[old as usize] != tb.block[s as usize];
        let moved = flags & F_MOVED_BY_PISTON != 0;
        if block_changed && self.containers.contains_key(&q) && !tb.air[old as usize] {
            // (the block entity goes with its block)
            if !rules::keeps_block_entity(old, s) { self.containers.remove(&q); }
        }
        // LevelChunk.setBlockState: the old block's block entity goes (sculk sensors: their game event listener)
        if block_changed && rules::vibrations::is_sensor(old) { rules::vibrations::removed(self, q); }
        if (block_changed || rules::is_rail(s)) && (flags & F_NEIGHBORS != 0 || moved) {
            rules::affect_neighbors_after_removal(self, old, q, moved);
        }
        if tb.block[self.cells[i] as usize] != tb.block[s as usize] { return false; }
        if flags & F_SKIP_ON_PLACE == 0 { rules::on_place(self, s, q, old, moved); }
        // ... and the new one's is made (a state change of the same block keeps it)
        if block_changed && rules::vibrations::is_sensor(s) && tb.block[self.cells[i] as usize] == tb.block[s as usize] { rules::vibrations::created(self, q, s); }
        let now = self.cells[self.idx(q)];
        if now == s {
            if flags & F_CLIENTS != 0 { self.mark_changed(q); }
            if flags & F_NEIGHBORS != 0 {
                self.update_neighbors_at(q, tb.block[old as usize]);
                if rules::has_analog_output(s) { rules::update_neighbour_for_output_signal(self, q, tb.block[s as usize]); }
            }
            if flags & F_KNOWN_SHAPE == 0 && limit > 0 {
                let nf = flags & !33;
                rules::update_indirect_neighbour_shapes(self, old, q, nf, limit - 1);
                for d in UPDATE_SHAPE_ORDER {
                    self.neighbor_shape_changed(opposite(d), q.rel(d), q, s, nf, limit - 1);
                }
                rules::update_indirect_neighbour_shapes(self, s, q, nf, limit - 1);
            }
        }
        true
    }

    /// Level.removeBlock
    pub fn remove_block(&mut self, q: P, moved: bool) -> bool {
        // (the cell's fluid stays: waterlogged blocks, kelp ... leave water)
        let left = if self.survival { rules::fluid::leftover(self.get(q)) } else { 0 };
        self.set_block(q, left, F_ALL | if moved { F_MOVED_BY_PISTON } else { 0 })
    }
    /// Level.destroyBlock (nothing drops in this world)
    pub fn destroy_block(&mut self, q: P, _drop: bool) -> bool { self.destroy_block_limit(q, _drop, 512) }
    pub fn destroy_block_limit(&mut self, q: P, _drop: bool, limit: i32) -> bool {
        let old = self.get(q);
        if t().air[old as usize] { return false; }
        // (Level.destroyBlock: Block.dropResources first - items only with block drops on, the capped env)
        if _drop && self.drops_on { self.drop_block(q, old); }
        let left = if self.survival { rules::fluid::leftover(old) } else { 0 };
        let destroyed = self.set_block_limit(q, left, F_ALL, limit);
        if destroyed { rules::vibrations::emit_at(self, rules::vibrations::Ev::BlockDestroy, q, rules::vibrations::Ctx::state(old)); }
        destroyed
    }

    // ------------------------------------------------------------------ neighbour updater (CollectingNeighborUpdater)
    /// LevelAccessor.neighborShapeChanged
    pub fn neighbor_shape_changed(&mut self, dir: Dir, pos: P, npos: P, nstate: S, flags: u32, limit: i32) {
        self.add_and_run(Update::Shape { dir, nstate, pos, npos, flags, limit });
    }
    /// Level.updateNeighborsAt
    pub fn update_neighbors_at(&mut self, pos: P, block: u16) { self.add_and_run(Update::Multi { src: pos, block, skip: None, idx: 0 }); }
    /// Level.updateNeighborsAtExceptFromFacing
    pub fn update_neighbors_at_except(&mut self, pos: P, block: u16, skip: Dir) {
        let idx = if NEIGHBOR_UPDATE_ORDER[0] == skip { 1 } else { 0 };
        self.add_and_run(Update::Multi { src: pos, block, skip: Some(skip), idx });
    }
    /// Level.neighborChanged(pos, block, orientation)
    pub fn neighbor_changed(&mut self, pos: P, block: u16) { self.add_and_run(Update::Simple { pos, block }); }
    /// Level.neighborChanged(state, pos, block, orientation, movedByPiston)
    pub fn neighbor_changed_state(&mut self, state: S, pos: P, block: u16, moved: bool) { self.add_and_run(Update::Full { state, pos, block, moved }); }

    fn add_and_run(&mut self, u: Update) {
        let running = self.upd_count > 0;
        // (nothing is under way and the update lands on a block that does not react to it: it would be pushed, popped
        // and dropped. The observer clocks of some builds send hundreds of millions of these.)
        if !running && !upd_check() {
            match u {
                Update::Shape { pos, .. } => { if react()[self.get(pos) as usize] & 1 == 0 { self.n_shape += 1; return; } }
                Update::Simple { pos, .. } => { if react()[self.get(pos) as usize] & 2 == 0 { self.n_neighbor += 1; return; } }
                Update::Full { state, .. } => { if react()[state as usize] & 2 == 0 { self.n_neighbor += 1; return; } }
                Update::Multi { .. } => {}
            }
        }
        let too_many = self.upd_count >= 1_000_000;
        self.upd_count += 1;
        if !too_many {
            if running { self.added.push(u); } else { self.stack.push(u); }
        }
        if !running { self.run_updates(); }
    }

    /// MCSIM_UPDCHECK: runs a rule call that the fast path leaves out and panics if it did anything.
    fn checked(&mut self, f: impl FnOnce(&mut World)) {
        let before = (self.n_set, self.sched_order, self.added.len(), self.stack.len(), self.block_events.len(), self.rand_draws, self.changed.len(), self.unmodelled, self.falling.len(), self.upd_count);
        f(self);
        let after = (self.n_set, self.sched_order, self.added.len(), self.stack.len(), self.block_events.len(), self.rand_draws, self.changed.len(), self.unmodelled, self.falling.len(), self.upd_count);
        assert!(before == after, "an update left out by the fast path did something: {before:?} -> {after:?}");
    }

    fn run_updates(&mut self) {
        while !self.stack.is_empty() || !self.added.is_empty() {
            for i in (0..self.added.len()).rev() {
                let u = self.added[i].clone();
                self.stack.push(u);
            }
            self.added.clear();
            while self.added.is_empty() {
                let top = self.stack.len() - 1;
                if !self.run_next(top) {
                    self.stack.remove(top);
                    break;
                }
            }
        }
        self.stack.clear();
        self.added.clear();
        self.upd_count = 0;
    }

    /// Runs one step of the update at stack index `i`; false when that update is finished.
    fn run_next(&mut self, i: usize) -> bool {
        match self.stack[i].clone() {
            Update::Shape { dir, nstate, pos, npos, flags, limit } => {
                self.n_shape += 1;
                let old = self.get(pos);
                if react()[old as usize] & 1 == 0 { if upd_check() { self.checked(|w| { let new = rules::update_shape(w, old, pos, dir, npos, nstate); assert!(new == old, "shape update changed an inert state"); }); } return false; }
                if flags & F_SKIP_WIRE_SHAPE == 0 || !crate::is_blk!(old, "redstone_wire") {
                    let new = rules::update_shape(self, old, pos, dir, npos, nstate);
                    self.update_or_destroy(old, new, pos, flags, limit);
                }
                false
            }
            Update::Simple { pos, block } => {
                let st = self.get(pos);
                self.n_neighbor += 1;
                if react()[st as usize] & 2 == 0 { if upd_check() { self.checked(|w| rules::neighbor_changed(w, st, pos, block, false)); } return false; }
                rules::neighbor_changed(self, st, pos, block, false);
                false
            }
            Update::Full { state, pos, block, moved } => {
                self.n_neighbor += 1;
                if react()[state as usize] & 2 == 0 { if upd_check() { self.checked(|w| rules::neighbor_changed(w, state, pos, block, moved)); } return false; }
                rules::neighbor_changed(self, state, pos, block, moved);
                false
            }
            Update::Multi { src, block, skip, idx } => {
                let d = NEIGHBOR_UPDATE_ORDER[idx];
                let mut next = idx + 1;
                if next < 6 && Some(NEIGHBOR_UPDATE_ORDER[next]) == skip { next += 1; }
                if let Update::Multi { idx: ref mut ix, .. } = self.stack[i] { *ix = next; }
                let np = src.rel(d);
                let st = self.get(np);
                self.n_neighbor += 1;
                if react()[st as usize] & 2 != 0 { rules::neighbor_changed(self, st, np, block, false); }
                else if upd_check() { self.checked(|w| rules::neighbor_changed(w, st, np, block, false)); }
                next < 6
            }
        }
    }

    /// Block.updateOrDestroy
    pub fn update_or_destroy(&mut self, old: S, new: S, pos: P, flags: u32, limit: i32) {
        if new != old {
            if t().air[new as usize] {
                self.destroy_block_limit(pos, flags & F_NO_DROPS == 0, limit);
            } else {
                self.set_block_limit(pos, new, flags & !F_NO_DROPS, limit);
            }
        }
    }

    // ------------------------------------------------------------------ scheduled ticks
    pub fn schedule_tick(&mut self, pos: P, block: u16, delay: i32) { self.schedule_tick_prio(pos, block, delay, 0); }
    /// priority: TickPriority value (-3 extremely high .. 3 extremely low; 0 normal)
    pub fn schedule_tick_prio(&mut self, pos: P, block: u16, delay: i32, prio: i8) {
        if !self.inside(pos) { return; }
        if !self.sched_set.insert((pos, block)) { return; }
        self.sched_order += 1;
        self.sched.insert((self.game_time + delay as i64, prio, self.sched_order, pos.x, pos.y, pos.z, block));
    }
    pub fn has_scheduled_tick(&self, pos: P, block: u16) -> bool { self.sched_set.contains(&(pos, block)) }
    /// LevelTicks.willTickThisTick is not modelled separately: a tick being run counts as no longer scheduled.
    pub fn scheduled_count(&self) -> usize { self.sched.len() + self.fsched.len() }

    /// (survival) Level.scheduleTick(pos, fluid, delay): the fluid tick list (priority normal)
    pub fn schedule_fluid_tick(&mut self, pos: P, fluid: u8, delay: i32) {
        if !self.inside(pos) || fluid == 0 { return; }
        if !self.fsched_set.insert((pos, fluid)) { return; }
        self.sched_order += 1;
        self.fsched.insert((self.game_time + delay as i64, 0, self.sched_order, pos.x, pos.y, pos.z, fluid));
    }
    pub fn has_scheduled_fluid_tick(&self, pos: P, fluid: u8) -> bool { self.fsched_set.contains(&(pos, fluid)) }
    /// (survival) ServerLevel.tick: fluidTicks.tick after the block ticks (tickFluid: the fluid there still of that type)
    pub fn run_fluid_ticks(&mut self) {
        if self.fsched.is_empty() { return; }
        let now = self.game_time;
        let mut due = Vec::new();
        while let Some(first) = self.fsched.iter().next().cloned() {
            if first.0 > now || due.len() >= 65536 { break; }
            self.fsched.remove(&first);
            due.push(first);
        }
        for d in &due { self.fsched_set.remove(&(p(d.3, d.4, d.5), d.6)); }
        for d in due {
            let q = p(d.3, d.4, d.5);
            if rules::fluid::fluid_of(self.get(q)).ty == d.6 {
                self.n_ticks += 1;
                rules::fluid::tick(self, q);
            }
        }
    }

    /// Runs the block ticks that are due (ServerLevel.tick: blockTicks.tick).
    pub fn run_scheduled(&mut self) {
        let now = self.game_time;
        let mut due = Vec::new();
        while let Some(first) = self.sched.iter().next().cloned() {
            if first.0 > now || due.len() >= 65536 { break; }
            self.sched.remove(&first);
            due.push(first);
        }
        for d in &due { self.sched_set.remove(&(p(d.3, d.4, d.5), d.6)); }
        for d in due {
            let q = p(d.3, d.4, d.5);
            let st = self.get(q);
            if t().block[st as usize] == d.6 {
                self.n_ticks += 1;
                rules::tick(self, st, q);
            }
        }
    }

    // ------------------------------------------------------------------ block events
    pub fn block_event(&mut self, pos: P, block: u16, b0: u8, b1: u8) {
        if self.block_event_set.insert((pos, block, b0, b1)) { self.block_events.push_back((pos, block, b0, b1)); }
    }
    pub fn run_block_events(&mut self) {
        let mut guard = 0;
        while let Some(e) = self.block_events.pop_front() {
            self.block_event_set.remove(&e);
            let st = self.get(e.0);
            if t().block[st as usize] == e.1 { rules::trigger_event(self, st, e.0, e.2, e.3); }
            guard += 1;
            if guard > 100000 { self.block_events.clear(); self.block_event_set.clear(); break; }
        }
    }
    pub fn pending_block_events(&self) -> usize { self.block_events.len() }

    // ------------------------------------------------------------------ support
    /// BlockState.isFaceSturdy(level, pos, direction, FULL)
    pub fn is_face_sturdy(&self, pos: P, dir: Dir) -> bool { rules::face_sturdy(self.get(pos), dir, 0) }
    /// Block.canSupportCenter
    pub fn can_support_center(&self, pos: P, dir: Dir) -> bool { rules::face_sturdy(self.get(pos), dir, 1) }
    /// Block.canSupportRigidBlock (top face, rigid support)
    pub fn can_support_rigid(&self, pos: P) -> bool { rules::face_sturdy(self.get(pos), UP, 2) }

    /// CollisionGetter.isUnobstructed for a block about to be placed: no entity that blocks building overlaps its collision shape.
    pub fn is_unobstructed(&self, s: S, pos: P) -> bool {
        let sh = rules::placement_collision_shape(s);
        let shape = &t().shapes[sh as usize];
        if shape.empty { return true; }
        let off = [pos.x as f64, pos.y as f64, pos.z as f64];
        !self.entities.iter().any(|e| shape.intersects(off, &e.bb))
    }

    /// FallingBlockEntity.fall: the block becomes a falling entity.
    pub fn spawn_falling(&mut self, pos: P, state: S) {
        self.falling.push(FallingBlock { state, pos: [pos.x as f64 + 0.5, pos.y as f64, pos.z as f64 + 0.5], vel: [0.0; 3], time: 0, on_ground: false, cancel_drop: false, removed: false });
        self.set_block(pos, 0, F_ALL);
    }
}

/// Per block state: bit 0 = its kind reacts to shape updates, bit 1 = to neighbour updates (`rules::shape_reacts`,
/// `rules::neighbor_reacts`).
fn react() -> &'static [u8] {
    static V: std::sync::OnceLock<Vec<u8>> = std::sync::OnceLock::new();
    V.get_or_init(|| { let tb = t(); (0..tb.block.len()).map(|s| {
        let k = tb.kind(s as S);
        // (survival) fluids: liquids react to both, other water-holding states to shape updates (rules::fluid)
        let liquid = k == crate::kinds::Kind::LiquidBlock;
        let fl = rules::fluid::has_fluid(s as S);
        (rules::shape_reacts(k) || fl) as u8 | ((rules::neighbor_reacts(k) || liquid) as u8) << 1 }).collect() })
}
fn upd_check() -> bool {
    static V: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *V.get_or_init(|| std::env::var_os("MCSIM_UPDCHECK").is_some())
}
