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
  stage 8: int3 survival switches, shulker-box logistics, huge round 2 knobs), `127c323d` (127c323, stage 9, alias
  `e0fe6844`: release 1.3.0 - the switch fold, reach, CHESTDIRECT; e0fe684..127c323 re-records gate rows only),
  `79e6d2a4` (79e6d2a, stage 10, alias `b5449854`: default3's catch fix - MCB_CATCHSIDE and MCB_BLOCKDOWN on;
  b544985..79e6d2a changes the README only), `f47a472a` (f47a472, stage 11: default3's straggler repair -
  MCB_EXACTSELF on, MCB_ENDDOWN off and refused; the default, alias `latest`). Older: `covertour` (= MCB Builder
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

- What acts where (f47a472a on): default3's straggler repair (owner 12-14). MCB_EXACTSELF, on by default in every env
  (Sw.DEFAULTS, `default_of` stage 11): Placing.exactClick answers true from the placement table, without asking the
  game, once `mainDone` and when the bot's own body is in the target cell (`bodyIn`): `placing.rs::exact_click`, guarded
  by `Sw.exact_self` (stage >= 11 and Sw.env). It acts in the depot: 10 of the 130 dev130 builds change against
  79e6d2a4. The counter exactSelf is not in metrics(): not ported. MCB_ENDDOWN (off; Builder.endGame's descend after a
  stranded first clean-up, blockDownStrand's half-height support and walk to a free side, Body.BD_HALF) runs
  Body.blockDown, which mcsim does not model: refused (`not_ported`, stage 11). Both variables are read from stage 11
  (`READ_11`). Snapshot stays at 354607e; these members get `map.tsv` lines when it moves.
  Checked (f47a472a): dev130 at 4096,-4096 against the fresh f47a472 rows verdicts 130/130, exact 127/130 (38bef115,
  5f74a607, 81f49223, as at every sync since 354607e3; the old binary's 79e6d2a4 rows give 119/130 on the same rows, so
  the port accounts for 8 exact builds). Guard: `--rev 79e6d2a4` rows identical to efc44343e3's (130/130). The
  fresh capped and survival rows (sy-f47a472a-rb5 / -shap20 / -sv43 / -mid12) are all Java CRASHes again (no detrand
  agent). Against the stored 238a315 capped rows (m130-rb5 / -shap20): pass agreement 20/24 = 0.833, Spearman(missing)
  0.859 (5753c5a2, 81f49223, 933080a4, c78cfc10 differ). EXACTSELF turns c78cfc10 and f6c88557 from FAIL to PASS in
  mcsim (both FAIL at 79e6d2a4 in the old and the new binary alike); 238a315 predates EXACTSELF, so those rows cannot
  say whether Java does the same. Survival / A/B arms: still not checkable on this line (no `mcsim surv`).
- What acts where (79e6d2a4 on, = b5449854): default3's catch fix, both on by default in every env (Sw.DEFAULTS,
  `default_of` stage 10). MCB_CATCHSIDE (Body.catchSide / catchClick: the catch's "edge" and "nofloor" landings get a
  piece in a neighbouring column, on falls of MCB_CATCHSIDE_MIN=6+) lives inside the catch, which runs only under
  `CATCH && rules.fallDamage`: no Rust code, as for CATCH. MCB_BLOCKDOWN (Body.blockDown, bdPlace, bdFree, bdOwn /
  bdOwned; Builder.blockDownStrand) is called only from Builder.strandHold, i.e. under MCB_STRANDHOLD, a
  Sw.SURVIVAL_ONLY switch (no default here, refused when set); `mayBreak`'s new `bdOwned` test is true only for blocks
  blockDown put down, so it is false in the depot and capped env: no Rust code. The three new variables (MCB_CATCHSIDE,
  MCB_CATCHSIDE_MIN, MCB_BLOCKDOWN) are read from stage 10 (`READ_10`, `read_at`). Nothing new on the refuse list (both
  switches are on by default). Adapter changes (CatchTest, DescendTest, ScaffoldTable) are test tools. Snapshot stays at
  354607e; these members get `map.tsv` lines when it moves. (An earlier sync of b544985 made the same port, 609d2e2,
  which never reached simsync/main; this one reuses it under the name 79e6d2a4.)
  Checked (79e6d2a4): dev130 at 4096,-4096 against the fresh 79e6d2a rows verdicts 130/130, exact 127/130 (38bef115,
  5f74a607, 81f49223, as at every sync since 354607e3); mcsim's rows at 79e6d2a4 equal its 127c323d rows (timing columns
  aside). Guard: `--rev 127c323d` rows identical to 4ee23c76d0's (130/130). The reused capped rows (sy-b5449854-rb5 /
  -shap20) are all Java CRASHes (no detrand agent, as at e0fe684 and b544985); against the stored 238a315 rows (m130-rb5
  / -shap20): pass agreement 20/24 = 0.833, Spearman(missing) 0.880 (5753c5a2, 81f49223, 933080a4, f6c88557 differ; as
  at 127c323d). Survival / A/B arms: not checkable on this line (no `mcsim surv`: the jobs exit 2). Note for whoever
  runs `simsync.py checks` here: its arm jobs still start (8 seeds each) and take over 50 minutes just to exit 2.
