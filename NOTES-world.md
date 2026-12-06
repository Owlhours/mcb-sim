# NOTES-world (simsurv WORLD agent, branch surv-world)

## SurvSite::load (survival.rs, above `run`)
- `SurvSite::load(terrain, target, wseed)`: ox/oz = snapshot corner + reach (`survival::reach(target)`). The site itself
  (SurvivalSite.pick) needs the world generator: take `site_x`/`site_z` from the Java row and build the path with
  `survival::terrain_path(dir, wseed, site_x, site_z, &target)` (or `terrain_candidates(dir, wseed, &target)` lists files
  of the right size). `biome` and `site_tries` cannot be computed in the sim (worldgen): copy them from the Java row.
- World: `World::from_terrain` (world.rs): absolute coords, `World::terrain = true`, no virtual ground. Outside the box:
  stone below, air above, beside = nearest column of the box (clamped). The world is extended upward with air to
  `oy + sy + 24` (the snapshot only reaches 40 above the highest ground). `w.survival = true` is set by load.
  `World::copy_cells()` makes a scratch copy that keeps the outside rule (bot/builder.rs `power_waits` builds one by
  hand with `World::new(..)` + `cells.clone()`: with a terrain world that gives virtual ground outside - BOT should use
  `copy_cells()` instead).
- Hut: `Hut::plan/build/fill` exact (block states, chest types/facing, door, red bed, wall torches, glowstone);
  `hut.fill(w, &site.stacks)` refills (for resets after `site.restore_snap0(w)`). Kit chest = last chest, slot order
  armour(4) tools(6: pickaxe axe shovel hoe shears sword) golden_carrot 64, cooked_beef 64 (+ xp bottles in b with
  MCB_SURV_BREAKABLE). `site.containers` = all chests but the kit chest, with ClientRun.findAccess (oy = hut.floor_y).
- snap0 = (x0, y0, z0, nx, ny, nz, ids) in Java Snapshot order (y, z, x; x fastest). `restore_snap0` = Snapshot.restore
  (setBlock 2|16: on_place runs, no neighbour/shape updates, block entities of changed cells dropped).
- Not modelled: `env.busy(20)` after Hut.build (20 server ticks: random ticks could e.g. turn grass under the planks to
  dirt before snap0), the 20 ticks after a TerrainCache restore, the worldgen block entities (terrain chests have no
  contents), worldgen entities (removed in Java too).
- Kit items appended to data/items.tsv (after the block items, so no existing item id moves): netherite armour,
  tools, shears, golden_carrot, cooked_beef, experience_bottle. Item ids are mcsim's (block order), not Java's
  registry ids: any bot logic that orders by item id may differ from Java.
- Check: `mcsim survsite /work/rows/survival/j0a/s0.*.tsv` (subcommand `survsite` in main.rs, code in survival.rs
  `survsite_main`). Result 2026-12-06: 39/39 rows identical (site_x site_z floor_y relief holes terrain_in_box
  tree_in_box water_in_box hut_chests hut_side), and hut min/max/bed identical to the 39 traces' `survival.hut`.
  Later (43 rows): 43/43 identical. And the whole set-up world in the grid area (terrain + hut, every block state) vs the
  traces' `world_initial` stream (tick 0): `mcsim survsite --dump DIR rows...` then
  `python3 sim-rs/tools/cmp_world_initial.py DIR /work/tr/j0a`: 43 builds, 2.2M cells, 63 differing cells, all in one
  build and all cave_air (sim) vs air (trace): identical for every purpose. (So `env.busy(20)` and the restore ticks
  changed nothing in the grid areas of these builds.)

