//! (survival env, the bot half) SurvivalRun.run from `client = env.join(...)` on (MCB Builder branch `survival`,
//! 7255be7: adapter/headless/src/mcb/headless/SurvivalRun.java): the kit, the seeding, the Grid from y0 read from the
//! world, the survey of the registered containers, builder segments with Rules.client(56) (ClientPlanner), the
//! survival care (`care`), the box cleared first (`clearable`, with MCB_FLOODGUARD), deaths (revive, pick-up,
//! reset from snap0), the judge, every survival column. The site itself (terrain, floor, hut, containers, snap0) is
//! the world half's `SurvSite::load`.
//!
//! Not modelled (said again in the columns where it shows): mobs (stage A runs Java with MCB_SURV_NOMOBS: mobs_seen,
//! engagements empty), absorption (0), status effects, the respawn screen, the wall-clock limit, the trace
//! (MCB_REPLAY). Java's `env.tickServer()` (a server tick without the client's) is a whole simulated tick here.
use crate::bot::rules::Rules;
use crate::bot::state::{pos_pack, ClientSite, Stock};
use crate::bot::Bot;
use crate::build::{Judged, Outcome, Target};
use crate::geom::p;
use crate::bot::grid::Outside;
use crate::sim::Sim;
use crate::survival::{SurvCols, SurvSite};
use crate::tables::*;
use crate::world::Stack;
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;

/// ClientRun.maxFall16: the client mod's default (Config.maxFall16)
pub const MAX_FALL16: i32 = 56;

fn env_int(k: &str, d: i64) -> i64 { std::env::var(k).ok().filter(|v| !v.trim().is_empty()).map(|v| v.trim().parse().expect(k)).unwrap_or(d) }

/// SurvivalRun.Stats: per-run statistics, updated every client tick.
pub struct Stats {
    pub ticks: i64, pub night_ticks: i64, pub water_ticks: i64, pub under_ticks: i64, pub min_air: i64, pub rain_ticks: i64,
    pub swim: f64, pub damage: f64, pub min_hp: f64,
    pub dmg_by: BTreeMap<String, f64>,
    pub food_eaten: i64, pub deaths: i64, pub resets: i64, pub items_lost: i64, pub recovered: i64,
    pub causes: Vec<String>,
    pub tool_breaks: i64,
    pub meals: i64, pub sleeps: i64, pub bed_ticks: i64, pub tool_swaps: i64,
    pub last_tools: i32,
    pub last_hp: f32, pub last_abs: f32, pub last_food: i32,
    pub lx: f64, pub lz: f64,
    pub last_dmg: String,
    /// (the per-tick hook's `lastCarried`) what the bot had at its last tick alive
    pub last_carried: Vec<(u16, i32)>,
    // ---- round 2 (surv2): hut nights, torches, flight; the recovery metrics (every arm)
    pub hut_nights: i64, pub torches: i64, pub flees: i64, pub flee_ticks: i64,
    pub rec_full: i64, pub rec_part: i64, pub rec_none: i64, pub lost_kit: i64, pub lost_mat: i64, pub lost_temp: i64, pub kit_replaced: i64, pub rec_deaths: i64,
    pub rec_ticks: i64, pub rec_wait: i64,
    /// food items eaten during the current recovery (MCB_RECOVER: not a loss)
    pub rec_eaten: i64,
    pub drops: DropTracker,
    /// (diagnostic MCSIM_SURVSTAT=1) the round-2 bot counters summed over the segments
    pub diag: BTreeMap<&'static str, i64>,
}
impl Default for Stats {
    fn default() -> Self {
        Stats { ticks: 0, night_ticks: 0, water_ticks: 0, under_ticks: 0, min_air: 300, rain_ticks: 0, swim: 0.0, damage: 0.0, min_hp: 20.0, dmg_by: BTreeMap::new(),
            food_eaten: 0, deaths: 0, resets: 0, items_lost: 0, recovered: 0, causes: Vec::new(), tool_breaks: 0, meals: 0, sleeps: 0, bed_ticks: 0, tool_swaps: 0,
            last_tools: -1, last_hp: -1.0, last_abs: 0.0, last_food: -1, lx: f64::NAN, lz: 0.0, last_dmg: String::new(), last_carried: Vec::new(),
            hut_nights: 0, torches: 0, flees: 0, flee_ticks: 0, rec_full: 0, rec_part: 0, rec_none: 0, lost_kit: 0, lost_mat: 0, lost_temp: 0, kit_replaced: 0, rec_deaths: 0, rec_ticks: 0, rec_wait: 0, rec_eaten: 0, drops: DropTracker::default(), diag: BTreeMap::new() }
    }
}

/// SurvivalRun.KIT_TOOLS
fn kit_tools() -> [u16; 6] {
    let it = |n: &str| *t().item_by_name.get(n).unwrap_or_else(|| panic!("no item {n}"));
    [it("netherite_pickaxe"), it("netherite_axe"), it("netherite_shovel"), it("netherite_hoe"), it("shears"), it("netherite_sword")]
}

/// ClientRun.carried: item -> count over the 36 slots, in slot order (a LinkedHashMap)
pub fn carried(sim: &Sim) -> Vec<(u16, i32)> {
    let mut m: Vec<(u16, i32)> = Vec::new();
    for i in 0..36 { let s = sim.pl.inv[i]; if s.count == 0 { continue; } merge(&mut m, s.item, s.count as i32); }
    m
}
fn merge(m: &mut Vec<(u16, i32)>, it: u16, n: i32) { if let Some(e) = m.iter_mut().find(|e| e.0 == it) { e.1 += n; } else { m.push((it, n)); } }

/// SurvivalRun.carriedAll: the 36 slots, the armour (head, chest, legs, feet), the off hand.
pub fn carried_all(sim: &Sim) -> Vec<(u16, i32)> {
    let mut m = carried(sim);
    for s in sim.pl.armor.iter().chain(std::iter::once(&sim.pl.offhand)) { if s.count > 0 { merge(&mut m, s.item, s.count as i32); } }
    m
}

/// SurvivalRun.tickStats (mobs: none in stage A)
pub fn tick_stats(sim: &Sim, st: &mut Stats) {
    let p = &sim.pl;
    let (hp, ab) = (p.health, 0.0f32);   // (absorption: not modelled, always 0)
    if st.last_hp >= 0.0 && hp + ab < st.last_hp + st.last_abs - 1e-4f32 {
        let src = if p.last_damage.is_empty() { "?".to_string() } else { p.last_damage.to_string() };
        let d = (st.last_hp + st.last_abs - hp - ab) as f64;
        st.damage += d;
        *st.dmg_by.entry(src.clone()).or_insert(0.0) += d;
        st.last_dmg = src;
    }
    st.last_hp = hp; st.last_abs = ab;
    if (hp as f64) < st.min_hp { st.min_hp = hp as f64; }
    let food = p.food_level;
    let dead = hp <= 0.0;
    if st.last_food >= 0 && food > st.last_food && !dead { st.food_eaten += 1; }
    st.last_food = food;
    {
        // (the kit is unbreakable unless MCB_SURV_BREAKABLE, which the simulator does not model: no tool breaks)
        let kt = kit_tools();
        let tc = (0..36).filter(|&i| p.inv[i].count > 0 && kt.contains(&p.inv[i].item)).count() as i32;
        if st.last_tools >= 0 && tc < st.last_tools && !dead && !sim.container_open() { st.tool_breaks += (st.last_tools - tc) as i64; }
        st.last_tools = if dead { -1 } else { tc };
    }
    if sim.w.is_dark_outside() { st.night_ticks += 1; }
    if sim.w.is_raining() { st.rain_ticks += 1; }
    if p.in_fluid(&sim.w, false) {
        st.water_ticks += 1;
        if !st.lx.is_nan() { st.swim += (p.pos[0] - st.lx).hypot(p.pos[2] - st.lz); }
    }
    // (Entity.isUnderWater: the eyes in water as of the tick before, and in water)
    if p.is_under_water() { st.under_ticks += 1; }
    st.min_air = st.min_air.min(p.air as i64);
    st.lx = p.pos[0]; st.lz = p.pos[2];
}

/// Java String.format("%.1f", x): the shortest decimal form of the double, rounded half up at the first decimal.
pub fn fmt1(x: f64) -> String {
    let neg = x < 0.0;
    let s = format!("{}", x.abs());
    let (int, frac) = s.split_once('.').unwrap_or((&s, ""));
    let mut digits: Vec<u8> = frac.bytes().collect();
    digits.resize(digits.len().max(2), b'0');
    let mut n: u64 = int.parse::<u64>().unwrap_or(0) * 10 + (digits[0] - b'0') as u64;
    if digits[1] >= b'5' { n += 1; }
    format!("{}{}.{}", if neg && n > 0 { "-" } else { "" }, n / 10, n % 10)
}

