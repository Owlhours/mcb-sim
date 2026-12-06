# NOTES-fluid (simsurv stage B, FLUID agent, branch surv-fluid)

Water / lava behaviour and the player in fluids, ported from the vanilla 26.2 sources. Everything is gated on
`World::survival` (the depot env never holds a fluid state); depot rows are unchanged.

## Fluid flow (`sim/src/rules/fluid.rs`)
- `fluid_of(state) -> Fl` = BlockState.getFluidState (LiquidBlock levels: 0 source, 1..7 flowing 8 - level, 8+
  falling 8; waterlogged blocks / kelp / seagrass / bubble columns: source water). `Fl::legacy_block` =
  createLegacyBlock. `height` (1 with the same fluid above, else amount / 9), `flow` (FlowingFluid.getFlow incl. the
  falling-water -6 pull next to solid faces).
- Fluid ticks: their own list (`World::schedule_fluid_tick`, `run_fluid_ticks`), keyed by exact Fluid type
  (water / flowing_water / lava / flowing_lava) like LevelTicks, run after the block ticks (ServerLevel.tick order),
  sub-tick order shared with the block ticks (monotonic: equivalent). `Sim::server_tick_body` runs them.
- FlowingFluid.tick / spread / spreadToSides / getSpread (EnumMap order N S W E) / getSlopeDistance / getNewLiquid
  (infinite water: 2 sources + solid or source below; lava conversion off) / isWaterHole / canPassThroughWall
  (Shapes.mergedFaceOccludes on the empty-context collision boxes) / canHoldAnyFluid / LiquidBlockContainer
  (SimpleWaterloggedBlock: placeLiquid only from a water source; double slabs, barriers, kelp, seagrass take none).
  Water: delay 5, drop-off 1, slope 4; lava (overworld): 30, 2, 2, getSpreadDelay's x4 with the level random
  (`w.level_rng`, approximated as all level-random draws are).
- spreadTo into a non-container: water drops the replaced block's loot (`World::drop_block` = Block.dropResources,
  e.g. flowers, grass), lava fizzes (no drop); lava flowing down into water makes stone.
- LiquidBlock hooks (`rules/mod.rs`): onPlace and neighborChanged -> shouldSpreadLiquid (lava touching water below /
  beside -> obsidian from a source, cobblestone from flowing; soul soil + blue ice -> basalt) then the fluid tick;
  updateShape: a source here or beside schedules the tick. Water-holding non-liquids schedule a water tick on every
  shape update (approximation: vanilla does it in nearly every branch of those blocks' updateShape).
  `World::react()` routes liquids / water-holding states to these (only those states: the depot never has them).
- `World::remove_block` / `destroy_block` leave the cell's fluid (Level.removeBlock / destroyBlock:
  fluidState.createLegacyBlock): breaking a waterlogged block, kelp, seagrass leaves a water source.
- Placement into source water waterlogs (`place::state_for_placement`: `WATERLOGGED = fluid at the clicked pos is
  Fluids.WATER`, a double slab never). Flowing water: not waterlogged (as vanilla).
- Ice (IceBlock.playerDestroy, in `Sim::destroy_block` after the drops): without silk touch (the kit axe, shovel and
  hoe have it, the pickaxe not) the ice turns into water when the block below blocks motion or is a liquid.
- MCB_SURV_MOAT (SurvivalRun): `SurvSite::load` writes the ring after `hut.build` with flags 2|16 like Java (the water's
  onPlace schedules its tick, so it spreads where the terrain beside it is lower), before snap0.

## Player in fluids (`sim/src/player.rs`)
- Entity.baseTick: `was_eye_in_water` = last tick's eyes (wasEyeInWater), then `update_fluid_interaction`
  (EntityFluidInteraction.update: box deflated 0.001, per fluid the highest surface above the feet, eyes in the eye
  column below the surface - no 0.111 offset in 26.2 -, the averaged current; fall distance reset in water; currents
  applied: water x0.014, lava x0.0023333), `update_swimming` (only while sprinting), fire (not in lava),
  fallDistance x0.5 in lava, firstTick (isInLava false in the first tick).
