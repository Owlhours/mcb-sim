//! (survival) Random ticks: ServerLevel.tickChunk's block ticks at random tick speed 3 and the light they read.
//!
//! What is modelled (vanilla 26.2, `World::survival` worlds only - the depot env never gets here):
//! - which sections tick: LevelChunkSection.isRandomlyTicking (a section holding at least one randomly ticking block
//!   or fluid state, `RT_TICKING`); Level.randValue's LCG advances three times per ticking section only, as in Java.
//! - LeavesBlock decay, SpreadingSnowyBlock (grass block, mycelium: dying under blocks, spreading onto dirt with light),
//!   FarmlandBlock moisture / drying to dirt, VineBlock spreading, BambooStalkBlock / BambooSaplingBlock growth,
//!   CropBlock (and beetroots), StemBlock (fruit too), CocoaBlock, SweetBerryBushBlock, NetherWartBlock, SugarCaneBlock,
//!   CactusBlock (flower too), GrowingPlantHeadBlock (kelp, weeping / twisting / cave vines), SnowLayerBlock and IceBlock
//!   melting by block light, SaplingBlock stage 0 -> 1 (growing a tree is `unmodelled`).
//! - light (`Light`): sky light from a per-column "first cell with direct sky" map (light 15 at and above it), spread
//!   sideways and down with the light engine's cost (max(1, dampening) per cell, face occlusion of slabs / stairs /
//!   snow layers / farmland / ...), and block light from the emitting states (glowstone, torches, lava ...). Queries
//!   are threshold tests with a bounded breadth-first search (no stored light: the game's stored light is what the
//!   engine converges to for these cases). Dampening / occlusion come from the shape tables plus a list of the
//!   noOcclusion blocks: approximated for exotic blocks.
//!
//! Approximated / not modelled: the positions (Java visits the chunk map's chunks - more than the snapshot box - in its
//! own order, so its LCG positions are not the sim's); the level random is the sim's (Java's is also drawn by mob
//! spawning attempts and tickPrecipitation's `nextInt(48)` per chunk); tickPrecipitation (snow accumulation and water
//! freezing in cold biomes, cauldrons) is left out; lava's random tick (fire), mushrooms spreading, copper weathering,
//! redstone ore, nylium, chorus, pitcher / torchflower crops, turtle / sniffer eggs, dripstone, amethyst, eyeblossoms
//! count as ticking (for the section selection) but do nothing; farmland trampling needs fall damage, which the Java
//! survival env's BotPlayer never takes (NOTES-world). Farmland's isRainingAt uses the site's biome for the whole box.
use crate::geom::*;
use crate::kinds::Kind;
use crate::props::*;
use crate::tables::*;
use crate::world::{World, F_ALL, F_CLIENTS};

// ------------------------------------------------------------------------------------------------ per-state tables
struct StateInfo {
    /// BlockState.isRandomlyTicking (or FluidState.isRandomlyTicking: lava)
    ticking: Vec<bool>,
    /// what `random_tick` does with the state (0 nothing)
    act: Vec<u8>,
    /// getLightDampening: 15 solid render, 0 propagates skylight down, else 1
    damp: Vec<u8>,
    /// faces (bit per Dir) that occlude light: only for states that use their shape for light occlusion
    occl: Vec<u8>,
    /// getLightEmission
    emit: Vec<u8>,
    /// FluidState is water / is full (amount 8, either fluid)
    water: Vec<bool>, full_fluid: Vec<bool>,
}

const A_LEAVES: u8 = 1;
const A_SPREAD: u8 = 2;
const A_FARMLAND: u8 = 3;
const A_VINE: u8 = 4;
const A_BAMBOO: u8 = 5;
const A_BAMBOO_SAPLING: u8 = 6;
const A_CROP: u8 = 7;
const A_BEETROOT: u8 = 8;
const A_STEM: u8 = 9;
const A_COCOA: u8 = 10;
const A_BERRY: u8 = 11;
const A_WART: u8 = 12;
const A_CANE: u8 = 13;
const A_CACTUS: u8 = 14;
const A_HEAD_KELP: u8 = 15;
const A_HEAD_AIR_DOWN: u8 = 16;
const A_HEAD_AIR_UP: u8 = 17;
const A_HEAD_CAVE: u8 = 18;
const A_SNOW: u8 = 19;
const A_ICE: u8 = 20;
const A_SAPLING: u8 = 21;

