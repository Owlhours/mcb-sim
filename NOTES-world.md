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
