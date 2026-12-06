//! The survival env (MCB Builder branch `survival`, round 1 = 7255be7): hard-mode survival on natural terrain, the
//! client mod's planner. Java: adapter/headless/src/mcb/headless/SurvivalRun.java (+ SurvivalSite, TerrainCache),
//! adapter/server/src/mcb/env/Env.java (bootSurvival). Docs: kit SURVIVAL-ENV.md.
//!
//! Split in two halves (two ports were written side by side; this is the seam between them):
//! - [`SurvSite::load`] (the world half): the terrain snapshot (`MCB_SURV_TERRAIN` .mcbterr, Java state ids) loaded
//!   into a `World` with absolute coordinates and no virtual flat ground, the build's floor from the median ground
//!   height, the supply hut planned / built / filled exactly as SurvivalRun.Hut, the grid bounds, the registered
//!   containers with their access spots, the bed, the bot's start spot, the reset snapshot.
//! - [`run`] (the bot half): Sim + kit, Grid read from the world, survey of the containers, builder segments with
//!   Rules.client, deaths / revive / pick-up / reset, the judge (GameSurvival), the survival columns.
#![allow(dead_code)]
use crate::geom::*;
use crate::props::*;
use crate::tables::*;
use crate::world::{Stack, World};

/// A registered container (ClientRun.Container): a double chest and where the bot stands / looks to open it.
#[derive(Clone, Debug, Default)]
pub struct Container {
    pub pos: (i32, i32, i32),
    pub other: Option<(i32, i32, i32)>,
    /// access stand cell (ClientRun.findAccess: ax, ay, az) and the point looked at (px, py, pz)
    pub ax: i32, pub ay: i32, pub az: i32,
    pub px: f64, pub py: f64, pub pz: f64,
    pub reachable: bool,
}

/// SurvivalRun.Hut, as far as the run needs it after the hut is built.
#[derive(Clone, Debug, Default)]
pub struct Hut {
    pub side: String,
    pub floor_y: i32,
    pub chests: i32,
    pub min_x: i32, pub min_z: i32, pub max_x: i32, pub max_z: i32,
    pub stand_x: i32, pub stand_z: i32,
    pub bed_head: (i32, i32, i32), pub bed_foot: (i32, i32, i32),
    /// {a, b} of each double chest, in fill order (the last one is the kit chest, not registered)
    pub chest_pos: Vec<((i32, i32, i32), (i32, i32, i32))>,
    /// the hut's frame: corner (ax, az), u axis (dux, duz: along the front), v axis (dvx, dvz: away from the box), length
    pub ax: i32, pub az: i32, pub dux: i32, pub duz: i32, pub dvx: i32, pub dvz: i32, pub len: i32,
}
impl Hut {
    pub fn contains(&self, x: i32, y: i32, z: i32) -> bool { x >= self.min_x && x <= self.max_x && z >= self.min_z && z <= self.max_z && y >= self.floor_y - 1 && y <= self.floor_y + 3 }
    pub fn wx(&self, u: i32, v: i32) -> i32 { self.ax + self.dux * u + self.dvx * v }
    pub fn wz(&self, u: i32, v: i32) -> i32 { self.az + self.duz * u + self.dvz * v }
}

/// Everything SurvivalRun has set up when the bot joins (before `client = env.join(...)`).
pub struct SurvSite {
    pub wseed: i64,
    /// build origin (floor_y = oy)
    pub ox: i32, pub oy: i32, pub oz: i32,
    /// the grid: x0..x0+nx-1, y0..y0+ny-1, z0..z0+nz-1 (gx0, gy0, gz0, nx, ny, nz in SurvivalRun)
    pub gx0: i32, pub gy0: i32, pub gz0: i32, pub nx: i32, pub ny: i32, pub nz: i32,
    pub hut: Hut,
    pub containers: Vec<Container>,
    /// the world with the hut built and filled (chest contents in `World::containers`)
    pub world: World,
    /// the reset snapshot (Snapshot.take after the hut is built, before it is filled):
    /// (x0, y0, z0, nx, ny, nz, state ids in the order y, z, x - x fastest), as SurvivalRun.Snapshot
    pub snap0: (i32, i32, i32, i32, i32, i32, Vec<u16>),
    /// row columns known at setup
    pub relief: i32, pub holes: i32, pub terrain_in_box: i32, pub tree_in_box: i32, pub water_in_box: i32,
    /// what the hut's chests got (item, count), the exact bill + loose + scaffolding, for reset refills
    pub stacks: Vec<Stack>,
}

/// SurvivalRun.LOOSE / SCAF (`-Dloose`, `-Dscaf`: the runner's defaults)
pub const LOOSE: i64 = 256;
pub const SCAF: i64 = 64;
/// SurvivalRun.GAP: between the build box and the hut's front wall
pub const GAP: i32 = 4;
/// Hut.W: inside width
pub const HUT_W: i32 = 5;

/// reach of the neighbourhood round the box (SurvivalRun.run: pinSite / loadAll / TerrainCache)
pub fn reach(target: &crate::build::Target) -> i32 { (target.sx.max(target.sz) + 40).max(72) }