fn info() -> &'static StateInfo {
    static I: std::sync::OnceLock<StateInfo> = std::sync::OnceLock::new();
    I.get_or_init(|| {
        let tb = t();
        let n = tb.n;
        let mut si = StateInfo { ticking: vec![false; n], act: vec![0; n], damp: vec![0; n], occl: vec![0; n], emit: vec![0; n], water: vec![false; n], full_fluid: vec![false; n] };
        for i in 0..n {
            let s = i as S;
            let name = tb.binfo(s).name.as_str();
            let kind = tb.kind(s);
            let age = get(s, P_AGE).map(|a| a as i32);
            // ---- fluids
            let lava = name == "lava";
            let water = crate::rules::survival::is_fluid_of(s, false);
            si.water[i] = water;
            if water || lava {
                let lvl = if name == "water" || lava { get(s, P_LEVEL).unwrap_or(0) } else { 0 };
                si.full_fluid[i] = lvl == 0 || lvl >= 8;
            }
            // ---- what ticks and what it does
            let (tick, act) = match kind {
                Kind::LeavesBlock => (get(s, P_DISTANCE) == Some(7) && !is_true(s, P_PERSISTENT), A_LEAVES),
                Kind::SnowyBlock if name == "grass_block" || name == "mycelium" => (true, A_SPREAD),
                Kind::FarmlandBlock => (true, A_FARMLAND),
                Kind::VineBlock => (true, A_VINE),
                Kind::BambooStalkBlock => (get(s, P_STAGE) == Some(0), A_BAMBOO),
                Kind::BambooSaplingBlock => (true, A_BAMBOO_SAPLING),
                Kind::CropBlock if name == "beetroots" => (age.unwrap_or(3) < 3, A_BEETROOT),
                Kind::CropBlock => (age.unwrap_or(7) < 7, A_CROP),
                Kind::StemBlock => (true, A_STEM),
                Kind::CocoaBlock => (age.unwrap_or(2) < 2, A_COCOA),
                Kind::SweetBerryBushBlock => (age.unwrap_or(3) < 3, A_BERRY),
                Kind::NetherWartBlock => (age.unwrap_or(3) < 3, A_WART),
                Kind::SugarCaneBlock => (true, A_CANE),
                Kind::CactusBlock => (true, A_CACTUS),
                Kind::KelpBlock => (age.unwrap_or(25) < 25, A_HEAD_KELP),
                Kind::WeepingVinesBlock => (age.unwrap_or(25) < 25, A_HEAD_AIR_DOWN),
                Kind::TwistingVinesBlock => (age.unwrap_or(25) < 25, A_HEAD_AIR_UP),
                Kind::CaveVinesBlock => (age.unwrap_or(25) < 25, A_HEAD_CAVE),
                Kind::SnowLayerBlock => (true, A_SNOW),
                Kind::SaplingBlock | Kind::MangrovePropaguleBlock => (true, A_SAPLING),
                _ if name == "ice" => (true, A_ICE),
                Kind::TorchflowerCropBlock => (age.unwrap_or(2) < 2, 0),
                Kind::PitcherCropBlock => (true, 0),
                Kind::ChorusFlowerBlock => (age.unwrap_or(5) < 5, 0),
                Kind::MushroomBlock => (true, 0),
                _ if lava => (true, 0),
                _ if matches!(name, "redstone_ore" | "deepslate_redstone_ore") => (is_true(s, P_LIT), 0),
                _ if matches!(name, "crimson_nylium" | "warped_nylium" | "turtle_egg" | "dried_ghast" | "budding_amethyst" | "pointed_dripstone"
                    | "sulfur_spike" | "nether_portal" | "open_eyeblossom" | "closed_eyeblossom" | "potted_open_eyeblossom" | "potted_closed_eyeblossom") => (true, 0),
                // WeatheringCopper: the blocks that still have a next stage (not waxed, not oxidized)
                _ if (name.contains("copper") || name.contains("lightning_rod")) && !name.contains("waxed") && !name.starts_with("oxidized")
                    && !name.contains("ore") && !name.starts_with("raw_") && !name.contains("torch") && name != "copper_ingot" => (true, 0),
                _ => (false, 0),
            };
            si.ticking[i] = tick;
            si.act[i] = if tick { act } else { 0 };
            // ---- light
            let no_occlusion = tb.leaves[i] || name.contains("glass") || name.contains("shulker_box") || name.contains("grate")
                || matches!(name, "ice" | "frosted_ice" | "barrier" | "beacon" | "honey_block" | "slime_block" | "spawner" | "trial_spawner" | "vault"
                    | "mangrove_roots" | "powder_snow" | "chorus_flower" | "test_instance_block" | "pale_moss_carpet");
            let full = tb.out_full[i];
            let has_fluid = water || lava;
            // TransparentBlock (glass and stained glass, not tinted glass) propagates skylight down; barrier too
            let transparent = (name.contains("glass") && name != "tinted_glass" && !name.contains("pane")) || name == "barrier";
            si.damp[i] = if full && !no_occlusion { 15 } else if (!full && !has_fluid) || transparent { 0 } else { 1 };
            let use_shape = match kind {
                Kind::SlabBlock => get(s, P_TYPE) != Some(V_DOUBLE),
                Kind::StairBlock | Kind::SnowLayerBlock | Kind::FarmlandBlock | Kind::DirtPathBlock | Kind::DaylightDetectorBlock
                | Kind::EndPortalFrameBlock | Kind::EnchantingTableBlock | Kind::LecternBlock | Kind::SculkSensorBlock | Kind::SculkShriekerBlock
                | Kind::StonecutterBlock => true,
                _ => name == "shelf" || name.ends_with("_shelf") || name == "calibrated_sculk_sensor",
            };
            if use_shape && !no_occlusion {
                let mut m = 0u8;
                for d in DIRS { if crate::rules::face_sturdy(s, d, 0) { m |= 1 << d; } }
                si.occl[i] = m;
            }
            si.emit[i] = tb.light[i];
        }
        si
    })
}

/// BlockState.isRandomlyTicking || FluidState.isRandomlyTicking (the states `random_ticks` counts per section)
#[inline]
pub fn random_ticking(s: S) -> bool { info().ticking[s as usize] }
#[inline]
fn damp(s: S) -> u8 { info().damp[s as usize] }
/// LightEngine.shapeOccludes between neighbours (light going from `from` in direction `d` into `to`)
#[inline]
fn occludes(from: S, to: S, d: Dir) -> bool { let i = info(); i.occl[from as usize] & (1 << d) != 0 || i.occl[to as usize] & (1 << opposite(d)) != 0 }

// ------------------------------------------------------------------------------------------------ the state kept per world
/// Counters of what the random ticks changed (diagnostics: `MCSIM_RTSTAT=1` prints them at the end of `mcsim surv`)
pub const STAT_NAMES: [&str; 16] = ["leaf_decay", "grass_die", "grass_spread", "farm_moist", "farm_dry", "farm_dirt", "vine", "bamboo", "crop", "stem", "cane_cactus", "plant_head", "snow_melt", "ice_melt", "sapling", "other"];

/// Random-tick and light bookkeeping of a survival world (`World::rt`), made on the first random tick and kept up to
/// date by `World::set_block` / `put_raw` (`cell_changed`).
pub struct Rt {
    // sections over the box: absolute section coordinates sx0.., counts
    sx0: i32, sy0: i32, sz0: i32, snx: i32, sny: i32, snz: i32,
    /// randomly ticking cells per section (inside the box)
    ticking: Vec<u32>,
    /// per section, which of its cells hold ticking states (bit (y & 15) << 8 | (z & 15) << 4 | (x & 15)): the random
    /// tick looks here before it reads the cell (the cells array is large; these stay in cache)
    bits: Vec<Option<Box<[u64; 64]>>>,
    /// light emitters (position, emission) per section
    emitters: Vec<Vec<(P, u8)>>,
    /// per column (x - x0) + (z - z0) * nx: the lowest y with direct sky (sky light 15 from there up)
    sky_top: Vec<i32>,
    /// the site's biome precipitation: 0 none, 1 rain, 2 snow
    pub precip: u8,
    // breadth-first search scratch
    seen: Vec<u32>, stamp: u32, queue: Vec<P>,
    pub stats: [u64; 16],
    pub stat_box: Option<(P, P)>,
    /// light answers kept while nothing that light depends on changed near them: key (position, need, darken, sky)
    /// -> (answer, `light_ver` when found); a section's `sec_ver` is the `light_ver` of its last change of light
    /// dampening / occlusion / emission or of direct sky
    light_cache: crate::fasthash::FastMap<u64, (bool, u64)>,
    light_ver: u64,
    sec_ver: Vec<u64>,
}

const SEEN_R: i32 = 16;
const SEEN_W: i32 = 2 * SEEN_R + 1;

