//! (survival env) The vanilla 26.2 survival rules that the depot env never meets: the kit's items (max-enchanted
//! netherite armour and tools, SurvivalRun.armor/tools), damage types with armour and enchantment protection
//! (LivingEntity.getDamageAfterArmorAbsorb / getDamageAfterMagicAbsorb, CombatRules), food (Foods, FoodConstants),
//! mining speed with a tool (Player.getDestroySpeed, Tool, ShearsItem, ToolMaterial.NETHERITE), the sky light and
//! darkness of the overworld (Timelines.OVERWORLD_DAY, WeatherAttributes, Level.updateSkyBrightness / isDarkOutside),
//! the weather cycle (ServerLevel.advanceWeatherCycle), random ticks (ServerLevel.tickChunk) and the drops of the kit
//! tools (data/drops_kit.tsv).
//!
//! An item stack here is only (item, count): enchantments are implied by the item. Every kit item is unique in the
//! survival env (armour, tools), so "the netherite pickaxe" is always the kit's pickaxe (efficiency V, fortune III,
//! unbreakable). Items of the same kind from elsewhere (none exist on natural terrain) would be taken for kit items.
#![allow(dead_code)]
use crate::geom::*;
use crate::tables::*;
use crate::world::{Stack, World};

fn item_id(name: &str) -> u16 { t().item_by_name.get(name).copied().unwrap_or(u16::MAX) }

/// What an item is to the survival rules.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tool { None, Pickaxe, Axe, Shovel, Hoe, Shears, Sword }

struct Kit { pick: u16, axe: u16, shovel: u16, hoe: u16, shears: u16, sword: u16, helmet: u16, chest: u16, legs: u16, boots: u16, carrot: u16, beef: u16 }
fn kit() -> &'static Kit {
    static K: std::sync::OnceLock<Kit> = std::sync::OnceLock::new();
    K.get_or_init(|| Kit {
        pick: item_id("netherite_pickaxe"), axe: item_id("netherite_axe"), shovel: item_id("netherite_shovel"), hoe: item_id("netherite_hoe"),
        shears: item_id("shears"), sword: item_id("netherite_sword"), helmet: item_id("netherite_helmet"), chest: item_id("netherite_chestplate"),
        legs: item_id("netherite_leggings"), boots: item_id("netherite_boots"), carrot: item_id("golden_carrot"), beef: item_id("cooked_beef"),
    })
}

pub fn tool_of(item: u16) -> Tool {
    if item == 0 { return Tool::None; }
    let k = kit();
    if item == k.pick { Tool::Pickaxe } else if item == k.axe { Tool::Axe } else if item == k.shovel { Tool::Shovel } else if item == k.hoe { Tool::Hoe }
    else if item == k.shears { Tool::Shears } else if item == k.sword { Tool::Sword } else { Tool::None }
}

/// The held stack's tool (an empty stack holds nothing)
pub fn held_tool(s: Stack) -> Tool { if s.count == 0 { Tool::None } else { tool_of(s.item) } }

/// ItemStack.getDestroySpeed -> Tool.getMiningSpeed (the first rule with a speed that matches; default 1.0)
pub fn tool_speed(tool: Tool, s: S) -> f32 {
    match tool {
        Tool::None => 1.0,
        // ToolMaterial.applyToolProperties: denies drops (incorrect_for_netherite_tool: empty), mines `mineable/..` at 9
        Tool::Pickaxe => if crate::in_tag!(s, "mineable/pickaxe") { 9.0 } else { 1.0 },
        Tool::Axe => if crate::in_tag!(s, "mineable/axe") { 9.0 } else { 1.0 },
        Tool::Shovel => if crate::in_tag!(s, "mineable/shovel") { 9.0 } else { 1.0 },
        Tool::Hoe => if crate::in_tag!(s, "mineable/hoe") { 9.0 } else { 1.0 },
        // ShearsItem.createToolProperties
        Tool::Shears => {
            if crate::is_blk!(s, "cobweb") || crate::in_tag!(s, "leaves") { 15.0 }
            else if crate::in_tag!(s, "wool") { 5.0 }
            else if crate::is_blk!(s, "glow_lichen") || crate::is_blk!(s, "vine") { 2.0 } else { 1.0 }
        }
        // ToolMaterial.applySwordProperties
        Tool::Sword => {
            if crate::is_blk!(s, "cobweb") { 15.0 } else if crate::in_tag!(s, "sword_instantly_mines") { f32::MAX } else if crate::in_tag!(s, "sword_efficient") { 1.5 } else { 1.0 }
        }
    }
}

