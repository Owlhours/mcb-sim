# Bringing mcsim to a new MCB Builder commit (notes for the sync automation)

mcsim (`sim-rs/` in mcb-sim) is a statement-by-statement Rust port of MCB Builder's planner (`core/src/mcb/bot`) plus a
re-implementation of the parts of Minecraft 26.2 it touches. A Java commit is ported by hand, then checked against Java
rows. This note says what to run, which files to read, and what is cheap or expensive. Times are on this box (5 cores
shared; mcsim ~3 min per dev130 set, Java ~45-60 min per dev130 set).

## 0. Where the port stands
- `sim-rs/port/java/COMMIT` = the MCB Builder commit the Rust port follows (now `dfdcf6c`, micro head). `port/java/` is
  the Java snapshot (made by `sim-rs/tools/snapshot.sh`), `port/map.tsv` says where each Java member lives in Rust or
  why it is not ported (`python3 sim-rs/tools/port.py check` must say `0 problems`).
- Revisions: `mcsim run ... --rev <name>`; names after covertour: `qimprove` (7dc6b91), `q3c` (28fdee8), `sl` (a42b682),
  `m0` (7218257), `micro` (4f45fa8 = dfdcf6c, the default, alias `latest`). Older: `covertour` (= MCB Builder
  7250ad0/eb9b62d) and the simulator-era names.
- Switches: `sim-rs/sim/src/sw.rs` - every Java switch with its `MCB_*` variable. `Sw.env` switches take their default
  from `Sw.DEFAULTS` of the revision (`default_of`: name, value, first stage). Plain `MCB_NO_X` / `MCB_X` switches read
  the variable directly, gated by the stage that brought them. Switches that are off by default and not ported are
  refused (`not_ported` list in sw.rs; GAP sub-switches in `bot/gap.rs`).

## 1. Find what changed (10 minutes)
```bash
cd /work/sim
sim-rs/tools/snapshot.sh /work/mcb-builder /tmp/new          # the new commit's Java, laid out like port/java
python3 sim-rs/tools/port.py status /tmp/new                 # changed members, grouped by Rust file, with fn locations
python3 sim-rs/tools/port.py diff /tmp/new Builder.          # the Java diff, member by member
git -C /work/mcb-builder diff <old>..<new> -- core/src adapter/headless adapter/server adapter/src   # whole hunks
```
Sort every hunk into: (a) behaviour on the depot path, (b) behind a switch that is off by default, (c) client-only
(`!depot`, `shortage != null`, registered containers, fall damage: `maxFall16 != NO_FALL_LIMIT`), (d) diagnostics
(counters, logs, `StackWalker`, profiles), (e) speed only (memos that give the same answers, NavQueue). Only (a) must be
ported for depot exactness; (b) is ported or added to the refuse list; (c)-(e) get a `map.tsv` line.
Watch for: Java virtual dispatch (a Builder method with the same signature overrides a Scaffolds one: `airBelow`),
calls with side effects inside `&&` chains (`finiteSupply()` latches), `Sw.env` defaults that change at a commit.

## 2. Port (most of the time)
- Rules: `sim-rs/port/CONVENTIONS.md` (Java idiom -> Rust idiom), `sim-rs/docs/tracking-the-java-bot.md`.
- New state of MCB Builder's history goes in `bot/mi.rs` (`Bot::mi`), switches in `sw.rs`, a new revision is a name in
  `rev.rs` (`make`: name -> stage) plus its stage in `sw.rs` defaults.
- Forced hits (ANYFACE, STILT): `Sim::force_hit` (BotClient.forceHit), consumed at the next client tick.
- A new route move: a constant in `bot/nav.rs`, its `HOW_BIT` entry (dry.rs), `on_tower`/`virtual_stand` if it stands on
  something it puts, `nav_build` counters, and travel in `bot/moves.rs`. A move that reads columns further than one
  away breaks the dry-pocket memo (`bot/dry.rs`): switch the memo off for it, as for GAP.
- `cargo build --release` (20 s), then `port.py finish /tmp/new <commit> [--force]` and `port.py check`.

## 3. Check (the order matters: cheapest first)
1. Old revisions unchanged: `mcsim run <list> out.tsv --rev covertour` (and the previous latest) must give the same rows
   as the binary before the port (only the wall-ms column differs). 12 builds take ~2 min.
2. Gate builds (Java-free on the Java side: expected rows are in MCB Builder): `scripts/synth-check.sh` with the harness
   built from the new commit (`MCB_BUILDER=<checkout> MCB_OUT=<dir> harness/build.sh`; the script's compare is in
   `/tmp/.../synthcmp.py`-style: verdict..failed sections of `gate/expected/26.2.tsv`). Note: the gate rows are re-recorded
   in MCB Builder only now and then; check `git log -- gate/expected` for the commit they belong to.
3. Stored Java rows (no Java run needed): `/work/kit/rows/` (INDEX.md). The microint arms are the reference trees:
   q3c, sl, m0 at 3 sites (64,64 / 4096,-4096 / 110000,0) on dev130 and lgfail57, depot env. Compare with
   `python3 sim-rs/tools/laddercmp.py "<rows glob>" sim.tsv` (verdict and exact = status, ticks, placed, missing, wrong,
   leftover, scaffolding placed/left, trips, sections). Queue mcsim runs with `sim-rs/tools/simq.sh queue.txt 2`
   (lines `rev list site out.tsv`; `MCB_SITE` is passed through).
