# fastsim: a speed-first approximation of the building bot

An event-driven simulator of the same task as `mcsim`, made only for speed, to try algorithms on: build order,
stance and scaffold planning, route search, supply trips, clean-up. It doesn't model Minecraft at all. It models
the bot on a coarse world, with its constants fitted first to `mcsim`'s logs (11-20) and now checked against the
Java harness's rows for the current bot.

## State at the `micro` bot (2026-12-04)

fastsim follows the bot of branch `micro` of the development repository (`dfdcf6c`, owner defaults with gap jumps
on). Its defaults are that bot's; each new rule has a switch back (below). It was brought up to date against
stored Java harness rows (depot env, seed 0), not against `mcsim`.

- **Game time** (fastsim / Java, builds both pass):
  - dev130 (130 builds) against micro: summed **0.94**, geometric mean **1.02**, sd of log ratio 0.25 per build;
    main pass alone 0.97. Against micro head with gap jumps (130 builds at 64,64): summed 0.98, geo 1.03, verdicts 127/130.
  - lgfail57 (large failing builds): summed **0.82**, geo 0.86, sd 0.36. Big builds' end game is too short in
    fastsim (about a third of Java's: the clean-up of loose pillars and the walks up and down the build).
  - huge33, against the huge worker's "best" arm (28 builds): summed 0.97, geo 1.06, sd 0.35.
- **Verdicts:** dev130 128/130; lgfail 46/57; huge 22/28. fastsim still does not predict which large builds fail.
- **Ranking: do switch effects carry over?** Arms of the stored Java A/B runs, the same switches in fastsim
  (geometric mean of B/A ticks over builds all four runs pass; per-build correlation of log effects):

  | effect | list | fastsim | Java | corr |
  |---|---|---|---|---|
  | ANYFACE (q3c -> af) | dev130 | 0.616 | 0.583 | 0.65 |
  | q3c -> micro | dev130 | 0.580 | 0.548 | 0.66 |
  | FASTTOWER (af -> aft) | dev130 | 0.972 | 0.986 | 0.81 |
  | WINGS + STILT (af -> afw) | dev130 | 0.993 | 0.990 | 0.31 |
  | af -> all five scaffold switches | dev130 | 0.966 | 0.958 | 0.30 |
  | ATTACHFIRST (off -> on) | dev130 | 0.974 | 0.978 | 0.34 |
  | ANYFACE | lgfail | 0.710 | 0.548 | 0.17 |
  | q3c -> micro | lgfail | 0.666 | 0.531 | 0.35 |
  | ATTACHFIRST | lgfail | 0.971 | 0.996 | 0.35 |
  | gap jumps (micro -> head) | dev130 | not modelled (1.000) | 0.992 | - |

  Big effects carry over in direction and roughly in size on ordinary builds, and the per-build effects correlate
  0.65-0.8. Small effects (2-4 %) come out with the right average on dev130 but the per-build agreement is weak
  (0.3): a single build's small change in fastsim says little. On large builds fastsim understates the gains.
- **Capped env** (`--capped 256,64`): experimental. It does **not** reproduce the capped verdicts (realbench5 2/5
  pass in fastsim against 4.2/5 of Java's draws; shap20 0/20 against 2.8/20), and the effects of the climb
  switches, which act only with a finite supply, are not modelled. Only the scaffold part (q3c -> all) keeps its
  direction (realbench5 geo 0.60 vs Java 0.56, shap20 0.72 vs 0.61).
- **Speed** (this host, loaded, the 11-21 binary run alongside): CPU for dev130 2.4 s -> 4.1 s, lgfail57 5.7 s ->
  6.6 s, huge33 8.4 s -> 9.4 s. Real-time factor at the median about 330,000x (dev130) against 700,000x before;
  half of that drop is that micro builds take half the game time. Capped runs are slow (~20,000x): a bot out of
  temporary blocks retries its put-off cells many times.

**What it's good for now:** ranking changes to build order, stance choice, click rules and scaffolding moves on
ordinary depot builds (dev130-like), as a first screen. **Not for:** which builds fail, large builds' end game,
the capped or client env, small per-build effects. A win in fastsim is a hypothesis to test in the Java harness
(or `mcsim`, once it is ported to `micro`).

### What changed for `micro` (each with its switch back)

| bot rule | fastsim | switch back |
|---|---|---|
| ANYFACE (no see-the-face rule) | clicks and breaks need reach only: no face toward the eye, no line of sight | `--no-anyface` |
| DEPOT_PACE (a depot build of 1,000+ cells is "behind its pace" from the start) | gates NEAR_CLEAN, COVER_TOUR, pace-gated walkways | `--pace-min N` (0 = never) |
| COVER_TOUR | before each pick: the stand within 4 across / 3 up or down that serves the most cells (8 a cell less 4 a block, 3+), walked to with nothing new put up, then a sweep | `--no-cover` |
| NEAR_CLEAN | clean-up takes the cheapest column foot next (blocks to walk + 4 a level below the highest), not the highest anywhere | `--no-near-clean` |
| WALK_WAY / WINGS | route move WING: a scaffolding piece put out sideways from a column top, at most 6 from a standing column; hanging pieces fall with their column | `--no-wings`, `--wings-pace` (q3c: pace-gated only) |
| FASTTOWER | a tower move is `t_tower_fast` (3) ticks shorter | `--no-fasttower` |
| ATTACHFIRST (PEN 1000, MINH 3) | pick penalty for a cell with nothing to attach to that a cell still to come beside or below will support, 3+ empty levels under it | `--attach-pen 0` |
| ROPE_FAR + ROPE_LITTER 64 | (behind pace, main pass) a way whose far end is 6+ blocks away is left standing for the clean-up, unless 64+ other loose blocks stand | `--no-rope-far` |
| WEB_LATE | cobwebs wait until the end game's first clean-up | (always) |
| end game order + EG_CAP | D, late D, C, webs, D, C, D, D, C, then rounds C(mine), D, (D), C stopping at the first round with no new low of cells to do + pieces standing | `--old-eg` |
| timeShort | 45 ticks a piece *standing* + 40,000 (was: a piece ever put up, at most 20,000) | `--old-eg` |
| helper blocks | Java's rules (only for blocks that stay without support; a second helper only once the rest stands) | `--loose-helpers` |
| cost-table climbs | charge the whole rise in pieces (temporary-block counts now within 15-20 % of Java's) | `--free-climb` |
| clean-up | `t_clean_dy` = 3 ticks a level of a piece's height (the walk up the build that fastsim's ways leave out) | `--cost t_clean_dy=0` |
| gap jumps (GAP, on at head) | **not modelled**: neutral in the depot (Java 0.992 geo, summed 0.96) | - |
| ROPESTAY, CLIMBSWEEP, SAFEUNDO, MINEFIX, STEPOFF, HANGGUARD | not modelled (finite supply / client only, or no counterpart) | - |
| int2 (bot `354607e`): deaths fixes (CATCH, SAFEPUSH, EDGEGUARD, NARROWGUARD, HANGBREAK, STEPSAFE, FOOTFIX, LEANFIX, TOPBAD, QUARRYWALK), supply upkeep (BOUND, BOUND_IDLE, DROPWATCH, QUARRY, UNDOPICK), CLIMBH=12 scoped to the capped depot | **not modelled, no change**: the deaths fixes act only where falls hurt, and the supply upkeep and CLIMBH only with a finite supply. STEPSAFE touches only the rope's step-off fall, which fastsim has no counterpart for. mcsim's rows at `354607e3` on dev130 (4096,-4096) are the same as at `micro` | - |
| bot `0387bc02` (tests only: Scaffolds.ropeTaken / ropeDropSince, Sw.resolve - extractions with the same behaviour; Sw.DEFAULTS unchanged) | **no change**: no behaviour changed, and fastsim has no rope take-down bookkeeping or `Sw.env` | - |
| bot `1885a4b7` (int3 survival switches: EAT, TOOLS, SILK, HUTNIGHT, RECOVER on but acting only on survival-runner data; FLOODSEAL, SWIM, SNOWDIG, LAVAGUARD, CELLCLEAR, STRAYBOX ... off; shulker-box logistics off; huge round 2 knobs MCB_TS_PER / PICK_DY / PICK_UP / RS_LOOSE / RS_TOWER at defaults that change nothing) | **no change**: nothing acts in the depot at the defaults, and fastsim has no survival world, boxes or those knobs. On the fresh 1885a4b rows (dev130, 4096,-4096): verdicts 127/130; on the 126 builds both pass, summed ticks 0.981, geo 1.032 (as at `0387bc02`) | - |
| bot `127c323d` (= e0fe6844, release 1.3.0: switch fold; reach's SWEEPBACK, SEALGROUND, FREELOOK=5, HOPPERFLOOR on; CHESTDIRECT; the survival bundle on in a survival world only; FLUIDS off) | **no change**: fastsim has no multi-click blocks, no look-decided states (ANYFACE: reach only), no hoppers as floors and no view at the chests, so none of these has a counterpart. On the fresh 127c323 rows (dev130, 4096,-4096): verdicts 127/130; on the 126 builds both pass, summed ticks 1.005, geo 1.037, sd(log) 0.23 (mcsim's own depot effect of this commit: 25 of 130 builds change, summed ticks x0.977, geo x0.995) | - |
| bot `79e6d2a4` (= b5449854; default3's catch fix: MCB_CATCHSIDE - the fall catch's piece in a neighbouring column for a landing with no full flat top, falls of 6+ - and MCB_BLOCKDOWN - the loose-block descend when stranded high, inside STRANDHOLD - both on) | **no change**: fastsim has no falls that hurt, no catch and no survival world. On the fresh 79e6d2a rows (dev130, 4096,-4096): verdicts 127/130; on the 126 builds both pass, summed ticks 1.005, geo 1.037, sd(log) 0.23 | - |
| bot `f47a472a` (default3's straggler repair: MCB_EXACTSELF on - after the main programme the placement check trusts the table when the bot's own body is in the target cell; MCB_ENDDOWN off) | **no change**: fastsim asks no game about a click (no placement prediction, so no refusal for a body in the way) and has no loose-block descend. On the fresh f47a472 rows (dev130, 4096,-4096): verdicts 127/130, summed ticks 1.009, geo 1.037, sd(log) 0.23 | - |

The 11-20 behaviour is approximately `--no-anyface --pace-min 0 --no-cover --no-near-clean --no-wings
--no-fasttower --attach-pen 0 --old-eg --loose-helpers --free-climb --cost t_clean_dy=0 --no-rope-far`: on dev130 that gives the
11-21 binary's rows (summed ticks 1.000, geo 1.002, verdicts 130/130; cobwebs now always wait). How it was brought up to date and how to do it again: `SYNC-NOTES.md`.

Lists packed before 2026-12-04 lack the cobweb bit in the palette (cobwebs then count as ordinary cells): run
`fastsim/prep.sh` (or `fastsim prep`) again.

### Checking it against Java rows

```bash
fastsim/target/release/fastsim run work/dev130.fsb > fs.tsv
python3 fastsim/tools/javacmp.py agree fs.tsv <java rows dir>               # game time, verdicts
python3 fastsim/tools/javacmp.py effect fsA.tsv fsB.tsv <java A> <java B>   # does an A/B effect carry over
FS_PROF=1 FS_PHCPU=1 fastsim/target/release/fastsim run ...                 # where the CPU goes
```

## History (11-21)

The numbers below are those of the 11-21 release, against `mcsim` at `d650a66`; they describe the old model.

- **Speed.** About 1,000,000× real time per core on the median development build: 1.06M× on 140 development
  builds and 1.12M× on 753 triage builds, measured on an idle Ryzen 5 5600X core. `mcsim` does 3,000–7,000× on
  the same builds. All 170 development builds run in under a second.
- **Agreement with `mcsim`** (seed 0; verdicts against `mcsim` at the bot's revision of 11-20, `d650a66` in the
  development repository):
  - **Game time**, summed per set: 0.89 / 0.81 / 0.87 / 0.90 (small / dev2 / dev3 / dev2big).
  - **Verdicts:** 139 / 140 on the development lists, 27 / 30 on dev2big, 90 / 100 on huge builds, but only
    292 / 753 on the triage set of small, hard builds. Two of `mcsim`'s own seeds agree on 99 % there.
- **What it was good for.** It ranked the game-time effects of order and routing changes on ordinary builds: 3 of 4
  such effects carried over to `mcsim`, and the effects correlated 0.77–0.85. It did **not** rank them on large
  builds, and it did **not** predict which builds fail. On the strict test, no fast level beat "nothing
  changes"; only level 2 with the `virtual` screen (about 3,100×) and level 3 (`mcsim`) did.

## Running

```bash
harness/run.sh tables                       # once: work/reference/mc/states.tsv (and java-extra/)
harness/run.sh prep my-schematics/*.litematic && cp work/corpus/prep-list.txt work/mylist.txt
fastsim/prep.sh work/mylist.txt work/mylist.fsb   # builds, writes work/fastsim/{states.tsv,click.bin}, packs the list
fastsim/target/release/fastsim run work/mylist.fsb
#   395c354eddde9cbecfde  PASS  done  2883  68793  3370  1  1  0  0  8  0  6  480  <sim ns>  <setup ns>  <rtf>  main=55871;...
#   builds=9 median_rtf=335002 p10=300848 p90=544277 aggregate_rtf=328922 cpu_ms=243.8     (stderr)
fastsim/target/release/fastsim run work/mylist.fsb --level 3     # every build in the linked copy of mcsim: mcsim's rows
fastsim/target/release/fastsim run work/mylist.fsb --level 2 --screen virtual   # fast screen, exact rerun of flagged builds
```

**Row columns:** hash, verdict, status, judged blocks, ticks, blocks placed (target plus scaffolding), skipped,
missing, 0, leftover, sections, failed sections, trips, scaffolding placed, simulation ns, set-up ns, real-time
factor, then `key=value` counters. `--trace` prints the event lines (`P` placed, `DF` put off, `M` pass markers,
`SK` stance chosen, and others), and `FS_PHSTAT=1` / `FS_SCSTAT=1` print per-pass and scaffolding statistics on
stderr.

**Knobs.** Every switch is in `src/main.rs`:
- `--cost name=v,...` sets the planner's weights and the tick table (`walk`, `jump`, `tower`, `bridge`, `t_walk`,
  `t_place`, `t_chest_open`, `t_wfail` ...).
- `--seed K` changes the draws.
- `--level 1|2|3` and `--screen bad|virtual` choose how much of `mcsim` to use.
- Switches named after the `mcsim` rule they turn off or bring back in: `--no-orphan`, `--no-close`,
  `--no-chain`, `--strict-helpers`, `--no-fail`, `--sweep-waiting`, `--centre-reach`, `--retry-budget N`, and
  others; the `micro` switches are in the table above.
- `--capped L,S[,lost]`: the capped env (L loose and S scaffolding pieces in the depot; pieces taken down come back,
  less `lost` per mille, default 40, and `t_pickup` ticks each). Experimental, see above.
- New row counters at the end of the `key=value` field: `wings`, `coverMoves`, `coverPlaced`, `sk` (main-pass stances:
  natural/underfoot/lean/column), `colPieces`, `mv` (moves by kind, walk..mine, wing), `cleanVisits`, `cleanY`,
  `dropsLost`.

Each STATUS entry of development named the switches that give an earlier binary's rows.

`fastsim kinds <list>` prints the block kinds of each build (used for the failure model), and
`fastsim replay <set.fsb> <dir>` asks fastsim's world the questions `mcsim`'s event logs record.

**Build note.** `.cargo/config.toml` builds with `-C target-cpu=native`. Development used `znver3`, which gives
the same code on that CPU. The binary is not portable between CPUs. `mcsim-ref/` is fastsim's own copy of
`mcsim`, from its development, with fastsim's instrumentation and knobs added (event-log lines, `dump_states`,
`dump_click`, `fsoracle.rs`). It is not the same as `sim-rs/sim`: its newest revision is `thoughtway` (11-17), so
`--level 3` gives `mcsim`'s rows at that revision, not at `covertour`. They match `sim-rs` only on builds that the later
revisions don't touch, such as the timber-frame house: 68,361 ticks in both.