impl Rt {
    fn new(w: &World, precip: u8) -> Rt {
        let (sx0, sy0, sz0) = (w.x0.div_euclid(16), w.y0.div_euclid(16), w.z0.div_euclid(16));
        let (sx1, sy1, sz1) = ((w.x0 + w.nx - 1).div_euclid(16), (w.y0 + w.ny - 1).div_euclid(16), (w.z0 + w.nz - 1).div_euclid(16));
        let (snx, sny, snz) = (sx1 - sx0 + 1, sy1 - sy0 + 1, sz1 - sz0 + 1);
        let ns = (snx * sny * snz) as usize;
        let mut rt = Rt { sx0, sy0, sz0, snx, sny, snz, ticking: vec![0; ns], bits: vec![None; ns], emitters: vec![Vec::new(); ns], sky_top: vec![0; (w.nx * w.nz) as usize], precip,
            seen: vec![0; (SEEN_W * SEEN_W * SEEN_W) as usize], stamp: 0, queue: Vec::new(), stats: [0; 16], stat_box: None,
            light_cache: Default::default(), light_ver: 1, sec_ver: vec![0; ns] };
        let inf = info();
        let mut i = 0usize;
        for y in w.y0..w.y0 + w.ny { for z in w.z0..w.z0 + w.nz { for x in w.x0..w.x0 + w.nx {
            let s = w.cells[i]; i += 1;
            if inf.ticking[s as usize] { let k = rt.sec(p(x, y, z)); rt.ticking[k] += 1; rt.set_bit(k, p(x, y, z), true); }
            if inf.emit[s as usize] > 0 { let k = rt.sec(p(x, y, z)); rt.emitters[k].push((p(x, y, z), inf.emit[s as usize])); }
        } } }
        for z in 0..w.nz { for x in 0..w.nx { rt.rescan_column(w, w.x0 + x, w.z0 + z, w.y0 + w.ny - 1); } }
        rt
    }
    #[inline]
    fn bit_of(q: P) -> usize { (((q.y & 15) << 8) | ((q.z & 15) << 4) | (q.x & 15)) as usize }
    fn set_bit(&mut self, k: usize, q: P, on: bool) {
        let b = Self::bit_of(q);
        let bs = self.bits[k].get_or_insert_with(|| Box::new([0u64; 64]));
        if on { bs[b >> 6] |= 1 << (b & 63); } else { bs[b >> 6] &= !(1 << (b & 63)); }
    }
    fn count_ticking(&mut self, k: usize, q: P, add: bool) {
        self.set_bit(k, q, add);
        if add { self.ticking[k] += 1; } else { self.ticking[k] -= 1; }
    }
    #[inline]
    fn sec(&self, q: P) -> usize { (((q.y.div_euclid(16) - self.sy0) * self.snz + (q.z.div_euclid(16) - self.sz0)) * self.snx + (q.x.div_euclid(16) - self.sx0)) as usize }
    /// section index of section coordinates, clamped to the box's sections
    #[inline]
    fn sec_c(&self, sx: i32, sy: i32, sz: i32) -> usize {
        let (x, y, z) = ((sx - self.sx0).clamp(0, self.snx - 1), (sy - self.sy0).clamp(0, self.sny - 1), (sz - self.sz0).clamp(0, self.snz - 1));
        ((y * self.snz + z) * self.snx + x) as usize
    }
    fn bump(&mut self, k: usize) { self.light_ver += 1; self.sec_ver[k] = self.light_ver; }
    #[inline]
    fn col(&self, w: &World, x: i32, z: i32) -> usize { ((z.clamp(w.z0, w.z0 + w.nz - 1) - w.z0) * w.nx + (x.clamp(w.x0, w.x0 + w.nx - 1) - w.x0)) as usize }
    /// The column's sky top again, from the cell at `y` down (the cells above `y` pass the sky straight down)
    fn rescan_column(&mut self, w: &World, x: i32, z: i32, y: i32) {
        let inf = info();
        let mut yy = (y + 1).min(w.y0 + w.ny);
        let mut upper = w.get(p(x, yy, z));
        while yy > w.y0 {
            let lower = w.get(p(x, yy - 1, z));
            if inf.damp[lower as usize] != 0 || inf.occl[upper as usize] & (1 << DOWN) != 0 || inf.occl[lower as usize] & (1 << UP) != 0 { break; }
            upper = lower;
            yy -= 1;
        }
        let c = self.col(w, x, z);
        let old = self.sky_top[c];
        if old != yy && !self.sec_ver.is_empty() {
            // the cells whose direct sky changed: min..max-1 of the old and new tops
            let (lo, hi) = (old.min(yy), old.max(yy) - 1);
            for sy in lo.div_euclid(16)..=hi.div_euclid(16) { let k = self.sec_c(x.div_euclid(16), sy, z.div_euclid(16)); self.bump(k); }
        }
        self.sky_top[c] = yy;
    }
    #[inline]
    fn exposed(&self, w: &World, q: P) -> bool { q.y >= self.sky_top[self.col(w, q.x, q.z)] }
}

/// (survival) Sets up the random-tick state of a world (done by the first random tick otherwise) with the site's biome
/// (for FarmlandBlock's isRainingAt).
pub fn start(w: &mut World, biome: &str) {
    let precip = biome_precipitation(biome);
    if w.rt.is_none() && w.nx > 0 { w.rt = Some(Box::new(Rt::new(w, precip))); }
    if let Some(rt) = w.rt.as_mut() { rt.precip = precip; }
}

/// Biome.getPrecipitationAt for the site's biome: hasPrecipitation false -> 0, base temperature below 0.15 -> snow (2),
/// else rain (1). (The height and noise temperature adjustments are left out.)
pub fn biome_precipitation(biome: &str) -> u8 {
    let b = biome.trim_start_matches("minecraft:");
    if b.contains("desert") || b.contains("savanna") || b.contains("badlands") { return 0; }
    if b.contains("snowy") || b.contains("frozen") || b.contains("ice_spikes") || b == "grove" || b == "jagged_peaks" { return 2; }
    1
}

/// World::set_block / put_raw hook: a cell of a world with random-tick state changed from `old` to `new`
pub fn cell_changed(w: &mut World, q: P, old: S, new: S) {
    let Some(mut rt) = w.rt.take() else { return };
    let inf = info();
    if inf.ticking[old as usize] != inf.ticking[new as usize] {
        let k = rt.sec(q);
        rt.count_ticking(k, q, inf.ticking[new as usize]);
    }
    let (eo, en) = (inf.emit[old as usize], inf.emit[new as usize]);
    if eo != en {
        let k = rt.sec(q);
        let v = &mut rt.emitters[k];
        if eo > 0 { if let Some(j) = v.iter().position(|e| e.0 == q) { v.swap_remove(j); } }
        if en > 0 { v.push((q, en)); }
    }
    if eo != en || inf.damp[old as usize] != inf.damp[new as usize] || inf.occl[old as usize] != inf.occl[new as usize] {
        let k = rt.sec(q);
        rt.bump(k);
    }
    if inf.damp[old as usize] != inf.damp[new as usize] || inf.occl[old as usize] != inf.occl[new as usize] {
        let c = rt.col(w, q.x, q.z);
        if q.y >= rt.sky_top[c] - 1 { rt.rescan_column(w, q.x, q.z, q.y); }
    }
    w.rt = Some(rt);
}