/// The terrain file of a site (TerrainCache.apply): `<dir>/<wseed>_<x0>_<z0>_<x1>_<z1>.mcbterr`. The site (ox, oz) is
/// SurvivalSite.pick's, which needs the world generator: take it from the Java row (`site_x`, `site_z`).
pub fn terrain_path(dir: &std::path::Path, wseed: i64, ox: i32, oz: i32, target: &crate::build::Target) -> std::path::PathBuf {
    let r = reach(target);
    dir.join(format!("{}_{}_{}_{}_{}.mcbterr", wseed, ox - r, oz - r, ox + target.sx + r, oz + target.sz + r))
}

/// The terrain files in `dir` that fit a build of this size (x1 - x0, z1 - z0 as TerrainCache names them) for `wseed`.
pub fn terrain_candidates(dir: &std::path::Path, wseed: i64, target: &crate::build::Target) -> Vec<std::path::PathBuf> {
    let r = reach(target);
    let mut out = Vec::new();
    let Ok(rd) = std::fs::read_dir(dir) else { return out };
    for e in rd.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        let Some(stem) = name.strip_suffix(".mcbterr") else { continue };
        let f: Vec<i64> = stem.split('_').filter_map(|v| v.parse().ok()).collect();
        if f.len() == 5 && f[0] == wseed && f[3] - f[1] == (target.sx + 2 * r) as i64 && f[4] - f[2] == (target.sz + 2 * r) as i64 { out.push(e.path()); }
    }
    out.sort();
    out
}

/// A terrain snapshot as written by TerrainCache (gzip: "MCBTERR1", ints x0 y0 z0 nx ny nz, then the Java block state
/// ids, x fastest, then z, then y).
pub struct Terrain { pub x0: i32, pub y0: i32, pub z0: i32, pub nx: i32, pub ny: i32, pub nz: i32, pub ids: Vec<u16> }

pub fn read_terrain(path: &std::path::Path) -> Result<Terrain, String> {
    let raw = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    if raw.len() < 18 || raw[0] != 0x1f || raw[1] != 0x8b || raw[2] != 8 { return Err(format!("{}: not gzip", path.display())); }
    // the gzip header (RFC 1952), then one raw deflate stream (schem::inflate skips a 2-byte zlib header)
    let flg = raw[3];
    let mut k = 10usize;
    if flg & 4 != 0 { let xlen = raw[k] as usize | (raw[k + 1] as usize) << 8; k += 2 + xlen; }
    if flg & 8 != 0 { while raw[k] != 0 { k += 1; } k += 1; }
    if flg & 16 != 0 { while raw[k] != 0 { k += 1; } k += 1; }
    if flg & 2 != 0 { k += 2; }
    let mut z = Vec::with_capacity(raw.len() - k + 2);
    z.extend_from_slice(&[0x78, 0x9c]);
    z.extend_from_slice(&raw[k..]);
    let d = crate::schem::inflate(&z);
    if d.len() < 32 || &d[0..8] != b"MCBTERR1" { return Err(format!("{}: not a terrain file", path.display())); }
    let rd = |p: usize| -> i32 { i32::from_be_bytes([d[p], d[p + 1], d[p + 2], d[p + 3]]) };
    let (x0, y0, z0, nx, ny, nz) = (rd(8), rd(12), rd(16), rd(20), rd(24), rd(28));
    let n = nx as usize * ny as usize * nz as usize;
    if d.len() < 32 + 4 * n { return Err(format!("{}: truncated ({} of {} cells)", path.display(), (d.len() - 32) / 4, n)); }
    let tb = t();
    let mut ids = Vec::with_capacity(n);
    for i in 0..n {
        let v = rd(32 + 4 * i);
        if v < 0 || v as usize >= tb.n { return Err(format!("{}: state id {v} unknown", path.display())); }
        ids.push(v as u16);
    }
    Ok(Terrain { x0, y0, z0, nx, ny, nz, ids })
}

// ------------------------------------------------------------------------------------------------ block facts
/// BlockState.getFluidState is not empty (water / lava, waterlogged blocks, kelp, seagrass, bubble columns)
pub fn has_fluid(s: S) -> bool { let tb = t(); tb.fluid[s as usize] || tb.dewater[s as usize] != s }
/// BlockState.getCollisionShape(level, pos) (empty context) is empty
pub fn no_collision_shape(s: S) -> bool { let tb = t(); tb.shapes[tb.col_shape[s as usize] as usize].empty }
pub fn is_log(s: S) -> bool { crate::in_tag!(s, "logs") }
pub fn is_leaves(s: S) -> bool { crate::in_tag!(s, "leaves") }

/// SurvivalRun.groundTop: the top ground cell of a column - the highest block that is neither air, nor leaves / log /
/// bamboo / cactus / huge mushroom, nor without collision (non-fluid); water counts as ground (its surface).
pub fn ground_top(w: &World, x: i32, z: i32) -> i32 {
    // Heightmap WORLD_SURFACE - 1: the highest non-air block (the world above the box is air)
    let tb = t();
    let min_y = -64;
    let mut y = w.y0 + w.ny - 1;
    while y > min_y && tb.air[w.get(p(x, y, z)) as usize] { y -= 1; }
    while y > min_y {
        let s = w.get(p(x, y, z));
        let skip = tb.air[s as usize] || is_leaves(s) || is_log(s) || crate::is_blk!(s, "bamboo") || crate::is_blk!(s, "cactus")
            || crate::is_blk!(s, "mushroom_stem") || crate::is_blk!(s, "brown_mushroom_block") || crate::is_blk!(s, "red_mushroom_block")
            || (!has_fluid(s) && no_collision_shape(s));
        if !skip { return y; }
        y -= 1;
    }
    y
}

