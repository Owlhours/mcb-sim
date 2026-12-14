# sync main 79e6d2a4: PASS

- mcb-builder `79e6d2a49f5d2d79a72cc731c369921bddbaf0af` (main); base `127c323d` (mcsim rev `127c323d`, mcb-sim `4ee23c76`)
- new mcsim revision: `79e6d2a4`; mcb-sim commits added: 2
- sample: depot:dev130:4096_-4096 (130 builds, fresh Java rows at the new commit)
- Claude: 129 min, $3.44, 10 turns

| mcsim vs fresh Java rows | verdicts agree | exact | ticks within 1% |
|---|---|---|---|
| before (base binary, rev 127c323d) | 130/130 | 127 | 129 |
| after (new binary, rev 79e6d2a4) | 130/130 | 127 | 129 |
| previous sync (its own sample) | | 127 | |

## Capped and survival checks

| sample | Java rows | builds | verdicts agree | other |
|---|---|---|---|---|
| cap rb5 | reused b5449854 (1 commits behind; no cap-path change): /work/rows/cap/sy-b5449854-rb5 | 0 | 0/0 | missing Spearman - |
| cap shap20 | reused b5449854 (1 commits behind; no cap-path change): /work/rows/cap/sy-b5449854-shap20 | 0 | 0/0 | missing Spearman - |
| survival sv43 | reused b5449854 (1 commits behind; no surv-path change): /work/rows/survival/sy-b5449854-sv43,/work/rows/survival/sy-b5449854-sv43-re | 0 (0 Java runs) | 0/0 | ticks geo - sd(log) -; deaths sim - java - |
| survival mid12 | reused b5449854 (1 commits behind; no surv-path change): /work/rows/survival/sy-b5449854-mid12,/work/rows/survival/sy-b5449854-mid12-re | 0 (0 Java runs) | 0/0 | ticks geo - sd(log) -; deaths sim - java - |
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
| revision 79e6d2a4 known | ok |  |
| guard: rev 127c323d unchanged | ok | 130/130 identical rows |
| stored rows 127c323d | ok | verdicts 130/130, exact 127 (ledger: 130 / 127) |
| fresh rows: verdicts all agree | ok | 130/130 (0 Java rows not comparable) |
| fresh rows: exact not worse | ok | 127 vs previous 127 |
| survival: switch-effect signs | ok | 0/0 signs match |
| synth check | ok | synth=stale gate_rows=dfdcf6c7 code=77b6cb78 |
| fastsim check | ok | fs_verdicts=127/130 fs_summed=1.005 fs_geo=1.037 fs_sdlog=0.23 fs_cpu_s=4.4 |

## What was ported (Claude's notes)

# port 79e6d2a4 (bot 127c323..79e6d2a, branch main)

**Bot change.** The default3 catch fix (owner 12-13), both switches on by default in every env (Sw.DEFAULTS):
- **MCB_CATCHSIDE** (Body.catchSide / catchClick, MCB_CATCHSIDE_MIN=6): when the fall catch's landing has no full flat top ("nofloor", or an "edge" over such a block), the catch puts its scaffolding piece in a neighbouring column and steers into it. Only on predicted falls of 6 or more blocks.
- **MCB_BLOCKDOWN** (Body.blockDown / bdPlace / bdFree / bdOwn, Builder.blockDownStrand, and a `bdOwned` test in both `mayBreak`s): a descend with loose blocks when stranded at or above the floor. It is called from Builder.strandHold.
- 79e6d2a itself only changes the README, so its code is the same as b544985's.

**Port** (simsync/main fb7e057 code, 34b4ec9 docs):
- Revision `79e6d2a4` (stage 10, aliases `79e6d2a`, `b5449854`, `b544985`) is the new default `latest`. `127c323d` and its alias `e0fe6844` can still be chosen by name.
- There is no Rust behaviour code, because neither switch can act in mcsim's envs:
  - The catch, side catch included, runs only under `CATCH && rules.fallDamage`. mcsim's depot and capped envs have no fall damage.
  - blockDown is reached only through strandHold, which needs MCB_STRANDHOLD. That switch is Sw.SURVIVAL_ONLY: it has no default on this line and is refused when set.
  - `bdOwned` is true only for blocks that blockDown put down.
- `sw.rs`:
  - adds the `default_of` entries MCB_CATCHSIDE=1 and MCB_BLOCKDOWN=1 at stage 10;
  - reads MCB_CATCHSIDE, MCB_CATCHSIDE_MIN and MCB_BLOCKDOWN from stage 10 (`READ_10`, `read_at`).