// ------------------------------------------------------------------------------------------------ light queries
impl World {
    /// Light at `q` is at least `need`: max(sky light - `darken`, block light) >= need (Level.getMaxLocalRawBrightness
    /// with darken = skyDarken, getRawBrightness(pos, 0) with 0); `sky` false: block light only
    /// (getBrightness(LightLayer.BLOCK, pos)).
    pub fn light_at_least(&mut self, q: P, need: i32, darken: i32, sky: bool) -> bool {
        let Some(mut rt) = self.rt.take() else { return false };
        // (a kept answer holds while no section within the reach 15 - need of q changed: the search and the emitters
        // it can see lie within that box, and so do the cells whose direct sky it reads)
        let key = ((q.x as u64 & 0x3FFFFF) << 42) | ((q.z as u64 & 0x3FFFFF) << 20) | ((q.y as u64 & 0x7FF) << 9) | ((need.clamp(0, 15) as u64) << 5)
            | ((darken.clamp(0, 15) as u64) << 1) | sky as u64;
        let r = match rt.light_cache.get(&key) {
            Some(&(ans, v)) if light_cache_valid(&rt, q, need, v) => ans,
            _ => {
                let ans = light_query(self, &mut rt, q, need, darken, sky);
                if rt.light_cache.len() > 1 << 20 { rt.light_cache.clear(); }
                let v = rt.light_ver;
                rt.light_cache.insert(key, (ans, v));
                ans
            }
        };
        self.rt = Some(rt);
        r
    }
}

fn light_cache_valid(rt: &Rt, q: P, need: i32, v: u64) -> bool {
    let r = (15 - need).max(1);
    let (a, b) = (q.off(-r, -r, -r), q.off(r, r, r));
    let (sx0, sy0, sz0) = (a.x.div_euclid(16).max(rt.sx0), a.y.div_euclid(16).max(rt.sy0), a.z.div_euclid(16).max(rt.sz0));
    let (sx1, sy1, sz1) = (b.x.div_euclid(16).min(rt.sx0 + rt.snx - 1), b.y.div_euclid(16).min(rt.sy0 + rt.sny - 1), b.z.div_euclid(16).min(rt.sz0 + rt.snz - 1));
    // (a box beyond the grid of sections: the clamped edge sections stand for it, as the world's outside does)
    let (sx0, sy0, sz0) = (sx0.min(rt.sx0 + rt.snx - 1), sy0.min(rt.sy0 + rt.sny - 1), sz0.min(rt.sz0 + rt.snz - 1));
    let (sx1, sy1, sz1) = (sx1.max(rt.sx0), sy1.max(rt.sy0), sz1.max(rt.sz0));
    for sy in sy0..=sy1 { for sz in sz0..=sz1 { for sx in sx0..=sx1 {
        if rt.sec_ver[rt.sec_c(sx, sy, sz)] > v { return false; }
    } } }
    true
}

fn light_query(w: &World, rt: &mut Rt, q: P, need: i32, darken: i32, sky: bool) -> bool {
    if need <= 0 { return true; }
    let inf = info();
    let damp = |s: S| inf.damp[s as usize];
    let occludes = |from: S, to: S, d: Dir| inf.occl[from as usize] & (1 << d) != 0 || inf.occl[to as usize] & (1 << opposite(d)) != 0;
    let sq = w.get(q);
    if inf.emit[sq as usize] as i32 >= need { return true; }
    let sky_d = if sky { 15 - darken - need } else { -1 };
    if sky_d >= 0 && rt.exposed(w, q) && damp(sq) == 0 { return true; }
    if damp(sq) == 15 { return false; }
    // the block light reach: the brightest emitter within range of `q`
    let mut blk_d = -1;
    {
        let r = 15 - need;
        if r >= 1 {
            let (a, b) = (q.off(-r, -r, -r), q.off(r, r, r));
            for sy in a.y.div_euclid(16).max(rt.sy0)..=b.y.div_euclid(16).min(rt.sy0 + rt.sny - 1) {
                for sz in a.z.div_euclid(16).max(rt.sz0)..=b.z.div_euclid(16).min(rt.sz0 + rt.snz - 1) {
                    for sx in a.x.div_euclid(16).max(rt.sx0)..=b.x.div_euclid(16).min(rt.sx0 + rt.snx - 1) {
                        let k = (((sy - rt.sy0) * rt.snz + (sz - rt.sz0)) * rt.snx + (sx - rt.sx0)) as usize;
                        for &(e, l) in &rt.emitters[k] {
                            let reach = l as i32 - need;
                            let d = (e.x - q.x).abs() + (e.y - q.y).abs() + (e.z - q.z).abs();
                            if d <= reach { blk_d = blk_d.max(reach); }
                        }
                    }
                }
            }
        }
    }
    let depth = sky_d.max(blk_d).min(SEEN_R);
    if depth < 1 { return false; }
    // breadth-first search outwards from q: light reaching q from a cell n at path length j is 15 - j for a cell
    // with direct sky (minus darken), emission - j for an emitter
    rt.stamp = rt.stamp.wrapping_add(1);
    if rt.stamp == 0 { rt.seen.iter_mut().for_each(|v| *v = 0); rt.stamp = 1; }
    let stamp = rt.stamp;
    let key = |n: P| (((n.y - q.y + SEEN_R) * SEEN_W + (n.z - q.z + SEEN_R)) * SEEN_W + (n.x - q.x + SEEN_R)) as usize;
    rt.queue.clear();
    rt.queue.push(q);
    let k0 = key(q);
    rt.seen[k0] = stamp;
    let (mut head, mut layer_end, mut j) = (0usize, 1usize, 0i32);
    while head < rt.queue.len() {
        if head == layer_end { j += 1; layer_end = rt.queue.len(); }
        let m = rt.queue[head]; head += 1;
        let sm = w.get(m);
        let jn = j + 1;
        for d in DIRS {
            let n = m.rel(d);
            let kn = key(n);
            if rt.seen[kn] == stamp { continue; }
            let sn = w.get(n);
            if occludes(sm, sn, d) { continue; }
            if blk_d >= 0 && inf.emit[sn as usize] as i32 - jn >= need { rt.queue.clear(); return true; }
            if damp(sn) == 15 { continue; }
            rt.seen[kn] = stamp;
            if sky_d >= jn && rt.exposed(w, n) && damp(sn) == 0 { rt.queue.clear(); return true; }
            if jn < depth { rt.queue.push(n); }
        }
    }
    false
}