/// ItemStack.isCorrectToolForDrops -> Tool.isCorrectForDrops (the first rule with a drops flag that matches)
pub fn tool_correct(tool: Tool, s: S) -> bool {
    match tool {
        Tool::None => false,
        Tool::Pickaxe => crate::in_tag!(s, "mineable/pickaxe"),
        Tool::Axe => crate::in_tag!(s, "mineable/axe"),
        Tool::Shovel => crate::in_tag!(s, "mineable/shovel"),
        Tool::Hoe => crate::in_tag!(s, "mineable/hoe"),
        Tool::Shears | Tool::Sword => crate::is_blk!(s, "cobweb"),
    }
}

/// Player.hasCorrectToolForDrops
pub fn has_correct_tool(held: Stack, s: S) -> bool { !t().requires_tool[s as usize] || tool_correct(held_tool(held), s) }

/// The mining_efficiency attribute the held item gives (efficiency V on every kit tool but the sword: 5*5 + 1)
pub fn mining_efficiency(held: Stack) -> f32 {
    match held_tool(held) { Tool::None | Tool::Sword => 0.0, _ => 26.0 }
}

// ------------------------------------------------------------------------------------------------ armour
/// Armour slots of `Player::armor`: head, chest, legs, feet
pub const HEAD: usize = 0;
pub const CHEST: usize = 1;
pub const LEGS: usize = 2;
pub const FEET: usize = 3;

/// (armor, toughness) of an armour piece (ArmorMaterials.NETHERITE: 3/8/6/3, toughness 3)
pub fn armor_of(item: u16) -> (f32, f32) {
    let k = kit();
    if item == k.helmet || item == k.boots { (3.0, 3.0) } else if item == k.chest { (8.0, 3.0) } else if item == k.legs { (6.0, 3.0) } else { (0.0, 0.0) }
}
/// EquippableComponent slot of an armour item (HEAD..FEET), if it is one
pub fn armor_slot(item: u16) -> Option<usize> {
    let k = kit();
    if item == k.helmet { Some(HEAD) } else if item == k.chest { Some(CHEST) } else if item == k.legs { Some(LEGS) } else if item == k.boots { Some(FEET) } else { None }
}
/// The kit's helmet: aqua affinity (submerged_mining_speed x5) and respiration III (oxygen_bonus 3)
pub fn is_kit_helmet(s: Stack) -> bool { s.count > 0 && s.item == kit().helmet }
pub fn is_kit_boots(s: Stack) -> bool { s.count > 0 && s.item == kit().boots }

