# NOTES-bot (simsurv BOT agent, branch surv-bot, rebased on `survival` 8a816fd)

## Ported (statement-level from /work/tools/jsurv = 7255be7)
- **Rules** (`bot/rules.rs`, `Bot.rules`): `Rules::headless()` default = every depot path as before; `Rules::client(56)` for
  the survival env. Fall limits (Nav.maxFall16) in drops, ladders, mining down (3 loops), sinking, gap jumps (`landing`,
  MCB_GAP_RISKY), HANGGUARD `hang_deep`; `may_break` (ownBlocksOnly, also in mine_ticks), `dangerous_break` (fallDamage,
  with STEP_OFF fallSlack16), timed climb (`near_touch`, MCB_NO_CLIMBSIM), readWorld (`refresh_from_world`/`read_cells`;
  `takeLoadedChunks` is empty in the sim: the site is loaded whole).
- **Grid**: `Grid::with_bounds` (y0 below the floor, flat ground optional), `Grid.outside` (`Outside`: the world's cells
  read live through a pointer, terrain world outside rule; repointed every body tick), padding of the search records
  mirrors the outside (`set_outside`, `refresh_padding`, `outside_changed`), `forget_bot` (grid handed to a new builder).
- **depot == false** paths (registered containers): stand/look of a Stock (Stock.ax..pz), supply_blocks /
  is_supply_chest, looseStates (is_loose, loose_carried, thrifty, loose_in_stock, switch_loose, restock's next loose kind
  LOOSE_ALL, temp_slots_wanted), finite_supply true, keep (restock), CLIENT_PACE, RETRY_SCAF, MINE_BUDGET (over_budget,
  self_way_down in stance 0 and self_place), ROPE_KEEP, STALE_CHECK, ROPE_OUT (+climb back), HANGGUARD hangs_near,
  CLEAN_CHECK, looseCarriedForStay, ROPE_LITTER depot-only, planClose at oy-1.
- survey, pick_up_around (+lying_around, ground_under, carried_items), clear_box/clear_wanted/clear_cell (+CLEARSTOCK).
- Survival switches (revision `surv`, stage 6, = latest; off unless set): STRAYBOX, EAT, SLEEP (care_now, care_hook from
  every search, survival_care, night, eat, sleep_trip, guard_health), TOOLS (hold_tool in break_block), LAVAGUARD
  (lava_near in stand16, stand cache of neighbours forgotten on lava changes; walkThrough/hazard via `bot::surv::wt/haz`),
  SNOWGUARD (same tables), CLEARSTOCK, SWIM (swim_cell, stand16 no-wading, Nav swim moves, Moves.swim, Body.surface).
- port/java = 7255be7; `port.py check`: 603 Java methods, 0 problems (Trace.java ignored: hooks are diagnostics).
- **survival run** (`survrun.rs`, called by `survival::run`): kit/seeding/warm-up as the world half, grid from y0 +
  outside, readGrid, survey reader builder, builder segments (Rules.client(56)), care, clearBox(clearable incl.
  FLOODGUARD, TOOLS speed), deaths (dead ticks, revive, r2 pick-up, equip_armor, recovered or reset from snap0), judge,
  every survival column. `mcsim surv <hash|list> out.tsv [--terrain DIR] [--index FILE] [--java ROWS]...`.

## Not ported / approximations
- askForLoose / askLow: `shortage` is null in every runner the simulator follows: no-ops (so is Builder.cleanup's call).
- pickUpAroundClimbing (and restock's fetchOnly): not called by SurvivalRun.
- swapIn (full inventory swap through the cursor): counted as `unmodelled` (needs PICKUP clicks in sim.rs).
- c.waitingForServer waits: false in the headless client anyway.
- EG_KEEP, SLIDE and the other refused switches stay refused. MCB_SURV_NOSKIP refused by `mcsim surv`.
- Runner: Java `env.tickServer()` (dead ticks, closing 5 ticks) is a whole sim tick; absorption 0; mobs none (mobs_seen,
  engagements empty); tool_breaks 0 (unbreakable kit); `biome`, `site_tries` from the index/Java row; `terrain` = "sim".
- Outside padding mirror follows the change list (a change after the server's broadcast in a tick shows in `get` at
  once but in the search records one tick later).

## Results (stage-A switches, vs Java j0a, 43 builds)
- sim (ef34b86+swim commit) vs j0a: same verdict 37/43, exact rows 0 (Java itself: j0a vs a mobs-on repeat, 1 exact of
  42); abd9b6a5 differs only in ticks (2161/2259); median sim/Java ticks 0.98. Mismatches: 146dacee 214a4706 95ff4e4f
  980ebf18 (Java "out of stock", see below), 98b3ec71 (Java no way to place 544), e04823a5 (Java drowned: water).
- Every verdict difference seen: Java skips cells "out of stock" (trips in the hundreds) for grass_block / dirt /
  farmland: Java converts them in the world (grass spread onto placed dirt, farmland drying / trampled to dirt,
  grass dying) and the bot takes them as strays and loses material. The sim's random ticks lack grass spread and
  farmland drying (NOTES-world): a WORLD item.

## For the integrator
- tables.rs is untouched: LAVAGUARD/SNOWGUARD apply to the planner's view only (`bot::surv::wt()`, `haz()`).
- build.rs: one line (Stock::depot constructor). bot/builder.rs power_waits uses World::copy_cells.
- Depot rows unchanged after every commit: `mcsim run` on 10 sv43 + 10 dev130 builds (latest) and 4 builds at
  --rev covertour, identical except wall/cpu columns (chk/cmp.sh, not committed).