4. Fresh Java rows only for what no stored row covers: build the harness at the commit and run
   `MCB_SITE=x,z harness/run.sh corpus <list> out.tsv 1000 1000000` (RunCorpus rows carry the `metrics` column, the
   fastest pointer to the mechanism that differs). dev130 is ~45-60 min per site at one process.
5. A build that differs: trace both sides. The Java bot has no event log any more; use verbose logs
   (`MCB_VERBOSE=1`; RunCorpus makes only the 2nd and later builds of a list verbose before a42b682 - put a small build
   first) against `mcsim run <hash> --rev <r> --verbose`, compare `PHASE`/`STRAY`/`FAIL`/`skip` lines by tick. For a finer
   cut add a `log("deferred cell ...")` / `log("DRES ...")` pair to a scratch copy of the Java tree (never the repo) -
   mcsim prints the same lines with `MCSIM_DRES=1 --verbose`. `MCSIM_WATCH=x,y,z` (build coordinates) and
   `MCSIM_BODY=from,to` show what the simulated bot saw. Bisect by switch: the same `MCB_NO_X=1` on both sides.
   Before blaming the port, run the build at the previous revision on both sides: several differences already
   existed at the base point (redstone/piston machines, pressure plates).

## 4. Rows that cannot match
- Java status `wall limit` (the ladder runner's 1800 s wall clock) or `HUNG`/`CRASH`: no tick count to match; use
  `--stop-at <java ticks>` if the row says how far it got, else exclude (laddercmp counts them as compared rows - check).
- Capped and client envs: item entities (drops) are not modelled; a run where the bot would look for drops counts
  `unmodelled` (stderr summary). See REPORT.md for what modelling them would take.

## 5. Survival env (MCB Builder round 1, branch `survival`; port in mcb-sim branch `survival`)
(Round 2, `survival2` 8322467, is revision `surv2` = stage 7, brought over by this procedure: NOTES-r2.md at the repo root.)
What is where (details and numbers: docs/survival.md, NOTES-{world,bot,fluid,rt,mob}.md at the repo root):
- Java side: `adapter/headless/src/mcb/headless/{SurvivalRun,SurvivalSite,TerrainCache,ClientRun,ClientPlanner}.java`,
  `adapter/server/src/mcb/env/{Env,BotClient}.java`, `core/src/mcb/bot/Rules.java` and every `!depot` / `rules.client`
  path of the planner. Revision `surv` = 7255be7 (`port/java/COMMIT` of that revision; `port.py check` 0 problems).
- Rust side: `sim/src/survival.rs` (SurvSite::load = set-up, exact), `survrun.rs` (SurvivalRun.run from the join on,
  the judge, every column), `bot/rules.rs` (Rules), `bot/surv.rs` (STRAYBOX/EAT/SLEEP/TOOLS/LAVAGUARD/SNOWGUARD/
  CLEARSTOCK/SWIM), `rules/survival.rs` (hunger, damage, tools, beds, clock, weather), `rules/randomtick.rs` (random
  ticks + light), `rules/fluid.rs` + `player.rs` fluid parts, `mobs.rs` (statistical mobs, `data/mobs.tsv`).
- Everything survival is gated on `World::survival` / `World::terrain` or a switch: the depot env must stay
  byte-identical (`mcsim run` on 10 sv43 + 10 dev130 builds, wall/cpu columns aside; `MCSIM_MOBS` unset = no mobs).

Bringing a new survival round over:
1. Sort the Java diff as in §1, plus two more classes: (f) env / world-rule changes in SurvivalRun, Env, BotClient
   (port into survival.rs / survrun.rs / rules/), (g) new switches (sw.rs with the round's stage; a new revision name
   if the planner's defaults change).
2. Snapshot, port, `port.py check`, depot rows unchanged (§3.1).
3. Java rows: run the new round's runner on the 43 smallest dev130 builds, mobs off (`MCB_SURV_NOMOBS=1`, bot commit
   4595799 adds it; re-apply on the new branch if the round did not take it), `MCB_DETRAND=1`, terrain saved
   (`MCB_SURV_TERRAIN=dir`), **three runs** (Java does not repeat: exact rows are not a target). Then
   `mcsim survsite <rows>` (set-up columns must be identical: worldgen / hut changes show here first), then
   `mcsim surv` 8 seeds and `/work/tools/distcmp.py` (majority verdict, pass-rate diff, median ticks, Java's median
   in the sim range). Round 1's level: 40/43 verdict, sd(log ticks) 0.22, Java vs itself 41/43, 0.19.
4. Mobs: if the round touches mob behaviour, the bot's reactions (guardHealth, sleep, eat) or the hut, rerun Java
   mobs-on campaigns (n0/n1-style: builds that see nights, ≥ 4 seeds per arm), `sim-rs/tools/mobrefit.sh`, check arm
   ranks with `mobcmp.py arms`. A change in the planner alone usually needs no refit (the model conditions on
   darkness and where the bot is, not on what it builds).
5. Watch list: fall damage (off in Java: BotPlayer is client-authoritative; if a round sets MCB_HARNESS_FALLS the sim
   has the port, `pl.harness_falls`), new damage sources, new random-tick blocks near sites (rules/randomtick.rs
   lists what ticks), item-id orderings (mcsim ids are not registry ids), wall-clock vs game limits.