/// Direction.getApproximateNearest(x, 0, z) for the unit vectors the hut uses
fn dir_xz(x: i32, z: i32) -> Dir {
    match (x.signum(), z.signum()) { (1, 0) => EAST, (-1, 0) => WEST, (0, 1) => SOUTH, (0, -1) => NORTH, _ => panic!("dir_xz({x}, {z})") }
}

fn add_stacks(out: &mut Vec<Stack>, item: u16, mut count: i64) {
    let max = t().items[item as usize].stack as i64;
    while count > 0 { let n = max.min(count); out.push(Stack { item, count: n as u8 }); count -= n; }
}

/// Site(target, ox, oy, oz, null).scaffoldItem: the first of Site.LOOSE the target does not use (client-mode site)
pub fn client_loose_item(target: &crate::build::Target) -> u16 {
    let tb = t();
    let mut used = vec![false; tb.blocks.len()];
    for &c in &target.ids { used[tb.block[c as usize] as usize] = true; }
    let cands = ["moss_block", "pale_moss_block", "dried_kelp_block", "hay_block", "dirt", "coarse_dirt", "netherrack", "cobblestone"];
    let chosen = cands.iter().find(|c| !used[tb.bid(c) as usize]).copied().unwrap_or("moss_block");
    tb.item[tb.default_of(chosen) as usize]
}

/// SurvivalRun.stacksNeeded: loose blocks (LOOSE), scaffolding (SCAF), then Site.requirements() in its order; with
/// MCB_SURV_SLACK n + max(4, n/20) of each kind.
pub fn stacks_needed(target: &crate::build::Target) -> Vec<Stack> {
    let tb = t();
    let slack = std::env::var_os("MCB_SURV_SLACK").is_some();
    let mut stacks = Vec::new();
    add_stacks(&mut stacks, client_loose_item(target), LOOSE);
    add_stacks(&mut stacks, *tb.item_by_name.get("scaffolding").unwrap(), SCAF);
    let mut per_state = vec![0i64; tb.n];
    for &c in &target.ids { per_state[c as usize] += 1; }
    // Site.requirements: a LinkedHashMap filled by state id
    let mut need: Vec<(u16, i64)> = Vec::new();
    let merge = |need: &mut Vec<(u16, i64)>, it: u16, n: i64| { if let Some(e) = need.iter_mut().find(|e| e.0 == it) { e.1 += n; } else { need.push((it, n)); } };
    for id in 1..tb.n {
        if per_state[id] == 0 || tb.item_count[id] == 0 { continue; }
        let it = tb.item[id];
        if it == 0 { continue; }
        merge(&mut need, it, per_state[id] * tb.item_count[id] as i64);
        let extra = crate::bot::state::content_item(id as u16);
        if extra != 0 { merge(&mut need, extra, per_state[id]); }
    }
    for (it, n) in need { add_stacks(&mut stacks, it, n + if slack { 4.max(n / 20) } else { 0 }); }
    stacks
}

/// An item of the kit by name (data/items.tsv has the kit's non-block items appended)
pub fn item(name: &str) -> u16 { *t().item_by_name.get(name).unwrap_or_else(|| panic!("no item {name} in data/items.tsv")) }

/// SurvivalRun.armor() then tools(): the kit's items (enchantments are not part of a `Stack`; see `rules::survival`)
pub const KIT_ARMOR: [&str; 4] = ["netherite_helmet", "netherite_chestplate", "netherite_leggings", "netherite_boots"];
pub const KIT_TOOLS: [&str; 6] = ["netherite_pickaxe", "netherite_axe", "netherite_shovel", "netherite_hoe", "shears", "netherite_sword"];