/// A damage type (data/minecraft/damage_type/*.json + the damage type tags that matter here)
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Dmg { pub name: &'static str, pub exhaustion: f32, pub bypasses_armor: bool, pub is_fall: bool, pub bypasses_effects: bool, pub is_fire: bool }
const fn dmg(name: &'static str, exhaustion: f32, bypasses_armor: bool) -> Dmg { Dmg { name, exhaustion, bypasses_armor, is_fall: false, bypasses_effects: false, is_fire: false } }
pub const IN_WALL: Dmg = dmg("in_wall", 0.0, true);
pub const CACTUS: Dmg = dmg("cactus", 0.1, false);
pub const HOT_FLOOR: Dmg = Dmg { is_fire: true, ..dmg("hot_floor", 0.1, false) };
pub const CAMPFIRE: Dmg = Dmg { is_fire: true, ..dmg("campfire", 0.1, false) };
pub const FREEZE: Dmg = dmg("freeze", 0.0, true);
pub const STARVE: Dmg = Dmg { bypasses_effects: true, ..dmg("starve", 0.0, true) };
pub const DROWN: Dmg = dmg("drown", 0.0, true);
pub const LAVA: Dmg = Dmg { is_fire: true, ..dmg("lava", 0.1, false) };
pub const IN_FIRE: Dmg = Dmg { is_fire: true, ..dmg("in_fire", 0.1, false) };
pub const ON_FIRE: Dmg = Dmg { is_fire: true, ..dmg("on_fire", 0.0, true) };
pub const SWEET_BERRY_BUSH: Dmg = dmg("sweet_berry_bush", 0.1, false);
pub const FALL: Dmg = Dmg { is_fall: true, ..dmg("fall", 0.0, true) };
pub const STALAGMITE: Dmg = Dmg { is_fall: true, ..dmg("stalagmite", 0.0, true) };

/// getDamageAfterArmorAbsorb + getDamageAfterMagicAbsorb for the armour worn (no effects: resistance never applies).
/// With nothing worn the damage comes back unchanged (the depot env).
pub fn after_armor_and_enchantments(armor: &[Stack; 4], d: &Dmg, mut damage: f32) -> f32 {
    let (mut total, mut tough) = (0.0f32, 0.0f32);
    let mut epf = 0.0f32;
    let k = kit();
    for s in armor.iter() {
        if s.count == 0 { continue; }
        let (a, tg) = armor_of(s.item);
        total += a; tough += tg;
        if armor_slot(s.item).is_some() {
            // protection IV on every piece (not bypasses_invulnerability: nothing here is); feather falling IV on boots
            epf += 4.0;
            if s.item == k.boots && d.is_fall { epf += 12.0; }
        }
    }
    if !d.bypasses_armor && total > 0.0 {
        // CombatRules.getDamageAfterAbsorb (no weapon)
        let toughness = 2.0f32 + tough / 4.0f32;
        let real = (total - damage / toughness).clamp(total * 0.2f32, 20.0f32);
        damage *= 1.0f32 - real / 25.0f32;
    }
    if d.bypasses_effects { return damage; }
    if damage <= 0.0 { return 0.0; }
    if epf > 0.0 {
        // CombatRules.getDamageAfterMagicAbsorb
        let real = epf.clamp(0.0, 20.0);
        damage *= 1.0f32 - real / 25.0f32;
    }
    damage
}

// ------------------------------------------------------------------------------------------------ fluids
/// The state holds water (water, a waterlogged block, kelp / seagrass / bubble column) or, with `lava`, lava
pub fn is_fluid_of(s: S, lava: bool) -> bool {
    if lava { return crate::is_blk!(s, "lava"); }
    let tb = t();
    crate::is_blk!(s, "water") || tb.dewater[s as usize] != s || (tb.fluid[s as usize] && !crate::is_blk!(s, "lava"))
}
/// FluidState.getAmount: a source or falling fluid 8, flowing 8 - level
fn fluid_amount(s: S) -> i32 {
    match get(s, crate::props::P_LEVEL) { Some(l) if crate::is_blk!(s, "water") || crate::is_blk!(s, "lava") => if l == 0 || l >= 8 { 8 } else { 8 - l as i32 }, _ => 8 }
}
/// FluidState.getHeight: 1 with the same fluid above, else amount / 9
pub fn fluid_height(w: &World, s: S, q: P) -> f32 {
    let lava = crate::is_blk!(s, "lava");
    if is_fluid_of(w.get(q.above()), lava) { return 1.0; }
    fluid_amount(s) as f32 / 9.0f32
}

// ------------------------------------------------------------------------------------------------ food
/// (nutrition, saturation) of a food item (Foods: golden carrot 6 / 1.2, cooked beef 8 / 0.8; saturation =
/// nutrition * modifier * 2), None if it is not food the survival env has
pub fn food_of(item: u16) -> Option<(i32, f32)> {
    let k = kit();
    if item == k.carrot { Some((6, 6.0f32 * 1.2f32 * 2.0f32)) } else if item == k.beef { Some((8, 8.0f32 * 0.8f32 * 2.0f32)) } else { None }
}
/// Consumable.consumeTicks of the foods (1.6 s)
pub const EAT_TICKS: i32 = 32;

// ------------------------------------------------------------------------------------------------ sky, clock, weather
/// Mth.lerp(float)
fn lerp(a: f32, b: f32, c: f32) -> f32 { b + a * (c - b) }

/// The overworld's SKY_LIGHT_LEVEL at a clock time (Timelines.OVERWORLD_DAY's multiplier track on 15, linear between
/// the keyframes 133: 1, 11867: 1, 13670: 0.26666668, 22330: 0.26666668, period 24000), then the weather layer.
pub fn sky_light_level(total_ticks: i64, rain_level: f32, thunder_level: f32) -> f32 {
    const K: [(i64, f32); 4] = [(133, 1.0), (11867, 1.0), (13670, 0.26666668), (22330, 0.26666668)];
    let tk = total_ticks.rem_euclid(24000);
    // KeyframeTrackSampler segments: (last - period, first), the keyframes, (last, first + period)
    let mut segs: Vec<(i64, f32, i64, f32)> = vec![(K[3].0 - 24000, K[3].1, K[0].0, K[0].1)];
    for i in 0..3 { segs.push((K[i].0, K[i].1, K[i + 1].0, K[i + 1].1)); }
    segs.push((K[3].0, K[3].1, K[0].0 + 24000, K[0].1));
    let seg = *segs.iter().find(|s| tk < s.2).unwrap_or(segs.last().unwrap());
    let m = if tk <= seg.0 { seg.1 } else if tk >= seg.2 { seg.3 } else {
        let alpha = (tk - seg.0) as f32 / (seg.2 - seg.0) as f32;
        lerp(alpha, seg.1, seg.3)
    };
    let mut v = 15.0f32 * m;
    // WeatherAttributes: rain (rainLevel - thunderLevel) then thunder, ALPHA_BLEND towards 4 with 0.3125 / 0.52734375
    let rain = rain_level - thunder_level;
    if rain > 0.0 { let rv = lerp(0.3125, v, 4.0); v = lerp(rain, v, rv); }
    if thunder_level > 0.0 { let tv = lerp(0.52734375, v, 4.0); v = lerp(thunder_level, v, tv); }
    v
}

/// java.util.SplittableRandom (the start weather: SurvivalRun's `new SplittableRandom(wseed * 31 + seed)`)
pub struct SplittableRandom { seed: i64, gamma: i64 }
impl SplittableRandom {
    const GOLDEN_GAMMA: i64 = 0x9e3779b97f4a7c15u64 as i64;
    pub fn new(seed: i64) -> Self { SplittableRandom { seed, gamma: Self::GOLDEN_GAMMA } }
    fn mix64(z: i64) -> i64 {
        let mut z = z as u64;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d049bb133111eb);
        (z ^ (z >> 31)) as i64
    }
    fn mix32(z: i64) -> i32 {
        let mut z = z as u64;
        z = (z ^ (z >> 33)).wrapping_mul(0x62a9d9ed799705f5);
        (((z ^ (z >> 28)).wrapping_mul(0xcb24d0a5c88c35b3)) >> 32) as i32
    }
    fn next_seed(&mut self) -> i64 { self.seed = self.seed.wrapping_add(self.gamma); self.seed }
    pub fn next_int(&mut self) -> i32 { let s = self.next_seed(); Self::mix32(s) }
    pub fn next_long(&mut self) -> i64 { let s = self.next_seed(); Self::mix64(s) }
    /// nextInt(origin, bound) (RandomSupport.boundedNextInt)
    pub fn next_int_range(&mut self, origin: i32, bound: i32) -> i32 {
        let mut r = self.next_int();
        if origin < bound {
            let n = bound.wrapping_sub(origin);
            let m = n.wrapping_sub(1);
            if n & m == 0 {
                r = (r & m).wrapping_add(origin);
            } else if n > 0 {
                let mut u = ((r as u32) >> 1) as i32;
                loop {
                    r = u % n;
                    if u.wrapping_add(m).wrapping_sub(r) >= 0 { break; }
                    u = ((self.next_int() as u32) >> 1) as i32;
                }
                r = r.wrapping_add(origin);
            } else {
                while r < origin || r >= bound { r = self.next_int(); }
            }
        }
        r
    }
}

/// UniformInt.sample (inclusive) with the level random
fn uniform(r: &mut crate::items::LegacyRandom, lo: i32, hi: i32) -> i32 { lo + next_int_bound(r, hi - lo + 1) }
/// LegacyRandomSource.nextInt(bound)
pub fn next_int_bound(r: &mut crate::items::LegacyRandom, bound: i32) -> i32 {
    if bound & (bound - 1) == 0 { return ((bound as i64 * r.next(31) as i64) >> 31) as i32; }
    loop {
        let bits = r.next(31);
        let val = bits % bound;
        if bits - val + (bound - 1) >= 0 { return val; }
    }
}

impl World {
    /// (survival) Level.isRaining: rain level above 0.2
    pub fn is_raining(&self) -> bool { self.rain_level as f64 > 0.2 }
    /// (survival) Level.getThunderLevel: thunder level x rain level
    pub fn thunder_level_eff(&self) -> f32 { self.thunder_level * self.rain_level }
    /// (survival) Level.isThundering: getThunderLevel above 0.9
    pub fn is_thundering(&self) -> bool { self.thunder_level_eff() as f64 > 0.9 }
    /// (survival) Level.isDarkOutside (skyDarken >= 4, as of the last updateSkyBrightness)
    pub fn is_dark_outside(&self) -> bool { self.sky_darken >= 4 }
    /// Level.updateSkyBrightness
    pub fn update_sky_brightness(&mut self) { self.sky_darken = (15.0f32 - sky_light_level(self.day_ticks, self.rain_level, self.thunder_level_eff())) as i32; }

    /// ServerLevel.advanceWeatherCycle (game rule advance_weather on). The draws come from the level random, which in
    /// the Java run every other consumer (random ticks, mob spawning attempts, ...) draws from too: the sim has a
    /// random of its own (seeded as DetRand seeds the level random), so the weather after the first clear stretch is
    /// vanilla-like, not Java's.
    pub fn advance_weather(&mut self) {
        let (mut clear, mut thunder_t, mut rain_t, mut thundering, mut raining) = (self.clear_weather_time, self.thunder_time, self.rain_time, self.thundering, self.raining);
        if clear > 0 {
            clear -= 1;
            thunder_t = if thundering { 0 } else { 1 };
            rain_t = if raining { 0 } else { 1 };
            thundering = false;
            raining = false;
        } else {
            if thunder_t > 0 {
                thunder_t -= 1;
                if thunder_t == 0 { thundering = !thundering; }
            } else if thundering {
                thunder_t = uniform(&mut self.level_rng, 3600, 15600);
            } else {
                thunder_t = uniform(&mut self.level_rng, 12000, 180000);
            }
            if rain_t > 0 {
                rain_t -= 1;
                if rain_t == 0 { raining = !raining; }
            } else if raining {
                rain_t = uniform(&mut self.level_rng, 12000, 24000);
            } else {
                rain_t = uniform(&mut self.level_rng, 12000, 180000);
            }
        }
        self.thunder_time = thunder_t; self.rain_time = rain_t; self.clear_weather_time = clear; self.thundering = thundering; self.raining = raining;
        self.thunder_level = (self.thunder_level + if self.thundering { 0.01 } else { -0.01 }).clamp(0.0, 1.0);
        self.rain_level = (self.rain_level + if self.raining { 0.01 } else { -0.01 }).clamp(0.0, 1.0);
    }
    /// ServerLevel.resetWeatherCycle
    pub fn reset_weather_cycle(&mut self) { self.rain_time = 0; self.raining = false; self.thunder_time = 0; self.thundering = false; }

    // -------------------------------------------------------------------------------------------- random ticks
    /// ServerLevel.tickChunk's random ticks at speed 3 over every 16-cube section of the world box (the snapshot's
    /// chunks are all force-loaded or within the 6-chunk simulation distance of the bot in the Java run).
    /// Approximated: the positions come from Level.randValue's LCG (randValue * 3 + 1013904223, >> 2) but the sections
    /// are visited in the sim's own order (Java: the chunk map's order) and the LCG starts from the seed DetRand gives
    /// Java's, so the cells picked are not Java's. Modelled random ticks: leaf decay (LeavesBlock.randomTick:
    /// not persistent at distance 7 -> drops and removed), grass/mycelium dying under a block that blocks light
    /// (SpreadingSnowyDirtBlock.randomTick, its first branch). Not modelled (they need the light engine or are not
    /// met): grass spreading, snow and ice melting, crops / saplings / vines growing, farmland drying, etc.
    pub fn random_ticks(&mut self) {
        if self.nx == 0 { return; }
        let tb = t();
        let (sx0, sy0, sz0) = (self.x0.div_euclid(16), self.y0.div_euclid(16), self.z0.div_euclid(16));
        let (sx1, sy1, sz1) = ((self.x0 + self.nx - 1).div_euclid(16), (self.y0 + self.ny - 1).div_euclid(16), (self.z0 + self.nz - 1).div_euclid(16));
        for cx in sx0..=sx1 { for cz in sz0..=sz1 { for cy in sy0..=sy1 {
            for _ in 0..3 {
                self.rand_value = self.rand_value.wrapping_mul(3).wrapping_add(1013904223);
                let v = self.rand_value >> 2;
                let q = p(cx * 16 + (v & 15), cy * 16 + (v >> 16 & 15), cz * 16 + (v >> 8 & 15));
                if !self.inside(q) { continue; }
                let s = self.get(q);
                if !tb.random_ticking(s) { continue; }
                self.random_tick(s, q);
            }
        } } }
    }

    /// BlockState.randomTick for the modelled blocks
    pub fn random_tick(&mut self, s: S, q: P) {
        use crate::kinds::Kind;
        match kind_of(s) {
            Kind::LeavesBlock => {
                if !is_true(s, crate::props::P_PERSISTENT) && get(s, crate::props::P_DISTANCE) == Some(7) {
                    // Block.dropResources (with the level random: leaves' loot is random) then Level.removeBlock
                    if self.drops_on { self.drop_block(q, s); }
                    self.remove_block(q, false);
                }
            }
            Kind::SnowyBlock if crate::is_blk!(s, "grass_block") || crate::is_blk!(s, "mycelium") => {
                if !grass_can_stay(self, s, q) { let d = t().default_of("dirt"); self.set_block(q, d, crate::world::F_ALL); }
            }
            _ => {}
        }
    }
}

/// SpreadingSnowyDirtBlock.canBeGrass: a snow layer of one above, or no water of level 8 above and the light
/// blocked into it from above below 15 (approximated by "the block above is not a full cube that blocks light":
/// LightEngine.getLightBlockInto for an opaque full block above is 15)
fn grass_can_stay(w: &World, _s: S, q: P) -> bool {
    let tb = t();
    let above = w.get(q.above());
    if crate::is_blk!(above, "snow") && get(above, crate::props::P_LAYERS) == Some(1) { return true; }
    // a full water block above (source or falling water, or a waterlogged block): FluidState.getAmount() == 8
    if crate::is_blk!(above, "water") && get(above, crate::props::P_LEVEL).map(|l| l == 0 || l >= 8).unwrap_or(false) { return false; }
    if tb.dewater[above as usize] != above { return false; }
    !(tb.full_cube[above as usize] && tb.light_opaque(above))
}

impl Tables {
    /// BlockState.isRandomlyTicking for the blocks `World::random_tick` models
    pub fn random_ticking(&self, s: S) -> bool {
        use crate::kinds::Kind;
        match self.kind(s) {
            Kind::LeavesBlock => true,
            Kind::SnowyBlock => true,
            _ => false,
        }
    }
    /// The block stops light from passing (a full opaque cube: not glass, leaves, ice and the like)
    pub fn light_opaque(&self, s: S) -> bool {
        if !self.full_cube[s as usize] || self.leaves[s as usize] { return false; }
        let n = &self.binfo(s).name;
        !(n.contains("glass") || n.ends_with("ice") || n == "barrier" || n == "spawner" || n == "beacon")
    }
}

// ------------------------------------------------------------------------------------------------ drops with the kit tools
/// What a block state drops when broken with a kit tool (data/drops_kit.tsv): per state, per tool (pickaxe, axe,
/// shovel, hoe, shears) the (item, count) list and whether the loot is random. A missing file or state falls back to
/// the hand drops of data/drops.tsv (the tool's enchantments ignored: approximated).
pub struct KitDrops { pub items: Vec<[Vec<(u16, u8)>; 5]>, pub random: Vec<[bool; 5]>, pub loaded: bool }
pub fn kit_drops() -> &'static KitDrops {
    static D: std::sync::OnceLock<KitDrops> = std::sync::OnceLock::new();
    D.get_or_init(|| {
        let tb = t();
        let mut d = KitDrops { items: (0..tb.n).map(|_| Default::default()).collect(), random: vec![[false; 5]; tb.n], loaded: false };
        let path = format!("{}/drops_kit.tsv", crate::paths::data());
        let Ok(text) = std::fs::read_to_string(&path) else { return d };
        d.loaded = true;
        for l in text.lines().skip(1) {
            let f: Vec<&str> = l.split('\t').collect();
            let id: usize = match f[0].parse() { Ok(v) => v, Err(_) => continue };
            if id >= tb.n { continue; }
            for k in 0..5 {
                let Some(col) = f.get(1 + k) else { continue };
                let (list, rnd) = match col.strip_suffix('?') { Some(c) => (c, true), None => (*col, false) };
                d.random[id][k] = rnd;
                for e in list.split(',').filter(|e| !e.is_empty()) {
                    let (name, n) = e.split_once(':').unwrap();
                    if let Some(&it) = tb.item_by_name.get(name) { d.items[id][k].push((it, n.parse().unwrap())); }
                }
            }
        }
        d
    })
}
/// Column of a tool in data/drops_kit.tsv
pub fn kit_drops_col(tool: Tool) -> Option<usize> {
    match tool { Tool::Pickaxe => Some(0), Tool::Axe => Some(1), Tool::Shovel => Some(2), Tool::Hoe => Some(3), Tool::Shears => Some(4), _ => None }
}

