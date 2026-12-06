//! (survival env, stage C) A statistical mob model: mcsim does not simulate mob AI (Java itself is not repeatable
//! with mobs); instead hostile mobs that engage the bot arrive as a Poisson process fitted to Java traces
//! (`sim-rs/tools/mobex.py` extracts, `mobfit.py` fits `sim-rs/data/mobs.tsv`), hit it at fitted rates with fitted raw
//! damages that go through `Player::hurt` (the kit's armour and protection, invulnerability, sleeping interrupted,
//! death), and leave. Off unless `MCSIM_MOBS=1`; with it off nothing here runs and no random is drawn.
//!
//! What it conditions on (all known exactly in the sim), every 5 ticks as SurvivalRun samples mobs:
//! - `dark`: Level.isDarkOutside (clock + weather);
//! - `loc`: the bot in the hut's box / outdoors open to the sky (no block above the head) / outdoors under a block;
//! - the biome (zombies are husks in deserts, skeletons strays in snowy biomes, as vanilla's spawn replacements);
//! - phantoms: vanilla PhantomSpawner on the bot's time since rest (sleeping / death reset it), sky darken >= 5,
//!   the bot open to the sky at or above sea level.
//!
//! Per present mob: hits at a constant rate (x `hit.hutmult` while the bot is in the hut; phantoms only reach a bot
//! open to the sky), leaves at a constant rate, burning / sun-shy types leave at sunrise, a creeper explodes on its
//! hit (leaves), a witch hit is followed by poison (magic, 1 per 25 ticks, never below 1 health). A death of the bot
//! closes the open engagements (`bot_died`); mobs still present engage the revived bot again (as in the Java traces,
//! where the same skeletons kill the bot again by the hut).
//!
//! Not modelled: mob movement / pathing / line of sight, knockback, the bot fighting back, creeper explosions
//! breaking blocks, zombies breaking the hut door, fire from burning zombies, status effects other than poison
//! (hunger from husks, slowness from strays), mobs blocking the bot's way, mob drops, endermen picking up blocks.
use crate::player::Player;
use crate::rules::survival as sv;
use crate::world::World;
use std::collections::BTreeMap;

/// The model's random: splitmix64 (seeded from MCB_SEED, the world seed and MCSIM_MOBS_SEED).
pub struct Rng(u64);
impl Rng {
    pub fn new(seed: u64) -> Rng { Rng(seed ^ 0x9e37_79b9_7f4a_7c15) }
    pub fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }
    /// uniform in [0, 1)
    pub fn f(&mut self) -> f64 { (self.next_u64() >> 11) as f64 * (1.0 / (1u64 << 53) as f64) }
    pub fn below(&mut self, n: u32) -> u32 { (self.f() * n as f64) as u32 }
    /// exponential with the given rate (per tick)
    pub fn exp(&mut self, rate: f64) -> f64 { if rate <= 0.0 { f64::INFINITY } else { -(1.0 - self.f()).ln() / rate } }
    pub fn chance(&mut self, rate: f64, dt: f64) -> bool { rate > 0.0 && self.f() < 1.0 - (-rate * dt).exp() }
}

#[derive(Clone, Default)]
pub struct TypeParams {
    pub name: String,
    /// engaging arrivals per tick at loc = sky, by dark (0 day, 1 dark)
    pub rate: [f64; 2],
    /// mobs that come within 16 blocks and never engage, per tick, by dark (mobs_seen only)
    pub seen: [f64; 2],
    pub loss: f64,
    pub hit: f64,
    pub eps: f64,
    pub burn: bool,
    pub dtype: String,
    /// raw (pre-armour, hard) damage per hit: (value, weight)
    pub raw: Vec<(f32, u32)>,
    /// the Java mobs of this type as (hit rate, leaving rate) pairs: a new mob is one of them, drawn uniformly
    /// (leaving rate 0: it was still there at sunrise / the night skip, so it stays till the next one)
    pub arch: Vec<(f64, f64)>,
}

pub struct Params {
    pub types: Vec<TypeParams>,
    /// loc multipliers of the arrival rates: hut, sky, roof
    pub loc: [f64; 3],
    pub hut_hit: f64,
    pub witch_poison: f64,
    /// passive / other types for mobs_seen: (name, rate by dark)
    pub seen_other: Vec<(String, [f64; 2])>,
    pub phantoms: bool,
}