impl Hut {
    /// Hut.plan: the flattest of the candidate spots beside the box
    pub fn plan(w: &World, sx: i32, sz: i32, ox: i32, oy: i32, oz: i32, n_stacks: usize) -> Hut {
        let doubles = ((n_stacks + 53) / 54 + 1) as i32;
        let rows = (doubles + 3) / 4;
        let len = 2 + 2 * rows + 3;
        let mut best: Option<Hut> = None;
        let mut best_score = f64::MAX;
        let sides = ["north", "south", "west", "east"];
        for si in 0..4 {
            let span = if si < 2 { sx } else { sz };
            let mut off = -2;
            while off <= (-2i32).max(span - HUT_W + 2) {
                let mut h = Hut { side: sides[si].into(), len, ..Default::default() };
                match si {
                    0 => { h.dux = 1; h.duz = 0; h.dvx = 0; h.dvz = -1; h.ax = ox + off; h.az = oz - GAP - 1; }
                    1 => { h.dux = 1; h.duz = 0; h.dvx = 0; h.dvz = 1; h.ax = ox + off; h.az = oz + sz + GAP; }
                    2 => { h.dux = 0; h.duz = 1; h.dvx = -1; h.dvz = 0; h.ax = ox - GAP - 1; h.az = oz + off; }
                    _ => { h.dux = 0; h.duz = 1; h.dvx = 1; h.dvz = 0; h.ax = ox + sx + GAP; h.az = oz + off; }
                }
                let mut gs = Vec::new();
                let mut water = 0;
                for u in -1..=HUT_W { for v in -3..=len {
                    let (x, z) = (h.wx(u, v), h.wz(u, v));
                    let g = ground_top(w, x, z);
                    gs.push(g);
                    if has_fluid(w.get(p(x, g, z))) { water += 1; }
                } }
                gs.sort();
                let med = gs[gs.len() / 2];
                let mut score = (water * 4) as f64;
                for &g in &gs { score += (g - med).abs() as f64; }
                score += ((med + 1 - oy).abs() * 2) as f64;
                if score < best_score { best_score = score; h.floor_y = med + 1; best = Some(h); }
                off += 3;
            }
        }
        let mut h = best.unwrap();
        h.floor_y = (oy - 1).max((oy + 1).min(h.floor_y));
        h.chests = doubles;
        h.min_x = i32::MAX; h.min_z = i32::MAX; h.max_x = i32::MIN; h.max_z = i32::MIN;
        for u in [-1, HUT_W] { for v in [-1, len] {
            h.min_x = h.min_x.min(h.wx(u, v)); h.max_x = h.max_x.max(h.wx(u, v));
            h.min_z = h.min_z.min(h.wz(u, v)); h.max_z = h.max_z.max(h.wz(u, v));
        } }
        h.stand_x = h.wx(2, len - 3); h.stand_z = h.wz(2, len - 3);
        h
    }

    /// Level.setBlock(pos, s, 2 | 16): no neighbour or shape updates; the hut's blocks do nothing on placing
    fn set(&self, w: &mut World, u: i32, y: i32, v: i32, s: S) {
        let q = p(self.wx(u, v), y, self.wz(u, v));
        // (the block entity goes with the block it belonged to)
        if !same_block(w.get(q), s) { w.containers.remove(&q); }
        w.set_block(q, s, crate::world::F_KNOWN_SHAPE);
    }

    /// Hut.build: the hut over whatever is there. (`env.busy(20)` after it - 20 server ticks of random ticks and
    /// whatever else the terrain does - is not modelled.)
    pub fn build(&mut self, w: &mut World) {
        let tb = t();
        let (planks, log, air) = (tb.default_of("oak_planks"), tb.default_of("oak_log"), 0 as S);
        let fy = self.floor_y;
        let len = self.len;
        for u in -1..=HUT_W { for v in -(GAP + 1)..=len {
            let porch = v < -1;
            if porch && (u < 1 || u > 3) { continue; }
            let (x, z) = (self.wx(u, v), self.wz(u, v));
            let g = ground_top(w, x, z);
            for y in g.min(fy - 2)..=fy - 2 { self.set(w, u, y, v, planks); }
            self.set(w, u, fy - 1, v, planks);
            for y in fy..=fy + if porch { 4 } else { 12 } { self.set(w, u, y, v, air); }
            if porch { continue; }
            let wall = u == -1 || u == HUT_W || v == -1 || v == len;
            let corner = (u == -1 || u == HUT_W) && (v == -1 || v == len);
            if wall { for y in fy..=fy + 2 { self.set(w, u, y, v, if corner { log } else { planks }); } }
            self.set(w, u, fy + 3, v, if u == 2 && v >= 0 && v < len && v % 3 == 1 { tb.default_of("glowstone") } else { planks });
        } }
        let out = dir_xz(-self.dvx, -self.dvz);
        let door = with(tb.default_of("oak_door"), P_FACING, dir_val(opposite(out)));
        self.set(w, 2, fy, -1, with(door, P_HALF, V_LOWER));
        self.set(w, 2, fy + 1, -1, with(door, P_HALF, V_UPPER));
        let torch = tb.default_of("wall_torch");
        let mut v = 0;
        while v < len {
            self.set(w, -2, fy + 1, v, with(torch, P_FACING, dir_val(dir_xz(-self.dux, -self.duz))));
            self.set(w, HUT_W + 1, fy + 1, v, with(torch, P_FACING, dir_val(dir_xz(self.dux, self.duz))));
            v += 3;
        }
        self.set(w, 0, fy + 1, -2, with(torch, P_FACING, dir_val(out)));
        self.set(w, 4, fy + 1, -2, with(torch, P_FACING, dir_val(out)));
        let back = dir_xz(self.dvx, self.dvz);
        let bed = with(tb.default_of("red_bed"), P_FACING, dir_val(back));
        self.set(w, 2, fy, len - 2, with(bed, P_PART, V_FOOT));
        self.set(w, 2, fy, len - 1, with(bed, P_PART, V_HEAD));
        self.bed_head = (self.wx(2, len - 1), fy, self.wz(2, len - 1));
        self.bed_foot = (self.wx(2, len - 2), fy, self.wz(2, len - 2));
        self.chest_pos.clear();
        for k in 0..self.chests {
            let (row, slot) = (k / 4, k % 4);
            let u = if slot % 2 == 0 { 0 } else { HUT_W - 1 };
            let hh = slot / 2;
            let v = 2 + 2 * row;
            let facing = if u == 0 { dir_xz(self.dux, self.duz) } else { dir_xz(-self.dux, -self.duz) };
            let along = dir_xz(self.dvx, self.dvz);
            let ta = if clockwise(facing) == along { V_LEFT } else { V_RIGHT };
            let tbv = if ta == V_LEFT { V_RIGHT } else { V_LEFT };
            let base = with(tb.default_of("chest"), P_FACING, dir_val(facing));
            self.set(w, u, fy + hh, v, with(base, P_TYPE, ta));
            self.set(w, u, fy + hh, v + 1, with(base, P_TYPE, tbv));
            self.chest_pos.push(((self.wx(u, v), fy + hh, self.wz(u, v)), (self.wx(u, v + 1), fy + hh, self.wz(u, v + 1))));
        }
    }

