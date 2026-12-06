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
}
impl Default for Stats {
    fn default() -> Self {
        Stats { ticks: 0, night_ticks: 0, water_ticks: 0, under_ticks: 0, min_air: 300, rain_ticks: 0, swim: 0.0, damage: 0.0, min_hp: 20.0, dmg_by: BTreeMap::new(),
            food_eaten: 0, deaths: 0, resets: 0, items_lost: 0, recovered: 0, causes: Vec::new(), tool_breaks: 0, meals: 0, sleeps: 0, bed_ticks: 0, tool_swaps: 0,
            last_tools: -1, last_hp: -1.0, last_abs: 0.0, last_food: -1, lx: f64::NAN, lz: 0.0, last_dmg: String::new(), last_carried: Vec::new() }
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
    b.cl.after_tick = Some(Box::new(move |sim: &Sim| { let mut st = h.borrow_mut(); st.ticks += 1; tick_stats(sim, &mut st); if !(sim.pl.health <= 0.0) { st.last_carried = carried_all(sim); } }));
}

/// A client tick of the runner's own (Java `client.tick()`, with its afterTick hook).
fn runner_tick(sim: &mut Sim, hook: &Rc<RefCell<Stats>>) {
    sim.tick();
    let mut st = hook.borrow_mut();
    st.ticks += 1;
    tick_stats(sim, &mut st);
    if sim.pl.health > 0.0 { st.last_carried = carried_all(sim); }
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
        { let mut st = hook.borrow_mut(); st.meals += b.cl.meals; st.sleeps += b.cl.sleeps; st.bed_ticks += b.cl.night_ticks; st.tool_swaps += b.cl.tool_swaps; }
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
        // (env.tickServer while dead: a whole simulated tick here, counted, no statistics)
        let mut i = 0;
        while i < 20 && sim_grid.sim.pl.health <= 0.0 { sim_grid.sim.tick(); hook.borrow_mut().ticks += 1; i += 1; }
        if hook.borrow().deaths > max_deaths { status = "too many deaths".into(); parts = sim_grid; break; }
        revive(&mut sim_grid.sim, &site, &hook);
        read_grid(&sim_grid.sim, &mut sim_grid.grid);
        sim_grid.sim.changes.clear();
        // walk back and pick up (as mcbc.Job after a death)
        let ticks = hook.borrow().ticks;
        let (p3, s0, have0, _) = survey(sim_grid, target, &site, &container_blocks, &keep, ticks, &hook);
        let ticks = hook.borrow().ticks;
        let mut r2 = builder(p3, target, s0, &container_blocks, &have0, &keep, ticks, tick_limit);
        care(&mut r2, &site);
        install_hook(&mut r2, &hook);
        let _ = guarded(&mut r2, |b| { b.care_now(); b.pick_up_around(died_at[0], died_at[1], died_at[2], 18.0, 5000); });
        r2.cl.after_tick = None;
        let mut pr = unmake(r2);
        if pr.sim.pl.health <= 0.0 {
            // died again on the way back for its items: a death of its own
            let mut st = hook.borrow_mut();
            st.deaths += 1;
            let c = if st.last_dmg.is_empty() { "?".to_string() } else { st.last_dmg.clone() };
            st.causes.push(c);
            drop(st);
            let mut i = 0;
            while i < 20 && pr.sim.pl.health <= 0.0 { pr.sim.tick(); hook.borrow_mut().ticks += 1; i += 1; }
        }
        pr.sim.pl.equip_armor();
        let now = carried_all(&pr.sim);
        let mut lost = 0i64;
        for &(it, n) in &had { lost += 0.max(n - now.iter().find(|e| e.0 == it).map(|e| e.1).unwrap_or(0)) as i64; }
        if lost == 0 && pr.sim.pl.health > 0.0 { hook.borrow_mut().recovered += 1; parts = pr; continue; }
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
/// found, in this order: in the index (`--index`, default DIR/index.tsv: columns `build`, `wseed`, `file` - the file
/// name relative to DIR or absolute - and, optionally, `biome`, `site_tries`, `terrain`), from a Java row of the build
/// (`--java`: site_x, site_z, wseed, biome, site_tries -> survival::terrain_path), else the one snapshot in DIR of the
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
        if let Some(r) = idx_rows.iter().find(|r| r.get("build") == Some(h)) {
            if let Some(w) = r.get("wseed").and_then(|v| v.parse().ok()) { wseed = w; }
            if let Some(f) = r.get("file") { let pf = std::path::Path::new(f); path = Some(if pf.is_absolute() { pf.to_path_buf() } else { std::path::Path::new(&dir).join(pf) }); }
            biome = r.get("biome").cloned().unwrap_or_default(); tries = r.get("site_tries").cloned().unwrap_or_default(); tnote = r.get("terrain").cloned().unwrap_or_default();
        }
        if let Some(r) = java_rows.iter().find(|r| r.get("build") == Some(h)) {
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
        let (o, mut cols, orc) = run(site, &target, ticks, verbose, oracle);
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