## How it works (11-21; the micro rules above come on top)

- **Clock.** Events, not ticks. A route costs `5 + 4·walk + 12·jump + 12·drop + 14·tower + 10·climb + 9·descend +
  18·bridge` ticks (fitted to 11,144 routes of `mcsim`, R² 0.958). Arriving costs 14 and a placement 1. Chest,
  breaking and failure times were fitted later, in rounds against `mcsim`'s event logs.
- **World.** For each column and each 64-cell word, eight 64-bit planes sit together in one cache line: solid,
  scaffold, occupied, needed, target, loose, and others. Standing, falls and "the column's next cell" are
  single-word bit operations. The target is one palette entry per cell, giving class bits, item, stack size and
  items per block.
- **Route search.** A* over standing cells with walk, jump, drop, tower, climb, bridge and break moves. It is
  bounded (24 + 4 per cell of distance, weighted estimate 1.5) and uses a stamped open-addressed node table, so
  the working set doesn't grow with the world. A route it doesn't find is charged from the cost table.
- **Policy.** `mcsim`'s bot, coarsely: columns bottom-up; a column eligible when no neighbour column has
  something lower to do; nearest eligible cell first, with `mcsim`'s penalties; stances near the cell or a
  scaffold column; trips loaded for the next cells; put-off passes; clean-up. Most of `mcsim`'s later rules came
  in as defaults, each with a switch back.