    /// Hut.fill: the stacks in order (27 to each half, a then b), the spare kit in the last chest's first half
    /// (armour, tools, 64 golden carrots, 64 steak; with MCB_SURV_BREAKABLE 27 stacks of experience bottles in b).
    pub fn fill(&self, w: &mut World, stacks: &[Stack]) {
        let mut si = 0;
        let n = self.chest_pos.len();
        for (k, &(a, b)) in self.chest_pos.iter().enumerate() {
            let (pa, pb) = (p(a.0, a.1, a.2), p(b.0, b.1, b.2));
            let mut ca = vec![Stack::default(); 27];
            let mut cb = vec![Stack::default(); 27];
            if k == n - 1 {
                let mut s = 0;
                for name in KIT_ARMOR.iter().chain(KIT_TOOLS.iter()) { ca[s] = Stack { item: item(name), count: 1 }; s += 1; }
                ca[s] = Stack { item: item("golden_carrot"), count: 64 }; s += 1;
                ca[s] = Stack { item: item("cooked_beef"), count: 64 };
                if std::env::var_os("MCB_SURV_BREAKABLE").is_some() { for j in 0..27 { cb[j] = Stack { item: item("experience_bottle"), count: 64 }; } }
            } else {
                let mut s = 0;
                while s < 54 && si < stacks.len() { if s < 27 { ca[s] = stacks[si]; } else { cb[s - 27] = stacks[si]; } s += 1; si += 1; }
            }
            w.containers.insert(pa, ca);
            w.containers.insert(pb, cb);
        }
    }
}

/// ClientRun.findAccess (mcbc.Job.findAccess): a cell beside the container to stand in (sturdy floor, feet and head
/// without collision, no fluid at the feet), inside the grid, from which the middle of the container is within 3.6.
pub fn find_access(w: &World, c: &mut Container, gx0: i32, gz0: i32, gx1: i32, gz1: i32, oy: i32) {
    let mut blocks = vec![c.pos];
    if let Some(o) = c.other { blocks.push(o); }
    let mut best = f64::MAX;
    for b in blocks { for d in HORIZONTAL { for dy in -1..=0 {
        let st = STEP[d as usize];
        let s = p(b.0 + st.0, b.1 + dy, b.2 + st.2);
        if s.x < gx0 || s.x > gx1 || s.z < gz0 || s.z > gz1 || s.y < oy - 1 { continue; }
        let (feet, head) = (w.get(s), w.get(s.above()));
        let standable = no_collision_shape(feet) && no_collision_shape(head) && w.is_face_sturdy(s.below(), UP) && !has_fluid(feet);
        if !standable { continue; }
        let (ex, ey, ez) = (s.x as f64 + 0.5, s.y as f64 + 1.62, s.z as f64 + 0.5);
        let (px, py, pz) = (b.0 as f64 + 0.5, b.1 as f64 + 0.45, b.2 as f64 + 0.5);
        let dist = ((ex - px) * (ex - px) + (ey - py) * (ey - py) + (ez - pz) * (ez - pz)).sqrt();
        if dist > 3.6 { continue; }
        let score = dist + if dy != 0 { 0.5 } else { 0.0 } + if s.y != oy { 0.2 } else { 0.0 };
        if score < best { best = score; c.ax = s.x; c.ay = s.y; c.az = s.z; c.px = px; c.py = py; c.pz = pz; c.reachable = true; }
    } } }
}