/// Site(target, ox, oy, oz, have) for registered containers: the loose block is the candidate the target does not use
/// that the owner has most of (the first such if none); looseStates = it, then every other unused candidate.
fn client_loose(target: &Target, have: &[(u16, i32)]) -> (u16, u16, Vec<u16>) {
    const LOOSE: [&str; 8] = ["moss_block", "pale_moss_block", "dried_kelp_block", "hay_block", "dirt", "coarse_dirt", "netherrack", "cobblestone"];
    let tb = t();
    let mut used = vec![false; tb.blocks.len()];
    for &c in &target.ids { used[tb.block[c as usize] as usize] = true; }
    let (mut chosen, mut best): (Option<u16>, i32) = (None, -1);
    for b in LOOSE {
        let def = tb.default_of(b);
        if used[tb.block[def as usize] as usize] { continue; }
        let n = have.iter().find(|e| e.0 == tb.item[def as usize]).map(|e| e.1).unwrap_or(0);
        if chosen.is_none() || n > best { chosen = Some(def); best = n; }
    }
    let state = chosen.unwrap_or_else(|| tb.default_of("moss_block"));
    let mut alt = vec![state];
    for b in LOOSE { let def = tb.default_of(b); if !used[tb.block[def as usize] as usize] && def != state { alt.push(def); } }
    (state, tb.item[state as usize], alt)
}

/// SurvivalRun.readGrid: every cell of the grid from the world (unloaded columns read as stone: all are loaded here).
pub fn read_grid(sim: &Sim, g: &mut crate::bot::grid::Grid) {
    let tb = t();
    for y in g.y0..g.y0 + g.ny { for z in g.z0..g.z0 + g.nz { for x in g.x0..g.x0 + g.nx {
        let id = sim.w.get(p(x, y, z));
        let i = g.idx(x, y, z);
        g.put(i, if tb.air[id as usize] { 0 } else { id });
    } } }
}

/// SurvivalRun.clearable (ClientRun's clearBox rule): a block in the box the bot may break to clear it.
pub fn clearable(b: &Bot, container_blocks: &[i64], i: usize) -> bool {
    let tb = t();
    let g = &b.g;
    let w = g.cur[i] as usize;
    let h = tb.destroy_time[w];
    let mut bt: i32 = if h < 0.0 { -1 } else { (h * (if tb.requires_tool[w] { 100.0f32 } else { 30.0f32 }) * 1.05f32).ceil() as i32 + 1 };
    // (MCB_TOOLS) with the kit's efficiency V netherite tool (speed 35) where one fits
    if h >= 0.0 && crate::sw::sw().tools && crate::bot::surv::tool(w as u16) > 0 { bt = (h * 30.0f32 / 35.0f32 * 1.05f32).ceil() as i32 + 1; }
    if !(0..=200).contains(&bt) { return false; }
    let (x, y, z) = (g.x_of(i), g.y_of(i), g.z_of(i));
    if !g.in_box(x, y, z) { return false; }
    if kind_of(w as u16) == crate::kinds::Kind::LiquidBlock { return false; }
    // (MCB_FLOODGUARD) a cell the target leaves empty, with water beside or above it, is not opened
    if crate::sw::sw().flood_guard && g.tgt[i] == 0 {
        use crate::bot::surv::water;
        if water(g.get(x + 1, y, z)) || water(g.get(x - 1, y, z)) || water(g.get(x, y, z + 1)) || water(g.get(x, y, z - 1)) || water(g.get(x, y + 1, z)) { return false; }
    }
    !container_blocks.contains(&pos_pack(x, y, z))
}

/// What the run's row takes from the last segment's builder (Java reads `b` after the loop).
#[derive(Default)]
struct SegOut { scaffold_placed: i64, scaffold_left: i64, skip_reasons: String, metrics: String, removed: i64, loose_out: i64, peak: i64 }
fn seg_out(b: &Bot) -> SegOut {
    SegOut { scaffold_placed: b.scaffold_placed, scaffold_left: b.scaffold_left() as i64, skip_reasons: format!("{{{}}}", b.skip_reasons.iter().map(|(k, v)| format!("{k}={v}")).collect::<Vec<_>>().join(", ")),
        metrics: b.metrics(), removed: b.mi.scaffold_removed, loose_out: b.mi.loose_out, peak: b.mi.scaffold_peak }
}

/// The run's shared pieces, handed from one builder (segment) to the next: Java keeps one client, grid and oracle.
struct Parts { sim: Sim, grid: crate::bot::grid::Grid, oracle: crate::oracle::Oracle }

/// The survival behaviours' knowledge (SurvivalRun.care): foods, kit tools (pickaxe, axe, shovel, hoe, shears), the bed.
fn care(b: &mut Bot, site: &SurvSite) {
    let it = |n: &str| *t().item_by_name.get(n).unwrap();
    b.cl.foods.push(it("golden_carrot")); b.cl.foods.push(it("cooked_beef"));
    b.cl.tools = Some(vec![it("netherite_pickaxe"), it("netherite_axe"), it("netherite_shovel"), it("netherite_hoe"), it("shears")]);
    let h = &site.hut;
    b.cl.bed = Some([h.bed_foot.0, h.bed_foot.1, h.bed_foot.2, h.stand_x, h.floor_y, h.stand_z]);
    // (surv2) the torch item (MCB_SURV_TORCHES); bed[6..12]: the cell just inside the hut's door, the cell behind it
    if crate::sw::sw().stage >= 7 {
        b.cl.torch_item = if crate::survival::torch_kit() > 0 { Some(it("torch")) } else { None };
        b.cl.hut = Some([h.wx(2, 0), h.floor_y, h.wz(2, 0), h.wx(2, 1), h.floor_y, h.wz(2, 1)]);
    }
}

/// ClientPlanner.builder(client, grid, site, oracle, maxFall16) with the survival runner's settings (keep, ticks).
fn builder(parts: Parts, target: &Target, stock: Vec<Stock>, container_blocks: &[i64], have: &[(u16, i32)], keep: &[u16], ticks: i64, max_ticks: i64) -> Bot {
    let Parts { sim, mut grid, oracle } = parts;
    grid.forget_bot();
    let (state, item, loose) = client_loose(target, have);
    let mut b = Bot::with_rules(sim, grid, stock, item, state, oracle, Rules::client(MAX_FALL16), Some(ClientSite { container_blocks: container_blocks.to_vec(), loose_states: loose }));
    if let Some(o) = b.g.outside.as_mut() { o.repoint(&b.c.w); }
    for &k in keep { b.cl.keep.insert(k); }
    b.ticks = ticks;
    b.max_ticks = max_ticks;
    b
}
fn unmake(b: Bot) -> Parts { let Bot { c, g, oracle, .. } = b; Parts { sim: c, grid: g, oracle } }

/// Runs `f` on the bot; an OutOfTime (death, tick limit) or another panic ends it as a Java RuntimeException would.
/// Returns the panic's message for a crash, "" for an OutOfTime, None when `f` returned.
fn guarded(b: &mut Bot, f: impl FnOnce(&mut Bot)) -> Option<String> {
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| f(b))) {
        Ok(()) => None,
        Err(e) if e.downcast_ref::<crate::sim::StackOverflow>().is_some() => std::panic::resume_unwind(e),
        Err(e) => Some(if e.downcast_ref::<crate::bot::OutOfTime>().is_some() { String::new() } else if let Some(s) = e.downcast_ref::<String>() { s.clone() } else if let Some(s) = e.downcast_ref::<&str>() { s.to_string() } else { "?".into() }),
    }
}

/// SurvivalRun.survey: the registered containers read by walking to each (a reader builder), then the site for the build.
fn survey(parts: Parts, target: &Target, site: &SurvSite, container_blocks: &[i64], keep: &[u16], ticks: i64, hook: &Rc<RefCell<Stats>>) -> (Parts, Vec<Stock>, Vec<(u16, i32)>, i64) {
    let have0 = carried(&parts.sim);
    let mut stock0 = Vec::new();
    for c in &site.containers {
        let mut s = Stock::depot(0, 0, c.pos.0, c.pos.1, c.pos.2, 0);
        s.ax = c.ax; s.ay = c.ay; s.az = c.az; s.px = c.px; s.py = c.py; s.pz = c.pz;
        stock0.push(s);
    }
    let mut reader = builder(parts, target, stock0, container_blocks, &have0, keep, ticks, i64::MAX);
    install_hook(&mut reader, hook);
    let _ = guarded(&mut reader, |b| b.survey());
    let t = reader.ticks;
    let stock = std::mem::take(&mut reader.stock);
    let mut have = carried(&reader.c);
    for s in &stock { if s.count > 0 { merge(&mut have, s.item, s.count); } }
    reader.cl.after_tick = None;
    (unmake(reader), stock, have, t)
}

