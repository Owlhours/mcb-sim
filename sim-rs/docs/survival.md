# The survival env in mcsim and fastsim

**The sim ranks, Java judges.** mcsim runs MCB Builder round 1's survival env (bot branch `survival` 7255be7: hard
mode, natural terrain from a snapshot, the supply hut, hunger, night, water, mobs) well enough to *rank* arms and
builds. A survival change is accepted only on Java rows. This page says how to run it, how to sweep, how well it
agrees, and what it gets wrong.

## Run it
```bash
cargo build --release -p sim            # mcsim (CARGO_TARGET_DIR as usual)
export MCB_WORK=/work/w                 # corpus + reference tables, as for `mcsim run`
# the round-1 stage-A switch set (what the Java campaigns used)
export MCB_STRAYBOX=1 MCB_EAT=1 MCB_TOOLS=1 MCB_SLEEP=1 MCB_LAVAGUARD=1 MCB_SNOWGUARD=1 MCB_CLEARSTOCK=1
mcsim surv <hash|list.txt> out.tsv --terrain /work/terrain [--java javarows.tsv] [--index index.tsv]
```
- Terrain: the Java env's `.mcbterr` snapshots (`MCB_SURV_TERRAIN` dir; `<wseed>_<x0>_<z0>_<x1>_<z1>.mcbterr`). The
  site itself needs the world generator, so mcsim takes `site_x`/`site_z` (and `biome`, `site_tries`) from a Java row
  (`--java`) or an index (`--index`, made by `tools/termindex.py <terrain dir> "<rows glob>"`: build, wseed, file,
  site_x, site_z, floor_y). **Every build you want to simulate needs one Java run first** (any arm, any seed, mobs on
  or off) to pick the site and save the snapshot. After that the sim is free.
- **World per seed**: the Java ladder runs seed k on world seed 1000 + k, so each Java run has its own site. To compare
  with a Java campaign of several seeds, run the sim once per Java run's site: `--java` with that run's rows (they name
  wseed and site; they win over DIR/index.tsv, an explicit `--index` wins over them), 8 sim seeds each, and compare
  with `tools/sitecmp.py "<java glob>" "<sim globs>"` (matches rows by build and wseed).