impl SurvSite {
    /// (world half) Loads a terrain snapshot and sets the site up as SurvivalRun does for this target. The build's
    /// origin is the snapshot's corner + reach (TerrainCache names the file by ox - reach, oz - reach).
    pub fn load(terrain: &std::path::Path, target: &crate::build::Target, wseed: i64) -> Result<SurvSite, String> {
        let tr = read_terrain(terrain)?;
        let r = reach(target);
        let (ox, oz) = (tr.x0 + r, tr.z0 + r);
        if tr.nx != target.sx + 2 * r + 1 || tr.nz != target.sz + 2 * r + 1 {
            return Err(format!("{}: {}x{} cells do not fit a {}x{} build (reach {r})", terrain.display(), tr.nx, tr.nz, target.sx, target.sz));
        }
        let max_y = crate::build::MAX_Y;
        // the world: the snapshot, with air above it up to the build's top + 24 (the snapshot reaches 40 above the
        // highest ground only)
        let mut ny = tr.ny;
        let mut ids = tr.ids;
        let layer = tr.nx as usize * tr.nz as usize;
        // (extended below, once the floor is known)
        let mut w = World::from_terrain(tr.x0, tr.y0, tr.z0, tr.nx, ny, tr.nz, std::mem::take(&mut ids), max_y);
        w.survival = true;
        // ---- the floor: median ground over the footprint + 1
        let (sx, sy, sz) = (target.sx, target.sy, target.sz);
        let mut ground = vec![0i32; (sx * sz) as usize];
        for z in 0..sz { for x in 0..sx { ground[(z * sx + x) as usize] = ground_top(&w, ox + x, oz + z); } }
        let mut sorted = ground.clone();
        sorted.sort();
        let oy = sorted[sorted.len() / 2] + 1;
        let (gmin, gmax) = (sorted[0], sorted[sorted.len() - 1]);
        // the world must hold the build and the grid above it
        let top_needed = (max_y).min(oy + sy + 24);
        if top_needed > w.y0 + w.ny - 1 {
            let extra = (top_needed - (w.y0 + w.ny - 1)) as usize;
            w.cells.resize(w.cells.len() + extra * layer, 0);
            ny += extra as i32;
            w.ny = ny;
        }
        let tb = t();
        let (mut water, mut tree, mut terr) = (0, 0, 0);
        for y in oy..oy + sy { for z in 0..sz { for x in 0..sx {
            let s = w.get(p(ox + x, y, oz + z));
            if tb.air[s as usize] { continue; }
            if has_fluid(s) { water += 1; } else if is_log(s) || is_leaves(s) { tree += 1; } else if !no_collision_shape(s) { terr += 1; }
        } } }
        let holes = ground.iter().filter(|&&g| g < oy - 1).count() as i32;
        // ---- the hut
        let stacks = stacks_needed(target);
        let mut hut = Hut::plan(&w, sx, sz, ox, oy, oz, stacks.len());
        // ---- the grid: box + hut, margin 6; from below the lowest ground (max 17 under the floor)
        let (x0, z0) = (ox.min(hut.min_x - 2), oz.min(hut.min_z - 2));
        let (x1, z1) = ((ox + sx - 1).max(hut.max_x + 2), (oz + sz - 1).max(hut.max_z + 2));
        let m = 6;
        let (gx0, gz0, gx1, gz1) = (x0 - m, z0 - m, x1 + m, z1 + m);
        let mut low = oy - 1;
        let mut z = gz0;
        while z <= gz1 { let mut x = gx0; while x <= gx1 { low = low.min(ground_top(&w, x, z)); x += 2; } z += 2; }
        let gy0 = (oy - 17).max(low - 1);
        let top = 8.min(max_y - (oy + sy));
        let gy1 = (oy - 1 + sy + 1 + top.max(0) - 1).max(hut.floor_y + 6);
        hut.build(&mut w);
        // (fluid agent) MCB_SURV_MOAT (swimming test): a closed ring of still water 2 wide and 2 deep, 1..2 out from the
        // box, dirt below, air above (y oy-3 .. oy+3), written as SurvivalRun does it (setBlock 2 | 16: the water's
        // onPlace still schedules its fluid tick, so it can spread where the terrain beside it is lower)
        if std::env::var_os("MCB_SURV_MOAT").is_some() {
            let (water, dirt) = (tb.default_of("water"), tb.default_of("dirt"));
            for z in oz - 3..oz + sz + 3 { for x in ox - 3..ox + sx + 3 {
                let d = (ox - x).max(x - (ox + sx - 1)).max((oz - z).max(z - (oz + sz - 1)));
                if !(1..=2).contains(&d) { continue; }
                for y in oy - 3..=oy + 3 {
                    let s = if y <= oy - 1 && y >= oy - 2 { water } else if y == oy - 3 { dirt } else { 0 };
                    w.set_block(p(x, y, z), s, crate::world::F_CLIENTS | crate::world::F_KNOWN_SHAPE);
                }
            } }
        }
        // ---- the reset snapshot (after the hut is built, before it is filled)
        let (sx0, sz0) = (gx0 - 8, gz0 - 8);
        let sy0 = (gy0 - 4).max(-64);
        let sy1 = (gy1 + 8).min(max_y);
        let (snx, sny, snz) = (gx1 + 8 - sx0 + 1, sy1 - sy0 + 1, gz1 + 8 - sz0 + 1);
        let mut cells = Vec::with_capacity((snx * sny * snz) as usize);
        for y in sy0..=sy1 { for z in sz0..sz0 + snz { for x in sx0..sx0 + snx { cells.push(w.get(p(x, y, z))); } } }
        let snap0 = (sx0, sy0, sz0, snx, sny, snz, cells);
        hut.fill(&mut w, &stacks);
        let (nx, nz, ny) = (gx1 - gx0 + 1, gz1 - gz0 + 1, gy1 - gy0 + 1);
        let mut containers = Vec::new();
        for k in 0..hut.chest_pos.len().saturating_sub(1) {
            let mut c = Container { pos: hut.chest_pos[k].0, other: Some(hut.chest_pos[k].1), ..Default::default() };
            find_access(&w, &mut c, gx0, gz0, gx1, gz1, hut.floor_y);
            containers.push(c);
        }
        Ok(SurvSite {
            wseed, ox, oy, oz, gx0, gy0, gz0, nx, ny, nz, hut, containers, world: w, snap0,
            relief: gmax - gmin, holes, terrain_in_box: terr, tree_in_box: tree, water_in_box: water, stacks,
        })
    }

