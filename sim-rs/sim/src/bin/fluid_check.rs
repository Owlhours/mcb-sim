//! (survival, stage B) Scenario checks of fluids against hand-computed vanilla 26.2 behaviour: `fluid_check`.
//! A small synthetic survival world (stone floor at y 0..3); each case builds its pools with raw writes (as
//! Level.setBlock 2|16 would, then a real update where vanilla would get one) and checks flow levels / timings,
//! the hardening of lava, water destroying plants, waterlogged blocks, and the player in water: sinking, rising with
//! jump held, air, depth strider, climbing out onto a bank, swimming across a moat. Prints PASS/FAIL lines.
use mcsim::*;
use mcsim::geom::*;
use mcsim::tables::*;
use mcsim::world::{World, F_ALL};

fn st(name: &str) -> u16 { t().default_of(name) }
fn water(level: u8) -> u16 { with(st("water"), props::P_LEVEL, level) }
fn lava(level: u8) -> u16 { with(st("lava"), props::P_LEVEL, level) }

/// a 32 x 16 x 32 survival world: stone at y 0..3 (top y = 3), air above
fn world() -> World {
    let mut w = World::new(-16, 0, -16, 32, 16, 32, 3, 319);
    w.survival = true;
    w.drops_on = true;
    for y in 0..=3 { for z in -16..16 { for x in -16..16 { w.put_raw(p(x, y, z), st("stone")); } } }
    w
}
/// a sim with the player far away (x -12) on the floor
fn sim_of(w: World) -> sim::Sim { sim::Sim::new(w, -12.5, 4.0, -12.5) }
fn name(s: u16) -> String { t().name(s).to_string() + &get(s, props::P_LEVEL).map(|l| format!("[{l}]")).unwrap_or_default() }