- **Clicks.** A cell can be clicked when a neighbour face looks toward the eye within reach (4.15 planning, 4.5
  clicking), and one of five points on it has a clear line from the eye. What a block needs in order to come out
  right is a 48-bit mask per state (6 faces × 8 view octants) taken from `mcsim`'s placement tables
  (`click.bin`).

## Simplifications and their likely bias

Each item is a place where an algorithm comparison in fastsim could come out differently in `mcsim`.

1. **No physics, no ticks.** Moves cost fixed ticks by kind. An algorithm that trades many short routes for few
   long ones is judged by the fitted per-route constant.
2. **Blocks are full cubes or nothing.** Slabs, stairs, fences and panes can all be stood on at full height, and
   doors and gates are never in the way. fastsim finds stands and ways that the bot doesn't have, so algorithms
   that depend on tight spaces are flattered.
3. **Clicking is geometry-light.** Part of the face, pitch and sneaking are ignored in the masks.
4. **Unfound routes come from the cost table.** The bot can't be shut in and never fails to get anywhere. Mazes,
   sealed rooms and long detours are too cheap, and the bot's trap checks, break-outs and repairs have no
   counterpart.
5. **Helpers.** A cell with no usable face gets a loose block lent to it. Where even that has nothing to stand
   against, a pair is charged without asking where the second goes.