impl Params {
    pub fn load() -> Params {
        let path = std::env::var("MCSIM_MOBS_PARAMS").unwrap_or_else(|_| format!("{}/mobs.tsv", crate::paths::data()));
        let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("MCSIM_MOBS: {path}: {e}"));
        Params::parse(&text)
    }
    pub fn parse(text: &str) -> Params {
        let mut kv: BTreeMap<String, String> = BTreeMap::new();
        for l in text.lines() {
            if l.starts_with('#') { continue; }
            if let Some((k, v)) = l.split_once('\t') { kv.insert(k.trim().to_string(), v.trim().to_string()); }
        }
        let num = |k: &str, d: f64| -> f64 { kv.get(k).and_then(|v| v.parse().ok()).unwrap_or(d) };
        let mut names: Vec<String> = Vec::new();
        for k in kv.keys() { if let Some(r) = k.strip_prefix("loss.") { names.push(r.to_string()); } }
        let mut types = Vec::new();
        for n in &names {
            let raw: Vec<(f32, u32)> = kv.get(&format!("raw.{n}")).map(|v| v.split(',').filter_map(|e| { let (a, b) = e.split_once(':').unwrap_or((e, "1")); Some((a.parse().ok()?, b.parse().ok()?)) }).collect()).unwrap_or_default();
            types.push(TypeParams {
                name: n.clone(),
                rate: [num(&format!("rate.{n}.0"), 0.0), num(&format!("rate.{n}.1"), 0.0)],
                seen: [num(&format!("seen.{n}.0"), 0.0), num(&format!("seen.{n}.1"), 0.0)],
                loss: num(&format!("loss.{n}"), 1.0 / 600.0),
                hit: num(&format!("hit.{n}"), 1.0 / 150.0),
                eps: num(&format!("eps.{n}"), 0.0),
                burn: num(&format!("burn.{n}"), 0.0) != 0.0,
                dtype: kv.get(&format!("dtype.{n}")).cloned().unwrap_or_else(|| "mob_attack".into()),
                raw: if raw.is_empty() { vec![(3.0, 1)] } else { raw },
                arch: kv.get(&format!("arch.{n}")).map(|v| v.split(',').filter_map(|e| { let (a, b) = e.split_once(':')?; Some((a.parse().ok()?, b.parse().ok()?)) }).collect()).unwrap_or_default(),
            });
        }
        let mut seen_other = Vec::new();
        for k in kv.keys() {
            if let Some(r) = k.strip_prefix("seen.") {
                if let Some(n) = r.strip_suffix(".0") { if !names.iter().any(|x| x == n) { seen_other.push((n.to_string(), [num(&format!("seen.{n}.0"), 0.0), num(&format!("seen.{n}.1"), 0.0)])); } }
            }
        }
        Params { types, loc: [num("loc.hut", 1.0), num("loc.sky", 1.0), num("loc.roof", 1.0)], hut_hit: num("hit.hutmult", 0.1), witch_poison: num("witch.poison", 3.0), seen_other, phantoms: num("phantom.vanilla", 1.0) != 0.0 }
    }
    fn idx(&self, n: &str) -> Option<usize> { self.types.iter().position(|t| t.name == n) }
}

/// The damage type of a mob's hit as the run's columns name it (`arrow:skeleton`): one leaked Dmg per name.
fn dmg_of(dtype: &str, mob: &str) -> &'static sv::Dmg {
    use std::sync::{Mutex, OnceLock};
    static M: OnceLock<Mutex<BTreeMap<String, &'static sv::Dmg>>> = OnceLock::new();
    let key = if mob.is_empty() { dtype.to_string() } else { format!("{dtype}:{mob}") };
    let mut m = M.get_or_init(|| Mutex::new(BTreeMap::new())).lock().unwrap();
    if let Some(d) = m.get(&key) { return d; }
    // vanilla damage types: magic / indirect_magic bypass armour (not enchantments); exhaustion 0.1 for the others
    let bypass = dtype == "magic" || dtype == "indirect_magic";
    let name: &'static str = Box::leak(key.clone().into_boxed_str());
    let d: &'static sv::Dmg = Box::leak(Box::new(sv::Dmg { name, exhaustion: if bypass { 0.0 } else { 0.1 }, bypasses_armor: bypass, is_fall: false, bypasses_effects: false, is_fire: false }));
    m.insert(key, d);
    d
}