fn install_hook(b: &mut Bot, hook: &Rc<RefCell<Stats>>) {
    let h = hook.clone();
    let r2 = crate::sw::sw().stage >= 7;
    b.cl.after_tick = Some(Box::new(move |sim: &Sim| { let mut st = h.borrow_mut(); st.ticks += 1; tick_stats(sim, &mut st); if !(sim.pl.health <= 0.0) { st.last_carried = carried_all(sim); } if r2 { st.drops.update(sim); } }));
}

/// A client tick of the runner's own (Java `client.tick()`, with its afterTick hook).
fn runner_tick(sim: &mut Sim, hook: &Rc<RefCell<Stats>>) {
    sim.tick();
    let mut st = hook.borrow_mut();
    st.ticks += 1;
    tick_stats(sim, &mut st);
    if sim.pl.health > 0.0 { st.last_carried = carried_all(sim); }
    if crate::sw::sw().stage >= 7 { st.drops.update(sim); }
}

/// SurvivalRun.revive: alive again at the hut (the same player entity; the respawn screen skipped), then 20 client ticks.
fn revive(sim: &mut Sim, site: &SurvSite, hook: &Rc<RefCell<Stats>>) {
    let pl = &mut sim.pl;
    pl.died = false; pl.removed = false; pl.death_time = 0;
    pl.health = 20.0;
    pl.food_level = 20;
    pl.saturation = 5.0;
    pl.air = 300;
    pl.fire_ticks = 0;
    pl.fall_distance = 0.0;
    pl.vel = [0.0; 3];
    pl.teleport(site.hut.stand_x as f64 + 0.5, site.hut.floor_y as f64, site.hut.stand_z as f64 + 0.5);
    { let mut st = hook.borrow_mut(); st.last_food = -1; st.last_hp = -1.0; }
    for _ in 0..20 { runner_tick(sim, hook); }
}