6. **The clean-up never leaves scaffolding.** Unreachable pieces get a stand mined beside them and are charged.
   A clean-up strategy can lose only time here, never a build.
7. **Loose blocks stay until the clean-up.** The bot takes its bridges away before it walks on. This changed
   on 11-20: `--keep-bridges` gives the old way.
8. **Trips.** The load is planned as the bot plans it, but the scan stops 16 rings after the slots are full, and
   unwanted items go back at no cost.
9. **Second halves** of two-cell blocks count as placed from the start.
10. **Waiting cells** are retried when one of their 26 neighbours changes, as in the bot, and put off after 12
    tries.
11. **No machines.** Moving redstone, falling blocks after placement, fluids and growth don't exist.
12. **The judge** counts a target cell as right or missing. "Wrong block" doesn't occur, and leaves are judged
    strictly.

## What was found with it

- **The cheat ladder** turns one limitation off at a time.
  - **Clicking is the bottleneck.** With the cheats on, the failing large list climbs from 30 to 47 of 57 passes,
    and huge33 from 11 to 27 of 33.
  - **The +11 passes split** (Shapley) as air 4.9 and sight 3.2, with reach, teleport, no-clean-up and stock at
    0.3–1.2 each.
  - **Ten of 57 still fail** with every cheat on: five hold cells that can't exist, and five are the bot's own
    doing (pistons firing while half built, sand on tripwire, and three others).