- Public: `in_fluid(&w, lava)` = isInWater / isInLava (cached: as of this tick's baseTick), `eye_in_water(&w)` =
  isEyeInFluid(WATER), `is_under_water()` = Entity.isUnderWater (wasEyeInWater && isInWater), `is_swimming()`,
  `water_height`, `lava_height`.
- LivingEntity.aiStep jump: jumpInLiquid +0.04 in water deeper than 0.4 or off the ground; in lava unless standing
  in shallow lava; jumpFromGround from the ground or shallow water.
- LivingEntity.travel -> travelInFluid: travelInWater (slow-down 0.8 / 0.9 sprinting, the kit boots' depth strider
  III = water_movement_efficiency 1.0 (3 x 0.33333334 clamped), halved off the ground: slow-down -> 0.546 / 0.673,
  speed -> getSpeed / 0.06; climbable + horizontal collision -> 0.2; y x0.8; getFluidFallingAdjustedMovement
  (-gravity/16, the -0.003 rule); jumpOutOfFluid (horizontal collision and Entity.isFree 0.6 higher: no collision and
  no liquid -> vy 0.3)); travelInLava (0.5, shallow: x0.8 y + falling adjustment; -gravity/4; jumpOutOfFluid).
- Player.travel swimming pitch steering; Player.getDesiredPose: SWIMMING while swimming (the 0.6 box).
- BotPlayer: crouching needs !isSwimming (and !sleeping), isSprintingPossible = food > 6 && !isInShallowWater,
  canStartSprinting allows moving slowly under water, isMovingSlowly = crouching || crawling (swimming pose out of
  water). Movement emission: in water the step counter advances (GameEvent.SWIM / sounds not modelled), no STEP
  vibration while swimming.
- Air (LivingEntity.baseTick, the world half's `tick_air`) is now driven by the tracker's eye state; mining's
  "eye in water" penalty (`Sim::destroy_progress_of`) too.

## Items (`sim/src/items.rs`)
- ItemEntity in fluids: both updateFluidInteraction calls of the tick (baseTick and after the move; non-player:
  normalised current x0.014), water deeper than 0.1: x0.99 and +5e-4 rising below 0.06 instead of gravity; lava x0.95
  (burning not modelled: counted as unmodelled).

## Checked
- `fluid_check` (src/bin/fluid_check.rs, needs MCB_WORK for the tables): 21 scenario checks against hand-computed
  vanilla results - channel flow levels 1..7 at ticks 5k and the 8th cell dry, infinite source, falling water over an
  edge and spreading at the bottom, lava + water (obsidian / cobblestone / stone), a dandelion washed away and dropped,
  waterlogged slab leaves water / spreads / placement waterlogs only in source water, sinking vy sequence exact, air
  -1/tick, jump-in-water first tick exact, bobbing at the surface, depth strider terminal speed, climbing out onto a
  bank level with the water cells' top, crossing a 2x2 moat, an item floating up. ALL PASS.
- Java trace e04823a55a9736241ddf (j0a, 7074 water ticks: the bot hopping along the bottom of a pond): by hand the
  player stream's per-tick dy matches the model exactly over hundreds of ticks (landing -> vy -0.005; jumpInLiquid
  +0.04 -> 0.035, 0.023, 0.0134, 0.00572, 0 (|v| < 0.003), -0.005, -0.009, -0.0122 ...; falling in: -0.23053 ->
  -0.18942 -> -0.15654 (x0.8 - 0.005)); walking on the bottom with depth strider converges to the land speed 0.2158.
- End to end (rebased on `survival` 626a90c with the BOT half): `mcsim surv` on the 43 j0a builds, without / with
  this branch: only e04823a5 (the one Java build with water: 7074 water ticks, drowned once) changes: water_ticks
  91 -> 2418 (Java 7074), under_ticks 2 -> 1893 (5628), min_air 299 -> -19 (-19), drown damage 0 -> 5.8 (27.5, a
  death). The sim's bot walks into the same pond (tick 14504 vs Java 14389, 2 cells away) and the per-tick hop
  pattern on its bottom (MCSIM_FLUIDLOG=2) is the Java trace's to the printed digits (dy 0.035 0.023 0.0134 0.00572 0
  -0.005 ... period 12 ticks). Verdicts vs Java unchanged elsewhere (31/43 same in this run, both binaries).
- Diagnostics: MCSIM_FLUIDLOG=1 prints the player's in/out-of-water transitions, =2 every tick in water.
- Depot: base (8a816fd) vs this branch on 16 builds (6 sv43 + 10 dev130): identical rows except the wall/cpu ms
  columns. place_check 0 of 139 failed, redstone_check 30/30, basic_check 65/66 (the pre-existing sign FAIL),
  surv_check 0 failed, `mcsim survsite` 43/43 identical.

## Not modelled / approximations
- Worldgen's pending fluid ticks: the traces show water appearing with no bot action near it (6704725e at tick 515
  j0a / 467 j0b, deep below the floor; 26e576ef at the trace region's bottom edge) - pending worldgen/post-processing
  ticks or changes outside the recorded region. The terrain snapshot has no pending ticks, so the sim never starts
  these flows.
- Bubble columns (making, ticking, pushing), lava's random tick (fire spread), concrete powder hardening in water,
  sponges, frosted ice, kelp/seagrass growth, campfire/candle extinguishing by placeLiquid, falling blocks' behaviour
  in water beyond what collisions give, lava burning item entities.
- Player: the splash effect's random draws (sound pitch, particles: the player's random, already Java-like only),
  swim sounds, GameEvent.SPLASH / SWIM, LocalPlayer.goDownInWater (BotPlayer never sneaks into it), bubble columns,
  dolphin's grace, flying. Shapes.block() identity read as "full cube collision shape at the cell".
- Lava flow uses the level random (x4 delay draw): Java's level random is drawn by other things too.

## For the integrator / BOT half
- survrun.rs (BOT's file, one line, own commit): under_ticks now counts `is_under_water()`.
- `SurvivalRun.tickStats`: water_ticks = `sim.pl.in_fluid(&sim.w, false)` (isInWater), under_ticks =
  `sim.pl.is_under_water()` (isUnderWater - NOT `eye_in_water`, which is isEyeInFluid), min_air = `sim.pl.air`.
  swim_dist: horizontal distance while in_fluid.
- Body.settle / surface (SWIM): `c.velocity().y` = `sim.pl.vel[1]`.
- MCB_SURV_MOAT is read in `SurvSite::load` (survival.rs, above `run`).
- Terrain copies for planning (`World::copy_cells`) carry no fluid ticks (fine: they are scratch).