/// (bot half) SurvivalRun.run from the join on. Returns the usual outcome, the survival columns (by name, in Java's
/// order; `biome`, `site_tries` and `terrain` are the caller's: worldgen facts the snapshot does not hold) and the oracle.
pub fn run(site: SurvSite, target: &Target, tick_limit: i64, verbose: bool, oracle: crate::oracle::Oracle) -> (Outcome, SurvCols, crate::oracle::Oracle) {
    let t0 = std::time::Instant::now();
    let tb = t();
    let mut out = Outcome { target_blocks: target.blocks, dims: format!("{}x{}x{}", target.sx, target.sy, target.sz), ..Default::default() };
    let seed: i64 = env_int("MCB_SEED", 0);
    let max_deaths = env_int("MCB_SURV_MAXDEATHS", 12);
    let (ox, oy, oz) = (site.ox, site.oy, site.oz);
    let (gx0, gy0, gz0, nx, ny, nz) = (site.gx0, site.gy0, site.gz0, site.nx, site.ny, site.nz);
    let (gx1, gz1) = (gx0 + nx - 1, gz0 + nz - 1);
    let mut site = site;
    let mut w = std::mem::replace(&mut site.world, crate::world::World::new(0, 0, 0, 1, 1, 1, 0, 0));
    // env.setFallDamage(true); MCB_SURV_NOSKIP: not modelled (refused); start time and weather (world half)
    if std::env::var_os("MCB_SURV_NOSKIP").is_some() { eprintln!("MCB_SURV_NOSKIP is not modelled"); std::process::exit(2); }
    crate::survival::start_world(&mut w, site.wseed, seed);
    // client = env.join(...) at the hut's stand; the respawn point at the bed; the kit; DetRand.reset; 3 ticks
    let mut sim = Sim::new(w, site.hut.stand_x as f64 + 0.5, site.hut.floor_y as f64, site.hut.stand_z as f64 + 0.5);
    sim.env = crate::sim::EnvState::new(true);
    sim.pl.respawn = Some(p(site.hut.bed_head.0, site.hut.bed_head.1, site.hut.bed_head.2));
    crate::survival::give_kit(&mut sim.pl);
    crate::survival::detrand_reset(&mut sim, seed ^ site.wseed);
    crate::rules::redstone::reset();
    crate::rules::vibrations::reset();
    for _ in 0..3 { sim.tick(); }
    sim.changes.clear();
    // the grid: box + hut, margin 6, from y0; outside it the world; read from the world
    let grass = tb.default_of("grass_block");
    let mut grid = crate::bot::grid::Grid::with_bounds(ox, oy, oz, target.sx, target.sy, target.sz, &target.ids, gx0, gy0, gz0, nx, nz, ny, grass, false);
    grid.set_outside(Outside::of_world(&sim.w));
    read_grid(&sim, &mut grid);
    sim.changes.clear();
    let mut container_blocks: Vec<i64> = Vec::new();
    for c in &site.containers { container_blocks.push(pos_pack(c.pos.0, c.pos.1, c.pos.2)); if let Some(o) = c.other { container_blocks.push(pos_pack(o.0, o.1, o.2)); } }
    let keep: Vec<u16> = carried(&sim).iter().map(|e| e.0).collect();
    let hook = Rc::new(RefCell::new(Stats::default()));
    hook.borrow_mut().last_carried = carried(&sim);
    let mut parts = Parts { sim, grid, oracle };
    let sw = crate::sw::sw();
    let r2 = sw.stage >= 7;
    // (surv2, recovery metrics) the kinds of items: kit (armour, tools, food), temporary blocks, the rest = materials
    let mut kit_ids: Vec<u16> = keep.clone();
    for name in crate::survival::KIT_ARMOR { let a = tb.item_by_name[name]; if !kit_ids.contains(&a) { kit_ids.push(a); } }
    let temp_ids: Vec<u16> = vec![client_loose(target, &[]).1, tb.item_by_name["scaffolding"]];
    // the spare-kit chest (the hut's last chest, not registered) and its access stand
    let kit_chest = {
        let &(a, b) = site.hut.chest_pos.last().unwrap();
        let mut c = crate::survival::Container { pos: a, other: Some(b), ..Default::default() };
        crate::survival::find_access(&parts.sim.w, &mut c, gx0, gz0, gx1, gz1, site.hut.floor_y);
        c
    };
    // (surv2, MCSIM_MOBS) the doorway cells MCB_HUTNIGHT / MCB_FLEE wall: the mob model's walled in-hut hit multiplier
    if r2 && parts.sim.w.mobs.is_some() {
        let h = &site.hut;
        let cells = [p(h.wx(2, 0), h.floor_y, h.wz(2, 0)), p(h.wx(2, 0), h.floor_y + 1, h.wz(2, 0))];
        parts.sim.w.hut_wall = Some((cells, hut_mult_walled(), None));
    }
    // ---- build, segment after segment (a death ends a segment)
    let (mut placed, mut broken, mut trips) = (0i64, 0i64, 0i64);
    let status: String;
    let mut seg;
    loop {
        let ticks = hook.borrow().ticks;
        let (p2, stock, have, _) = survey(parts, target, &site, &container_blocks, &keep, ticks, &hook);
        let ticks = hook.borrow().ticks;
        let mut b = builder(p2, target, stock, &container_blocks, &have, &keep, ticks, tick_limit);
        care(&mut b, &site);
        b.verbose = verbose;
        install_hook(&mut b, &hook);
        let cb = container_blocks.clone();
        match guarded(&mut b, |b| { let cbs = cb.clone(); let _ = b.clear_box(&move |bot: &Bot, i: usize| clearable(bot, &cbs, i)); }) {
            None => b.run(),
            Some(msg) => b.status = format!("crash: {}", if msg.is_empty() { "mcb.bot.Body$OutOfTime".to_string() } else { msg }),
        }
        placed += b.placed; broken += b.broken; trips += b.trips;
        { let mut st = hook.borrow_mut(); st.meals += b.cl.meals; st.sleeps += b.cl.sleeps; st.bed_ticks += b.cl.night_ticks + b.cl.hut_ticks; st.tool_swaps += b.cl.tool_swaps;
          st.hut_nights += b.cl.hut_nights; st.torches += b.cl.torches_placed; st.flees += b.cl.flees; st.flee_ticks += b.cl.flee_ticks;
          for (k, v) in [("snow_dug", b.cl.snow_dug), ("snow_escapes", b.cl.snow_escapes), ("flood_seals", b.cl.flood_seals), ("flood_seal_fails", b.cl.flood_seal_fails), ("flood_fills", b.cl.flood_fills),
                         ("flood_fill_fails", b.cl.flood_fill_fails), ("unstrands", b.cl.unstrands), ("unstrand_fails", b.cl.unstrand_fails), ("cell_cleared", b.cl.cell_cleared)] { *st.diag.entry(k).or_insert(0) += v; } }
        let seg_status = b.status.clone();
        seg = seg_out(&b);
        b.cl.after_tick = None;
        let died = b.died;
        let mut sim_grid = unmake(b);
        if !died { status = seg_status; parts = sim_grid; break; }
        // ---- a death
        let died_at;
        let had;
        {
            let mut st = hook.borrow_mut();
            st.deaths += 1;
            let c = if st.last_dmg.is_empty() { "?".to_string() } else { st.last_dmg.clone() };
            st.causes.push(c);
            let pl = &sim_grid.sim.pl;
            died_at = [pl.pos[0].floor() as i32, pl.pos[1].floor() as i32, pl.pos[2].floor() as i32];
            had = st.last_carried.clone();
        }
        let died_tick = hook.borrow().ticks;
        if r2 { hook.borrow_mut().drops.start(&sim_grid.sim, died_at); }
        // (env.tickServer while dead: a whole simulated tick here, counted, no statistics)
        let mut i = 0;
        while i < 20 && sim_grid.sim.pl.health <= 0.0 { sim_grid.sim.tick(); hook.borrow_mut().ticks += 1; i += 1; }
        if hook.borrow().deaths > max_deaths { status = "too many deaths".into(); parts = sim_grid; break; }
        revive(&mut sim_grid.sim, &site, &hook);
        read_grid(&sim_grid.sim, &mut sim_grid.grid);
        sim_grid.sim.changes.clear();
        let mut borrowed: Vec<(u16, i32)> = Vec::new();
        let mut recoverer: Option<Bot> = None;
        let mut pr;
        if sw.recover {
            // ---- MCB_RECOVER: back for the items until all are back, the drops despawn, or too many deaths
            let rc = Rk { target, site: &site, container_blocks: &container_blocks, keep: &keep, tick_limit, verbose, max_deaths, kit_chest: &kit_chest, kit_ids: &kit_ids };
            let (p4, bot, rs) = recover(sim_grid, &rc, &hook, died_at, died_tick, &had, &mut borrowed);
            if let Some(rs) = rs { status = rs; parts = p4.unwrap_or_else(|| unmake(bot.unwrap())); break; }
            match bot { Some(b) => { recoverer = Some(b); pr = None; } None => { pr = p4; } }
        } else {
        // walk back and pick up (as mcbc.Job after a death)
        let ticks = hook.borrow().ticks;
        let (p3, s0, have0, _) = survey(sim_grid, target, &site, &container_blocks, &keep, ticks, &hook);
        let ticks = hook.borrow().ticks;
        let mut r2b = builder(p3, target, s0, &container_blocks, &have0, &keep, ticks, tick_limit);
        care(&mut r2b, &site);
        install_hook(&mut r2b, &hook);
        let _ = guarded(&mut r2b, |b| { b.care_now(); b.pick_up_around(died_at[0], died_at[1], died_at[2], 18.0, 5000); });
        r2b.cl.after_tick = None;
        let mut p5 = unmake(r2b);
        if p5.sim.pl.health <= 0.0 {
            // died again on the way back for its items: a death of its own
            let mut st = hook.borrow_mut();
            st.deaths += 1; st.rec_deaths += 1;
            let c = if st.last_dmg.is_empty() { "?".to_string() } else { st.last_dmg.clone() };
            st.causes.push(c);
            if r2 { let pl = &p5.sim.pl; let at2 = [pl.pos[0].floor() as i32, pl.pos[1].floor() as i32, pl.pos[2].floor() as i32]; st.drops.start(&p5.sim, at2); }
            drop(st);
            let mut i = 0;
            while i < 20 && p5.sim.pl.health <= 0.0 { p5.sim.tick(); hook.borrow_mut().ticks += 1; i += 1; }
        }
        p5.sim.pl.equip_armor();
        pr = Some(p5);
        }
        let (now, alive) = { let sim = match (&pr, &recoverer) { (Some(p), _) => &p.sim, (None, Some(b)) => &b.c, _ => unreachable!() }; (carried_all(sim), sim.pl.health > 0.0) };
        let get = |m: &[(u16, i32)], k: u16| m.iter().find(|e| e.0 == k).map(|e| e.1).unwrap_or(0);
        let mut lost = 0i64;
        let mut eat_allow = if sw.recover { hook.borrow().rec_eaten } else { 0 };
        let food_ids = [tb.item_by_name["golden_carrot"], tb.item_by_name["cooked_beef"]];
        for &(it, n) in &had {
            let mut miss = 0.max(n + if sw.recover_judge_kit { 0 } else { get(&borrowed, it) } - get(&now, it)) as i64;
            // (MCB_RECOVER) food it ate on the way is not lost
            if eat_allow > 0 && miss > 0 && food_ids.contains(&it) { let d = miss.min(eat_allow); miss -= d; eat_allow -= d; }
            lost += miss;
        }
        if r2 {
            // (recovery metrics) what came back by pickup, by kind
            let mut st = hook.borrow_mut();
            let mut back = 0i64;
            for &(k, n) in &had {
                let got = n.min(0.max(get(&now, k) - get(&borrowed, k)));
                back += got as i64;
                let miss = (n - got) as i64;
                if kit_ids.contains(&k) { st.lost_kit += miss; if sw.recover_judge_kit { st.kit_replaced += miss.min(0.max(get(&now, k) - got) as i64); } }
                else if temp_ids.contains(&k) { st.lost_temp += miss; } else { st.lost_mat += miss; }
            }
            if lost == 0 && alive { st.rec_full += 1; } else if back > 0 { st.rec_part += 1; } else { st.rec_none += 1; }
            st.rec_ticks += st.ticks - died_tick;
            st.drops.finish();
        }
        if lost == 0 && alive {
            hook.borrow_mut().recovered += 1;
            if let Some(mut b) = recoverer.take() {
                if !borrowed.is_empty() { give_back(&mut b, &hook, &kit_chest, &borrowed, &had); }
                b.cl.after_tick = None;
                pr = Some(unmake(b));
            }
            parts = pr.unwrap();
            continue;
        }
        let mut pr = match (pr, recoverer) { (Some(p), _) => p, (None, Some(mut b)) => { b.cl.after_tick = None; unmake(b) } _ => unreachable!() };
        // ---- not all back: the site goes back to its initial state, the clock runs on
        { let mut st = hook.borrow_mut(); st.items_lost += lost; st.resets += 1; }
        if pr.sim.pl.health <= 0.0 { revive(&mut pr.sim, &site, &hook); }
        site.restore_snap0(&mut pr.sim.w);
        let (cxm, czm) = ((gx0 + gx1) as f64 / 2.0, (gz0 + gz1) as f64 / 2.0);
        let (hx, hz) = (nx as f64 / 2.0 + 40.0, nz as f64 / 2.0 + 40.0);
        pr.sim.w.items.retain(|e| !((e.pos[0] - cxm).abs() < hx && (e.pos[2] - czm).abs() < hz));
        pr.sim.w.falling.retain(|f| !((f.pos[0] - cxm).abs() < hx && (f.pos[2] - czm).abs() < hz));
        site.hut.fill(&mut pr.sim.w, &site.stacks);
        pr.sim.pl.inv = [Stack::default(); 36];
        pr.sim.pl.armor = [Stack::default(); 4];
        crate::survival::give_kit(&mut pr.sim.pl);
        pr.sim.admin_teleport(site.hut.stand_x as f64 + 0.5, site.hut.floor_y as f64, site.hut.stand_z as f64 + 0.5);
        pr.sim.pl.health = 20.0;
        pr.sim.pl.food_level = 20;
        { let mut st = hook.borrow_mut(); st.last_food = -1; st.last_hp = -1.0; }
        for _ in 0..5 { runner_tick(&mut pr.sim, &hook); }
        if let Some(o) = pr.grid.outside.as_mut() { o.repoint(&pr.sim.w); }
        read_grid(&pr.sim, &mut pr.grid);
        pr.grid.refresh_padding();
        pr.sim.changes.clear();
        parts = pr;
    }
    let Parts { sim: mut bc, grid: bg, oracle } = parts;
    let st = hook.borrow();
    out.status = status;
    out.ticks = st.ticks; out.placed = placed; out.broken = broken; out.trips = trips;
    out.scaffold_placed = seg.scaffold_placed; out.scaffold_left = seg.scaffold_left;
    out.skip_reasons = seg.skip_reasons;
    out.metrics = seg.metrics;
    out.extra = format!("{}\t{}\t{}\t{}", seg.removed, seg.loose_out, seg.peak, 0);
    // (diagnostic MCSIM_SURVINV=1: what the bot carries at the end)
    if std::env::var_os("MCSIM_SURVINV").is_some() { eprintln!("SURVINV lying={} drops_on={} free={} {}", bc.w.items.iter().filter(|e| !e.removed).count(), bc.w.drops_on, (0..36).filter(|&i| bc.pl.inv[i].count == 0).count(), carried(&bc).iter().map(|e| format!("{}:{}", tb.items[e.0 as usize].name, e.1)).collect::<Vec<_>>().join(",")); }
    // (diagnostic MCSIM_SURVSTAT=1: the round-2 bot counters of the main segments)
    if std::env::var_os("MCSIM_SURVSTAT").is_some() { eprintln!("SURVSTAT {}", st_diag(&st)); }
    // (diagnostic MCSIM_RTSTAT=1: what the random ticks changed)
    if std::env::var_os("MCSIM_RTSTAT").is_some() { if let Some(rt) = bc.w.rt.as_ref() { eprintln!("RTSTAT {}", crate::rules::randomtick::STAT_NAMES.iter().zip(rt.stats.iter()).filter(|(_, &v)| v > 0).map(|(k, v)| format!("{k}={v}")).collect::<Vec<_>>().join(" ")); } }
    // (env.tickServer x 5 before the snapshot)
    bc.release_keys();
    for _ in 0..5 { bc.tick(); }
    let mut snap = vec![0u16; target.ids.len()];
    let mut i = 0;
    for y in 0..target.sy { for z in 0..target.sz { for x in 0..target.sx { snap[i] = bc.w.get(p(ox + x, oy + y, oz + z)); i += 1; } } }
    out.judge = crate::build::judge(target, &snap);
    // terrain cleared: natural non-air cells in the grid that are no longer what they were
    let (sx0, sy0, sz0, snx, sny, snz, ref ids) = site.snap0;
    let snap0 = |x: i32, y: i32, z: i32| -> Option<u16> {
        if x < sx0 || y < sy0 || z < sz0 || x >= sx0 + snx || y >= sy0 + sny || z >= sz0 + snz { return None; }
        Some(ids[(((y - sy0) * snz + (z - sz0)) * snx + (x - sx0)) as usize])
    };
    let dirt = tb.default_of("dirt");
    let (mut cleared, mut outside_broken) = (0i64, 0i64);
    for y in gy0..gy0 + ny { for z in gz0..gz1 + 1 { for x in gx0..gx1 + 1 {
        let Some(s0) = snap0(x, y, z) else { continue };
        if tb.air[s0 as usize] || crate::survival::has_fluid(s0) || site.hut.contains(x, y, z) || crate::survival::is_leaves(s0) || crate::survival::no_collision_shape(s0) { continue; }
        let s1 = bc.w.get(p(x, y, z));
        if tb.block[s1 as usize] != tb.block[s0 as usize] && !(tb.block[s1 as usize] == tb.block[dirt as usize] && crate::in_tag!(s0, "dirt")) { cleared += 1; if !bg.in_box(x, y, z) { outside_broken += 1; } }
    } } }
    out.wall_ms = t0.elapsed().as_secs_f64() * 1000.0;
    let mut c: Vec<(String, String)> = Vec::new();
    let mut put = |k: &str, v: String| c.push((k.to_string(), v));
    put("wseed", site.wseed.to_string()); put("site_x", ox.to_string()); put("site_z", oz.to_string()); put("floor_y", oy.to_string()); put("biome", String::new());
    put("site_tries", String::new()); put("relief", site.relief.to_string()); put("holes", site.holes.to_string());
    put("terrain_in_box", site.terrain_in_box.to_string()); put("tree_in_box", site.tree_in_box.to_string()); put("water_in_box", site.water_in_box.to_string());
    put("hut_chests", site.hut.chests.to_string()); put("hut_side", site.hut.side.clone());
    put("deaths", st.deaths.to_string()); put("resets", st.resets.to_string()); put("recovered", st.recovered.to_string());
    put("death_causes", st.causes.join(","));
    put("damage", fmt1(st.damage));
    put("damage_by", st.dmg_by.iter().map(|(k, v)| format!("{k}={}", fmt1(*v))).collect::<Vec<_>>().join(","));
    put("min_hp", fmt1(st.min_hp));
    // (mobs.rs with MCSIM_MOBS=1: the model's mobs; else none, as Java with MCB_SURV_NOMOBS)
    let (seen, eng) = bc.w.mobs.as_ref().map(|m| m.columns()).unwrap_or_default();
    if let (Some(m), Some(_)) = (bc.w.mobs.as_ref(), std::env::var_os("MCSIM_MOBSTAT")) { eprintln!("MOBSTAT cells day hut/sky/roof {:?} dark {:?}", m.cells[0], m.cells[1]); eprintln!("MOBSTAT reach outdoors day {:?} dark {:?}", m.reach_cells[0], m.reach_cells[1]); }
    put("mobs_seen", seen);
    put("engagements", eng);
    put("food_eaten", st.food_eaten.to_string());
    put("night_ticks", st.night_ticks.to_string()); put("rain_ticks", st.rain_ticks.to_string());
    put("water_ticks", st.water_ticks.to_string()); put("under_ticks", st.under_ticks.to_string()); put("min_air", st.min_air.to_string());
    put("swim_dist", fmt1(st.swim));
    put("terrain_cleared", cleared.to_string()); put("outside_broken", outside_broken.to_string());
    put("items_lost", st.items_lost.to_string()); put("tool_breaks", st.tool_breaks.to_string());
    put("meals", st.meals.to_string()); put("sleeps", st.sleeps.to_string()); put("bed_ticks", st.bed_ticks.to_string()); put("tool_swaps", st.tool_swaps.to_string());
    put("final_food", bc.pl.food_level.to_string()); put("final_hp", fmt1(bc.pl.health as f64));
    put("breakable", "0".into());
    put("terrain", String::new());
    if crate::sw::sw().stage >= 7 {
        // (surv2) round 2's columns, in Java's order
        put("hut_nights", st.hut_nights.to_string()); put("torches", st.torches.to_string());
        put("flees", st.flees.to_string()); put("flee_ticks", st.flee_ticks.to_string());
        put("rec_full", st.rec_full.to_string()); put("rec_part", st.rec_part.to_string()); put("rec_none", st.rec_none.to_string());
        put("lost_kit", st.lost_kit.to_string()); put("lost_mat", st.lost_mat.to_string()); put("lost_temp", st.lost_temp.to_string());
        put("kit_replaced", st.kit_replaced.to_string()); put("rec_ticks", st.rec_ticks.to_string()); put("rec_wait", st.rec_wait.to_string()); put("rec_deaths", st.rec_deaths.to_string());
        put("drop_despawned", st.drops.despawned.to_string()); put("drop_burned", st.drops.burned.to_string()); put("drop_void", st.drops.voided.to_string());
        put("drop_mob", st.drops.mob.to_string()); put("drop_notfound", st.drops.not_found.to_string());
    }
    (out, SurvCols(c), oracle)
}

