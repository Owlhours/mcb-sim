//! (survival, world half) Scenario checks of the survival world rules on a real site: `surv_check <java-rows.tsv>`
//! takes the first row whose terrain snapshot exists, loads the site and plays: idle ticks at the hut, mining speed with
//! the kit pickaxe, eating, sleeping through the night, random-tick cost, falls, starving; (surv2) powder snow (sinking,
//! freezing, breaking) and the walled hut with the mob model. Prints PASS/FAIL lines.
use mcsim::*;

fn main() {
    tables::init(&paths::reference(), &paths::data());
    let args: Vec<String> = std::env::args().collect();
    let text = std::fs::read_to_string(&args[1]).unwrap();
    let mut lines = text.lines();
    let cols: Vec<&str> = lines.next().unwrap().split('\t').collect();
    let k = |n: &str| cols.iter().position(|c| *c == n).unwrap();
    let row: Vec<&str> = lines.next().unwrap().split('\t').collect();
    let (h, wseed, sx, sz) = (row[k("build")], row[k("wseed")].parse::<i64>().unwrap(), row[k("site_x")].parse::<i32>().unwrap(), row[k("site_z")].parse::<i32>().unwrap());
    let schem = schem::Schem::load(&schem::Schem::cache_file(&paths::corpus(), h)).unwrap();
    let target = build::Target::new(&schem);
    let path = survival::terrain_path(std::path::Path::new("/work/terrain"), wseed, sx, sz, &target);
    let mut site = survival::SurvSite::load(&path, &target, wseed).unwrap();
    survival::start_world(&mut site.world, wseed, 0);
    let hut = site.hut.clone();
    let mut sim = sim::Sim::new(std::mem::replace(&mut site.world, world::World::new(0, 0, 0, 1, 1, 1, -61, 319)), hut.stand_x as f64 + 0.5, hut.floor_y as f64, hut.stand_z as f64 + 0.5);
    survival::give_kit(&mut sim.pl);
    survival::detrand_reset(&mut sim, wseed);
    let mut fails = 0;
    let mut check = |ok: bool, what: String| { println!("{}  {what}", if ok { "PASS" } else { "FAIL" }); if !ok { fails += 1; } };
    for _ in 0..40 { sim.tick(); }
    check(sim.on_ground() && sim.health() == 20.0 && (sim.y() - hut.floor_y as f64).abs() < 1e-9, format!("stands on the hut floor at {:.3}, health {}", sim.y(), sim.health()));
    check(sim.day_time() == 1040 && !sim.w.is_dark_outside() && !sim.w.is_raining(), format!("clock {} (1000 + 40), bright, clear for {} more ticks", sim.day_time(), sim.w.clear_weather_time));
    // mining speed: the pickaxe in the hotbar
    let pick = survival::item("netherite_pickaxe");
    sim.pl.inv[0] = world::Stack { item: pick, count: 1 };
    sim.select_slot(0);
    sim.tick(); sim.tick();
    let stone = tables::t().default_of("stone");
    let pr = sim.destroy_progress_of(stone);
    check((pr - 35.0 / 1.5 / 30.0).abs() < 1e-6, format!("stone with the efficiency V netherite pickaxe: progress {pr} a tick (35 / 1.5 / 30)"));
    let dirt = tables::t().default_of("dirt");
    check((sim.destroy_progress_of(dirt) - 1.0 / 0.5 / 30.0).abs() < 1e-6, format!("dirt with the pickaxe (not its tool): {}", sim.destroy_progress_of(dirt)));
    // eating: steak in the hotbar, food 10
    let beef = survival::item("cooked_beef");
    sim.pl.inv[1] = world::Stack { item: beef, count: 3 };
    sim.select_slot(1);
    sim.pl.food_level = 10; sim.pl.saturation = 0.0;
    sim.allow_item_use(true);
    // (on the roof, looking up into the cleared air: the use click hits no block)
    sim.admin_teleport(hut.stand_x as f64 + 0.5, hut.floor_y as f64 + 4.0, hut.stand_z as f64 + 0.5);
    for _ in 0..5 { sim.tick(); }
    sim.look(0.0, -90.0);
    sim.tick();
    sim.hold_use(true);
    let mut t_eat = 0;
    for i in 0..100 { sim.tick(); if sim.food() > 10 && t_eat == 0 { t_eat = i + 1; } }
    sim.hold_use(false);
    sim.tick();
    check(sim.food() == 20 && sim.pl.inv[1].count == 1 && (sim.pl.saturation - 20.0).abs() < 1e-3, format!("ate: food {} saturation {} steak left {} (first meal after {} ticks)", sim.food(), sim.pl.saturation, sim.pl.inv[1].count, t_eat));
    // sleeping: night, back in the hut, look at the bed foot, click
    sim.admin_teleport(hut.stand_x as f64 + 0.5, hut.floor_y as f64, hut.stand_z as f64 + 0.5);
    for _ in 0..5 { sim.tick(); }
    sim.w.day_ticks = 13000; sim.w.update_sky_brightness();
    let (bx, by, bz) = hut.bed_foot;
    let e = sim.eye();
    let (dx, dy, dz) = (bx as f64 + 0.5 - e[0], by as f64 + 0.3 - e[1], bz as f64 + 0.5 - e[2]);
    let yaw = (-dx.atan2(dz)).to_degrees() as f32;
    let pitch = (-dy.atan2((dx * dx + dz * dz).sqrt())).to_degrees() as f32;
    sim.look(yaw, pitch);
    sim.tick();
    sim.click_use();
    sim.tick();
    check(sim.sleeping(), format!("sleeps after a click on the bed at night (dark {})", sim.w.is_dark_outside()));
    let mut woke = 0;
    for i in 0..200 { sim.tick(); if !sim.sleeping() { woke = i + 1; break; } }
    check(woke > 0 && sim.day_time() < 200, format!("woke after {woke} ticks at day time {} (the night skipped); stands at {:.2} {:.2} {:.2}", sim.day_time(), sim.x(), sim.y(), sim.z()));
    // random ticks: cost of 2000 ticks
    let t0 = std::time::Instant::now();
    for _ in 0..2000 { sim.tick(); }
    let ms = t0.elapsed().as_secs_f64() * 1000.0;
    check(ms < 4000.0, format!("2000 idle ticks with random ticks over a {}x{}x{} world in {ms:.0} ms", sim.w.nx, sim.w.ny, sim.w.nz));
    // falls (MCB_HARNESS_FALLS only): 10 blocks onto the roof, 7 damage x 0.2 (feather falling IV + protection IV)
    sim.pl.harness_falls = true;
    sim.pl.health = 20.0;
    sim.admin_teleport(hut.stand_x as f64 + 0.5, hut.floor_y as f64 + 14.0, hut.stand_z as f64 + 0.5);
    sim.tick();
    for _ in 0..60 { sim.tick(); if sim.on_ground() { break; } }
    check((sim.health() - 18.6).abs() < 1e-4 && sim.pl.last_damage == "fall", format!("a 10-block fall with the kit: health {} ({})", sim.health(), sim.pl.last_damage));
    sim.pl.harness_falls = false;
    // starving
    sim.pl.food_level = 0; sim.pl.saturation = 0.0;
    sim.pl.health = 20.0;
    let hp0 = sim.health();
    for _ in 0..800 { sim.tick(); }
    check(sim.health() < hp0 && sim.pl.last_damage == "starve", format!("starving: health {hp0} -> {} ({})", sim.health(), sim.pl.last_damage));
    // (surv2) powder snow: the player sinks in (no collision without leather boots, fallDistance 0 as in the Java env),
    // is slowed, freezes to 140 ticks frozen, then takes freeze damage 1 every 40 ticks; the kit shovel breaks it at once
    {
        let powder = tables::t().default_of("powder_snow");
        let (px, pz) = (hut.stand_x, hut.stand_z);
        let top = hut.floor_y + 4;   // (on the roof: two cells of powder snow over the roof's top)
        let mut fy = top;
        while sim.w.get(geom::p(px, fy, pz)) != 0 { fy += 1; }
        for dy in 0..3 { sim.w.set_block(geom::p(px, fy + dy, pz), powder, world::F_CLIENTS); }
        sim.pl.food_level = 20; sim.pl.saturation = 0.0; sim.pl.health = 20.0;
        sim.admin_teleport(px as f64 + 0.5, (fy + 2) as f64 + 0.5, pz as f64 + 0.5);
        let mut frozen_at = 0;
        let hp0 = sim.health();
        for i in 0..400 { sim.tick(); if frozen_at == 0 && sim.pl.ticks_frozen >= 140 { frozen_at = i + 1; } }
        check(sim.y() < (fy + 1) as f64 && sim.y() >= fy as f64 - 1e-9, format!("sank into powder snow: feet at {:.3} (the powder snow from {fy})", sim.y()));
        check(frozen_at >= 140 && frozen_at <= 160 && sim.pl.ticks_frozen == 140, format!("fully frozen after {frozen_at} ticks (ticks_frozen {})", sim.pl.ticks_frozen));
        check(sim.health() < hp0 && sim.pl.last_damage == "freeze", format!("freezing: health {hp0} -> {} ({})", sim.health(), sim.pl.last_damage));
        let shovel = survival::item("netherite_shovel");
        sim.pl.inv[2] = world::Stack { item: shovel, count: 1 };
        sim.select_slot(2);
        sim.tick(); sim.tick();
        // (26.2: powder snow is in no mineable tag - the shovel is no faster than a hand: 1 / 0.25 / 30, 8 ticks; Nav.C_SNOW's
        // comment "instant with the kit's shovel" is the Java author's assumption, the game decides on both sides)
        check((sim.destroy_progress_of(powder) - 1.0 / 0.25 / 30.0).abs() < 1e-6, format!("powder snow with the kit shovel: progress {} a tick (hand speed, 8 ticks)", sim.destroy_progress_of(powder)));
        for dy in 0..3 { sim.w.set_block(geom::p(px, fy + dy, pz), 0, world::F_CLIENTS); }
        sim.pl.health = 20.0;
    }
    // (surv2) the walled hut (MCB_HUTNIGHT): while both doorway cells are shut the mob model's in-hut hit multipliers
    // (reach.<type>[0], or the legacy hit.hutmult) are hit.hutmult_walled (0 by default); a night in the walled hut with mobs takes no mob damage
    {
        let cells = [geom::p(hut.wx(2, 0), hut.floor_y, hut.wz(2, 0)), geom::p(hut.wx(2, 0), hut.floor_y + 1, hut.wz(2, 0))];
        let m = mobs::Mobs::new(&sim.w, 0, wseed, (hut.min_x, hut.floor_y - 1, hut.min_z, hut.max_x, hut.floor_y + 3, hut.max_z), "plains");
        sim.w.mobs = Some(Box::new(m));
        sim.w.hut_wall = Some((cells, 0.0, None));
        let mul = |sim: &mut sim::Sim| sim.w.mobs.as_mut().unwrap().hooks().1.iter().map(|v| **v).collect::<Vec<f64>>();
        let normal = mul(&mut sim);
        sim.admin_teleport(hut.wx(2, 1) as f64 + 0.5, hut.floor_y as f64, hut.wz(2, 1) as f64 + 0.5);
        sim.pl.food_level = 20; sim.pl.health = 20.0;
        let moss = tables::t().default_of("moss_block");
        for &q in &cells { sim.w.set_block(q, moss, world::F_CLIENTS); }
        sim.w.day_ticks = 13000; sim.w.update_sky_brightness();
        let mut dmg = 0.0f32;
        let mut seen = 0usize;
        for _ in 0..9000 { let h = sim.health(); sim.tick(); seen = seen.max(sim.hostiles_near(16.0) as usize); if sim.health() < h { dmg += h - sim.health(); } }
        let walled = mul(&mut sim);
        check(walled.iter().all(|&v| v == 0.0) && dmg == 0.0, format!("a night in the walled hut: in-hut hit multipliers {walled:?} (open: {normal:?}), mob damage {dmg}, up to {seen} hostiles near"));
        for &q in &cells { sim.w.set_block(q, 0, world::F_CLIENTS); }
        sim.tick();
        let open = mul(&mut sim);
        check(open == normal, format!("doorway open again: multipliers {open:?}"));
        sim.w.mobs = None;
    }
    println!("surv_check: {fails} failed");
    std::process::exit(if fails > 0 { 1 } else { 0 });
}
