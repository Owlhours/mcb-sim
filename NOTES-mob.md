# NOTES-mob (simsurv stage C: a statistical mob model in mcsim; branch surv-mob)

**The sim ranks, Java judges.** Mob AI is not simulated. Hostile mobs are a fitted random process around the
bot; their hits go through the real `Player::hurt` (armour, protection IV, invulnerability, sleep interrupted,
death), so the bot's eat / guardHealth / sleep reactions, deaths, revive, pick-up and resets run through the
existing code. Off by default; with it off the rows are identical (sv43 mobs-off 43/43, depot 20/20 except wall/cpu ms).

## Use
- `MCSIM_MOBS=1 mcsim surv ...` turns it on. Seeded from `MCB_SEED` x world seed x `MCSIM_MOBS_SEED` (vary the last
  for more mob draws at the same bot seed). `MCSIM_MOBS_PARAMS=file` replaces `sim-rs/data/mobs.tsv`.
- `MCSIM_MOBLOG=1`: every arrival / hit / leave on stderr; `MCSIM_MOBSTAT=1`: the bot's alive ticks per
  (dark, loc) at the end of each run (exposure).
- Refit in one command: `sim-rs/tools/mobrefit.sh [OUT] [--seeds a-b] [--sleep 0|1] [--only GLOB]`
  (mobex.py extracts every mobs-on trace incrementally into a facts file, mobfit.py fits).
- Compare: `sim-rs/tools/mobcmp.py levels --java GLOB --sim GLOB [--per-build]` (means with 95% bootstrap CIs over
  builds) and `mobcmp.py arms --ja --jb --sa --sb [--metric ...] [--per-build]` (arm effect B-A per build in Java and
  sim, Spearman over builds, sign agreement, overall effect with CIs).

