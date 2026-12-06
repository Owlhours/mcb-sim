//! Item entities (drops), for the capped env (`MCSIM_CAP=loose,scaffolding`: the depot site with a finite temporary-block
//! supply and block drops on, as MCB Builder's ladder runner `cap` mode). A port of what the bot meets of
//! `ItemEntity` (26.2): spawning by `Block.popResource` (with MCB_DETRAND's random: `DetRandHook`), the tick (gravity,
//! collision, friction, bounce, merging, despawn after 6000 ticks), the player's pickup (`Player.aiStep` touch,
//! `Inventory.add`). Not modelled (counted as `unmodelled` where met): fluids, hoppers taking items, items pushed out of
//! blocks (`moveTowardsClosestSpace`), drops with random loot, container contents. Entity ids start at an arbitrary base,
//! so the `(tickCount + id) % 4` rest rule and the merge timing are approximations.
use crate::geom::*;
use crate::physics::{self, Ctx};
use crate::tables::*;
use crate::world::World;

/// net.minecraft.world.level.levelgen.LegacyRandomSource (java.util.Random's generator)
#[derive(Clone, Debug)]
pub struct LegacyRandom { seed: i64 }
impl LegacyRandom {
    pub fn new(seed: i64) -> Self { let mut r = LegacyRandom { seed: 0 }; r.set_seed(seed); r }
    pub fn set_seed(&mut self, seed: i64) { self.seed = (seed ^ 25214903917) & 281474976710655; }
    pub fn next(&mut self, bits: u32) -> i32 { self.seed = (self.seed.wrapping_mul(25214903917).wrapping_add(11)) & 281474976710655; (self.seed >> (48 - bits)) as i32 }
    pub fn next_float(&mut self) -> f32 { self.next(24) as f32 * 5.9604645E-8f32 }
    pub fn next_double(&mut self) -> f64 { let upper = self.next(26); let lower = self.next(27); let c = ((upper as i64) << 27) + lower as i64; c as f64 * (1.110223E-16f32 as f64) }
}

#[derive(Clone, Debug)]
pub struct ItemEnt {
    pub id: i32,
    pub pos: [f64; 3],
    pub vel: [f64; 3],
    pub item: u16,
    pub count: u8,
    pub age: i32,
    pub pickup_delay: i32,
    pub on_ground: bool,
    pub tick_count: i32,
    pub removed: bool,
}
const HALF_W: f64 = 0.125;
const H: f64 = 0.25;
impl ItemEnt {
    pub fn bb(&self) -> Aabb { Aabb::new(self.pos[0] - HALF_W, self.pos[1], self.pos[2] - HALF_W, self.pos[0] + HALF_W, self.pos[1] + H, self.pos[2] + HALF_W) }
    fn mergable(&self) -> bool { !self.removed && self.pickup_delay != 32767 && self.age != -32768 && self.age < 6000 && (self.count as i32) < max_stack(self.item) }
}

pub fn max_stack(item: u16) -> i32 { t().items[item as usize].stack as i32 }

/// What a block state drops when a player breaks it by hand: (item, count) pairs, whether it needs a tool, whether the
/// loot is random (data/drops.tsv, written by harness DumpDrops from the 26.2 loot tables).
/// `items` names only block items (the depot env as it always was: items without a block were not in the item
/// table then), `full` every item (the survival env).
pub struct Drops { pub items: Vec<Vec<(u16, u8)>>, pub random: Vec<bool>, pub full: Vec<Vec<(u16, u8)>> }
pub fn drops() -> &'static Drops {
    static D: std::sync::OnceLock<Drops> = std::sync::OnceLock::new();
    D.get_or_init(|| {
        let tb = t();
        let path = format!("{}/drops.tsv", crate::paths::data());
        let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path}: {e}"));
        let mut items = vec![Vec::new(); tb.n];
        let mut random = vec![false; tb.n];
        let mut full = vec![Vec::new(); tb.n];
        for l in text.lines().skip(1) {
            let f: Vec<&str> = l.split('\t').collect();
            let id: usize = f[0].parse().unwrap();
            if id >= tb.n { continue; }
            random[id] = f.get(3) == Some(&"1");
            if f[1] == "1" { continue; }   // (needs a tool: nothing by hand)
            for e in f[2].split(',').filter(|e| !e.is_empty()) {
                let (name, n) = e.split_once(':').unwrap();
                if let Some(&it) = tb.item_by_name.get(name) {
                    full[id].push((it, n.parse().unwrap()));
                    if !tb.items[it as usize].blocks.is_empty() { items[id].push((it, n.parse().unwrap())); }
                }
            }
        }
        Drops { items, random, full }
    })
}