    /// The row columns SurvivalRun knows at setup, by name (site_x site_z floor_y relief holes terrain_in_box
    /// tree_in_box water_in_box hut_chests hut_side)
    pub fn setup_cols(&self) -> Vec<(&'static str, String)> {
        vec![("site_x", self.ox.to_string()), ("site_z", self.oz.to_string()), ("floor_y", self.oy.to_string()), ("relief", self.relief.to_string()),
             ("holes", self.holes.to_string()), ("terrain_in_box", self.terrain_in_box.to_string()), ("tree_in_box", self.tree_in_box.to_string()),
             ("water_in_box", self.water_in_box.to_string()), ("hut_chests", self.hut.chests.to_string()), ("hut_side", self.hut.side.clone())]
    }

    /// Snapshot.restore: every cell of snap0 that differs is set back (Level.setBlock flags 2 | 16: no updates, no
    /// drops); the block entities of the cells that changed go. The caller refills the chests (`Hut::fill`).
    pub fn restore_snap0(&self, w: &mut World) {
        let (x0, y0, z0, nx, ny, nz, ref ids) = self.snap0;
        let mut i = 0;
        for y in y0..y0 + ny { for z in z0..z0 + nz { for x in x0..x0 + nx {
            let q = p(x, y, z);
            let id = ids[i]; i += 1;
            if w.get(q) != id { w.containers.remove(&q); w.set_block(q, id, crate::world::F_CLIENTS | crate::world::F_KNOWN_SHAPE); }
        } } }
    }
}

/// The survival row columns (SurvivalRun.Outcome.cols), in order, as strings.
#[derive(Default, Clone, Debug)]
pub struct SurvCols(pub Vec<(String, String)>);

/// (bot half) Runs one build in the survival env on a loaded site.
/// (The bot half is in survrun.rs.)
pub fn run(site: SurvSite, target: &crate::build::Target, tick_limit: i64, verbose: bool, oracle: crate::oracle::Oracle) -> (crate::build::Outcome, SurvCols, crate::oracle::Oracle) {
    crate::survrun::run(site, target, tick_limit, verbose, oracle)
}

/// SurvivalRun's world start after the hut (before `env.join`): the clock at MCB_SURV_TIME (default 1000), the
/// weather clear for SplittableRandom(wseed * 31 + seed).nextInt(12000, 180000) ticks (no rain, no thunder), block
/// drops on, the sky brightness. `seed` = MCB_SEED.
pub fn start_world(w: &mut World, wseed: i64, seed: i64) {
    w.survival = true;
    w.drops_on = true;
    w.day_ticks = std::env::var("MCB_SURV_TIME").ok().and_then(|v| v.trim().parse().ok()).unwrap_or(1000);
    let mut wr = crate::rules::survival::SplittableRandom::new(wseed.wrapping_mul(31).wrapping_add(seed));
    w.raining = false; w.thundering = false; w.rain_time = 0; w.thunder_time = 0;
    w.clear_weather_time = wr.next_int_range(12000, 180000);
    w.rain_level = 0.0; w.thunder_level = 0.0;
    w.update_sky_brightness();
}

/// DetRand.reset(env, client, salt) for what the sim models (salt = MCB_SEED ^ wseed): the level random (here: the
/// weather draws), Level.randValue (random-tick positions), the player's random, DetRandHook's drop random.
pub fn detrand_reset(sim: &mut crate::sim::Sim, salt: i64) {
    sim.w.level_rng = crate::items::LegacyRandom::new(0x5DEECE66Di64 ^ salt);
    sim.w.rand_value = (0x2F6B1C3Di64 ^ salt ^ ((salt as u64) >> 32) as i64) as i32;
    sim.pl.rng = crate::items::LegacyRandom::new(0x2545F4914F6CDD1Du64 as i64 ^ salt);
    sim.w.drop_rng = crate::items::LegacyRandom::new(0x9E3779B97F4A7C15u64 as i64 ^ salt);
}

/// SurvivalRun.giveKit: the armour worn, the tools (pickaxe, axe, shovel, hoe, shears, sword) from slot 35
/// down, then 64 golden carrots and 32 steak.
pub fn give_kit(pl: &mut crate::player::Player) {
    for (k, name) in KIT_ARMOR.iter().enumerate() { pl.armor[k] = Stack { item: item(name), count: 1 }; }
    let mut slot = 35usize;
    for name in KIT_TOOLS { pl.inv[slot] = Stack { item: item(name), count: 1 }; slot -= 1; }
    pl.inv[slot] = Stack { item: item("golden_carrot"), count: 64 }; slot -= 1;
    pl.inv[slot] = Stack { item: item("cooked_beef"), count: 32 };
    // (surv2) MCB_SURV_TORCHES=<n>: n torches, stacks of 64 on down (SurvivalRun.TORCH_KIT)
    let mut n = torch_kit();
    while n > 0 { slot -= 1; pl.inv[slot] = Stack { item: item("torch"), count: n.min(64) as u8 }; n -= 64; }
}