## The model (sim/src/mobs.rs, parameters in sim-rs/data/mobs.tsv)
What it conditions on (all exact in the sim), every 5 ticks as SurvivalRun samples mobs:
- `dark` = Level.isDarkOutside (clock + weather);
- `loc` = bot in the hut's box / outdoors open to the sky (nothing but air above the head) / outdoors under a block;
- biome: zombies -> husks in deserts, skeletons -> strays in snowy biomes (4 in 5, vanilla's replacements);
- phantoms: vanilla PhantomSpawner on the bot's time since rest (reset by sleeping and death), sky darken >= 5, the
  bot open to the sky at y >= 63 (no Java phantom data yet: hit rate is a placeholder);
- `reach` (since surv-mob2; params with `reach.bins`): the bot's feet above the tick-0 ground of its column
  (SurvivalRun.groundTop of the snapshot; the hut's columns: its floor), bins <= 1 / 2-3 / 4-7 / >= 8. Arrivals x
  `arr.reach` (1, 0.63, 0.64, 0.31; fitted jointly with the loc multipliers); a present mob's hit rate x
  `reach.<type>` of the state (hut, reach 0..3), per class (melee / spider / ranged / creeper; zombie 0.09, 1.82,
  0.89, 0.21, 0.05; skeleton 0.10, 1.52, 1.23, 0.74, 0.19). See "Reach" below for why they are calibrated.
Process:
1. **Arrivals** of mobs that engage the bot: Poisson, rate `rate.<type>.<dark>` x `loc.<loc>` (one loc multiplier
   pooled over types). Fitted as engagements / exposure (alive ticks) per cell from the traces (mobex.py reproduces
   SurvivalRun's engagement definition: an Enemy with getTarget()==bot within 16 blocks, sampled every 5 ticks;
   checked: per-type episode totals match the Java `engagements` columns within a few counts).
2. **A new mob is one of the Java mobs of its type** ("archetypes", `arch.<type>`: its hit rate = outdoor hits /
   outdoor presence, its leaving rate = 1 / presence; a mob whose presence ended at a sunrise / night skip / run end
   is censored: it stays till sunrise). This keeps the observed mix of harmless passers-by and campers that hit
   every 40-100 ticks for a whole night - the campers are what kills.
3. **Hits**: exponential gaps at the mob's rate (>= 10 ticks), accepted with prob `hit.hutmult` (0.13) while the bot
   is in the hut (zombies break in on hard; skeletons rarely get a line), phantoms only on a bot open to the sky. Raw
   damage drawn from `raw.<type>` (pre-armour, hard; recovered from the trace's damage rows by inverting the kit's
   armour/protection formula, unarmoured stretches after a death taken as they are, killing blows dropped): zombie
   4.5, arrows 4.5/6/7.5 (+1.5/3), spider 3, creeper explosions 1.5..46 raw, witch harming 1.5..9 followed by
   `witch.poison` (3.5) magic ticks every 25 ticks that never go below 1 health. Damage types as Java names them
   (`mob_attack:zombie`, `arrow:skeleton`, `player_explosion:creeper`, `indirect_magic:witch`, `magic`), so
   damage_by / death_causes have Java's format.
4. **Leaving**: at the archetype's rate; burning / sun-shy types (zombie, skeleton, stray, spider, phantom, drowned)
   at sunrise (also after a night skip); a creeper on its explosion. A bot death closes the open engagements
   (`bot_died`); mobs still present engage the revived (unarmoured!) bot again - the death cascade seen in Java.
5. **Bed**: while any mob is present, `start_sleep_in_bed` refuses (BedBlock's monster check), so the bot waits by
   the bed (the sleep loop's 100-tick waits).
6. **Columns**: mobs_seen = engaging arrivals + non-engaging arrivals (`seen.<type>.<dark>`, incl. bats, bees,
   endermen); engagements = episodes per type and outcome (left / bot_hurt / bot_died / mob_died), with Java's
   break-off-and-retarget episodes added at `eps.<type>` per present tick.

Fitted (all data so far, 119 runs): night (dark) arrivals per tick at sky: zombie 2.0e-4 (one per ~4,900 dark
outdoor ticks), creeper 4.8e-5, skeleton 3.6e-5, spider 2.4e-5; day: creeper 9.4e-6, zombie 5.1e-6, skeleton 2.6e-6,
pillager 1.7e-6 (one patrol), witch 8.6e-7; loc multipliers hut 0.64, roof 0.58. (Current default, 306 runs incl.
the n0/n1 long builds, with reach: dark at sky and reach 0: zombie 4.6e-4, creeper 1.7e-4, skeleton 1.7e-4, spider
1.2e-4; loc hut 0.058, roof 0.69. With reach, `hit.hutmult` is unused: the hut is state 0 of `reach.<type>`.)
`hit.hutmult_walled` (round 2, MCB_HUTNIGHT): written by mobfit when traces with that switch exist, in the units of
`reach.<type>` (a multiplier of the mob's mean hit rate, from hut hits / hut present ticks of those runs); the walled
hut stretches are kept out of the normal hut multiplier.

## Reach (surv-mob2): what the traces show, what the sim does with it
Java (n0/n1/x-j0b-mobson/c0/c1 traces, 287 runs): hits are concentrated where the bot is reachable. Present-zombie
ticks per zombie hit (no-sleep n0, outdoors): feet <= 1 above the ground ~55-65, 2-3 up ~85-120, 4-7 up ~450, >= 8 up
~2,500; skeletons hardly care until >= 8 (66 / 62-88 / 88 / 184); spiders and creepers in between. "Feet above the
tick-0 ground of the column" separated best of the simple sim-exact variables tried (the min over the 3x3 columns,
standing on a placed block vs terrain, on_ground were all weaker). First deaths in Java n0: one zombie with 30-130 hits
in the 3000 ticks before, all at reach 0.
But the sim's bot is where it is regardless of the mobs, while in Java a present mob finds the bot reachable far more
often than the bot's own time share: 67% of zombie present ticks are at reach 0 vs 48% of the bot's dark outdoor ticks
(the mobs arrive when it is low, stay while it is, and/or keep it low - knockback, interrupted climbs; not modelled).
Multipliers normalised to the reach-0 rate (what the traces say literally) cut the sim's hits in half: held-out n0
deaths 1.69 -> 1.28 (and a replay of the Java mobs' exact hit timelines thinned by reach: 0.54). So they are
calibrated to mean 1 over the bot's dark exposure per state: a mob's mean hit rate stays its Java hits / presence, the
hits move to the ticks where the sim's bot is reachable. That is what the default does.

## Not modelled
The reach-presence interaction (mobs keeping the bot low / reachable), mob positions, pathing, line of sight, knockback, the bot fighting back (it never does), creeper explosions
breaking blocks (Java: craters in the build / terrain), zombies breaking the hut door as an event, fire from
burning zombies (Java `on_fire` ~0.2 HP/run), hunger (husk) / slowness (stray) effects, mobs blocking paths or
pushing the bot off scaffolds, endermen, site-specific spawn density (caves, canopy, open badlands: a per-run
random effect looked small: overdispersion 1/k = 0.13 on 66 runs), mobs spawned before the bot arrives.

## Validation (95% bootstrap CIs over builds; sim = 8 mob seeds per build/seed; data/mobs.tsv fitted on 106 runs:
x-j0b-mobson 43 + the c0/c1 seed 1 and 4 traces there were)
1. **Held-out arm, the strongest test: round-1 base bot `b2`** (no SLEEP/EAT/STRAYBOX/...: works outdoors every
   night; never used in the fit, no traces) vs the fixes arm `f5`, 43 sv43 sites. Sim: switches of j0b minus the
   survival fixes (b2's exact planner switches are not recorded, and b2 ran on fresh worldgen, not restored terrain).
   | | Java b2 | sim b2-like |
   |---|---|---|
   | deaths / run | 4.09 [2.67, 5.67] | 2.60 [1.50, 3.85] |
   | P(a death) | 0.63 [0.49, 0.77] | 0.34 [0.23, 0.46] |
   | pass | 0.60 [0.47, 0.74] | 0.69 [0.56, 0.82] |
   | damage / run | 158 [103, 218] | 66 [39, 96] |
   Arm effect b2 - f5 per build, Java vs sim: deaths +3.86 [2.49, 5.30] vs +2.63 [1.53, 3.86], **Spearman 0.81**,
   same sign 23/30; damage +143 vs +65, Spearman 0.78, same sign 29/35; pass -0.19 [-0.35, -0.05] vs
   -0.17 [-0.29, -0.06]; log ticks +1.37 vs +1.01, Spearman 0.54, same sign 40/43. Death causes: zombie 1.84 vs 1.52
   per run (ok), skeleton 0.88 vs 0.27 (x3 low), creeper 0.19 vs 0.06, spider 0.19 vs 0.07, husk 0.33 vs 0.22.
2. **Sleep arm, seed 0, sv43** (x-j0b-mobson, in the fit): engagements per run zombie 1.58 [0.14, 3.79] vs 1.17,
   creeper 0.44 vs 0.35, skeleton 0.42 vs 0.19; deaths 0.23 [0.05, 0.51] vs 0.02 [0.00, 0.06], damage 9.0 [2.3, 18.1]
   vs 1.9 [0.4, 4.0] (low). Why: arrivals are calibrated per exposure (47 engagements observed vs 46.0 expected over
   66 runs), but the sim's bot spends half as many dark ticks outdoors (41.7k vs 81.2k summed over the 43 builds):
   Java's deaths are on the 3 builds where its bot could not reach the bed one night ("night: no way to the bed",
   9-25k dark outdoor ticks) and then cascaded (unarmoured after the death); the sim's bot reaches the bed there
   (26e576ef 0.6k vs 9.7k, d3c72935 6.8k vs 25.4k). Mobs-on minus mobs-off per build (Java j0b/j0c vs
   x-j0b-mobson; sim mobs-off vs on): damage Spearman 0.51 (same top builds 5f74a607 9ebaf2bf d3c72935), deaths 0.20,
   ticks 0.06 (Java's mobs-off repeats differ by +-20% ticks themselves).
3. **Seeds 1/4, sv20, c1 (sleep) and c0 (no sleep)**, model fitted on seed 0 only (MCSIM_MOBS_PARAMS, held out):
   c1 damage 0.63 [0, 1.95] vs 0.73 [0.02, 2.09], c0 0.19 [0, 0.61] vs 1.12 [0, 3.75], deaths 0 vs 0.00-0.01,
   pass 0.88 vs 0.93 / 0.92 vs 0.92. sv20 builds are short (night ticks ~0.1k per run): only 2132a597 sees a
   night, so sv20 cannot tell the arms apart (Java's per-build c0-c1 differences are seed noise; rank correlations on
   them mean nothing). The no-sleep arm needs longer builds to be tested.

4. **Long builds that see nights, no-sleep n0 vs sleep n1 (/work/w/svL.txt, 14 builds), held out** (surv-mob2): fit
   on x-j0b-mobson + c0/c1 + n0/n1 seeds 1-2 (274 runs); Java n0 seeds 3-4 (19 runs) / n1 seed 3 (14 runs); sim 8
   bot seeds per arm (MCB_SLEEP=off / 1, + STRAYBOX EAT TOOLS LAVAGUARD SNOWGUARD CLEARSTOCK). Same facts, old model
   (no reach) vs reach (calibrated, the default) vs reach normalised to reach 0 (not used):
   | | Java | old | reach (default) | reach, uncalibrated |
   |---|---|---|---|---|
   | n0 deaths / run | 3.79 [1.85, 6.16] | 1.69 [0.50, 3.41] | 1.88 [0.88, 3.14] | 1.28 [0.51, 2.23] |
   | n0 P(a death) | 0.58 [0.33, 0.84] | 0.30 [0.14, 0.46] | 0.34 [0.21, 0.49] | 0.26 [0.12, 0.42] |
   | n0 damage | 171 [86, 294] | 90 [50, 142] | 83 [51, 120] | 62 [35, 91] |
   | n0 pass | 0.58 [0.29, 0.81] | 0.73 | 0.77 | 0.74 |
   | n1 deaths / run | 0.79 [0.29, 1.29] | 0.21 [0.05, 0.41] | 0.25 [0.02, 0.65] | 0.21 |
   | arm effect deaths (n0-n1) | +3.64 [1.54, 6.21] | +1.57 [0.45, 3.22] | +1.63 [0.89, 2.60] | +1.06 [0.47, 1.76] |
   | per-build Spearman, deaths / damage | (Java s1 vs s2: 0.54) | -0.25 / -0.14 | 0.23 / 0.19 | 0.42 / 0.27 |
   Reach helps a little (levels, rank of the arm effect from negative to positive) and is far from closing the gap:
   the sim's no-sleep deaths are still half of Java's. (The earlier h12 fit the main session tested, fitted on fewer c*
   runs: 0.93 deaths.)
   **b2 vs f5 re-check** (validation 1, with the all-data default): b2 deaths 5.77 [4.20, 7.40] (Java 4.09, before
   2.60), P(a death) 0.56 (0.63; before 0.34), damage 138 [101, 175] (158; before 66), pass 0.56 (0.60; before 0.69);
   arm effect deaths +5.77 vs Java +3.86 (before +2.63), Spearman 0.76 (before 0.81), damage +136 vs +143 (before +65),
   Spearman 0.77 (0.78), log ticks Spearman 0.49 (0.54). Levels much closer (deaths now overshoot); ranks about the
   same. Not separated: how much is the reach rule and how much the refit on the n0/n1 no-sleep traces.

## What it gets wrong (so far)
- **The no-sleep first death (svL n0)**: Java 0.58 runs with a death vs sim 0.34. Not from too few hits: on the n0
  builds the sim's pre-death zombie hits (old model 80 / run, reach model ~45) and the worst 3000-tick window (median 45
  hits) are like Java's (40-60 / run; window median 23-42), the food level at the hits (15-17: no natural regeneration
  on hard, the bot does not eat during those attacks in either) and the regeneration between hits are alike too
  (Java 6.3, sim 4.9 HP per 1000 ticks). What differs: the other mobs (Java n0 per run: skeleton 42 HP vs sim 13-19,
  creeper 13 vs 3-4, spider 14 vs 4-7, parched 21 and spear-husk hits not modelled at all) and the run length (Java runs
  2x longer, 2x the dark ticks, where deaths feed back into longer runs). Next: types from the n0 traces with their own
  presence (parched, spear husk / zombie, camel_husk), and checking why the Java bot spends 2x the nights on the same
  builds.
- The reach-presence correlation (mobs present when the bot is low) is calibrated away, not modelled: the sim's bot's
  position does not react to mobs (no knockback, no interrupted climbs).
- Levels low where Java's bot is stuck outdoors at night: that is bot-path divergence (the sim's bot usually reaches
  the bed), not the mob process; deaths feed back into longer runs and more nights in Java.
- Skeletons / creepers / spiders too mild in the no-sleep regime (x3 fewer skeleton deaths on b2 before the n0 refit;
  n0 damage by skeletons still x2-3 low).
- Daytime mobs are site-specific (caves, canopy) and pooled here; pillager patrols rest on one patrol.
- Phantoms: vanilla spawner but no Java phantom hits seen in traces yet (b2 Java 0.62 HP/run vs sim 0.23).