impl World {
    /// Block.dropResources(state, level, pos, blockEntity, player, tool) for a block a player broke with `held`
    pub fn drop_block_with(&mut self, q: P, state: S, held: Stack) {
        if !self.drops_on || state == 0 { return; }
        let tool = held_tool(held);
        let d = kit_drops();
        match kit_drops_col(tool) {
            Some(k) if d.loaded => {
                if d.random[state as usize][k] { self.unmodelled += 1; }
                if self.containers.get(&q).map(|c| c.iter().any(|s| s.count > 0)).unwrap_or(false) { self.unmodelled += 1; }
                for &(it, n) in d.items[state as usize][k].clone().iter() { self.pop_resource(q, it, n); }
            }
            // (no table: the loot without the tool's enchantments; drops.tsv lists the loot of tool-only blocks too)
            _ if t().requires_tool[state as usize] && tool_correct(tool, state) => {
                for &(it, n) in crate::items::drops_any(state).iter() { self.pop_resource(q, it, n); }
            }
            _ => self.drop_block(q, state),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn splittable_random_matches_java() {
        // jshell: new java.util.SplittableRandom(1000L * 31 + 0).nextInt(12000, 180000) == 67693
        assert_eq!(SplittableRandom::new(31000).next_int_range(12000, 180000), 67693);
    }
    #[test]
    fn sky_darkness() {
        // bright at 1000 and 12000, dark at 13000 and 18000, bright again at 23500
        let dark = |t: i64| (15.0f32 - sky_light_level(t, 0.0, 0.0)) as i32 >= 4;
        assert!(!dark(1000) && !dark(12000) && dark(13000) && dark(18000) && !dark(23500));
    }
}
