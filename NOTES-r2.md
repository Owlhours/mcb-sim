# NOTES-r2: MCB Builder survival round 2 in mcsim (revision `surv2`)

Branch `surv-r2` (from mcb-sim `survival` 020d7a8). Java: MCB Builder `survival2` 8322467 (the env-only commit 155ca08 on
top, MCB_SURV_NOMOBS + the random-tick LCG reset, was already ported in round 1). "The sim ranks, Java judges."

## How to run it
```bash
cargo build --release -p sim                      # mcsim (CARGO_TARGET_DIR as usual)
export MCB_WORK=/work/w
# the round-2 best set (no MCB_SLEEP: 9b9t rules)
export MCB_STRAYBOX=1 MCB_EAT=1 MCB_TOOLS=1 MCB_LAVAGUARD=1 MCB_SNOWGUARD=1 MCB_SWIM=1 MCB_CLEARSTOCK=1 \
       MCB_HUTNIGHT=1 MCB_FLOODSEAL=1 MCB_CELLCLEAR=1 MCB_RECOVER=1 MCB_RECOVER_WAIT=1 MCB_SNOWDIG=last
mcsim surv <hash|list> out.tsv --terrain /work/terrain --java /work/w/jA.tsv     # default revision = surv2
mcsim surv ... --rev surv                          # round 1 (7255be7): rows as before, byte for byte
```
`latest` is now `surv2` (stage 7). The round-2 switches exist only from stage 7 (`sw.rs`), so `--rev surv` and older never
see them. The depot env does not change (all round-2 code is behind switches that are off, or behind stage 7 in the
survival runner).

Diagnostics: `MCSIM_SURVSTAT=1` prints the round-2 bot counters (snow_dug, snow_escapes, flood_seals/_fails,
flood_fills/_fails, unstrands/_fails, cell_cleared) summed over the main segments.

## What is ported (statement level, `port/java` = 8322467, `port.py check`: 625 methods, 0 problems)
- **MCB_HUTNIGHT** (Builder.hideInHut / hutNight / putTemp, careHook / survivalCare0 / guardHealth): at nightfall into
  the hut, the two doorway cells walled with loose blocks, out at dawn. `bed[6..12]` is `Cl::hut` (SurvivalRun.care sets
  it from surv2 on: hut.wx/wz(2, 0) and (2, 1)).
- **MCB_FLEE** (fleeDue, hideInHut(false)); `Client.hostilesNear` = `Sim::hostiles_near` (see the mob model below).
- **MCB_TORCHES** (torchHere) + **MCB_SURV_TORCHES** kit (survival.rs `give_kit`, `torch_kit`); `Client.blockLight` =
  `Sim::block_light`: the random ticks' light model (`World::light_at_least`, sky off), binary search for the value.