/// The ladder runner's row (Ladder.row with env "survival") followed by the survival columns; `cols` as `run` gave them,
/// with `biome`, `site_tries`, `terrain` filled in by the caller. `seed`, `rung` as the Java run's.
pub fn ladder_row(hash: &str, seed: i64, rung: &str, o: &Outcome, cols: &SurvCols) -> (String, String) {
    const HEADER: [&str; 33] = ["build", "seed", "rung", "env", "pass", "status", "blocks", "missing", "wrong", "leftover", "ticks_real", "ticks_billed", "ticks_per_block", "placed", "broken",
        "scaf_placed", "scaf_removed", "scaf_left", "loose_out", "freed_up", "freed_down", "air_scaf", "air_target", "sight", "drops_lost", "drops_taken", "trips", "wall_ms", "sections",
        "failed_sections", "bad_head", "skips", "scaf_peak"];
    let j: &Judged = &o.judge;
    // (Outcome.extra carries scaf_removed, loose_out, scaf_peak, freed from `run`)
    let l: Vec<i64> = o.extra.split('\t').map(|v| v.parse().unwrap_or(0)).collect();
    let (removed, loose_out, peak, freed) = (l.first().copied().unwrap_or(0), l.get(1).copied().unwrap_or(0), l.get(2).copied().unwrap_or(0), l.get(3).copied().unwrap_or(0));
    let billed = o.ticks - freed;
    let mut bad: Vec<(&String, &i32)> = j.bad_by_block.iter().collect();
    bad.sort_by(|a, b| b.1.cmp(a.1));
    let bad_s: String = bad.iter().take(3).map(|(k, v)| format!("{k}={v};")).collect();
    let tpb = if o.target_blocks == 0 { 0.0 } else { billed as f64 / o.target_blocks as f64 };
    let mut row = vec![hash.to_string(), seed.to_string(), rung.to_string(), "survival".into(), if j.pass { "1" } else { "0" }.into(), o.status.clone(), o.target_blocks.to_string(),
        j.missing.to_string(), j.wrong.to_string(), j.leftover.to_string(), o.ticks.to_string(), billed.to_string(), crate::survrun::fmt2(tpb), o.placed.to_string(), o.broken.to_string(),
        o.scaffold_placed.to_string(), removed.to_string(), o.scaffold_left.to_string(), loose_out.to_string(), "0".into(), "0".into(), "0".into(), "0".into(), "0".into(), "0".into(), "0".into(),
        o.trips.to_string(), format!("{:.0}", o.wall_ms), j.sections.to_string(), j.failed_sections.to_string(), bad_s, o.skip_reasons.replace(['\t', '\n'], " "), peak.to_string()];
    let mut head: Vec<String> = HEADER.iter().map(|s| s.to_string()).collect();
    for (k, v) in &cols.0 { head.push(k.clone()); row.push(v.replace('\n', " ")); }
    (head.join("\t"), row.join("\t"))
}

