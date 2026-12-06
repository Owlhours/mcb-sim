# NOTES-rt (simsurv RT agent, branch surv-rt on `survival` 4d5e77b)

## What changed
- `sim/src/rules/randomtick.rs` (new; the old random-tick code of rules/survival.rs moved here and grew):
  - **Which sections tick**: LevelChunkSection.isRandomlyTicking: per section the count of randomly ticking states
    (block or fluid: lava), kept by `World::set_block` / `put_raw` (`World::rt`, None outside survival worlds - the
    depot env never touches it). Level.randValue advances 3x per *ticking* section only, as in Java (before: every
    section of the box). Leaves tick only while decaying (distance 7, not persistent), crops / cocoa / berries /
    plant heads / bamboo only below their max age / stage, as their isRandomlyTicking.
  - **Modelled random ticks** (vanilla 26.2 statement by statement): LeavesBlock decay; SpreadingSnowyBlock (grass
    block, mycelium: canStayAlive with getLightDampeningInto - dies under solid-render blocks and under blocks whose
    occlusion shape covers the bottom face (bottom slabs, stairs, snow layers > 1, farmland, paths ...), not under a top
    slab / glass / leaves; spreads with light >= 9 above it, 4 tries in -1..1 x -3..1 x -1..1, canPropagate);
    FarmlandBlock (isNearWater 9x2x9, isRainingAt with the site biome's precipitation, moisture 7..0 then dirt unless a
    crop is above; turnToDirt game event); VineBlock (all branches, canSpread, copyRandomFaces); BambooStalkBlock /
    BambooSaplingBlock (growBamboo with leaves and stage); CropBlock + beetroots (getGrowthSpeed); StemBlock (fruit);
    CocoaBlock; SweetBerryBushBlock; NetherWartBlock; SugarCaneBlock; CactusBlock (flower); GrowingPlantHeadBlock
    (kelp 0.14, weeping / twisting / cave vines 0.1, cave vine berries); SnowLayerBlock / IceBlock melting by block
    light; SaplingBlock stage 0 -> 1 (stage 1 -> tree: `unmodelled`).
  - **Light** (`World::light_at_least(q, need, darken, sky)`): a threshold test of max(sky - darken, block). Sky: a
    per-column "lowest cell with direct sky" map (light 15 there and above), then a breadth-first search of depth
    15 - need with the engine's cost max(1, dampening) (leaves / water cost 1 but stop direct sky) and face
    occlusion of the shape-occluding blocks (useShapeForLightOcclusion: slabs, stairs, snow layers, farmland, paths,
    daylight detector, lectern ...). Block light: emitters (tables `light`) per section, same search. Dampening:
    15 for solid render (full outline and not a noOcclusion block: leaves, glass, ice, slime, honey, grates, shulker
    boxes, ...), 0 when skylight passes down (non-full shape without fluid, TransparentBlock glass, barrier), else 1.
    Unit tests in the module (light, grass/farmland/vines). Approximation for exotic blocks (no state table of
    lightDampening/canOcclude is available).
- `world.rs`: `rt` field + the hook in `set_block_limit` / `put_raw` (two lines). `survrun.rs`: `randomtick::start`
  with the biome, stat box = grid, `MCSIM_RTSTAT=1` prints the random ticks' changes in the grid. `main.rs`: `mcsim
  surv` writes `MCSIM_PROF` samples.
- Not modelled (count as ticking for the section choice only): lava fire, mushrooms spreading, copper weathering,
  redstone ore, nylium, chorus, pitcher / torchflower crops, eggs, dripstone, amethyst, eyeblossoms.
  tickPrecipitation (snow accumulation / water freezing in cold biomes while raining, cauldrons) and its level random
  draws are left out (no water->ice or air->snow in any j0a/j0b trace). Farmland trampling needs fall damage, which
  the Java BotPlayer never takes. pushEntitiesUp on farmland -> dirt is not done.
- Positions cannot be Java's: Java visits the chunk map's chunks (more than the snapshot box) in its own order, and its
  level random is also drawn by spawning and precipitation.

## Results (43 builds of /work/w/sv43.txt, stage-A switches)
Same verdict, before (survival 4d5e77b) -> after (this branch):
- vs j0a 38/43 -> 41/43; vs j0b 37/43 -> 40/43; vs j0c 37/43 -> 40/43 (j0b vs j0c themselves: 40/42).
- The four "out of stock" builds (146dacee 214a4706 95ff4e4f 980ebf18) agree now on every rung.
- Churn in the grid (sim RTSTAT vs the Java traces' `blocks` with cause env; base/rtcmp.py, base/jstat.py, not
  committed), totals over 43 builds: grass dying 2305 vs 2241 (j0b) / 2260 (j0c); grass spreading 2326 vs 2232 / 2251;
  farmland -> dirt 51 vs 60 / 60; vines 1298 vs 1035 / 959; crops 54 vs 59 / 52. Per build mostly within noise.
- Remaining disagreements:
  - 3bc731b4: target grass_block under cobblestone (dies in Java and sim). A race between the bot and grass dying:
    Java fails on all 3 rungs (missing 6/6/10, out of stock); the sim passes at seed 0 (1464 ticks, grid grass deaths
    0) and fails on 2 of seeds 1..6 (missing 7, 5). The Java bot is slower here (2178-2246 ticks vs 1460-1830).
  - 8e4b187c: grass dying under blocks again; Java j0a passes (missing 15), j0b/j0c fail (27-29, out of stock). Sim
    passes with 12 missing. Java's own verdict differs between rungs.
  - e04823a5 (stage B: water/drowning): sim fails like j0a/j0c, j0b passes. d5b7fc0a: only j0c fails (Java variance).
  - 98b3ec71 ("no way to place" 544 in j0a): j0b and j0c pass with ~170 skips, as the sim (164): j0a was the outlier.

## Speed (rows identical before/after each speed commit; checked on all 43)
- ticking sections only (part of the fidelity commit): about 2x on these builds.
- bits per section of which cells tick (a miss does not read the large cells array), light answers cached per
  (position, need, darken, sky) until a section within reach 15 - need changes light (dampening / occlusion /
  emission / direct sky): another ~1.5x.
- Bench (user CPU, binaries interleaved, best of 3, host load average ~120 so absolute numbers are low): 9 builds
  (every 5th of sv43): survival 4d5e77b 18.0 s for 129.5k ticks (359x) -> this branch 9.7 s for 133.1k ticks (684x):
  1.9x per tick; 4 big builds (9ebaf2bf 26e576ef 5294622b d69f9ebb): 17.7 s / 197.6k ticks -> 10.9-12.1 s / 215.8k
  ticks: 2.2-2.4x. With the light host of the first runs (4d5e77b ~810x over all 43) that is ~1600-1900x.
  Profile now: random ticks ~20% (the bits lookups, light cache), the bot's nav search ~30%: the rest of the gap to
  depot speed is the bot (survival grids are larger) and the bigger world.

## Checks
- Depot: `mcsim run` on 20 builds (latest) + 4 (--rev covertour): rows identical to survival 4d5e77b's binary (wall /
  cpu columns aside). place_check no panic, redstone_check 30/30, basic_check 65/66 (the known sign FAIL),
  surv_check 0 failed, `cargo test randomtick` 2 passed.