/// The loot of a block state whatever the tool (data/drops.tsv lists it also for the states that need a tool)
pub fn drops_any(state: u16) -> &'static [(u16, u8)] {
    static D: std::sync::OnceLock<Vec<Vec<(u16, u8)>>> = std::sync::OnceLock::new();
    &D.get_or_init(|| {
        let tb = t();
        let path = format!("{}/drops.tsv", crate::paths::data());
        let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path}: {e}"));
        let mut items = vec![Vec::new(); tb.n];
        for l in text.lines().skip(1) {
            let f: Vec<&str> = l.split('\t').collect();
            let id: usize = f[0].parse().unwrap();
            if id >= tb.n { continue; }
            for e in f[2].split(',').filter(|e| !e.is_empty()) {
                let (name, n) = e.split_once(':').unwrap();
                if let Some(&it) = tb.item_by_name.get(name) { items[id].push((it, n.parse().unwrap())); }
            }
        }
        items
    })[state as usize]
}

impl World {
    /// Block.popResource with MCB_DETRAND (DetRandHook's random for the offsets and the item's first motion).
    pub fn pop_resource(&mut self, q: P, item: u16, count: u8) {
        if !self.drops_on || count == 0 { return; }
        let r = &mut self.drop_rng;
        let half_h = H / 2.0;
        let x = q.x as f64 + 0.5 + (r.next_double() * 0.5 - 0.25);
        let y = q.y as f64 + 0.5 + (r.next_double() * 0.5 - 0.25) - half_h;
        let z = q.z as f64 + 0.5 + (r.next_double() * 0.5 - 0.25);
        let _yrot = r.next_float();
        let vx = r.next_double() * 0.2 - 0.1;
        let vz = r.next_double() * 0.2 - 0.1;
        self.next_entity_id += 1;
        self.items.push(ItemEnt { id: self.next_entity_id, pos: [x, y, z], vel: [vx, 0.2, vz], item, count, age: 0, pickup_delay: 10, on_ground: false, tick_count: 0, removed: false });
    }

    /// Block.dropResources for a block a player broke by hand (or that broke as the world changed: `destroy_block`).
    pub fn drop_block(&mut self, q: P, state: u16) {
        if !self.drops_on || state == 0 { return; }
        let d = drops();
        if d.random[state as usize] { self.unmodelled += 1; }
        if self.containers.get(&q).map(|c| c.iter().any(|s| s.count > 0)).unwrap_or(false) { self.unmodelled += 1; }
        let list = if self.survival { &d.full[state as usize] } else { &d.items[state as usize] };
        for &(it, n) in list.clone().iter() { self.pop_resource(q, it, n); }
    }