- Seeds: `MCB_SEED=s` (the bot's DetRand seed, the random ticks, the level random). Use ≥ 8 seeds per build: one sim
  seed is one draw, like one Java run.
- Water: `MCB_SWIM=1` (the bot's swimming), `MCB_SURV_MOAT=1` (the moat site variant, read in `SurvSite::load`).
  Water-site campaigns (`MCB_SURV_WATER`) choose a different site: they need their own snapshots.
- Mobs: `MCSIM_MOBS=1` (off by default: a fitted statistical model, see below). `MCSIM_MOBS_SEED` varies mob draws at
  a fixed bot seed; `MCSIM_MOBS_PARAMS=file` replaces `sim-rs/data/mobs.tsv`.
- Sleep: `MCB_SLEEP=1` on, `MCB_SLEEP=off` off (an empty value means on, as in Java's Sw).
- Diagnostics: `MCSIM_RTSTAT=1` (random-tick changes in the grid), `MCSIM_FLUIDLOG=1`, `MCSIM_MOBLOG=1`,
  `MCSIM_MOBSTAT=1`, `--verbose` (the bot's log lines, as the depot env).
- Rows: one TSV row per run, Java's SurvivalRun columns by name (`terrain` = `sim`; `biome`, `site_tries` copied).
- Site check: `mcsim survsite <java rows...>` recomputes every set-up column (43/43 identical on j0a);
  `--dump DIR` + `tools/cmp_world_initial.py` compares the whole set-up world with traces.

## Sweeps
1. Pick builds with a Java snapshot (or run one Java pass, any arm, to make them).
2. Write one env file per arm (switch set) and run `mcsim surv` per arm per seed, one process per core:
   ```bash
   for arm in a b; do for s in $(seq 0 7); do
     (set -a; . arms/$arm.env; MCB_SEED=$s; slot.sh mcsim surv list.txt sim-$arm/s$s.tsv --terrain T --index I) &
   done; done; wait
   ```
3. Compare arms on the sim side (per-build pass rate, median ticks, deaths), then run Java only on the top arms.
   `/work/tools/distcmp.py "<java globs>" "<sim glob>"` (per build: pass rates, median ticks, the sim's seed range,
   majority verdict), `sim-rs/tools/mobcmp.py levels|arms` (deaths, damage by source, arm effects with bootstrap
   CIs, Spearman over builds).
4. fastsim (`fastsim surv <set.fsb> <index.tsv> [--wseed W] [--surv-cost k=v]`) is a cheaper first screen for ticks
   only (no verdict changes, no mobs): see fastsim/README.md, "Survival".

Cost: mcsim ~1600–1900× game speed per core on a quiet host (~400× per process at load 70); the 43 smallest dev130
builds take ~1 min per seed per core. Java survival: ~14× game speed per JVM including ~40 s of world generation
per build, ~3 GB heap each.

## Round 2 (revision `surv2`, the default)
MCB Builder `survival2` 8322467: MCB_HUTNIGHT, MCB_FLOODSEAL, MCB_SNOWDIG(=last), MCB_CELLCLEAR, MCB_RECOVER(+_WAIT,
_JUDGE=kit), MCB_TORCHES (+MCB_SURV_TORCHES), MCB_FLEE, the swim exit change (MCB_SWIMUP), and the runner's recovery
columns. `--rev surv` gives round 1's rows unchanged. Best set (no sleep):
`MCB_STRAYBOX MCB_EAT MCB_TOOLS MCB_LAVAGUARD MCB_SNOWGUARD MCB_SWIM MCB_CLEARSTOCK MCB_HUTNIGHT MCB_FLOODSEAL MCB_CELLCLEAR
MCB_RECOVER MCB_RECOVER_WAIT =1, MCB_SNOWDIG=last`. Mobs-off agreement (r2b, 43 sv43 builds, 8 sim seeds vs 1 Java run):
majority verdict 40/43, median ticks geo 0.96, sd(log) 0.20 - round 1's level. What is ported and approximated
(hostilesNear from the mob model, the walled hut's `hit.hutmult_walled`, powder snow): /NOTES-r2.md.
With mobs and on the moat, at each Java run's own site: moat (12 builds × 4 Java runs) per-site verdict 41/48, ticks
geo 1.01 sd 0.29; mobs on (14 long builds × 4) verdict 13/14, deaths 0.36 vs Java 0.55 per run, nights in the walled
hut 3.78 vs 3.77; best vs base arm (HUTNIGHT, RECOVER, ...) deaths +2.2 vs +4.3, damage +74 vs +141, passes −0.10
vs −0.32 (all outside noise, about half Java's size). The sim strands in flooded dips more often than Java (8.6 % of
moat runs vs 1/48) and never waits for RECOVER_WAIT (Java: 327 ticks per run).

## How well it agrees (round-1 bot, wseed 1000)
Java does not repeat itself in this env even with mobs off on restored terrain and `MCB_DETRAND` (j0b vs j0c: exact
rows 1/43, ticks within 1 % on 7/43, sd(log ticks) 0.19, same verdict 41/43). So the yardstick is distributional:
sim seeds vs Java runs per build.

| check | builds | result |
|---|---|---|
| A: set-up (site, floor, hut, counts) | 43 | 43/43 identical; 63 of 2.2M cells differ (cave_air vs air) |
| A: mobs off, 8 sim seeds vs 3 Java runs | 43 | majority verdict 40/43; mean \|pass-rate diff\| 0.07; median ticks geo 0.96, sd(log) 0.22 |
| B: water sites, MCB_SWIM, 2 Java runs | 12 | verdict 11/12; ticks geo 0.96 sd 0.26 (Java vs itself sd 0.55) |
| B: moat, 2 Java runs | 12 | verdict 11/12; ticks geo 1.07 sd 0.29 (Java vs itself sd 0.32) |
| C: arm effect b2 (no sleep) vs f5, held out | 20 | deaths +2.6 [1.5, 3.9] vs Java +3.9 [2.5, 5.3]; Spearman 0.81 (damage 0.78) |
| round 2: moat, best set, 4 Java runs on their own sites | 12 (48 sites) | per site 41/48; ticks geo 1.01 sd 0.29 |
| round 2: mobs on, best vs base, same sites | 14 | deaths +2.2 vs +4.3, damage +74 vs +141, pass −0.10 vs −0.32; Spearman 0.42 / 0.31 / 0.44 |

See /work/REPORT.md (simsurv) for the full numbers, including mid-size builds and the sleep/no-sleep arms.

## What the sim gets wrong (one page)
**Everything mob-related is a statistical model, not mobs.** No positions, pathing, line of sight, knockback,
creeper craters, zombies breaking the door, burning zombies' fire, husk hunger / stray slowness, mobs blocking paths or
pushing the bot off scaffolds, endermen. Arrivals are a Poisson process by darkness and where the bot is (hut / open
sky / under a block); each arriving mob copies a real Java mob's hit rate and stay. It ranks arms by deaths and
damage (Spearman ~0.8) but the levels are low (round-1 base bot: 2.6 deaths per run vs Java 4.1); skeletons,
creepers and spiders are too mild when the bot does not sleep; phantoms have no Java data (placeholder). Site-specific
spawn density (caves, canopy, badlands) is not modelled.

**Round 2 specifics**: RECOVER_WAIT's "hostile at the death spot / at the bed" has no mob positions to look at, so
the sim never waits; stranding in a 1–2-deep flooded dip (no swim exit one block up, unstrand only for wading water)
happens ~4× as often as in Java (8.6 % of moat runs vs 1/48; the mechanism is Java's); the walled hut takes
`hit.hutmult_walled` (0.0056) of the mean hit rate. Like Java, one site in 784 runs recurses without end in
remove_scaffold/tunnel_to/undo_rope: the run ends with no row (Java's StackOverflowError).

**The bot path diverges from Java's within a few hundred ticks**, as Java's diverges from itself: per-run rows never
match exactly. Use ≥ 8 seeds and compare distributions.

**Random ticks are approximate.** Modelled (26.2 statement by statement): leaf decay, grass/mycelium dying under
blocks and spreading, farmland drying, vines, bamboo, crops, stems, cocoa, berries, sugar cane, cactus, kelp/cave
vines, snow/ice melting, saplings to stage 1 (a tree growing is `unmodelled`), with a threshold light model. Not:
snow accumulation and water freezing in cold-biome rain, lightning, copper, mushrooms, nylium, dripstone, amethyst,
lava fire. Like Java the sim advances the random-tick LCG only for sections with ticking blocks, but in its own
section order, not the chunk map's, and outside the snapshot nothing ticks. So *which* grass block dies
when is a draw on both sides — the cause of most verdict disagreements (3bc731b4, 8e4b187c, 980ebf18: Java runs out
of grass/dirt more often; the sim passes more).

**The level random is approximate**: weather after the first clear stretch (the first stretch is exact), lava flow
delays, item throws on death.

**Fluids**: flow, sources, waterlogging, hardening and the player in water (swimming, depth strider, current, air,
drowning) are ported. Not: worldgen's pending fluid ticks (water appears near some sites in Java with no bot action;
the snapshot has no pending ticks), bubble columns, sponges, kelp growth, concrete powder, lava burning items.

**No fall damage, no sprint exhaustion — as Java.** The Java env's BotPlayer is client-authoritative: falls and
movement statistics are never counted unless `MCB_HARNESS_FALLS` is set (the sim ports that path too). If a later
round turns harness falls on, check it on Java rows first.

**Set-up details**: worldgen block entities (terrain chests are empty), worldgen entities, the 20 server ticks after
the hut build and after a terrain restore (no difference seen in 43 builds). Site choice needs Java (above).

**Bot paths not ported**: swapIn (whole-inventory swap through the cursor) counts as `unmodelled`; askLow /
askForLoose are no-ops (no shortage handler in any runner). Item ids are mcsim's, not Java's registry ids.

**Wall-clock limits**: Java's 48 h game limit / 1800 s wall limit. The sim has the game limit only. A run still going
at the limit is neither pass nor fail: look at its trace (steady building vs pillaring to nowhere).

**fastsim's survival mode** models none of the above: depot run × 3 plus terrain clearing terms; it predicts no
survival failures.

## Keeping it in sync
See docs/sync-notes.md, "Survival env".