- **MCB_FLOODSEAL**: Body.breakBlock -> Builder.beforeBreak / sealWater (seal cells in the box are scaffold, outside
  `out_seals`), holdTool ice -> the silk-touch axe, Placing.tryPlace (water is no placement), doCell0's flood fill under
  the bottom layer and placing into water, attempt's drain before self-placing in deep water and the re-plan after
  unstrand, Supplies.restock0's unstrand + retry, Builder.mayBreak (unstrand may take its own outside seals), Nav: no
  JUMP while the feet are in water deeper than a film (`surv::wade_deep`: Java's "level=5/6/7" name test), BRIDGE over
  water; Moves.bridge's success test. unstrand / unstrand0 as Java, including its quirk that the step-aside loop over
  Body's six directions only tries z-1 and z+1.
- **MCB_SNOWDIG** (and `=last`): Nav SNOW move (19) and snowMoves / underBox, dug states (h, head room), the snowOn
  second search in route / routePlan, go_to's one-way test, travel's blocked-edge list, travelImpl's SNOW step and the
  powder snow cleared before a BRIDGE, snowDig, snowEscape (from search() and guardHealth), BuildState.mayBreak (powder
  snow anywhere). `StateInfo.powder` = `surv::powder`.
- **MCB_CELLCLEAR** (cellClearable + Builder.clearCell before "occupied by another block").
- **Swim exit**: no exit onto a bank one block up at surv2 unless MCB_SWIMUP (revision `surv` keeps it).
- **SurvivalRun** (survrun.rs): MCB_RECOVER (`recover`: gearUp, MCB_RECOVER_WAIT daylight and hostile waits, pickup
  rounds 18 / 32 / 32 climbing round every death spot until the drops are 200 ticks from despawning, deaths on the way
  (spots added, at most 2 more tries, give-up with mobs at the bed or the spots), food eaten not a loss, MCB_RECOVER_JUDGE=kit
  `replaceKit`, `giveBack` after a full recovery), Supplies.pickUpAroundClimbing with `fetchOnly`, BotClient's
  RECOVER_WATER (items floating in water count as lying: the item box's water interaction), DropTracker, every new
  column in Java's names and order (hut_nights torches flees flee_ticks rec_full rec_part rec_none lost_kit lost_mat
  lost_temp kit_replaced rec_ticks rec_wait rec_deaths drop_despawned drop_burned drop_void drop_mob drop_notfound),
  bed_ticks includes the hut nights, rec_deaths in the round-1 walk-back path too. All of it only at stage 7.
- **World**: powder snow needed nothing new (entity inside: 0.9/1.5/0.9 stuck multiplier, FREEZE to 140 ticks, thawing
  by 2, frost slowdown, 1 freeze damage per 40 ticks fully frozen, climbable: all there since round 1). Placing into
  water and ice drops with the silk-touch kit axe were there too (rules/place.rs, sim.rs IceBlock.playerDestroy).

## Approximations and what is left out (also in code comments)
- **Mobs** (`MCSIM_MOBS=1` only; with it off hostilesNear is 0, as Java with MCB_SURV_NOMOBS): the statistical model has
  no positions. `hostilesNear(r)` and SurvivalRun.hostileNear(spots, r) are "any engaging mob present" for every r and
  every spot (`Mobs::hooks`, the one accessor appended to mobs.rs). Consequences: FLEE fires whenever the bot is below
  12 with any engaged mob; RECOVER_WAIT's "wait while mobs are at the death spot but not at the bed" never waits (both
  are the same mobs), its daylight wait stops as soon as any mob is present; after a death on the way back the bot gives
  up whenever a mob is still engaged. Java's "taken by a mob" drop fate is never counted (drop_mob 0).
- **The walled hut**: while both doorway cells are shut (`World::hut_wall`, checked before every mob tick in
  `Sim::tick`), the model's in-hut hit multipliers - `reach.<type>[0]` of every type (state 0 = in the hut; with older
  params without reach, the legacy acceptance `hit.hutmult`) - are replaced by `hit.hutmult_walled` from the params, a
  multiplier of the mob's mean hit rate (default 0.0 if the key is absent; read by survrun.rs `hut_mult_walled`). mobfit
  fits it from MCB_HUTNIGHT traces (r2n*). Arrivals at the hut are not changed (mobs_seen / engagements still count them).
  Changing reach[0] also changes the thinning top for the other states while the hut is walled (the bot is inside then).
- **Powder snow and the shovel**: in 26.2 powder snow is in no mineable tag, so the kit shovel breaks it at hand speed
  (1 / 0.25 / 30 a tick, 8 ticks). Java's Nav.C_SNOW comment ("instant with the kit's shovel") is the author's
  assumption; the game decides on both sides. PowderSnowBlock's falling collision shape (fallDistance > 2.5) never
  applies: the Java env's BotPlayer never accumulates fallDistance (client-authoritative, NOTES-world); with
  MCB_HARNESS_FALLS it would, and the sim does not model that shape (Ctx has no fall distance).
- **Item burning** in lava/fire is not modelled: drop_burned stays 0.
- **The wall limit**: Java's runner ends a run at its wall-clock limit (now also during a death / recovery / reset);
  the sim has only the game-tick limit. A Java `wall limit` row has no sim counterpart.
- `recover`'s returned builder after a death on the way back: Java hands the dead builder to giveBack, which only runs
  after a full recovery - impossible after a death that dropped everything again - so the sim drops it.