// ------------------------------------------------------------------------------------------------ the random ticks
fn next_int(w: &mut World, bound: i32) -> i32 { crate::rules::survival::next_int_bound(&mut w.level_rng, bound) }
fn next_bool(w: &mut World) -> bool { w.level_rng.next(1) != 0 }
fn next_float(w: &mut World) -> f32 { w.level_rng.next_float() }
fn next_double(w: &mut World) -> f64 { w.level_rng.next_double() }
/// counts a change (inside the stat box, if one is set: the grid, as the Java trace's `blocks` stream records)
fn stat(w: &mut World, k: usize, q: P) {
    if let Some(rt) = w.rt.as_mut() {
        if let Some((a, b)) = rt.stat_box { if q.x < a.x || q.y < a.y || q.z < a.z || q.x > b.x || q.y > b.y || q.z > b.z { return; } }
        rt.stats[k] += 1;
    }
}
/// (diagnostics) Counts `Rt::stats` only for changes within a..=b
pub fn set_stat_box(w: &mut World, a: P, b: P) { if let Some(rt) = w.rt.as_mut() { rt.stat_box = Some((a, b)); } }

impl World {
    /// ServerChunkCache.tickChunks -> ServerLevel.tickChunk's block ticks at random tick speed 3 over the sections of
    /// the world box that hold randomly ticking states (the snapshot's chunks are all force-loaded or within the
    /// simulation distance of the bot in the Java run). Positions from Level.randValue's LCG (randValue * 3 +
    /// 1013904223, >> 2); approximated: the chunks are visited in the sim's order and only the box's (see the module
    /// comment).
    pub fn random_ticks(&mut self) {
        if self.nx == 0 { return; }
        if self.rt.is_none() { start(self, ""); }
        let inf = info();
        let (sx0, sy0, sz0, snx, sny, snz) = { let rt = self.rt.as_ref().unwrap(); (rt.sx0, rt.sy0, rt.sz0, rt.snx, rt.sny, rt.snz) };
        for cx in 0..snx { for cz in 0..snz { for cy in 0..sny {
            let k = ((cy * snz + cz) * snx + cx) as usize;
            if self.rt.as_ref().unwrap().ticking[k] == 0 { continue; }
            let (bx, by, bz) = ((sx0 + cx) * 16, (sy0 + cy) * 16, (sz0 + cz) * 16);
            for _ in 0..3 {
                self.rand_value = self.rand_value.wrapping_mul(3).wrapping_add(1013904223);
                let r = self.rand_value >> 2;
                let q = p(bx + (r & 15), by + (r >> 16 & 15), bz + (r >> 8 & 15));
                // (a cell whose state does not tick: nothing to do - the bits say so without reading the cell)
                let b = Rt::bit_of(q);
                match &self.rt.as_ref().unwrap().bits[k] { Some(bs) if bs[b >> 6] & (1 << (b & 63)) != 0 => {}, _ => continue }
                if !self.inside(q) { continue; }
                let s = self.get(q);
                let a = inf.act[s as usize];
                if a != 0 { self.random_tick(a, s, q); }
            }
        } } }
    }

    /// One random tick of the cell at `q` (as if the LCG had picked it; tests and checks)
    pub fn random_tick_at(&mut self, q: P) {
        if self.rt.is_none() { start(self, ""); }
        let s = self.get(q);
        let a = info().act[s as usize];
        if a != 0 { self.random_tick(a, s, q); }
    }