## Survival world rules (`World::survival` on; all gated on it - the depot env is unchanged)
Call order the run (BOT) should use, mirroring SurvivalRun after `hut.fill`:
1. `survival::start_world(&mut site.world, wseed, seed)` (clock = MCB_SURV_TIME or 1000, clear weather for
   `SplittableRandom(wseed*31+seed).nextInt(12000,180000)` ticks - checked against Java's SplittableRandom -, drops on).
2. `Sim::new(world, hut.stand_x + 0.5, hut.floor_y, hut.stand_z + 0.5)`; `sim.pl.respawn = Some(bed_head)`.
3. `survival::give_kit(&mut sim.pl)` (armour worn in `pl.armor` [head, chest, legs, feet], tools 35..30, carrots 29,
   steak 28), then `survival::detrand_reset(&mut sim, seed ^ wseed)` (level random, randValue, player random, drop random).
Things the bot half reads/calls:
- `sim.food()`, `health()`, `dead()`, `day_time()` (day_ticks % 24000), `thunder()` (= Level.isThundering: thunder x rain
  level > 0.9), `sleeping()`, `using_item()`, `allow_item_use(on)`.
- `sim.w.is_dark_outside()` (night_ticks), `sim.w.is_raining()` (rain_ticks), `sim.pl.in_fluid(&w, false)` (isInWater:
  water_ticks), `sim.pl.eye_in_water(&w)` (isUnderWater-ish: under_ticks), `sim.pl.air` (min_air).
- `sim.pl.last_damage`: the damage type name of the last hurt ("in_wall", "freeze", "drown", "starve", "lava", "on_fire",
  "cactus", "hot_floor", "campfire", "sweet_berry_bush") for death_causes / damage_by (health deltas as Java's tickStats).
- `sim.pl.equip_armor()` (SurvivalRun.equipArmor), `sim.pl.armor` / `offhand` for carriedAll.
- Revive (SurvivalRun.revive) is the run's: set `pl.died=false, removed=false, death_time=0, health=20, food_level=20,
  saturation=5, air=300, fire_ticks=0, fall_distance=0, vel=0`, `sim.admin_teleport(..)`.
- Reset: `site.restore_snap0(&mut w)`, `site.hut.fill(&mut w, &site.stacks)`, remove `w.items` within 40 of the grid centre,
  clear `pl.inv/armor/offhand`, `give_kit`, teleport, health/food full.
- Eating: with `allow_item_use(true)` a use click that hits no block uses the held stack (food below 20 -> 32 ticks of
  use, then nutrition/saturation added and one taken). Letting go of use (hold_use false) releases (stops eating).
  `continue_attack` is skipped while using, `hold_use` does not restart use while using (BotClient).
- Beds: a use click on the bed (head or foot) with survival on -> Player.startSleepInBed checks (dark outside, within 3/2/3
  of head or foot, two free cells above, sets `pl.respawn`). The night skip happens in the next server tick after the
  sleep counter reached 100: day_ticks -> next multiple of 24000, the player stands up (BedBlock.findStandUpPosition),
  rain/thunder reset if raining. MCB_SURV_NOSKIP: never skips.
- Mining: `Sim::destroy_progress_of` uses the held kit tool (netherite speed 9 on its mineable tag, shears 15/5/2,
  efficiency +26 via `pl.mining_eff` which updates in the player tick - so one tick late after a slot change, as
  LivingEntity.detectEquipmentUpdates - , correct tool -> /30 else /100, off ground /5, eye in water without the kit
  helmet x0.2). Drops: `data/drops_kit.tsv` per tool (tools/gen_kit_drops.py from the 26.2 loot tables);
  ClientRun/SurvivalRun's `clearable` bt formula is the bot's.
- `rules::survival::{tool_of, held_tool, tool_speed, tool_correct, has_correct_tool, KIT...}` for the bot's TOOLS logic.

### Important finding: no fall damage in the Java survival env
BotPlayer is a ServerPlayer (client-authoritative), so Entity.move never calls checkFallDamage for it; only with
MCB_HARNESS_FALLS (BotPlayer.aiStep -> doCheckFallDamage) are falls counted. The j0a traces' switches have no
MCB_HARNESS_FALLS, so in Java the bot never takes fall damage and fallDistance stays 0 (maybeBackOffFromEdge's
isAboveGround with fallDistance 0, as the sim already does). The sim does the same (no fall damage). With MCB_HARNESS_FALLS (`pl.harness_falls`, read
from the environment) the port of doCheckFallDamage runs (fallDistance, fallOn modifiers of hay/honey/bed/slime/powder
snow, water and climbables reset it, floor(fd - 3) x modifier, then armour/feather falling: a 10-block fall = 1.4). Feather falling / protection numbers are in
`rules::survival::after_armor_and_enchantments` for when it is.
Also: ServerPlayer.checkMovementStatistics runs only from movement packets, which BotPlayer never sends: sprinting /
swimming cost no exhaustion in Java. Exhaustion sources: jumps (0.05 / 0.2 sprint-jump), breaking with the right tool
(0.005), damage types' exhaustion, natural regen (6 per heart / saturation spent).

### Checked against Java
- Darkness: with the clock ticking before the level's sky update, dark = day time 12523..23477 (clear weather). Java rows
  agree exactly: 6b5b6c99 (29536 ticks, no sleep) night_ticks 10955 = 23477 - 12523 + 1; 581529a3 (15666 ticks)
  night_ticks 4147 = (1003 + 15666) - 12523 + 1 (start 1000 + the 3 warm-up ticks).
- Clock: the traces' `world` stream has daytime 1004 at run tick 1 (1000 + 3 warm-up + 1): one clock tick per server tick.
- Weather start: SplittableRandom(31000).nextInt(12000, 180000) = 67693 (jshell) = the sim's (unit test).

### Exactness / approximations
- Exact by construction: FoodData (hard), regen, starvation, eating ticks and values, damage reduction (netherite 3/8/6/3,
  toughness 3, protection IV x4, feather falling IV on boots, clamp 20 -> x0.2 at most), mining speed, the sky
  light/darkness curve (Timelines keyframes + weather alpha blend), weather counters while clear, sleep counter,
  night-skip time jump.
- Approximated: the level random (weather draws after the first clear stretch: Java's level random is also drawn by the
  spawning-chunk shuffle every tick and by random ticks); the player random (respiration air keeps, death-drop throws:
  Java also draws it for sounds); the random-tick positions (Java's randValue LCG is reset by DETRAND, but Java advances
  it only for sections holding randomly ticking blocks and in the chunk map's order - the sim visits every section of
  the world box in its own order); the clock tick placement (assumed before the level tick: MinecraftServer source not
  in the decompiled tree); fluids: no fluid physics/pushing (stage B) - only isInWater/eye-in-water tests for air,
  extinguishing, the lava hurt (4, armour+protection apply) and 15 s of fire (on_fire 1 / 20 ticks, bypasses armour).
- Random ticks modelled: leaf decay (persistent=false, distance 7 -> drop + remove; the distance updates after logs are
  broken were already ported: LeavesBlock updateShape/tick), grass/mycelium -> dirt under a light-blocking full cube.
  Not modelled: grass spread, snow/ice melt and snow accumulation in rain, crops/saplings/vines growth, lightning.
- Kit drops: random loot (fortune on ores, leaves' saplings/sticks/apples with non-shears tools, seeds from grass) is
  flagged and counts as `unmodelled`; the count written is the deterministic base.
- Death: everything carried (36 slots, offhand, armour feet..head) thrown as item entities (pickup delay 40) when drops
  are on (always in survival).
- `surv_check <rows.tsv>` (src/bin/surv_check.rs): scenario checks on a real site - stands on the hut floor, clock,
  pickaxe speed, eating 2 steaks, sleeping through the night (wakes at day time 0), 2000 idle ticks with random ticks
  (~0.1 ms/tick), a 10-block fall with MCB_HARNESS_FALLS, starving to 10. All PASS.
- Not modelled: sweet berry bush / cactus contact are; magma, campfire, in_wall, freeze existed. Not: drowning in a
  bubble column edge cases, fire from fire blocks (in_fire), suffocation in the sleeping pose, absorption, effects.
- Items: non-block items appended to data/items.tsv (kit + drop items like coal, flint, stick, snowball...). The depot
  hand-drop list (`Drops::items`) still ignores non-block items (as before); survival uses `Drops::full`.

### Depot check
`base/` (not committed) holds mcsim built from aa6ce30 and its rows on 16 builds (6 of sv43 + 10 of dev130):
current rows identical except wall/cpu ms columns; capped env (MCSIM_CAP=256,64) identical on 5; place_check 0 FAIL,
redstone_check 30/30, basic_check 65/66 (the one FAIL, "sign: ... opens the editor", fails the same with the main tree's
/work/target/release/basic_check: pre-existing).
