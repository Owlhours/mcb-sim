# sync main f47a472a: PASS

- mcb-builder `f47a472a8fb41560e42b57b84d6f6b1ea7ffcddf` (main); base `8c9baa75` (mcsim rev `79e6d2a4`, mcb-sim `efc44343`)
- new mcsim revision: `f47a472a`; mcb-sim commits added: 2
- sample: depot:dev130:4096_-4096 (130 builds, fresh Java rows at the new commit)
- Claude: 112 min, $3.16, 5 turns

| mcsim vs fresh Java rows | verdicts agree | exact | ticks within 1% |
|---|---|---|---|
| before (base binary, rev 79e6d2a4) | 130/130 | 119 | 128 |
| after (new binary, rev f47a472a) | 130/130 | 127 | 130 |
| previous sync (its own sample) | | 127 | |

## Capped and survival checks

| sample | Java rows | builds | verdicts agree | other |
|---|---|---|---|---|
| cap rb5 | 1 cap-path files changed since b5449854 (Sw.java) | 0 | 0/0 | missing Spearman - |
| cap shap20 | 1 cap-path files changed since b5449854 (Sw.java) | 0 | 0/0 | missing Spearman - |
| survival sv43 | 1 surv-path files changed since b5449854 (Sw.java) | 0 (0 Java runs) | 0/0 | ticks geo - sd(log) -; deaths sim - java - |
| survival mid12 | 1 surv-path files changed since b5449854 (Sw.java) | 0 (0 Java runs) | 0/0 | ticks geo - sd(log) -; deaths sim - java - |
| effect r3set | no rows | 0 | | |
| effect level | no rows | 0 | | |
| effect fight | no rows | 0 | | |
| effect mat | no rows | 0 | | |
| effect eathp | no rows | 0 | | |
| effect ropenight | no rows | 0 | | |
| effect r3set-mid | no rows | 0 | | |
| effect level-mid | no rows | 0 | | |
| effect fight-mid | no rows | 0 | | |
| effect eathp-mid | no rows | 0 | | |
| effect ropenight-mid | no rows | 0 | | |
| effect merge130-ropenight-mid | no rows | 0 | | |

| check | result | detail |
|---|---|---|
| public tree | ok | public-tree check passed |
| mcsim builds | ok |  |
| fastsim builds | ok |  |
| revision f47a472a known | ok |  |
| guard: rev 79e6d2a4 unchanged | ok | 130/130 identical rows |
| stored rows 8c9baa75 | ok | none for the base commit (not checked; `simsync.py rowset` registers them) |
| fresh rows: verdicts all agree | ok | 130/130 (0 Java rows not comparable) |
| fresh rows: exact not worse | ok | 127 vs previous 127 |
| survival: switch-effect signs | ok | 0/0 signs match |
| synth check | ok | synth=stale gate_rows=dfdcf6c7 code=7c87d2eb |
| fastsim check | ok | fs_verdicts=127/130 fs_summed=1.009 fs_geo=1.037 fs_sdlog=0.23 fs_cpu_s=4.9 |

## What was ported (Claude's notes)

# port f47a472a (bot 8c9baa7..f47a472, branch main)

**Bot change.** default3's straggler repair (owner 12-14):
- **MCB_EXACTSELF**, on by default in every env (Sw.DEFAULTS). Once the main programme is over (`mainDone`), Placing.exactClick answers from the placement table, without asking the game, when the bot's own body is in the target cell (`bodyIn`). Counter: exactSelf.
- **MCB_ENDDOWN**, off. It covers three things, all gated by the switch:
  - Builder.endGame: when the first clean-up found the bot stranded with pieces still standing, it climbs down with loose blocks (blockDownStrand), then cleans up again.
  - blockDownStrand / Body.blockDown (BD_HALF) also start from a half-height floor.
  - blockDownStrand walks to the nearest cell of the bot's floor that has a free side.

**Port** (simsync/main: 17b2875 code, d699172 docs):
- Revision `f47a472a` (stage 11, alias `f47a472`) is the new default `latest`. `79e6d2a4` (alias b5449854) can still be chosen by name.
- `placing.rs::exact_click` gets `sw().exact_self && main_done && body_in(x, y, z) -> true`, at the same point as in Java: after the believed/blockAt test, before the oracle.
- `Sw.exact_self` = stage >= 11 && Sw.env("MCB_EXACTSELF"). The `default_of` entry is MCB_EXACTSELF=1 at stage 11.
- MCB_ENDDOWN goes on the refuse list (`not_ported`, stage 11): it runs Body.blockDown, which mcsim does not model. A run with it set exits 2; with `=off` it runs.
- MCB_ENDDOWN and MCB_EXACTSELF are read from stage 11 (`READ_11`).
- The counters exactSelf and endDowns are not in metrics(), so they are not ported.
- The snapshot stays at 354607e (no port.py finish). These members get `map.tsv` lines when the snapshot moves. port.py check reports 0 problems, and check-public-tree passes.