struct Mob {
    ty: usize,
    /// the type as the columns name it (husk / stray by biome)
    name: String,
    next_hit: f64,
    hit: f64,
    loss: f64,
    burn: bool,
    ep_open: bool,
    ep_hurt: bool,
}

pub struct Mobs {
    p: Params,
    rng: Rng,
    mobs: Vec<Mob>,
    t: i64,
    hut: (i32, i32, i32, i32, i32, i32),
    desert: bool,
    snowy: bool,
    last_dark: bool,
    was_dead: bool,
    since_rest: i64,
    phantom_next: i64,
    /// pending poison ticks
    poison: Vec<i64>,
    pub seen: BTreeMap<String, i64>,
    pub engage: BTreeMap<String, i64>,
    /// (MCSIM_MOBLOG) one line per event on stderr
    log: bool,
    /// alive ticks per (dark, loc) as sampled every 5 ticks (MCSIM_MOBSTAT=1 prints them at the end of a run)
    pub cells: [[i64; 3]; 2],
}

/// MCSIM_MOBS=1 turns the model on
pub fn enabled() -> bool { std::env::var("MCSIM_MOBS").map(|v| v.trim() == "1").unwrap_or(false) }

impl Mobs {
    /// `hut`: the hut's box (min x, y, z, max x, y, z); `biome`: the site's biome as the Java row names it.
    pub fn new(seed: i64, wseed: i64, hut: (i32, i32, i32, i32, i32, i32), biome: &str) -> Mobs {
        let salt: i64 = std::env::var("MCSIM_MOBS_SEED").ok().and_then(|v| v.trim().parse().ok()).unwrap_or(0);
        let b = biome.trim_start_matches("minecraft:");
        let desert = b == "desert";
        let snowy = matches!(b, "snowy_plains" | "ice_spikes" | "frozen_river" | "frozen_ocean" | "deep_frozen_ocean" | "snowy_slopes" | "frozen_peaks" | "jagged_peaks" | "grove" | "snowy_taiga");
        let mut rng = Rng::new((seed as u64).wrapping_mul(0x1000_0000_01b3) ^ (wseed as u64).rotate_left(17) ^ (salt as u64).wrapping_mul(0x9e37_79b9));
        let phantom_next = 0;
        let _ = rng.next_u64();
        Mobs { p: Params::load(), rng, mobs: Vec::new(), t: 0, hut, desert, snowy, last_dark: false, was_dead: false, since_rest: 0, phantom_next, poison: Vec::new(),
            seen: BTreeMap::new(), engage: BTreeMap::new(), log: std::env::var_os("MCSIM_MOBLOG").is_some(), cells: [[0; 3]; 2] }
    }

    fn close(&mut self, i: usize, out: &str) {
        let m = &mut self.mobs[i];
        if !m.ep_open { return; }
        m.ep_open = false;
        let res = if out.is_empty() { if m.ep_hurt { "bot_hurt" } else { "left" } } else { out };
        *self.engage.entry(format!("{}:{}", m.name, res)).or_insert(0) += 1;
        m.ep_hurt = false;
    }

    fn open(&mut self, i: usize) { let m = &mut self.mobs[i]; if !m.ep_open { m.ep_open = true; m.ep_hurt = false; } }

    /// where the bot is: 0 hut, 1 open to the sky, 2 under a block
    fn loc(&self, w: &World, pl: &Player) -> usize {
        let (x, y, z) = (pl.pos[0].floor() as i32, pl.pos[1].floor() as i32, pl.pos[2].floor() as i32);
        let h = self.hut;
        if x >= h.0 && x <= h.3 && y >= h.1 && y <= h.4 && z >= h.2 && z <= h.5 { return 0; }
        if open_sky(w, x, y, z) { 1 } else { 2 }
    }