/// Java String.format("%.2f", x) (the shortest decimal form, half up)
pub fn fmt2(x: f64) -> String {
    let s = format!("{}", x.abs());
    let (int, frac) = s.split_once('.').unwrap_or((&s, ""));
    let mut digits: Vec<u8> = frac.bytes().collect();
    digits.resize(digits.len().max(3), b'0');
    let mut n: u64 = int.parse::<u64>().unwrap_or(0) * 100 + ((digits[0] - b'0') as u64) * 10 + (digits[1] - b'0') as u64;
    if digits[2] >= b'5' { n += 1; }
    format!("{}{}.{:02}", if x < 0.0 && n > 0 { "-" } else { "" }, n / 100, n % 100)
}

#[cfg(test)]
mod tests {
    #[test]
    fn fmt_like_java() {
        assert_eq!(super::fmt1(20.0), "20.0"); assert_eq!(super::fmt1(13.25), "13.3"); assert_eq!(super::fmt1(0.0), "0.0"); assert_eq!(super::fmt1(6.5), "6.5");
        assert_eq!(super::fmt2(41.833333), "41.83"); assert_eq!(super::fmt2(0.125), "0.13"); assert_eq!(super::fmt2(53.22), "53.22");
    }
}

/// `mcsim surv <hash|list-file> out.tsv [--terrain DIR] [--index FILE] [--java ROWS.tsv]... [--ticks N] [--rung R] [--verbose]`:
/// runs builds in the survival env and appends one row per build to out.tsv in the Java ladder runner's format (the 33
/// usual columns, then the survival ones; a header first when the file is new). The terrain snapshot of a build is
/// found, in this order: in the index given by `--index` (columns `build`, `wseed`, `file` - the file
/// name relative to DIR or absolute - and, optionally, `biome`, `site_tries`, `terrain`), from a Java row of the build
/// (`--java`: site_x, site_z, wseed, biome, site_tries -> survival::terrain_path), in DIR/index.tsv, else the one snapshot in DIR of the
/// build's size for the world seed (MCB_WSEED, default 1000 + MCB_SEED). DIR: --terrain, $MCB_SURV_TERRAIN, /work/terrain.
pub fn surv_main(args: &[String]) -> i32 {
    let mut dir = std::env::var("MCB_SURV_TERRAIN").unwrap_or_else(|_| "/work/terrain".into());
    let (mut index, mut java, mut rest): (Option<String>, Vec<String>, Vec<String>) = (None, Vec::new(), Vec::new());
    let mut ticks = env_int("MCB_SURV_TICKS", 48 * 3600 * 20);
    let mut rung = "sim".to_string();
    let mut verbose = false;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--terrain" => { i += 1; dir = args[i].clone(); }
            "--index" => { i += 1; index = Some(args[i].clone()); }
            "--java" => { i += 1; java.push(args[i].clone()); }
            "--ticks" => { i += 1; ticks = args[i].parse().expect("--ticks N"); }
            "--rung" => { i += 1; rung = args[i].clone(); }
            "--verbose" => verbose = true,
            o => rest.push(o.to_string()),
        }
        i += 1;
    }
    if rest.len() != 2 { eprintln!("usage: mcsim surv <hash|list-file> out.tsv [--terrain DIR] [--index FILE] [--java ROWS.tsv]... [--ticks N] [--rung R] [--verbose]"); return 2; }
    let seed = env_int("MCB_SEED", 0);
    let wseed_default = std::env::var("MCB_WSEED").ok().filter(|v| !v.trim().is_empty()).map(|v| v.trim().parse::<i64>().expect("MCB_WSEED")).unwrap_or(1000 + seed);
    let hashes: Vec<String> = if std::path::Path::new(&rest[0]).is_file() { std::fs::read_to_string(&rest[0]).unwrap().lines().filter_map(|l| l.split_whitespace().next().map(|s| s.to_string())).collect() } else { vec![rest[0].clone()] };
    // a table by name: (header, rows) of a TSV file
    let table = |path: &str| -> Vec<std::collections::HashMap<String, String>> {
        let Ok(text) = std::fs::read_to_string(path) else { return Vec::new() };
        let mut lines = text.lines();
        let Some(head) = lines.next() else { return Vec::new() };
        let cols: Vec<String> = head.split('\t').map(|s| s.to_string()).collect();
        lines.map(|l| cols.iter().cloned().zip(l.split('\t').map(|s| s.to_string())).collect()).collect()
    };
    let idx_rows = table(index.as_deref().unwrap_or(&format!("{dir}/index.tsv")));
    let java_rows: Vec<_> = java.iter().flat_map(|f| table(f)).collect();
    let out_path = &rest[1];
    let mut oracle = crate::oracle::Oracle::new();
    let mut bad = 0;
    for h in &hashes {
        let s = match crate::schem::Schem::load(&crate::schem::Schem::cache_file(&crate::paths::corpus(), h)) { Ok(s) => s, Err(e) => { eprintln!("{h}: {e}"); bad += 1; continue; } };
        let target = Target::new(&s);
        let (mut biome, mut tries, mut tnote) = (String::new(), String::new(), String::new());
        let mut wseed = wseed_default;
        let mut path: Option<std::path::PathBuf> = None;
        // (an explicit --index first; then a --java row of the build; the default DIR/index.tsv only without one: a
        // campaign whose seeds ran on other worlds, wseed 1000 + seed, names its sites by its rows)
        let jrow = java_rows.iter().find(|r| r.get("build") == Some(h));
        if let Some(r) = idx_rows.iter().find(|r| r.get("build") == Some(h)).filter(|_| index.is_some() || jrow.is_none()) {
            if let Some(w) = r.get("wseed").and_then(|v| v.parse().ok()) { wseed = w; }
            if let Some(f) = r.get("file") { let pf = std::path::Path::new(f); path = Some(if pf.is_absolute() { pf.to_path_buf() } else { std::path::Path::new(&dir).join(pf) }); }
            biome = r.get("biome").cloned().unwrap_or_default(); tries = r.get("site_tries").cloned().unwrap_or_default(); tnote = r.get("terrain").cloned().unwrap_or_default();
        }
        if let Some(r) = jrow {
            if path.is_none() {
                if let Some(w) = r.get("wseed").and_then(|v| v.parse().ok()) { wseed = w; }
                let (sx, sz): (i32, i32) = (r.get("site_x").and_then(|v| v.parse().ok()).unwrap_or(0), r.get("site_z").and_then(|v| v.parse().ok()).unwrap_or(0));
                path = Some(crate::survival::terrain_path(std::path::Path::new(&dir), wseed, sx, sz, &target));
            }
            if biome.is_empty() { biome = r.get("biome").cloned().unwrap_or_default(); }
            if tries.is_empty() { tries = r.get("site_tries").cloned().unwrap_or_default(); }
        }
        if path.is_none() {
            let c = crate::survival::terrain_candidates(std::path::Path::new(&dir), wseed, &target);
            if c.len() == 1 { path = Some(c[0].clone()); } else { eprintln!("{h}: {} terrain snapshots of its size for world seed {wseed} in {dir} (give --index or --java)", c.len()); bad += 1; continue; }
        }
        let path = path.unwrap();
        let mut site = match SurvSite::load(&path, &target, wseed) { Ok(s) => s, Err(e) => { eprintln!("{h}: {e}"); bad += 1; continue; } };
        // (the random ticks' farmland reads the biome's precipitation)
        crate::rules::randomtick::start(&mut site.world, &biome);
        crate::rules::randomtick::set_stat_box(&mut site.world, p(site.gx0, site.gy0, site.gz0), p(site.gx0 + site.nx - 1, site.gy0 + site.ny - 1, site.gz0 + site.nz - 1));
        // (stage C, MCSIM_MOBS=1) the statistical mob model (mobs.rs), seeded from MCB_SEED and the world seed
        if crate::mobs::enabled() {
            let h = &site.hut;
            site.world.mobs = Some(Box::new(crate::mobs::Mobs::new(&site.world, seed, wseed, (h.min_x, h.floor_y - 1, h.min_z, h.max_x, h.floor_y + 3, h.max_z), &biome)));
        }
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| run(site, &target, ticks, verbose, oracle)));
        let (o, mut cols, orc) = match r {
            Ok(v) => v,
            Err(e) if e.downcast_ref::<crate::sim::StackOverflow>().is_some() => {
                eprintln!("{} StackOverflowError: no row (as a Java run that throws one)", &h[..8.min(h.len())]);
                oracle = crate::oracle::Oracle::new(); bad += 1; continue;
            }
            Err(e) => std::panic::resume_unwind(e),
        };
        oracle = orc;
        for (k, v) in cols.0.iter_mut() {
            if k == "biome" { *v = biome.clone(); }
            if k == "site_tries" { *v = tries.clone(); }
            if k == "terrain" { *v = if tnote.is_empty() { "sim".into() } else { tnote.clone() }; }
        }
        let (head, row) = ladder_row(h, seed, &rung, &o, &cols);
        use std::io::Write;
        let new = std::fs::metadata(out_path).map(|m| m.len() == 0).unwrap_or(true);
        let mut f = std::fs::OpenOptions::new().create(true).append(true).open(out_path).unwrap();
        if new { writeln!(f, "{head}").unwrap(); }
        writeln!(f, "{row}").unwrap();
        eprintln!("{} {} | {} | ticks={} placed={} broken={} missing={} wrong={} leftover={} deaths={} wall={:.0}ms", &h[..8.min(h.len())], if o.judge.pass { "PASS" } else { "FAIL" }, o.status, o.ticks, o.placed, o.broken, o.judge.missing, o.judge.wrong, o.judge.leftover,
            cols.0.iter().find(|c| c.0 == "deaths").map(|c| c.1.clone()).unwrap_or_default(), o.wall_ms);
    }
    if bad > 0 { 1 } else { 0 }
}