    /// BlockState.randomTick for the modelled blocks
    fn random_tick(&mut self, a: u8, s: S, q: P) {
        let tb = t();
        match a {
            A_LEAVES => {
                // LeavesBlock.randomTick (decaying: not persistent, distance 7): Block.dropResources then Level.removeBlock
                if self.drops_on { self.drop_block(q, s); }
                self.remove_block(q, false);
                stat(self, 0, q);
            }
            A_SPREAD => self.spreading_snowy_tick(s, q),
            A_FARMLAND => {
                let m = get(s, P_MOISTURE).unwrap_or(0);
                if !near_water(self, q) && !self.raining_at(q.above()) {
                    if m > 0 { self.set_block(q, with(s, P_MOISTURE, m - 1), F_CLIENTS); stat(self, 3, q); }
                    else if !crate::in_tag!(self.get(q.above()), "maintains_farmland") { self.farmland_to_dirt(q); stat(self, 5, q); }
                } else if m < 7 { self.set_block(q, with(s, P_MOISTURE, 7), F_CLIENTS); stat(self, 3, q); }
            }
            A_VINE => self.vine_tick(s, q),
            A_BAMBOO => {
                if next_int(self, 3) == 0 && tb.air[self.get(q.above()) as usize] && self.light_at_least(q.above(), 9, 0, true) {
                    let height = bamboo_height_below(self, q) + 1;
                    if height < 16 { self.grow_bamboo(s, q, height); stat(self, 7, q); }
                }
            }
            A_BAMBOO_SAPLING => {
                if next_int(self, 3) == 0 && tb.air[self.get(q.above()) as usize] && self.light_at_least(q.above(), 9, 0, true) {
                    let b = with(tb.default_of("bamboo"), P_LEAVES, V_SMALL);
                    self.set_block(q.above(), b, F_ALL);
                    stat(self, 7, q);
                }
            }
            A_CROP | A_BEETROOT => {
                if a == A_BEETROOT && next_int(self, 3) == 0 { return; }
                if self.light_at_least(q, 9, 0, true) {
                    let age = get(s, P_AGE).unwrap_or(0);
                    let max = if a == A_BEETROOT { 3 } else { 7 };
                    if age < max {
                        let speed = growth_speed(self, s, q);
                        if next_int(self, (25.0f32 / speed) as i32 + 1) == 0 { self.set_block(q, with(s, P_AGE, age + 1), F_CLIENTS); stat(self, 8, q); }
                    }
                }
            }
            A_STEM => {
                if self.light_at_least(q, 9, 0, true) {
                    let speed = growth_speed(self, s, q);
                    if next_int(self, (25.0f32 / speed) as i32 + 1) == 0 {
                        let age = get(s, P_AGE).unwrap_or(0);
                        if age < 7 { self.set_block(q, with(s, P_AGE, age + 1), F_CLIENTS); stat(self, 9, q); } else {
                            // Direction.Plane.HORIZONTAL.getRandomDirection
                            let d = HORIZONTAL[next_int(self, 4) as usize];
                            let r = q.rel(d);
                            let below = self.get(r.below());
                            let pumpkin = tb.binfo(s).name == "pumpkin_stem";
                            let support = if pumpkin { crate::in_tag!(below, "supports_pumpkin_stem_fruit") } else { crate::in_tag!(below, "supports_melon_stem_fruit") };
                            if tb.air[self.get(r) as usize] && support {
                                let (fruit, att) = if pumpkin { ("pumpkin", "attached_pumpkin_stem") } else { ("melon", "attached_melon_stem") };
                                self.set_block(r, tb.default_of(fruit), F_ALL);
                                self.set_block(q, with(tb.default_of(att), P_FACING, dir_val(d)), F_ALL);
                                stat(self, 9, q);
                            }
                        }
                    }
                }
            }
            A_COCOA => {
                if next_int(self, 5) == 0 { let age = get(s, P_AGE).unwrap_or(0); if age < 2 { self.set_block(q, with(s, P_AGE, age + 1), F_CLIENTS); stat(self, 8, q); } }
            }
            A_BERRY => {
                let age = get(s, P_AGE).unwrap_or(0);
                if age < 3 && next_int(self, 5) == 0 && self.light_at_least(q.above(), 9, 0, true) {
                    let ns = with(s, P_AGE, age + 1);
                    self.set_block(q, ns, F_CLIENTS);
                    crate::rules::vibrations::emit_at(self, crate::rules::vibrations::Ev::BlockChange, q, crate::rules::vibrations::Ctx::state(ns));
                    stat(self, 8, q);
                }
            }
            A_WART => {
                let age = get(s, P_AGE).unwrap_or(0);
                if age < 3 && next_int(self, 10) == 0 { self.set_block(q, with(s, P_AGE, age + 1), F_CLIENTS); stat(self, 8, q); }
            }
            A_CANE => {
                if tb.air[self.get(q.above()) as usize] {
                    let mut h = 1;
                    while same_block(self.get(q.off(0, -h, 0)), s) { h += 1; }
                    if h < 3 {
                        let age = get(s, P_AGE).unwrap_or(0);
                        if age == 15 {
                            self.set_block(q.above(), tb.default_of("sugar_cane"), F_ALL);
                            self.set_block(q, with(s, P_AGE, 0), 260);
                        } else { self.set_block(q, with(s, P_AGE, age + 1), 260); }
                        stat(self, 10, q);
                    }
                }
            }
            A_CACTUS => self.cactus_tick(s, q),
            A_HEAD_KELP | A_HEAD_AIR_DOWN | A_HEAD_AIR_UP | A_HEAD_CAVE => {
                let prob = if a == A_HEAD_KELP { 0.14 } else { 0.1 };
                let age = get(s, P_AGE).unwrap_or(25);
                if age < 25 && next_double(self) < prob {
                    let g = q.rel(if a == A_HEAD_AIR_DOWN || a == A_HEAD_CAVE { DOWN } else { UP });
                    let gs = self.get(g);
                    let ok = if a == A_HEAD_KELP { crate::is_blk!(gs, "water") } else { tb.air[gs as usize] };
                    if ok {
                        let mut ns = with(s, P_AGE, age + 1);
                        // CaveVinesBlock.getGrowIntoState: berries with 0.11 (level.getRandom(), the same random)
                        if a == A_HEAD_CAVE { let b = next_float(self) < 0.11f32; ns = with_bool(ns, P_BERRIES, b); }
                        self.set_block(g, ns, F_ALL);
                        stat(self, 11, q);
                    }
                }
            }
            A_SNOW => {
                if self.light_at_least(q, 12, 0, false) {
                    if self.drops_on { self.drop_block(q, s); }
                    self.remove_block(q, false);
                    stat(self, 12, q);
                }
            }
            A_ICE => {
                // IceBlock.randomTick: block light > 11 - lightDampening (1); melt: water (the overworld does not evaporate it)
                if self.light_at_least(q, 11, 0, false) {
                    let water = tb.default_of("water");
                    self.set_block(q, water, F_ALL);
                    self.neighbor_changed(q, block_of(water));
                    stat(self, 13, q);
                }
            }
            A_SAPLING => {
                if self.light_at_least(q.above(), 9, self.sky_darken, true) && next_int(self, 7) == 0 {
                    // SaplingBlock.advanceTree: stage 0 -> 1; stage 1 grows the tree (not modelled)
                    if get(s, P_STAGE) == Some(0) { self.set_block(q, with(s, P_STAGE, 1), 4); } else { self.unmodelled += 1; }
                    stat(self, 14, q);
                }
            }
            _ => {}
        }
    }

    /// SpreadingSnowyBlock.randomTick (grass block -> dirt, mycelium -> dirt)
    fn spreading_snowy_tick(&mut self, s: S, q: P) {
        let tb = t();
        let dirt = tb.default_of("dirt");
        if !can_stay_alive(self, q) {
            self.set_block(q, dirt, F_ALL);
            stat(self, 1, q);
            return;
        }
        if self.light_at_least(q.above(), 9, self.sky_darken, true) {
            let def = tb.blocks[block_of(s) as usize].default;
            for _ in 0..4 {
                let dx = next_int(self, 3) - 1;
                let dy = next_int(self, 5) - 3;
                let dz = next_int(self, 3) - 1;
                let tp = q.off(dx, dy, dz);
                if same_block(self.get(tp), dirt) && can_stay_alive(self, tp) && !info().water[self.get(tp.above()) as usize] {
                    let snowy = crate::in_tag!(self.get(tp.above()), "snow");
                    if self.set_block(tp, with_bool(def, P_SNOWY, snowy), F_ALL) { stat(self, 2, tp); }
                }
            }
        }
    }

    /// FarmlandBlock.turnToDirt (pushEntitiesUp: the player is not pushed - approximated)
    fn farmland_to_dirt(&mut self, q: P) {
        let d = t().default_of("dirt");
        self.set_block(q, d, F_ALL);
        crate::rules::vibrations::emit_at(self, crate::rules::vibrations::Ev::BlockChange, q, crate::rules::vibrations::Ctx::state(d));
    }

    /// Level.isRainingAt: raining, sky visible (and the motion-blocking heightmap at or below), the biome rains
    pub fn raining_at(&self, q: P) -> bool {
        if !self.is_raining() { return false; }
        let Some(rt) = self.rt.as_ref() else { return false };
        rt.precip == 1 && rt.exposed(self, q)
    }