    /// One server tick (after the player's): arrivals and leaving every 5 ticks, hits when due.
    pub fn tick(&mut self, w: &mut World, pl: &mut Player) {
        self.t += 1;
        let t = self.t;
        let dead = pl.died || pl.health <= 0.0;
        // time since rest (ServerPlayer: +1 a tick awake and alive; reset by sleeping and by death)
        if pl.sleeping || dead { self.since_rest = 0; } else { self.since_rest += 1; }
        if dead && !self.was_dead {
            for i in 0..self.mobs.len() { self.close(i, "bot_died"); }
            self.poison.clear();
        }
        if !dead && self.was_dead { for i in 0..self.mobs.len() { self.open(i); } }
        self.was_dead = dead;
        let dark = w.is_dark_outside();
        if self.last_dark && !dark {
            // sunrise: the burning / sun-shy ones go
            let mut i = 0;
            while i < self.mobs.len() {
                if self.mobs[i].burn { self.close(i, "mob_died"); if self.log { eprintln!("MOB {t} sunrise {} gone", self.mobs[i].name); } self.mobs.swap_remove(i); } else { i += 1; }
            }
        }
        self.last_dark = dark;
        if t % 5 == 0 {
            let loc = self.loc(w, pl);
            if !dead {
                let d = dark as usize;
                self.cells[d][loc] += 5;
                for ty in 0..self.p.types.len() {
                    let (rate, sr) = (self.p.types[ty].rate[d] * self.p.loc[loc], self.p.types[ty].seen[d]);
                    if self.rng.chance(rate, 5.0) { self.spawn(ty, t); }
                    if self.rng.chance(sr, 5.0) { let n = self.rename(&self.p.types[ty].name.clone()); *self.seen.entry(n).or_insert(0) += 1; }
                }
                for k in 0..self.p.seen_other.len() {
                    let (n, r) = (self.p.seen_other[k].0.clone(), self.p.seen_other[k].1[d]);
                    if self.rng.chance(r, 5.0) { *self.seen.entry(n).or_insert(0) += 1; }
                }
            }
            // leaving, and engagements broken off and taken up again (Java's episodes)
            let mut i = 0;
            while i < self.mobs.len() {
                let (loss, eps) = (self.mobs[i].loss, self.p.types[self.mobs[i].ty].eps);
                if self.rng.chance(loss, 5.0) { self.close(i, ""); if self.log { eprintln!("MOB {t} {} left", self.mobs[i].name); } self.mobs.swap_remove(i); continue; }
                if !dead && self.rng.chance(eps, 5.0) { self.close(i, ""); self.open(i); }
                i += 1;
            }
            w.monsters_near_bed = !self.mobs.is_empty();
            // phantoms (PhantomSpawner: every 60-119 s; sky darken >= 5; the player at or above sea level, open to the sky)
            if self.p.phantoms {
                self.phantom_next -= 5;
                if self.phantom_next <= 0 {
                    self.phantom_next += (60 + self.rng.below(60) as i64) * 20;
                    let y = pl.pos[1].floor() as i32;
                    // (DifficultyInstance.isHarderThan(random * 3): hard's local difficulty is 2.25..6.75; taken as passing 4 in 5)
                    if w.sky_darken >= 5 && !dead && y >= 63 && loc == 1 && self.rng.f() < 0.8 && (self.rng.f() * self.since_rest.max(1) as f64) >= 72000.0 {
                        if let Some(ty) = self.p.idx("phantom") {
                            let n = 1 + self.rng.below(4);
                            for _ in 0..n { self.spawn(ty, t); }
                        }
                    }
                }
            }
        }
        // hits
        if !dead {
            let loc = if self.mobs.is_empty() && self.poison.is_empty() { 1 } else { self.loc(w, pl) };
            let mut i = 0;
            while i < self.mobs.len() {
                if (self.mobs[i].next_hit as i64) > t { i += 1; continue; }
                let ty = self.mobs[i].ty;
                let hit_rate = self.mobs[i].hit;
                let is_phantom = self.p.types[ty].name == "phantom";
                let mult = if is_phantom { if loc == 1 { 1.0 } else { 0.0 } } else if loc == 0 { self.p.hut_hit } else { 1.0 };
                // the next one at least 10 ticks on (LivingEntity's invulnerability halves anything closer anyway)
                self.mobs[i].next_hit = t as f64 + 10.0f64.max(self.rng.exp(hit_rate));
                if !self.mobs[i].ep_open || self.rng.f() >= mult { i += 1; continue; }
                let raw = pick(&mut self.rng, &self.p.types[ty].raw);
                let dmg = dmg_of(&self.p.types[ty].dtype, &self.mobs[i].name);
                let hurt = pl.hurt(w, raw, *dmg);
                if self.log { eprintln!("MOB {t} hit {} raw {raw} -> health {} ({})", self.mobs[i].name, pl.health, hurt); }
                if hurt { self.mobs[i].ep_hurt = true; }
                if self.p.types[ty].name == "witch" && hurt {
                    let k = self.p.witch_poison.floor() as i64 + (self.rng.f() < self.p.witch_poison.fract()) as i64;
                    for j in 1..=k { self.poison.push(t + 25 * j); }
                }
                if pl.health <= 0.0 { break; }
                if self.p.types[ty].name == "creeper" { self.close(i, "mob_died"); self.mobs.swap_remove(i); continue; }
                i += 1;
            }
            if !self.poison.is_empty() && pl.health > 0.0 {
                let due: Vec<i64> = self.poison.iter().copied().filter(|&k| k <= t).collect();
                self.poison.retain(|&k| k > t);
                for _ in due { if pl.health > 1.0 { pl.hurt(w, 1.0, *dmg_of("magic", "")); } }
            }
        }
    }