fn main() {
    tables::init(&paths::reference(), &paths::data());
    let mut fails = 0;
    let mut check = |ok: bool, what: String| { println!("{}  {what}", if ok { "PASS" } else { "FAIL" }); if !ok { fails += 1; } };

    // ---- 1. a source behind a dam in a 1-wide channel (walls z = -1 and 1): breaking the dam lets it flow one cell
    // per 5 ticks, levels 1..7, the 8th cell stays dry (water drop-off 1)
    {
        let mut w = world();
        for x in 0..12 { w.put_raw(p(x, 4, -1), st("stone")); w.put_raw(p(x, 4, 1), st("stone")); }
        w.put_raw(p(-1, 4, 0), st("stone"));
        w.put_raw(p(0, 4, 0), water(0));
        w.put_raw(p(1, 4, 0), st("stone"));
        let mut s = sim_of(w);
        s.tick();
        s.w.remove_block(p(1, 4, 0), false);
        let mut first = [0i64; 10];
        for t in 1..=60 { s.tick(); for k in 1..10 { if first[k] == 0 && s.w.get(p(k as i32, 4, 0)) != 0 { first[k] = t; } } }
        let lv: Vec<String> = (1..10).map(|k| name(s.w.get(p(k, 4, 0)))).collect();
        let want: Vec<String> = (1..8).map(|k| name(water(k as u8))).chain(["air".to_string(), "air".to_string()]).collect();
        check(lv == want, format!("channel levels after 60 ticks: {lv:?}"));
        check(first[1..8] == [5, 10, 15, 20, 25, 30, 35], format!("water reaches cell k at tick 5k: {:?}", &first[1..8]));
    }
    // ---- 2. infinite water: two sources with a gap on a solid floor; the gap (flowing first) becomes a source
    {
        let mut w = world();
        for x in -1..4 { w.put_raw(p(x, 4, -1), st("stone")); w.put_raw(p(x, 4, 1), st("stone")); }
        w.put_raw(p(-1, 4, 0), st("stone")); w.put_raw(p(3, 4, 0), st("stone"));
        w.put_raw(p(0, 4, 0), water(0)); w.put_raw(p(2, 4, 0), water(0));
        w.put_raw(p(1, 4, 0), st("dirt"));
        let mut s = sim_of(w);
        s.tick();
        s.w.remove_block(p(1, 4, 0), false);
        for _ in 0..5 { s.tick(); }
        check(s.w.get(p(1, 4, 0)) == water(0), format!("gap between two sources after 5 ticks: {} (a new source)", name(s.w.get(p(1, 4, 0)))));
    }
    // ---- 3. a source on a ledge: opening the side lets it fall: falling water (level 8+) down the face, spreading at
    // the bottom
    {
        let mut w = world();
        // ledge: stone column x 0..1 up to y 6; source at (0, 7, 0) walled except +x; below +x a drop to the floor (y 4)
        for y in 4..=6 { w.put_raw(p(0, y, 0), st("stone")); }
        w.put_raw(p(0, 7, 0), water(0));
        for (dx, dz) in [(-1, 0), (0, -1), (0, 1)] { w.put_raw(p(dx, 7, dz), st("stone")); }
        w.put_raw(p(1, 7, 0), st("dirt"));
        w.put_raw(p(1, 6, 0), 0);
        let mut s = sim_of(w);
        s.tick();
        s.w.remove_block(p(1, 7, 0), false);
        for _ in 0..40 { s.tick(); }
        let col: Vec<String> = (4..=7).rev().map(|y| name(s.w.get(p(1, y, 0)))).collect();
        // (1,7) level 1 (beside the source), (1,6..4) falling (level 9: 8 - 7 + 8 for amount... falling = 8 + 0)
        check(s.w.get(p(1, 7, 0)) == water(1) && (4..=6).all(|y| s.w.get(p(1, y, 0)) == water(8)), format!("water over the edge, (1,7..4): {col:?} (1 then falling 8)"));
        check(s.w.get(p(2, 4, 0)) == water(1), format!("at the bottom it spreads: (2,4,0) = {} (falling water spreads at 7 = level 1)", name(s.w.get(p(2, 4, 0)))));
    }
    // ---- 4. lava meets water: lava source beside water -> obsidian; flowing lava beside water -> cobblestone;
    // flowing lava falling onto water -> stone
    {
        let mut w = world();
        w.put_raw(p(0, 4, 0), lava(0));
        w.put_raw(p(5, 4, 0), lava(2));
        w.put_raw(p(10, 5, 0), lava(0));
        w.put_raw(p(10, 4, 0), st("dirt"));
        let mut s = sim_of(w);
        s.tick();
        s.w.set_block(p(1, 4, 0), water(0), F_ALL);
        s.w.set_block(p(6, 4, 0), water(0), F_ALL);
        // water under a lava source: the lava's own spreading downwards hits water -> stone at the water's cell
        for (dx, dz) in [(-1, 0), (1, 0), (0, -1), (0, 1)] { s.w.put_raw(p(10 + dx, 5, dz), st("stone")); }
        s.w.set_block(p(10, 4, 0), water(0), 2);
        s.w.neighbor_changed(p(10, 5, 0), 0);
        for _ in 0..40 { s.tick(); }
        check(s.w.get(p(0, 4, 0)) == st("obsidian"), format!("lava source beside water: {}", name(s.w.get(p(0, 4, 0)))));
        check(s.w.get(p(5, 4, 0)) == st("cobblestone"), format!("flowing lava beside water: {}", name(s.w.get(p(5, 4, 0)))));
        check(s.w.get(p(10, 4, 0)) == st("stone") || s.w.get(p(10, 5, 0)) == st("obsidian"), format!("lava over water: lava cell {}, water cell {}", name(s.w.get(p(10, 5, 0))), name(s.w.get(p(10, 4, 0)))));
    }
    // ---- 5. water flowing over a plant destroys it and drops its loot (a dandelion drops itself)
    {
        let mut w = world();
        w.put_raw(p(0, 4, 0), water(0));
        w.put_raw(p(1, 3, 0), st("grass_block"));
        w.put_raw(p(1, 4, 0), st("dandelion"));
        for (dx, dz) in [(-1, 0), (0, -1), (0, 1), (1, -1), (1, 1), (2, 0)] { w.put_raw(p(dx, 4, dz), st("stone")); }
        let mut s = sim_of(w);
        s.tick();
        s.w.neighbor_changed(p(0, 4, 0), 0);
        for _ in 0..6 { s.tick(); }
        let items: Vec<String> = s.w.items.iter().filter(|e| !e.removed).map(|e| format!("{}x{}", t().item_by_name.iter().find(|(_, &v)| v == e.item).map(|(k, _)| k.clone()).unwrap_or_default(), e.count)).collect();
        check(s.w.get(p(1, 4, 0)) == water(1) && items.iter().any(|i| i.starts_with("dandelion")), format!("dandelion washed away: cell {}, items {items:?}", name(s.w.get(p(1, 4, 0)))));
    }
    // ---- 6. waterlogged blocks: removing a waterlogged slab leaves a source; a waterlogged slab feeds an opened cell
    {
        let mut w = world();
        let slab = with(st("oak_slab"), props::P_WATERLOGGED, props::V_TRUE);
        w.put_raw(p(0, 4, 0), slab);
        w.put_raw(p(3, 4, 0), slab);
        w.put_raw(p(4, 4, 0), st("dirt"));
        for (dx, dz) in [(5, 0), (4, -1), (4, 1)] { w.put_raw(p(dx, 4, dz), st("stone")); }
        let mut s = sim_of(w);
        s.tick();
        s.w.remove_block(p(0, 4, 0), false);
        check(s.w.get(p(0, 4, 0)) == water(0), format!("broken waterlogged slab leaves {}", name(s.w.get(p(0, 4, 0)))));
        s.w.remove_block(p(4, 4, 0), false);
        for _ in 0..5 { s.tick(); }
        check(s.w.get(p(4, 4, 0)) == water(1), format!("waterlogged slab spreads into the opened cell: {}", name(s.w.get(p(4, 4, 0)))));
        // placement into source water waterlogs (the clicked cell is the water: replaced)
        let c = rules::PlaceCtx { item: *t().item_by_name.get("oak_slab").unwrap(), hit_pos: p(4, 3, 0), face: UP, hit: [4.5, 4.0, 0.5], inside: false, yaw: 0.0, pitch: 90.0, sneak: false, player_pos: [-12.5, 4.0, -12.5], replace_clicked: false }.resolve(&s.w);
        let pl = rules::predict_place(&s.w, &c);
        let at = p(0, 4, 0);
        let c2 = rules::PlaceCtx { hit_pos: at.below(), hit: [0.5, 4.0, 0.5], ..c.clone() }.resolve(&s.w);
        let pl2 = rules::predict_place(&s.w, &c2);
        check(pl2.map(|(q, st2)| q == at && is_true(st2, props::P_WATERLOGGED)).unwrap_or(false) && pl.map(|(_, st1)| !is_true(st1, props::P_WATERLOGGED)).unwrap_or(false),
            format!("a slab placed into source water is waterlogged ({:?}), into flowing water not ({:?})", pl2.map(|x| name(x.1)), pl.map(|x| name(x.1))));
    }
    // ---- 7. the player in still water (a 6 x 6 pool, 6 deep: floor y 3, water y 4..9)
    let pool = || {
        let mut w = world();
        for y in 4..=9 { for z in -8..8 { for x in -8..8 { w.put_raw(p(x, y, z), st("stone")); } } }
        for y in 4..=9 { for z in -3..3 { for x in -3..3 { w.put_raw(p(x, y, z), water(0)); } } }
        w
    };
    {
        // sinking with no input from rest at y 6: v' = 0.8 v - 0.005 (gravity / 16; no depth strider), -> -0.025
        let mut s = sim::Sim::new(pool(), 0.5, 6.0, 0.5);
        s.tick();
        let mut vs = Vec::new();
        for _ in 0..6 { s.tick(); vs.push(s.pl.vel[1]); }
        let mut v = 0.0f64; let mut want = Vec::new();
        // tick 1 above already ran: v = -0.005 from rest
        v = (v * 0.8f32 as f64) - 0.005;
        for _ in 0..6 { if v.abs() < 0.003 { v = 0.0; } v = v * 0.8f32 as f64 - 0.005; want.push(v); }
        let ok = vs.iter().zip(&want).all(|(a, b)| (a - b).abs() < 1e-12);
        check(ok && s.pl.in_fluid(&s.w, false), format!("sinking: vy {:?} (want {:?})", vs.iter().map(|v| format!("{v:.6}")).collect::<Vec<_>>(), want.iter().map(|v| format!("{v:.6}")).collect::<Vec<_>>()));
        // air: the eyes under water lose 1 a tick (no respiration)
        let a0 = s.pl.air;
        for _ in 0..10 { s.tick(); }
        check(a0 - s.pl.air == 10 && s.pl.eye_in_water(&s.w) && s.pl.is_under_water(), format!("air {} -> {} in 10 ticks under water", a0, s.pl.air));
    }
    {
        // rising with jump held from rest at y 5: v' = 0.8 (v + 0.04) - 0.005 while not falling; settles bobbing at the
        // surface (water top y 10): the feet stay near 10 - 1.62 + ... (eye height 1.62, jump threshold 0.4)
        let mut s = sim::Sim::new(pool(), 0.5, 5.0, 0.5);
        s.tick();
        let v0 = s.pl.vel[1];
        s.keys(false, false, false, false, true, false, false);
        s.tick();
        let v1 = s.pl.vel[1];
        // (not falling after the +0.04: no -0.003 rule)
        let want1 = (v0 + 0.04f32 as f64) * 0.8f32 as f64 - 0.005;
        check((v1 - want1).abs() < 1e-12, format!("first tick of jump in water: vy {v1:.6} (want {want1:.6})"));
        let (mut lo, mut hi) = (f64::MAX, f64::MIN);
        for i in 0..200 { s.tick(); if i >= 120 { lo = lo.min(s.y()); hi = hi.max(s.y()); } }
        check(lo > 9.0 && hi < 10.5 && s.pl.air == 300, format!("bobs at the surface (top 9.889) with jump held: feet {lo:.3}..{hi:.3}, air {}", s.pl.air));
    }
    {
        // depth strider III (kit boots): swimming off the ground, forward: v' = 0.673 (v + 0.06 x 0.98) -> 0.1209
        let mut s = sim::Sim::new(pool(), -2.5, 7.0, 0.5);
        s.pl.armor[rules::survival::FEET] = world::Stack { item: survival::item("netherite_boots"), count: 1 };
        s.look(-90.0, 0.0);
        s.tick();
        s.keys(true, false, false, false, true, false, false);
        let mut vmax = 0.0f64;
        for _ in 0..12 { s.tick(); vmax = vmax.max(s.pl.vel[0]); }
        let slow = 0.8f32 + (0.54600006f32 - 0.8f32) * 0.5f32;
        let sp = (0.02f32 + (0.1f32 - 0.02f32) * 0.5f32) as f64 * 0.98f32 as f64;
        let term = sp * slow as f64 / (1.0 - slow as f64);
        check((vmax - term).abs() < 0.01, format!("swim speed with depth strider III: vx up to {vmax:.4} (terminal {term:.4})"));
    }
    // ---- 8. out of the water onto a bank whose top is level with the top of the water cells (Grid: a stand one up
    // from the swim cell), forward + jump: climbs out
    {
        let mut w = pool();
        // the pool's water cells up to y 9 (surface 9.889); the bank: stone up to y 9 for x >= 3 (the pool wall)
        for z in -8..8 { for x in 3..8 { w.put_raw(p(x, 10, z), 0); } }
        let mut s = sim::Sim::new(w, 0.5, 8.5, 0.5);
        s.look(-90.0, 0.0);
        s.tick();
        s.keys(true, false, false, false, true, false, false);
        let mut out = 0;
        for i in 0..200 { s.tick(); if s.on_ground() && s.y() >= 10.0 - 1e-9 && s.x() > 3.3 { out = i + 1; break; } }
        check(out > 0, format!("climbs out onto the bank 1 above the water after {out} ticks (pos {:.2} {:.2})", s.x(), s.y()));
    }
    // ---- 9. a 2-wide 2-deep moat between two banks level with the water surface: forward + jump crosses it
    {
        let mut w = world();
        for z in -8..8 { for x in -8..8 { w.put_raw(p(x, 4, z), st("stone")); w.put_raw(p(x, 5, z), st("stone")); } }
        for z in -8..8 { for x in 0..2 { w.put_raw(p(x, 4, z), water(0)); w.put_raw(p(x, 5, z), water(0)); } }
        let mut s = sim::Sim::new(w, 0.5, 4.5, 0.5);
        s.pl.armor[rules::survival::FEET] = world::Stack { item: survival::item("netherite_boots"), count: 1 };
        s.look(-90.0, 0.0);
        s.tick();
        s.keys(true, false, false, false, true, false, false);
        let (mut wet, mut done, mut min_air) = (0, 0, 300);
        for i in 0..200 { s.tick(); if s.pl.in_fluid(&s.w, false) { wet += 1; } min_air = min_air.min(s.pl.air); if s.on_ground() && s.x() > 2.5 && s.y() >= 6.0 - 1e-9 { done = i + 1; break; } }
        check(done > 0 && wet > 0 && min_air == 300, format!("crosses the moat in {done} ticks ({wet} in water, min air {min_air})"));
    }
    // ---- 10. an item dropped at the bottom of the pool floats up (x0.99, +5e-4 a tick below 0.06) to the surface
    {
        let mut s = sim::Sim::new(pool(), -12.5, 10.0, -12.5);
        s.w.drop_block(p(0, 4, 0), st("dandelion"));
        let y0 = s.w.items[0].pos[1];
        let (mut lo, mut hi) = (f64::MAX, f64::MIN);
        for i in 0..400 { s.tick(); if i >= 200 { let y = s.w.items[0].pos[1]; lo = lo.min(y); hi = hi.max(y); } }
        // (it overshoots, falls back under gravity once less than 0.1 deep and bobs, damped only by the 0.98 drag)
        check(y0 < 5.0 && lo > 6.0 && hi > 9.3 && hi < 10.2, format!("an item in water rises from y {y0:.2} and bobs at the surface (9.889): {lo:.2}..{hi:.2} over ticks 200..400"));
    }
    println!("{}", if fails == 0 { "ALL PASS".to_string() } else { format!("{fails} FAIL") });
    std::process::exit(if fails == 0 { 0 } else { 1 });
}