- Trace events (night/morning/flee/recover_wait/recover_giveup/drop_left) and verbose log text: not ported.
- The dry-pocket memo (MCSIM_DRYMEMO) is off with MCB_SNOWDIG (snow steps read their column down through powder snow,
  outside a pocket's dependency box), as it is with GAP.

## Checks
- **Depot rows unchanged**: `mcsim run` on 10 sv43 + 10 dev130 builds (MCB_WORK=/work/w), default revision (now surv2)
  vs the binary of `survival` 020d7a8: identical but for the wall/cpu columns.
- **Round-1 rows unchanged**: 8 sv43 builds, stage-A switches, `mcsim surv list out.tsv --terrain /work/terrain
  --java /work/w/jA.tsv`: `--rev surv` identical (wall_ms aside); at the default surv2 identical too in every round-1
  column (only the 19 new columns are added).
- `port.py check`: 625 Java methods, 0 problems. `cargo test`: pass. fluid_check: ALL PASS. surv_check: 0 failed,
  with the new checks: sinking into powder snow, 140 ticks to fully frozen, freeze damage, hand-speed breaking, a
  night in the walled hut with the mob model (acceptance 0, no mob damage) and the acceptance back when opened.
- MCSIM_NAVCHECK=1 with the best set and MCB_SNOWDIG=1 (snow steps in every search) on c02527ab (the grove build: snow
  digs and cell clears happen), 980ebf18, 146dacee: no difference between the two search forms.

## Round-2 numbers vs Java
See the table at the end (filled in as Java rows arrive).

### r2b (best set, mobs off, 43 sv43 builds, Java seed 0 = 1 run per build; sim MCB_SEED 0-7)
`python3 /work/tools/distcmp.py "/work/rows/survival/r2b/s0.*.tsv" "<sim>/s*.tsv"`:
majority verdict **40/43**, mean |pass-rate diff| 0.06, median ticks sim/Java geo **0.964**, sd(log) **0.202**, Java's
median inside the sim's range 35/43 (round 1: 40/43, 0.96, 0.22; Java vs itself 41/43, 0.19). The three verdict
differences (3bc731b4, 8e4b187c, 980ebf18: sim passes 4-6 of 8, Java fails) are the round-1 ones (grass/dirt random
ticks: Java runs out of stock more often). hut_nights: Java 55, sim medians 50 (42/43 builds within 1); bed_ticks (now
incl. the hut nights) 626k vs 537k.

### Moat (MCB_SURV_MOAT, ws12, mobs off; no Java r2m rows yet): FLOODSEAL's effect in the sim
Best set vs best set without MCB_FLOODSEAL, 8 seeds: majority passes 8/12 vs 4/12 (Java's round-2 report: 4/12 -> 8/12).
Lost with FLOODSEAL: 1374ebee (8/8 -> 3/8), 388ab487 (8/8 -> 0/8: the bot ends in a 2-deep flooded dip it cannot swim
out of - no swim exit one block up in round 2, and unstrand only acts on wading water; the run then ends at once with 122
"no way to place"). Check these two against r2m when it arrives.

## Open problems / leads
- **e04823a5** (r2b): in 2 of 8 seeds (2, 3: 74k, 240k ticks, water_ticks 33k / 149k) the bot falls into a 2-deep
  water dip during the first clean-up and stays there (no swim exit one up; unstrand is for wading water only); Java's one
  run had 70 water ticks and 27k ticks. Same mechanism as the moat build 388ab487. Probably faithful (Java's planner has
  the same rules), but worth one Java repeat or a trace look.
- **RECOVER with mobs**: the model's mobs have no place, so "mobs at the death spot but not at the bed" cannot be told
  apart; RECOVER_WAIT never waits in the sim. If the r2n* rows show rec_wait > 0 in Java, the mob model needs a notion of
  "mobs left behind at the death spot" (e.g. mobs present at the death leave the bot after the respawn).
- No mobs-on round-2 Java rows yet (r2n*): deaths / rec_* columns not compared. The walled hut's `hit.hutmult_walled` is
  0.0 until mobfit fits it.

## Validation with Java's round-2 rows (r2m, r2n, r2ns)
Java seeds 1–4 run on world 1000 + seed: compare per site (`--java` that run's rows, `tools/sitecmp.py`). An earlier
pass that put every sim run on the wseed-1000 site (DIR/index.tsv won over `--java`; fixed) looked far worse
(moat 8/12, ticks geo 1.53 sd 0.74).
- r2m moat: per site 41/48; sim pass 0.77 where Java passed, 0.19 where it failed; ticks geo 1.01 sd 0.29. Stranded
  runs: sim 33/384, Java 1/48. 388ab487 (the FLOODSEAL loss above): Java fails it at wseed 1000 too, passes 3 other sites.
- r2n/r2ns (mob params refit with their traces: hit.hutmult_walled 0.0056): verdict 13/14 (best), hut nights 3.78 vs
  3.77, deaths 0.36 vs 0.55 (best), 2.56 vs 5.11 (base); arm effect deaths +2.17 vs +4.29, pass −0.10 vs −0.32.
- rec_wait: Java 327 ticks per best run, sim 0 (open problem above stands).
- 26e576ef wseed 1001 base seed 0: endless remove_scaffold -> break_block -> find_break -> tunnel_to -> undo_rope
  recursion, a faithful port of Java's; ends as Java's StackOverflowError would (no row).