// ------------------------------------------------------------------ (surv2, MCB_RECOVER) back for the items after a death

/// SurvivalRun.DESPAWN: ticks a dropped item lies before it despawns (ItemEntity.LIFETIME)
const DESPAWN: i64 = 6000;

/// (surv2) the mob model's in-hut hit multiplier with the doorway walled: `hit.hutmult_walled` of the mob params (a
/// multiplier of the mob's mean hit rate in place of `reach.<type>[0]`; without reach params it replaces `hit.hutmult`)
/// (MCSIM_MOBS_PARAMS or data/mobs.tsv), 0.0 if absent (a walled hut keeps zombies out; to be fitted on Java's
/// HUTNIGHT mobs-on campaigns).
fn hut_mult_walled() -> f64 {
    let path = std::env::var("MCSIM_MOBS_PARAMS").unwrap_or_else(|_| format!("{}/mobs.tsv", crate::paths::data()));
    std::fs::read_to_string(&path).ok().and_then(|t| t.lines().filter(|l| !l.starts_with('#')).find_map(|l| { let (k, v) = l.split_once('\t')?; if k.trim() == "hit.hutmult_walled" { v.trim().parse().ok() } else { None } })).unwrap_or(0.0)
}

/// What `recover` needs of the run.
struct Rk<'a> {
    target: &'a Target, site: &'a SurvSite, container_blocks: &'a [i64], keep: &'a [u16], tick_limit: i64, verbose: bool, max_deaths: i64,
    kit_chest: &'a crate::survival::Container, kit_ids: &'a [u16],
}

fn floor3(sim: &Sim) -> [i32; 3] { [sim.pl.pos[0].floor() as i32, sim.pl.pos[1].floor() as i32, sim.pl.pos[2].floor() as i32] }

/// SurvivalRun.hostileNear(level, spots, r): a hostile mob within r of any spot. The mob model has no positions (its
/// engaging mobs are round the bot): any present mob counts, whatever the spot and r (`Sim::hostiles_near`). With the
/// model off, never (Java with MCB_SURV_NOMOBS).
fn hostile_near(sim: &mut Sim, r: f64) -> bool { sim.hostiles_near(r) > 0 }

fn add_to(m: &mut Vec<(u16, i32)>, k: u16, n: i32) { if let Some(e) = m.iter_mut().find(|e| e.0 == k) { e.1 += n; } else { m.push((k, n)); } }
fn get_of(m: &[(u16, i32)], k: u16) -> i32 { m.iter().find(|e| e.0 == k).map(|e| e.1).unwrap_or(0) }

/// SurvivalRun.recover (MCB_RECOVER): after a death (the bot alive again at the bed): armour from the spare-kit chest for
/// the way back, optionally a wait in the hut while hostile mobs are near (MCB_RECOVER_WAIT; at night, for daylight if it
/// comes before the drops despawn), then the pickup round the death spot(s) - 18 blocks, then 32, then 32 climbing with
/// temporary blocks - until nothing lies there or the first drops are about to despawn. A death on the way is a death of
/// its own: its spot is added and the bot goes again (at most 2 more times, and only when no hostile mob is near). With
/// MCB_RECOVER_JUDGE=kit, kit items still missing are then taken from the spare-kit chest. Returns the parts (after a
/// death on the way) or the last recovering bot (alive: `giveBack` walks with it), and a run status to stop with.
/// (The chest transfers are a harness shortcut, as in Java: the bot walks to the chest, the items move without clicks.)
fn recover(parts: Parts, rk: &Rk, hook: &Rc<RefCell<Stats>>, died_at: [i32; 3], died_tick: i64, had: &[(u16, i32)], borrowed: &mut Vec<(u16, i32)>) -> (Option<Parts>, Option<Bot>, Option<String>) {
    let sw = crate::sw::sw();
    let deadline = died_tick + DESPAWN - 200;
    let mut spots: Vec<[i32; 3]> = vec![died_at];
    hook.borrow_mut().rec_eaten = 0;
    let mut parts = parts;
    let mut attempt = 0;
    loop {
        // after a death on the way back: mobs at the bed - no survey walk, no wait among them: give up at once
        if attempt > 0 && hostile_near(&mut parts.sim, 8.0) { return (Some(parts), None, None); }
        let ticks = hook.borrow().ticks;
        let (p3, s0, have0, _) = survey(parts, rk.target, rk.site, rk.container_blocks, rk.keep, ticks, hook);
        let ticks = hook.borrow().ticks;
        let mut r2 = builder(p3, rk.target, s0, rk.container_blocks, &have0, rk.keep, ticks, rk.tick_limit);
        care(&mut r2, rk.site);
        r2.verbose = rk.verbose;
        install_hook(&mut r2, hook);
        let meals0 = r2.cl.meals;
        let st_ticks = || hook.borrow().ticks;
        let spots_c = spots.clone();
        let _ = guarded(&mut r2, |b| {
            b.care_now();
            gear_up(b, rk.kit_chest, borrowed);
            let mut give_up = false;
            // MCB_RECOVER_WAIT, at night: if the sun is up before the drops despawn (with time to walk there and pick up),
            // wait for it in the hut (zombies and skeletons burn)
            if sw.recover_wait && attempt == 0 {
                let tod = b.c.w.day_ticks.rem_euclid(24000);
                if (12542..23460).contains(&tod) {
                    let to_day = 24000 + 300 - tod;
                    if st_ticks() + to_day < deadline - 1500 {
                        let t0 = st_ticks();
                        while st_ticks() - t0 < to_day && !hostile_near(&mut b.c, 6.0) { b.idle(40); }
                        let w = st_ticks() - t0;
                        hook.borrow_mut().rec_wait += w;
                    }
                }
            }
            if sw.recover_wait || attempt > 0 {
                let t0 = st_ticks();
                // (the model: "near the spots" and "near the bed" are the same mobs, so this wait never waits)
                while st_ticks() < deadline - 2500 && hostile_near(&mut b.c, 24.0) && !hostile_near(&mut b.c, 8.0) { b.idle(40); }
                let w = st_ticks() - t0;
                hook.borrow_mut().rec_wait += w;
                give_up = attempt > 0 && (hostile_near(&mut b.c, 24.0) || hostile_near(&mut b.c, 8.0));
            }
            let mut round = 0;
            while round < 3 && st_ticks() < deadline && !give_up {
                let r = if round == 0 { 18.0 } else { 32.0 };
                for sp in &spots_c {
                    if st_ticks() >= deadline { break; }
                    let budget = 1.max(5000.min(deadline - st_ticks()));
                    if round == 2 { b.pick_up_around_climbing(sp[0], sp[1], sp[2], r, budget); } else { b.pick_up_around(sp[0], sp[1], sp[2], r, budget); }
                }
                let mut left = 0;
                for sp in &spots_c { left += b.lying_around(sp[0], sp[1], sp[2], 32.0); }
                if left == 0 { break; }
                round += 1;
            }
        });
        hook.borrow_mut().rec_eaten += r2.cl.meals - meals0;
        if r2.c.pl.health > 0.0 {
            r2.c.pl.equip_armor();
            if sw.recover_judge_kit { let _ = guarded(&mut r2, |b| replace_kit(b, rk.kit_chest, borrowed, had, rk.kit_ids)); }
            r2.c.pl.equip_armor();
            return (None, Some(r2), None);
        }
        // died again on the way: a death of its own; go again while the first drops last
        r2.cl.after_tick = None;
        let mut pr = unmake(r2);
        let at = floor3(&pr.sim);
        {
            let mut st = hook.borrow_mut();
            st.deaths += 1; st.rec_deaths += 1;
            let c = if st.last_dmg.is_empty() { "?".to_string() } else { st.last_dmg.clone() };
            st.causes.push(c);
            st.drops.start(&pr.sim, at);
        }
        spots.push(at);
        let mut i = 0;
        while i < 20 && pr.sim.pl.health <= 0.0 { pr.sim.tick(); hook.borrow_mut().ticks += 1; i += 1; }
        if hook.borrow().deaths > rk.max_deaths { return (Some(pr), None, Some("too many deaths".into())); }
        revive(&mut pr.sim, rk.site, hook);
        read_grid(&pr.sim, &mut pr.grid);
        pr.sim.changes.clear();
        // (Java returns the dead builder as the recoverer here; it is used only after a full recovery, which a death on
        // the way back - everything carried dropped again - rules out)
        if attempt >= 2 || hook.borrow().ticks >= deadline - 600 { return (Some(pr), None, None); }
        parts = pr;
        attempt += 1;
    }
}