/// (surv2) SurvivalRun.TORCH_KIT: MCB_SURV_TORCHES=<n> (0 before round 2)
pub fn torch_kit() -> i32 {
    if crate::sw::sw().stage < 7 { return 0; }
    std::env::var("MCB_SURV_TORCHES").ok().filter(|v| !v.trim().is_empty()).map(|v| v.trim().parse().expect("MCB_SURV_TORCHES")).unwrap_or(0)
}

/// `mcsim survsite [--terrain DIR] <java-rows.tsv>...`: for every Java survival row whose terrain snapshot is in DIR
/// (default $MCB_SURV_TERRAIN or /work/terrain), loads the site (`SurvSite::load`) and compares the setup columns
/// (site_x site_z floor_y relief holes terrain_in_box tree_in_box water_in_box hut_chests hut_side) with the row.
/// Exit code 1 if any differ.
pub fn survsite_main(args: &[String]) -> i32 {
    let mut dir = std::env::var("MCB_SURV_TERRAIN").unwrap_or_else(|_| "/work/terrain".into());
    let mut files = Vec::new();
    // --dump DIR: the grid area of the set-up world as DIR/<build>.grid (u16 LE state ids, y then z then x fastest)
    let mut dump: Option<String> = None;
    let mut i = 0;
    while i < args.len() {
        if args[i] == "--terrain" { i += 1; dir = args[i].clone(); } else if args[i] == "--dump" { i += 1; dump = Some(args[i].clone()); } else { files.push(args[i].clone()); }
        i += 1;
    }
    let (mut ok, mut bad, mut missing) = (0, 0, 0);
    for f in files {
        let text = std::fs::read_to_string(&f).unwrap_or_else(|e| panic!("{f}: {e}"));
        let mut lines = text.lines();
        let Some(head) = lines.next() else { continue };
        let cols: Vec<&str> = head.split('\t').collect();
        let col = |row: &Vec<&str>, name: &str| -> String { cols.iter().position(|c| *c == name).and_then(|k| row.get(k)).map(|v| v.to_string()).unwrap_or_default() };
        for l in lines {
            let row: Vec<&str> = l.split('\t').collect();
            let h = col(&row, "build");
            let wseed: i64 = col(&row, "wseed").parse().unwrap_or(0);
            let (sx, sz): (i32, i32) = (col(&row, "site_x").parse().unwrap_or(0), col(&row, "site_z").parse().unwrap_or(0));
            let schem = match crate::schem::Schem::load(&crate::schem::Schem::cache_file(&crate::paths::corpus(), &h)) { Ok(s) => s, Err(e) => { eprintln!("{h}: {e}"); missing += 1; continue; } };
            let target = crate::build::Target::new(&schem);
            let path = terrain_path(std::path::Path::new(&dir), wseed, sx, sz, &target);
            if !path.exists() { println!("{h}\tno terrain ({})", path.display()); missing += 1; continue; }
            let t0 = std::time::Instant::now();
            let site = match SurvSite::load(&path, &target, wseed) { Ok(s) => s, Err(e) => { println!("{h}\tERROR {e}"); bad += 1; continue; } };
            let mut diffs = Vec::new();
            for (k, v) in site.setup_cols() { let j = col(&row, k); if j != v { diffs.push(format!("{k} java={j} sim={v}")); } }
            let ms = t0.elapsed().as_millis();
            if let Some(d) = &dump {
                let mut b = Vec::new();
                for y in site.gy0..site.gy0 + site.ny { for z in site.gz0..site.gz0 + site.nz { for x in site.gx0..site.gx0 + site.nx { b.extend_from_slice(&site.world.get(p(x, y, z)).to_le_bytes()); } } }
                let _ = std::fs::write(format!("{d}/{h}.grid"), b);
            }
            if diffs.is_empty() { ok += 1; println!("{h}\tOK\t{}x{}x{} floor {} hut {} {} chests, grid {}x{}x{}, {} containers reachable {}/{} hut min {:?} max {:?} bed {:?} ({ms} ms)", target.sx, target.sy, target.sz, site.oy, site.hut.side, site.hut.chests, site.nx, site.ny, site.nz, site.containers.len(), site.containers.iter().filter(|c| c.reachable).count(), site.containers.len(),
                [site.hut.min_x - site.ox, site.hut.floor_y - 1 - site.oy, site.hut.min_z - site.oz], [site.hut.max_x - site.ox, site.hut.floor_y + 3 - site.oy, site.hut.max_z - site.oz],
                [site.hut.bed_head.0 - site.ox, site.hut.bed_head.1 - site.oy, site.hut.bed_head.2 - site.oz]); }
            else { bad += 1; println!("{h}\tDIFF\t{}", diffs.join("; ")); }
        }
    }
    println!("survsite: {ok} identical, {bad} differ, {missing} without terrain/schematic");
    if bad > 0 { 1 } else { 0 }
}