- Nothing new goes on the refuse list: both switches are on by default.
- This is the same code as the earlier b5449854 sync's port (609d2e2), which never reached simsync/main. I reused it under the new name and re-checked the Java diff: catchBefore is called only under fallDamage, and blockDownStrand only from strandHold.
- Smoke tests:
  - MCB_STRANDHOLD=1 exits 2 at 79e6d2a4.
  - MCB_BLOCKDOWN=off with MCB_CATCHSIDE_MIN=3 runs.
- The snapshot stays at 354607e (no port.py finish). port.py check reports 0 problems, and check-public-tree passes.

**fastsim.** No model change: it has no falls that hurt, no catch and no survival world. I added a README row.

**Measured** (depot dev130 at 4096,-4096):
- Builds: `cargo build --release` has no warnings. fastsim builds, with its one pre-existing warning (`escapes` never read).
- Guard: the new binary at `--rev 127c323d` gives rows identical to the 4ee23c76d0 binary's (own worktree and target dir) on 130/130 builds, timing columns aside.
- Against the 130 fresh Java rows of 79e6d2a: verdicts 130/130, exact 127/130, the same as the previous sync.
  - The three that differ are 38bef115, 5f74a607 and 81f49223, the same three as at every sync since 354607e3. I did not investigate them in this run.
  - mcsim's 79e6d2a4 rows are identical to its 127c323d rows.
- fastsim against the fresh rows: verdicts 127/130. On the 126 builds that pass on both sides, summed ticks are 1.005, geo 1.037, sd(log) 0.23.
- Capped:
  - The reused rows (sy-b5449854-rb5/-shap20) are all Java CRASHes ("MCB_DETRAND set but the JVM has no -javaagent:detrand.jar"), so they give no comparison (n=0).
  - Against the stored 238a315 rows (m130-rb5/-shap20) at `--rev 79e6d2a4`, pass agreement is 20/24 = 0.833 (rb5 4/5, shap20 16/19) and pooled Spearman(missing) is 0.880. Both are the same as at 127c323d.
  - The builds whose verdicts differ are 5753c5a2, 81f49223, 933080a4 and f6c88557.

**Not done / will fail.**
- Survival and the A/B arm effects cannot be checked on this line. mcsim on simsync/main has no `mcsim surv`, so every survival and arm job exits 2 ("usage"). The checks' arm jobs still take over 50 minutes to go through all their seeds.
- Merging the m130-gated survival line (where `mcsim surv` lives) is still an owner decision; see the 127c323d notes.
- The detrand agent is missing from the Java capped/survival jobs, so every one of those rows crashes. This needs fixing in the box or ladder, which I may not edit.
- I did not run the gate-row synth check (`scripts/synth-check.sh`): it needs a harness built from the bot commit, i.e. a Java build, which this run may not start.

## Bot commits

```
79e6d2a README: results at a glance (small 99 %, medium 94.9 %, big in progress), from the 1.0.0 goal sample
b544985 Merge catchside: the fall catch on odd blocks (MCB_CATCHSIDE) and the loose-block descend (MCB_BLOCKDOWN), both on by default (owner 12-13)
77b6cb7 MCB_CATCHSIDE and MCB_BLOCKDOWN on by default (owner 12-13: "have both on, this only seems like a good thing"); =off turns either off; SwTest; HISTORY 1.3.x note
e025512 MCB_CATCHSIDE v3: only on predicted falls of MCB_CATCHSIDE_MIN (6) blocks or more (the v2 client losses were short false alarms onto stairs / a door)
61b8496 MCB_CATCHSIDE: an edge landing acts only when the landing block has no full flat top; never a side piece into a build cell (client A/B: 3 losses from side pieces on harmless edge falls)
d20cbef MCB_BLOCKDOWN: used when stranded at or above the floor (Builder.strandHold -> blockDownStrand; trace events block_down / block_down_end)
dabb538 MCB_BLOCKDOWN: its own placed blocks may be broken (bdOwn; booked as temporary via catchPlaced); refusal reason in bdWhy
54ab82f MCB_BLOCKDOWN: mcb.game.Hit (compile fix)
fb091ba MCB_BLOCKDOWN (off): Body.blockDown, the legal descend with loose blocks (side face out, bottom face under, break underfoot); DescendTest
fb68867 MCB_CATCHSIDE: the piece may also stand at the neighbour column own floor (down to 2 cells below the landing top) when no higher cell can hold one
a694e6f MCB_CATCHSIDE: an "edge" landing gets the neighbour-column piece too (the feet column itself included)
1e9fd47 ScaffoldTable: scaffolding next to every block state from the game rules (above / sturdyUp / side / under), with a --check mode
666c479 SWITCHES.md: MCB_CATCHSIDE
d68b97c MCB_CATCHSIDE (off): a landing with no full flat top gets its catch piece in a neighbouring column and the bot steers into it; CatchTest: 1-wide strip floors (<type>1)
a2d501f gasearch: CatchTest floors fence, carpet, stairs, lantern, chain (piece cell on a stone floor)
```