- **Oracle studies.**
  - **The bot fails, not the targets.** A checker calls 22 of 27 failures on the failing list buildable, and 55
    of 61 on huge-dev100.
  - **Oracles per decision gain little,** only +2 to +4 passes, and most "search cut short" labels were wrong.
  - **Three targets were handed back to the bot.** Put off a powered part while its power disagrees with its
    target state. Let a gravity block stand on a walk-through block. Fix the "cut short" label.
- **Fix prototypes for the bot** (`--retry-budget`, the rope's feed, clean-up order) were measured in fastsim
  and in patched copies of `mcsim`. Their write-ups were not published with this repository; the commit
  messages carry their numbers.

## Open when the project closed (11-21), as then

1. **Huge builds' main pass** takes ×1.09 of `mcsim`'s time where both finish, although fastsim lays only part of
   `mcsim`'s rope. `--retry-budget 400` lays it, but loses verdicts.
2. **fastsim's straight walks lay half of `mcsim`'s rope blocks.** Its loops lay 0.68 blocks each, against
   `mcsim`'s 1.16.
3. **`mcsim`'s column stances in the clean-up are missing.** On one build, fastsim's clean-up takes 62k ticks
   against `mcsim`'s 411k.
4. **A verdict screen cheaper than `virtual`** was never found.
5. **A bucket queue for the search** (`FS_BUCKETQ=1`, off) saves 2–3 % of cycles.