    /// VineBlock.randomTick (game rule spread_vines on)
    fn vine_tick(&mut self, s: S, q: P) {
        let tb = t();
        if next_int(self, 4) != 0 { return; }
        // Direction.getRandom: VALUES = down, up, north, south, west, east
        let d = DIRS[next_int(self, 6) as usize];
        let above = q.above();
        let vine = tb.default_of("vine");
        let empty = |w: &World, r: P| tb.air[w.get(r) as usize];
        let acceptable = |w: &World, r: P, dir: Dir| crate::rules::basic::can_attach_to(dir, w.get(r));
        if is_horizontal(d) && !is_true(s, dir_prop(d)) {
            if !vine_can_spread(self, q) { return; }
            let tp = q.rel(d);
            let edge = self.get(tp);
            if tb.air[edge as usize] {
                let (cw, ccw) = (clockwise(d), counter_clockwise(d));
                let cw_face = is_true(s, dir_prop(cw));
                let ccw_face = is_true(s, dir_prop(ccw));
                let (cw_test, ccw_test) = (tp.rel(cw), tp.rel(ccw));
                if cw_face && acceptable(self, cw_test, cw) {
                    self.set_block(tp, with_bool(vine, dir_prop(cw), true), F_CLIENTS);
                } else if ccw_face && acceptable(self, ccw_test, ccw) {
                    self.set_block(tp, with_bool(vine, dir_prop(ccw), true), F_CLIENTS);
                } else {
                    let op = opposite(d);
                    if cw_face && empty(self, cw_test) && acceptable(self, q.rel(cw), op) {
                        self.set_block(cw_test, with_bool(vine, dir_prop(op), true), F_CLIENTS);
                    } else if ccw_face && empty(self, ccw_test) && acceptable(self, q.rel(ccw), op) {
                        self.set_block(ccw_test, with_bool(vine, dir_prop(op), true), F_CLIENTS);
                    } else if (next_float(self) as f64) < 0.05 && acceptable(self, tp.above(), UP) {
                        self.set_block(tp, with_bool(vine, P_UP, true), F_CLIENTS);
                    } else { return; }
                }
                stat(self, 6, q);
            } else if acceptable(self, tp, d) {
                self.set_block(q, with_bool(s, dir_prop(d), true), F_CLIENTS);
                stat(self, 6, q);
            }
        } else {
            if d == UP && q.y < self.y0 + self.ny - 1 {
                // canSupportAtFace(UP): the block above is acceptable
                if acceptable(self, above, UP) { self.set_block(q, with_bool(s, P_UP, true), F_CLIENTS); stat(self, 6, q); return; }
                if empty(self, above) {
                    if !vine_can_spread(self, q) { return; }
                    let mut ab = s;
                    for hd in HORIZONTAL {
                        if next_bool(self) || !acceptable(self, above.rel(hd), hd) { ab = with_bool(ab, dir_prop(hd), false); }
                    }
                    if HORIZONTAL.iter().any(|&hd| is_true(ab, dir_prop(hd))) { self.set_block(above, ab, F_CLIENTS); stat(self, 6, q); }
                    return;
                }
            }
            if q.y > self.y0 {
                let bp = q.below();
                let bs = self.get(bp);
                if tb.air[bs as usize] || same_block(bs, s) {
                    let before = if tb.air[bs as usize] { vine } else { bs };
                    let mut after = before;
                    for hd in HORIZONTAL { if next_bool(self) && is_true(s, dir_prop(hd)) { after = with_bool(after, dir_prop(hd), true); } }
                    if before != after && HORIZONTAL.iter().any(|&hd| is_true(after, dir_prop(hd))) { self.set_block(bp, after, F_CLIENTS); stat(self, 6, q); }
                }
            }
        }
    }

    /// BambooStalkBlock.growBamboo
    fn grow_bamboo(&mut self, s: S, q: P, height: i32) {
        let below = self.get(q.below());
        let two = q.off(0, -2, 0);
        let two_s = self.get(two);
        let is_bamboo = |x: S| crate::is_blk!(x, "bamboo");
        let mut leaves = V_NONE;
        if height >= 1 {
            if !is_bamboo(below) || get(below, P_LEAVES) == Some(V_NONE) { leaves = V_SMALL; }
            else if is_bamboo(below) && get(below, P_LEAVES) != Some(V_NONE) {
                leaves = V_LARGE;
                if is_bamboo(two_s) {
                    self.set_block(q.below(), with(below, P_LEAVES, V_SMALL), F_ALL);
                    self.set_block(two, with(two_s, P_LEAVES, V_NONE), F_ALL);
                }
            }
        }
        let age = if get(s, P_AGE) != Some(1) && !is_bamboo(two_s) { 0 } else { 1 };
        let stage = if (height < 11 || !(next_float(self) < 0.25f32)) && height != 15 { 0 } else { 1 };
        let b = t().default_of("bamboo");
        self.set_block(q.above(), with(with(with(b, P_AGE, age), P_LEAVES, leaves), P_STAGE, stage), F_ALL);
    }

    /// CactusBlock.randomTick
    fn cactus_tick(&mut self, s: S, q: P) {
        let tb = t();
        let above = q.above();
        if !tb.air[self.get(above) as usize] { return; }
        let mut h = 1;
        let age = get(s, P_AGE).unwrap_or(0);
        while same_block(self.get(q.off(0, -h, 0)), s) {
            h += 1;
            if h == 3 && age == 15 { return; }
        }
        let cactus = tb.default_of("cactus");
        if age == 8 && crate::rules::can_survive(self, cactus, above) {
            let chance = if h >= 3 { 0.25 } else { 0.1 };
            if next_double(self) <= chance { self.set_block(above, tb.default_of("cactus_flower"), F_ALL); stat(self, 10, q); }
        } else if age == 15 && h < 3 {
            self.set_block(above, cactus, F_ALL);
            let a0 = with(s, P_AGE, 0);
            self.set_block(q, a0, 260);
            self.neighbor_changed(above, block_of(cactus));
            stat(self, 10, q);
        }
        if age < 15 { self.set_block(q, with(s, P_AGE, age + 1), 260); }
    }
}

/// SpreadingSnowyBlock.canStayAlive (the block itself is a full block with no shape for light occlusion, so only
/// the state above counts: a single snow layer keeps it, a full fluid above or a block above whose light dampening
/// into it is 15 - solid render, or a bottom face that occludes - kills it)
fn can_stay_alive(w: &World, q: P) -> bool {
    let above = w.get(q.above());
    if crate::is_blk!(above, "snow") && get(above, P_LAYERS) == Some(1) { return true; }
    let inf = info();
    if inf.full_fluid[above as usize] { return false; }
    if inf.damp[above as usize] == 15 { return false; }
    inf.occl[above as usize] & (1 << DOWN) == 0
}

/// FarmlandBlock.isNearWater: water within 4 sideways, at its level or one above
fn near_water(w: &World, q: P) -> bool {
    let inf = info();
    for y in q.y..=q.y + 1 { for z in q.z - 4..=q.z + 4 { for x in q.x - 4..=q.x + 4 {
        if inf.water[w.get(p(x, y, z)) as usize] { return true; }
    } } }
    false
}

/// VineBlock.canSpread: fewer than 5 vines within 4 sideways and 1 up / down
fn vine_can_spread(w: &World, q: P) -> bool {
    let mut max = 5;
    for x in q.x - 4..=q.x + 4 { for y in q.y - 1..=q.y + 1 { for z in q.z - 4..=q.z + 4 {
        if crate::is_blk!(w.get(p(x, y, z)), "vine") { max -= 1; if max <= 0 { return false; } }
    } } }
    true
}