/// SurvivalRun.atKitChest: walks to the spare-kit chest (without temporary blocks); the chest's first half if within
/// reach then.
fn at_kit_chest(b: &mut Bot, kc: &crate::survival::Container) -> Option<crate::geom::P> {
    if !kc.reachable || !b.walk_to(kc.ax, kc.ay, kc.az, 20000) { return None; }
    let q = p(kc.pos.0, kc.pos.1, kc.pos.2);
    let pl = &b.c.pl;
    let (dx, dy, dz) = (pl.pos[0] - (q.x as f64 + 0.5), pl.pos[1] - (q.y as f64 + 0.5), pl.pos[2] - (q.z as f64 + 0.5));
    if dx * dx + dy * dy + dz * dz > 4.5 * 4.5 { return None; }
    if b.c.w.containers.contains_key(&q) { Some(q) } else { None }
}

/// SurvivalRun.gearUp: armour for the way back - each empty armour slot from the spare-kit chest (recorded as borrowed).
fn gear_up(b: &mut Bot, kc: &crate::survival::Container, borrowed: &mut Vec<(u16, i32)>) {
    if !b.c.pl.armor.iter().any(|s| s.count == 0) { return; }
    let Some(q) = at_kit_chest(b, kc) else { return };
    let n = b.c.w.containers[&q].len();
    for i in 0..n {
        let s = b.c.w.containers[&q][i];
        if s.count == 0 { continue; }
        let Some(k) = crate::rules::survival::armor_slot(s.item) else { continue };
        if b.c.pl.armor[k].count != 0 { continue; }
        b.c.pl.armor[k] = s;
        add_to(borrowed, s.item, s.count as i32);
        b.c.w.containers.get_mut(&q).unwrap()[i] = Stack::default();
    }
}

/// SurvivalRun.replaceKit (MCB_RECOVER_JUDGE=kit): kit items still missing after the pickup, from the spare-kit chest.
fn replace_kit(b: &mut Bot, kc: &crate::survival::Container, borrowed: &mut Vec<(u16, i32)>, had: &[(u16, i32)], kit_ids: &[u16]) {
    let now = carried_all(&b.c);
    let mut need: Vec<(u16, i32)> = Vec::new();
    for &(k, n) in had { if kit_ids.contains(&k) && n > get_of(&now, k) { need.push((k, n - get_of(&now, k))); } }
    if need.is_empty() { return; }
    let Some(q) = at_kit_chest(b, kc) else { return };
    let len = b.c.w.containers[&q].len();
    for i in 0..len {
        let s = b.c.w.containers[&q][i];
        if s.count == 0 { continue; }
        let k = s.item;
        let n = get_of(&need, k).min(s.count as i32);
        if n <= 0 { continue; }
        let left = b.c.pl.inventory_add(k, n as u8) as i32;
        let moved = n - left;
        b.c.w.containers.get_mut(&q).unwrap()[i].count -= moved as u8;
        if b.c.w.containers[&q][i].count == 0 { b.c.w.containers.get_mut(&q).unwrap()[i] = Stack::default(); }
        add_to(&mut need, k, -moved);
        add_to(borrowed, k, moved);
    }
}

/// SurvivalRun.giveBack: after a full recovery, what was borrowed from the spare-kit chest and is now surplus goes back.
fn give_back(b: &mut Bot, hook: &Rc<RefCell<Stats>>, kc: &crate::survival::Container, borrowed: &[(u16, i32)], had: &[(u16, i32)]) {
    let now = carried_all(&b.c);
    let mut back: Vec<(u16, i32)> = Vec::new();
    for &(k, v) in borrowed { let n = v.min(get_of(&now, k) - get_of(had, k)); if n > 0 { back.push((k, n)); } }
    if back.is_empty() { return; }
    b.ticks = hook.borrow().ticks;
    let mut q = None;
    let _ = guarded(b, |b| { q = at_kit_chest(b, kc); });
    let Some(q) = q else { return };
    let len = b.c.w.containers[&q].len();
    for i in 0..36 {
        let s = b.c.pl.inv[i];
        if s.count == 0 { continue; }
        let k = s.item;
        let n = get_of(&back, k).min(s.count as i32);
        if n <= 0 { continue; }
        let mut put = n;
        let max = crate::items::max_stack(k);
        let chest = b.c.w.containers.get_mut(&q).unwrap();
        for j in 0..len {
            if put == 0 { break; }
            let t = chest[j];
            if t.count == 0 { chest[j] = Stack { item: k, count: put as u8 }; put = 0; }
            else if t.item == k && (t.count as i32) < max { let m = put.min(max - t.count as i32); chest[j].count += m as u8; put -= m; }
        }
        let moved = n - put;
        b.c.pl.inv[i].count -= moved as u8;
        if b.c.pl.inv[i].count == 0 { b.c.pl.inv[i] = Stack::default(); }
        add_to(&mut back, k, -moved);
    }
}

/// SurvivalRun.DropTracker (recovery metrics, every arm of round 2; observes only): the item entities a death dropped,
/// and what became of them - burned (never in the sim: items do not burn), despawned, fell out of the world, taken by a
/// mob (never: the mob model has no positions and picks nothing up), picked up by the bot or merged (not counted), still
/// lying at the end of the recovery (not found).
#[derive(Default)]
pub struct DropTracker {
    /// (entity id, last snapshot: age, count, x, y, z; None = settled)
    ents: Vec<(i32, Option<(i32, i32, f64, f64, f64)>)>,
    pub despawned: i64, pub burned: i64, pub voided: i64, pub mob: i64, pub not_found: i64,
}
impl DropTracker {
    fn snap(e: &crate::items::ItemEnt) -> (i32, i32, f64, f64, f64) { (e.age, e.count as i32, e.pos[0], e.pos[1], e.pos[2]) }
    fn start(&mut self, sim: &Sim, at: [i32; 3]) {
        let (x0, y0, z0, x1, y1, z1) = ((at[0] - 6) as f64, (at[1] - 6) as f64, (at[2] - 6) as f64, (at[0] + 7) as f64, (at[1] + 7) as f64, (at[2] + 7) as f64);
        for e in sim.w.items.iter() {
            if e.removed || e.age < 0 || e.age >= 100 { continue; }
            let bb = e.bb();
            if !(bb.max[0] > x0 && bb.min[0] < x1 && bb.max[1] > y0 && bb.min[1] < y1 && bb.max[2] > z0 && bb.min[2] < z1) { continue; }
            if !self.ents.iter().any(|t| t.0 == e.id) { self.ents.push((e.id, Some(Self::snap(e)))); }
        }
    }
    fn update(&mut self, sim: &Sim) {
        for t in self.ents.iter_mut() {
            let Some(l) = t.1 else { continue };
            if let Some(e) = sim.w.items.iter().find(|e| e.id == t.0 && !e.removed) { t.1 = Some(Self::snap(e)); continue; }
            t.1 = None;
            let n = l.1 as i64;
            let pl = &sim.pl.pos;
            if l.0 >= DESPAWN as i32 - 2 { self.despawned += n; }
            else if l.3 < (sim.w.y0 + 1) as f64 { self.voided += n; }
            else if (pl[0] - l.2).powi(2) + (pl[1] - l.3).powi(2) + (pl[2] - l.4).powi(2) <= 9.0 { }
        }
    }
    fn finish(&mut self) {
        // (the ones still lying at the end of the recovery: alive at the last tick's update)
        for t in self.ents.iter() { if let Some(l) = t.1 { self.not_found += l.1 as i64; } }
        self.ents.clear();
    }
}

fn st_diag(st: &Stats) -> String { st.diag.iter().map(|(k, v)| format!("{k}={v}")).collect::<Vec<_>>().join(" ") }