    fn rename(&mut self, n: &str) -> String {
        // vanilla's spawn replacements: husks in deserts, strays in the snowy biomes (4 in 5)
        if n == "zombie" && self.desert && self.rng.f() < 0.8 { return "husk".into(); }
        if n == "skeleton" && self.snowy && self.rng.f() < 0.8 { return "stray".into(); }
        n.to_string()
    }

    fn spawn(&mut self, ty: usize, t: i64) {
        let base = self.p.types[ty].name.clone();
        let name = self.rename(&base);
        // a husk does not burn
        let burn = self.p.types[ty].burn && name != "husk";
        let (hit, loss) = { let tp = &self.p.types[ty]; if tp.arch.is_empty() { (tp.hit, tp.loss) } else { tp.arch[self.rng.below(tp.arch.len() as u32) as usize] } };
        // (a leaving rate 0 means "till sunrise": for a type that does not burn, e.g. a husk, the type's mean rate)
        let loss = if loss <= 0.0 && !burn { self.p.types[ty].loss } else { loss };
        let first = t as f64 + self.rng.exp(hit);
        if self.log { eprintln!("MOB {t} {name} engages (hit rate {hit:.4}, leaving {loss:.5})"); }
        *self.seen.entry(name.clone()).or_insert(0) += 1;
        self.mobs.push(Mob { ty, name, next_hit: first, hit, loss, burn, ep_open: true, ep_hurt: false });
    }

    /// the engagements still open at the end are closed as Java's run end leaves them (not counted)
    pub fn columns(&self) -> (String, String) {
        let j = |m: &BTreeMap<String, i64>| m.iter().map(|(k, v)| format!("{k}={v}")).collect::<Vec<_>>().join(",");
        (j(&self.seen), j(&self.engage))
    }
}

fn pick(rng: &mut Rng, raw: &[(f32, u32)]) -> f32 {
    let tot: u32 = raw.iter().map(|e| e.1).sum();
    let mut k = rng.below(tot.max(1));
    for &(v, c) in raw { if k < c { return v; } k -= c; }
    raw.last().map(|e| e.0).unwrap_or(3.0)
}

/// Level.canSeeSky-ish: nothing but air above the head (block y + 2) up to the world's top
pub fn open_sky(w: &World, x: i32, y: i32, z: i32) -> bool {
    let tb = crate::tables::t();
    let top = w.y0 + w.ny;
    let mut yy = y + 2;
    while yy < top {
        let s = w.get(crate::geom::p(x, yy, z));
        if s != 0 && !tb.air[s as usize] { return false; }
        yy += 1;
    }
    true
}