/// BambooStalkBlock.getHeightBelowUpToMax
fn bamboo_height_below(w: &World, q: P) -> i32 {
    let mut h = 0;
    while h < 16 && crate::is_blk!(w.get(q.off(0, -(h + 1), 0)), "bamboo") { h += 1; }
    h
}

/// CropBlock.getGrowthSpeed
fn growth_speed(w: &World, s: S, q: P) -> f32 {
    let mut speed = 1.0f32;
    let below = q.below();
    for xx in -1..=1 { for zz in -1..=1 {
        let mut bs = 0.0f32;
        let st = w.get(below.off(xx, 0, zz));
        if crate::in_tag!(st, "grows_crops") {
            bs = 1.0;
            if get(st, P_MOISTURE).unwrap_or(0) > 0 { bs = 3.0; }
        }
        if xx != 0 || zz != 0 { bs /= 4.0; }
        speed += bs;
    } }
    let is = |r: P| same_block(w.get(r), s);
    let (n, so, we, e) = (q.rel(NORTH), q.rel(SOUTH), q.rel(WEST), q.rel(EAST));
    let horizontal = is(we) || is(e);
    let vertical = is(n) || is(so);
    if horizontal && vertical { speed /= 2.0; } else if is(we.rel(NORTH)) || is(e.rel(NORTH)) || is(e.rel(SOUTH)) || is(we.rel(SOUTH)) { speed /= 2.0; }
    speed
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn light_basics() {
        crate::tables::init(&crate::paths::reference(), &crate::paths::data());
        let tb = t();
        let air = 0;
        let stone = tb.default_of("stone");
        let torch = tb.default_of("torch");
        // a 20x20x20 world: stone floor at y 4, a stone roof at y 10 over x 2..17 z 2..17
        let mut w = World::from_terrain(0, 0, 0, 20, 20, 20, vec![air; 8000], 40);
        for z in 0..20 { for x in 0..20 { w.put_raw(p(x, 4, z), stone); } }
        start(&mut w, "plains");
        assert!(w.light_at_least(p(2, 5, 2), 15, 0, true));
        for z in 2..18 { for x in 2..18 { w.set_block(p(x, 10, z), stone, 2); } }
        // under the roof's middle: far from the open sky
        assert!(w.light_at_least(p(10, 5, 10), 7, 0, true) && !w.light_at_least(p(10, 5, 10), 8, 0, true));
        // at the roof's edge: light from the side
        assert!(w.light_at_least(p(2, 5, 10), 14, 0, true) && !w.light_at_least(p(2, 5, 10), 15, 0, true));
        // at night only block light counts
        assert!(!w.light_at_least(p(2, 5, 2), 9, 11, true));
        w.set_block(p(10, 5, 12), torch, 2);
        assert!(w.light_at_least(p(10, 5, 10), 12, 0, true));
        assert!(!w.light_at_least(p(10, 5, 10), 13, 0, true));
        // removing the roof opens the sky again
        for z in 2..18 { for x in 2..18 { w.set_block(p(x, 10, z), air, 2); } }
        assert!(w.light_at_least(p(10, 5, 10), 15, 0, true));
    }

    #[test]
    fn grass_farmland_vines() {
        crate::tables::init(&crate::paths::reference(), &crate::paths::data());
        let tb = t();
        let (stone, grass, dirt) = (tb.default_of("stone"), tb.default_of("grass_block"), tb.default_of("dirt"));
        let mut w = World::from_terrain(0, 0, 0, 20, 20, 20, vec![0; 8000], 40);
        for z in 0..20 { for x in 0..20 { w.put_raw(p(x, 3, z), stone); w.put_raw(p(x, 4, z), grass); } }
        w.put_raw(p(10, 4, 10), dirt);
        start(&mut w, "plains");
        // daylight: a dirt cell in a grass field turns to grass after some random ticks of its neighbours
        for i in 0.. {
            assert!(i < 2000, "grass did not spread");
            w.random_tick_at(p(9 + (i % 3), 4, 9 + (i / 3 % 3)));
            if same_block(w.get(p(10, 4, 10)), grass) { break; }
        }
        // at night (no block light) it does not spread
        w.set_block(p(10, 4, 10), dirt, F_ALL);
        for i in 0..500 { w.sky_darken = 11; w.random_tick_at(p(9 + (i % 3), 4, 9 + (i / 3 % 3))); }
        assert!(same_block(w.get(p(10, 4, 10)), dirt));
        // grass under stone dies, under a top slab it stays, under a bottom slab it dies
        w.set_block(p(2, 5, 2), stone, F_ALL);
        w.random_tick_at(p(2, 4, 2));
        assert!(same_block(w.get(p(2, 4, 2)), dirt));
        let slab = tb.default_of("oak_slab");
        w.set_block(p(4, 5, 4), with(slab, P_TYPE, V_TOP), F_ALL);
        w.random_tick_at(p(4, 4, 4));
        assert!(same_block(w.get(p(4, 4, 4)), grass));
        w.set_block(p(4, 5, 4), with(slab, P_TYPE, V_BOTTOM), F_ALL);
        w.random_tick_at(p(4, 4, 4));
        assert!(same_block(w.get(p(4, 4, 4)), dirt));
        // farmland away from water dries (moisture 7 -> 0) and then turns to dirt; near water it stays wet
        let farm = with(tb.default_of("farmland"), P_MOISTURE, 7);
        w.set_block(p(15, 4, 15), farm, F_ALL);
        for _ in 0..7 { w.random_tick_at(p(15, 4, 15)); }
        assert_eq!(get(w.get(p(15, 4, 15)), P_MOISTURE), Some(0));
        w.random_tick_at(p(15, 4, 15));
        assert!(same_block(w.get(p(15, 4, 15)), dirt));
        w.set_block(p(15, 4, 15), farm, F_ALL);
        w.set_block(p(18, 4, 15), tb.default_of("water"), F_ALL);
        for _ in 0..20 { w.random_tick_at(p(15, 4, 15)); }
        assert_eq!(get(w.get(p(15, 4, 15)), P_MOISTURE), Some(7));
        // a vine on a wall grows down into the air below it
        for y in 5..15 { w.set_block(p(6, y, 12), stone, F_ALL); }
        let vine = with_bool(tb.default_of("vine"), P_EAST, true);
        w.set_block(p(5, 12, 12), vine, F_ALL);
        for _ in 0..400 { w.random_tick_at(p(5, 12, 12)); }
        assert!(crate::is_blk!(w.get(p(5, 11, 12)), "vine"));
    }
}