    /// ItemEntity.tick for every item (after the falling blocks: both by creation order in the Java world; approximated).
    pub fn tick_items(&mut self) {
        if self.items.is_empty() { return; }
        let ctx = Ctx { descending: false, bottom: 0.0, entity: true, falling_block: false, holding_scaffolding: false, noclip: None };
        let n = self.items.len();
        for i in 0..n {
            if self.items[i].removed { continue; }
            let mut e = self.items[i].clone();
            e.tick_count += 1;
            if e.count == 0 { e.removed = true; self.items[i] = e; continue; }
            if e.pickup_delay > 0 && e.pickup_delay != 32767 { e.pickup_delay -= 1; }
            let old = [floor(e.pos[0]), floor(e.pos[1]), floor(e.pos[2])];
            // (survival) Entity.baseTick's updateFluidInteraction (the current pushes), then in water (above 0.1) the
            // underwater movement (x0.99, rising 5e-4 below 0.06), in lava x0.95 (burning items: not modelled)
            let mut fluid_h = (0.0f64, 0.0f64);
            if self.survival {
                let (tw, tl) = crate::rules::fluid::interaction(self, &e.bb(), e.pos[1] + 0.2125f32 as f64, old[0], old[2]);
                if tw.height > 0.0 { crate::rules::fluid::apply_current(&tw, &mut e.vel, crate::rules::fluid::WATER_PUSH, false); }
                if tl.height > 0.0 { crate::rules::fluid::apply_current(&tl, &mut e.vel, crate::rules::fluid::LAVA_PUSH, false); self.unmodelled += 1; }
                fluid_h = (tw.height, tl.height);
            } else {
                let cell = self.get(p(old[0], old[1], old[2]));
                if t().fluid[cell as usize] { self.unmodelled += 1; }
            }
            if fluid_h.0 > 0.1f32 as f64 || fluid_h.1 > 0.1f32 as f64 {
                let m = if fluid_h.0 > 0.1f32 as f64 { 0.99f32 as f64 } else { 0.95f32 as f64 };
                e.vel = [e.vel[0] * m, e.vel[1] + if e.vel[1] < 0.06f32 as f64 { 5.0e-4f32 as f64 } else { 0.0 }, e.vel[2] * m];
            } else {
            e.vel[1] -= 0.04;
            }
            let hd2 = e.vel[0] * e.vel[0] + e.vel[2] * e.vel[2];
            if !(e.on_ground && !(hd2 > 1.0e-5f32 as f64) && (e.tick_count + e.id) % 4 != 0) {
                let bb = e.bb();
                let ctx2 = Ctx { bottom: e.pos[1], ..ctx };
                let mv = physics::collide(self, &ctx2, &bb, e.vel, e.on_ground, 0.0);
                e.pos = [e.pos[0] + mv[0], e.pos[1] + mv[1], e.pos[2] + mv[2]];
                let (xc, yc, zc) = (e.vel[0] != mv[0], e.vel[1] != mv[1], e.vel[2] != mv[2]);
                e.on_ground = yc && e.vel[1] < 0.0;
                if xc { e.vel[0] = 0.0; }
                if zc { e.vel[2] = 0.0; }
                if yc { e.vel[1] = 0.0; }   // (Block.updateEntityMovementAfterFallOn; slime and beds bounce: not modelled)
                let air = 0.98f32 as f64;
                let mut gf = air;
                if e.on_ground {
                    let below = self.get(p(floor(e.pos[0]), floor(e.pos[1] - 0.500001), floor(e.pos[2])));
                    gf = (0.98f32 * t().friction[below as usize]) as f64;
                }
                e.vel = [e.vel[0] * gf, e.vel[1] * air, e.vel[2] * gf];
                if e.on_ground && e.vel[1] < 0.0 { e.vel[1] *= -0.5; }
            }
            let moved = floor(e.pos[0]) != old[0] || floor(e.pos[1]) != old[1] || floor(e.pos[2]) != old[2];
            // (survival) ItemEntity.tick's second updateFluidInteraction (after the move: the current once more)
            if self.survival {
                let (tw, tl) = crate::rules::fluid::interaction(self, &e.bb(), e.pos[1] + 0.2125f32 as f64, floor(e.pos[0]), floor(e.pos[2]));
                if tw.height > 0.0 { crate::rules::fluid::apply_current(&tw, &mut e.vel, crate::rules::fluid::WATER_PUSH, false); }
                if tl.height > 0.0 { crate::rules::fluid::apply_current(&tl, &mut e.vel, crate::rules::fluid::LAVA_PUSH, false); }
            }
            self.items[i] = e;
            let rate = if moved { 2 } else { 40 };
            if self.items[i].tick_count % rate == 0 && self.items[i].mergable() { self.merge_items(i); }
            let e = &mut self.items[i];
            if e.age != -32768 { e.age += 1; }
            if e.age >= 6000 { e.removed = true; }
        }
        self.items.retain(|e| !e.removed);
    }

    /// ItemEntity.mergeWithNeighbours
    fn merge_items(&mut self, i: usize) {
        let bb = self.items[i].bb().inflate3(0.5, 0.0, 0.5);
        for j in 0..self.items.len() {
            if j == i || !self.items[j].mergable() || !self.items[j].bb().intersects(&bb) { continue; }
            let (a, b) = (self.items[i].clone(), self.items[j].clone());
            if a.item != b.item || a.count as i32 + b.count as i32 > max_stack(a.item) { continue; }
            // the smaller stack goes into the larger
            let (to, from) = if b.count < a.count { (i, j) } else { (j, i) };
            let delta = (max_stack(self.items[to].item).min(64) - self.items[to].count as i32).min(self.items[from].count as i32);
            self.items[to].count += delta as u8;
            self.items[from].count -= delta as u8;
            self.items[to].pickup_delay = self.items[to].pickup_delay.max(self.items[from].pickup_delay);
            self.items[to].age = self.items[to].age.min(self.items[from].age);
            if self.items[from].count == 0 { self.items[from].removed = true; }
            if self.items[i].removed { break; }
        }
    }
}