- What acts where (127c323d on, = e0fe6844): the switch fold (e1957a2: 82 dead switches removed, 100 folded into permanent code) -
  `sw::var_at` hides every `MCB_*` variable the 127c323d tree no longer reads (`READ_9`, grepped from core + adapter),
  in `sw.rs`, `rev.rs` (via `ENV_STAGE`), `gap.rs` and the old candidate variables; a folded `Sw.env` switch keeps its
  `default_of` entry (and is not turned off by MCB_STOCK). On everywhere: reach's HOPPERFLOOR, SWEEPBACK=1, SEALGROUND,
  FREELOOK=5 (ports cherry-picked from the reach-fable line, read in `cand.rs` only from stage 9; LOWCOL / AIMX ported,
  off), CHESTDIRECT (`Bot::aim_container`: the depot's chest click is a forced hit, no turn), TOWERSTRIP (the depot keeps
  the old strip rule: no code). BOUND / DROPWATCH / QUARRY no longer wait for `ckpt::armed` (`upkeep_unarmed`). Capped
  env: DetRand's entity ids (ITEM_IDS = 2^24 + 2 after the settling ticks; a falling block takes an id). The survival
  bundle (Sw.SURVIVAL_ONLY: FIGHT, TILL, HARVEST, LEVEL(GAP), LOGOFF, LEFTCLEAR, LEFTPAIR, SUPPLYFIX(+WAITCAP), PITESCAPE,
  STRANDHOLD, ATTACKREL, CREEPER, UNTRAP, EGESCAPE, TREEFELL, OOSMEMO, FIGHTSTALE, FIGHTWATER, PUTSPARE ...) has no
  default here: mcsim on this line has no survival world (`mcsim surv` lives on the m130-gated line); set by hand each is
  refused, as are FLUIDS / FLUIDJUDGE / PASSFULL, HOTFLOOR, REPAIR, ROPENIGHT, SAFETY40, HELPEARLY, CHESTAIM,
  DETRAND_SALT, MCB_TIMER when set (the depot has no timer gate: Java's timer acts only then) and MCB_HOPPERFLOOR=2.
  Judge changes (grass/dirt rules, the layer above the box) cannot act in the depot (no random ticks: grass and dirt never
  swap): not ported. The MCBX_* speed work (planner memos, FASTPHYS, hopper tickers) is off by default and gives the same
  answers: no code. Snapshot stays at 354607e (no `port.py finish`); 127c323d's new members get `map.tsv` lines when it moves.
  Stances step 3's new in-grid test for a column top is guarded by stage 9 (review of this port; unguarded it could
  drop a `floating` candidate at stage <= 8 for a bottom-layer cell). Capped env: the entity-id reset is unconditional
  at stage 9 (Java: only under MCB_DETRAND, which the capped runs set).
  Checked (127c323d): dev130 at 4096,-4096 against the fresh 127c323 rows verdicts 130/130, exact 127/130 (38bef115,
  5f74a607, 81f49223, the same three as at 354607e3 .. 1885a4b7). 6704725e, which Java e0fe684 ran 11 ticks longer
  (12,652), is 12,641 in Java 127c323 as in mcsim: run-to-run variation in Java, not the port. Guard: `--rev 1885a4b7`
  rows identical to e0ff5a69d2's. The fresh capped rows of e0fe684 (sy-e0fe6844-rb5/-shap20) all crashed in Java (no
  detrand agent); against the 238a315 capped rows (m130-rb5/-shap20), pooled: pass
  agreement 0.833 (20/24; 5753c5a2 and three shap20 builds differ), Spearman(missing) 0.880. No survival check is possible on
  this line (no survival world: `mcsim surv` lives on the m130-gated line, whose stage numbering differs - merging the
  two lines is an owner decision).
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