**fastsim.** No model change: it asks no game about a click (no placement prediction), so it has nothing to refuse for a body in the way, and it has no loose-block descend. I added a README row.

**Measured** (depot dev130 at 4096,-4096):
- Builds: `cargo build --release` has no warnings. fastsim builds, with its one pre-existing warning (`escapes`).
- Guard: the new binary at `--rev 79e6d2a4` gives rows identical to efc44343e3's (own worktree and target dir) on 130/130 builds, timing columns aside.
- Against the 130 fresh Java rows of f47a472, at `--rev f47a472a`: verdicts 130/130, exact 127/130 (the same count as at the previous sync).
  - The old binary's 79e6d2a4 rows give 119/130 on the same Java rows, so the port accounts for 8 exact builds. EXACTSELF changes 10 of the 130 builds in mcsim.
- Still differing: 38bef115, 5f74a607 and 81f49223, the same three as at every sync since 354607e3. All three agree on the verdict.
  - 5f74a607: Java 17,586 ticks, mcsim 17,534. Its known divergence (docs/requests.md: drop/hopper physics around t≈3512) is in the main programme, before EXACTSELF can act.
  - 38bef115: missing 17 in Java, 11 in mcsim; ticks 294,329 vs 294,427 (the gap was ~2,400 ticks at 79e6d2a).
  - 81f49223: missing 7 vs 5.
  - I did not trace these three this run. The fresh Java rows carry no metrics column, and tracing needs Java verbose logs, i.e. a Java run, which I may not start.
- fastsim against the fresh rows: verdicts 127/130, summed ticks 1.009, geo 1.037, sd(log) 0.23.
- Capped:
  - The fresh rows (sy-f47a472a-rb5/-shap20) are all Java CRASHes ("MCB_DETRAND set but the JVM has no -javaagent:detrand.jar"), so they give no comparison.
  - Against the stored 238a315 rows (m130-rb5/-shap20) at `--rev f47a472a` with MCSIM_CAP=256,64: pass agreement 20/24 = 0.833 (rb5 4/5, shap20 16/19) and pooled Spearman(missing) 0.859. At 79e6d2a4 they were 0.833 and 0.880.
  - The builds whose verdicts differ are 5753c5a2, 81f49223, 933080a4 and c78cfc10.
  - EXACTSELF turns c78cfc10 and f6c88557 from FAIL to PASS in mcsim. I checked both with the old and the new binary at 79e6d2a4: identical FAIL rows there. 238a315 predates EXACTSELF, so its rows cannot say whether Java f47a472 does the same.

**Not done / will fail.**
- Survival and the A/B arms cannot be checked.
  - The fresh survival rows (sy-f47a472a-sv43, -mid12) are all Java CRASHes (no detrand agent), and the `-re` row dirs named in the task do not exist.
  - mcsim on simsync/main has no `mcsim surv`, so every survival and arm job exits 2.
- Because of this, I ran the capped part through the driver's own cap_sim / cap_compare, not the full `simsync.py checks`.
- The detrand agent is missing from the Java capped/survival jobs. This needs fixing in the box or ladder, which I may not edit.
- I did not run the gate-row synth check: it needs a harness built from the bot commit, i.e. a Java build.

## Bot commits

```
f47a472 Merge exe-merge: MCB_EXACTSELF on by default, MCB_ENDDOWN off (owner 12-14 ~11:50; default3, gate PASS 7c87d2e). Local only, not pushed.
7c87d2e MCB_EXACTSELF on by default (owner 12-14; =off turns it off), MCB_ENDDOWN stays off; SwTest, SWITCHES.md, HISTORY "1.3.x: the last block"
1d7a56a MCB_ENDDOWN: no free side where the bot stands - walk to the nearest cell of its floor that has one, then down
a60e0d6 MCB_ENDDOWN: the descend also starts from a half-height floor (support in the feet own cell), gated by the switch
e405c99 MCB_ENDDOWN: after the end game first clean-up found the bot stranded (the stranded flag is set by that clean-up restock)
e2b1477 MCB_ENDDOWN (off): stranded at the start of the end game, climb down (blockDown) before the clean-up; straggler 23ad37w1
db275b2 MCB_EXACTSELF v2: only after the main programme (put-off passes, end game); v1 changed most depot rows and cost 2 exact whole builds
aaff6d9 MCB_EXACTSELF (off): exactClick trusts the placement table when the bot own body is in the target cell (planned from another stance); straggler a4fe10w0
```
