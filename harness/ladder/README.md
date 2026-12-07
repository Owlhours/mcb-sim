# ladder: the experiment boxes' batch runner (one TSV row per run)

The runner the experiment boxes use for A/B runs over build lists (`/work/ladder` in a box). It is not compiled by
`harness/build.sh`: `build.sh` compiles a given MCB Builder checkout, this harness and the runner into a frozen classes
directory.

- `build.sh [checkout]` -> `/work/bin/classes-<sha>-<dirty>-<runner>`: bot + harness + `mcb.ladder.Ladder`, plus
  `mcb-build.properties` (the trace header's stamp: `bot.commit` full sha, `bot.branch`, `bot.dirty`, `bot.build`,
  `harness.commit`) and `detrand.jar` built from the checkout's `adapter/detrand`. `LadderSurv` (the survival env) is
  compiled only for checkouts that have `mcb.headless.SurvivalRun`, so the same runner works on v1.1.0.
- `job.sh <depot|cap|client|survival> <rung> <cheats|-> <seed> <list> <shard i> <of n> [wall s] [xmx]`: builds i, i+n, ...
  of the list, one row per build to `/work/rows/<env>/<rung>/s<seed>.<i>.tsv`; rerun = resume. `CLASSES=` required;
  `MCB_DETRAND=1` adds the agent; `MCB_SITE=x,z`, `MCB_HARNESS_FALLS=1` (client env falls hurt) and every bot switch
  pass through. `survival`: one JVM per build (each boots its own world: `Env.bootSurvival`, world seed `MCB_WSEED`,
  default 1000 + seed); the row is the usual 33 columns followed by SurvivalRun's columns (read them by name).
- `MCB_REPLAY=<dir>`: every run is traced; the runner hands the finished row to the trace writer
  (`TraceWriter.finishPending`), so the trace header carries the row; `MCB_REPLAY_ARM`, `MCB_REPLAY_BOX`,
  `MCB_REPLAY_CAMPAIGN` pass through.

Envs: `depot` (plentiful self-filling chests, drops off), `cap` (the depot with 256 loose + 64 scaffolding, drops on;
rung suffixes `-L<n>`/`-S<n>`), `client` (registered chests, falls, drops on), `survival` (natural terrain, hard mode,
mobs, hunger; `SURVIVAL-ENV.md` of the survival experiment). Paths assume the box layout (`/work/src/mcb-sim`,
`/work/w`, `/work/rows`).
