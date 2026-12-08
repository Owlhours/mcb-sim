# Bringing mcsim to a new MCB Builder commit (notes for the sync automation)

mcsim (`sim-rs/` in mcb-sim) is a statement-by-statement Rust port of MCB Builder's planner (`core/src/mcb/bot`) plus a
re-implementation of the parts of Minecraft 26.2 it touches. A Java commit is ported by hand, then checked against Java
rows. This note says what to run, which files to read, and what is cheap or expensive. Times are on this box (5 cores
shared; mcsim ~3 min per dev130 set, Java ~45-60 min per dev130 set).

## 0. Where the port stands
- `sim-rs/port/java/COMMIT` = the MCB Builder commit the Rust port follows (now `354607e`, micro head of 2026-12-06). `port/java/` is
  the Java snapshot (made by `sim-rs/tools/snapshot.sh`), `port/map.tsv` says where each Java member lives in Rust or
  why it is not ported (`python3 sim-rs/tools/port.py check` must say `0 problems`).
- Revisions: `mcsim run ... --rev <name>`; names after covertour: `qimprove` (7dc6b91), `q3c` (28fdee8), `sl` (a42b682),
  `m0` (7218257), `micro` (4f45fa8 = dfdcf6c), `354607e3` (354607e, stage 6: int2 - the deaths fixes, the hugefix supply
  upkeep, CLIMBH scoped to the capped depot, TOPBAD), `0387bc02` (0387bc0, stage 7: tests only - Scaffolds.ropeTaken /
  ropeDropSince and Sw.resolve are extractions with the same behaviour, Sw.DEFAULTS as at stage 6), `1885a4b7` (1885a4b,
  stage 8: int3 survival switches, shulker-box logistics, huge round 2 knobs; the default, alias `latest`). Older: `covertour` (= MCB Builder
  7250ad0/eb9b62d) and the simulator-era names.
- The snapshot (`port/java`) stays at 354607e: the members 0387bc02 added (Scaffolds.ropeTaken, inlined in `undo_rope`;
  Scaffolds.ropeDropSince, inlined in `hung_way_back`; Sw.resolve, the rule of `env_at`) get their `map.tsv` lines when
  the snapshot next moves (`port.py check` calls lines for members not in the snapshot stale).
  1885a4b7's new members wait for the same move: Builder's survival care (eat, sleepTrip, hideInHut, torchHere,
  putTemp, careHook, walkTo, idle), FLOOD_SEAL (beforeBreak, sealWater, unstrand), cellClearable, Body.surface /
  inWaterCell / holdTool / isKitTool, Grid.lavaNear / swimCell, Nav.swimMoves / snowMoves / underBox / wadeDeep,
  Moves.swim / snowDig / snowEscape, Supplies' box members (shulkerOn .. packBoxes, keepItem, tempItem, pickaxe),
  BuildState.cheatGive, Trace2: all behind switches that are refused or need survival data (no Rust code).
- What acts where (1885a4b7 on): the survival switches that are on by default (EAT, TOOLS, SILK, HUTNIGHT, RECOVER,
  RECOVER_WAIT) need what only the survival runner hands the planner (foods, kit tools, the hut, a death): in the
  depot, capped and client envs they do nothing, and mcsim has no code for them (`default_of` lists them). The off ones
  (FLOODSEAL, SWIM, LAVAGUARD, SNOWDIG, CLEARSTOCK, CELLCLEAR, STRAYBOX, SLEEP, TORCHES, FLEE) and the logistics'
  MCB_SHULKER (and Depot's MCB_BOXTOOL) are refused. Ported: the huge round 2 knobs MCB_TS_PER, MCB_PICK_DY,
  MCB_PICK_UP, MCB_RS_LOOSE, MCB_RS_TOWER (`sw.rs`, armed with `ckpt::armed`, as Java's Ckpt.armed: always without a
  checkpoint); at their defaults they change nothing. Not ported: the cheats (free-travel, free-restock, all-kinds,
  MCB_GIVE_COST: Cheat is refused), MCB_PINALL and the simsurv DET work (adapter only). Placing's ground-hole stand
  now reads `g.oy - 1` for `g.y0` (the survival grid can reach lower): the same cell in mcsim's grids.
- Switches: `sim-rs/sim/src/sw.rs` - every Java switch with its `MCB_*` variable. `Sw.env` switches take their default
  from `Sw.DEFAULTS` of the revision (`default_of`: name, value, first stage). Plain `MCB_NO_X` / `MCB_X` switches read
  the variable directly, gated by the stage that brought them. Switches that are off by default and not ported are
  refused (`not_ported` list in sw.rs; GAP sub-switches in `bot/gap.rs`).

- What acts where (354607e3 on): the deaths fixes (CATCH, SAFEPUSH, EDGEGUARD, NARROWGUARD, HANGBREAK, FOOTFIX, LEANFIX,
  SWEEPGUARD, TOPBAD, QUARRYWALK) act only where falls hurt - mcsim has no fall damage, so they have no Rust code
  (map.tsv). The exception is STEPSAFE: it is not gated on fall damage, so the rope take-down's step-off fall on the
  depot needs CATCH on and scaffolding carried. The supply upkeep (BOUND, BOUND_IDLE, DROPWATCH, QUARRY, UNDOPICK,
  CLIMBH under CLIMBH_SCOPE, and STARVE / FUTILE / FALLGUARD / ROPEROOF, which are off) acts only with a finite supply
  (`finite_supply`, which latches): the capped env (MCSIM_CAP). It is ported, but no Java capped rows of that commit
  have checked it yet. KINDFIX is refused (it needs switchLoose, client only).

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
