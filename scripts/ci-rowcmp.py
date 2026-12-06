#!/usr/bin/env python3
"""Compares simulator rows with the recorded Java rows of MCB Builder's gate builds (ci/rows/gate-26.2.tsv).

  ci-rowcmp.py exact <names.tsv> <rows dir> <java rows>
      mcsim: every build's verdict, status, blocks, ticks, placed, skipped, missing, wrong, leftover, sections and
      failed sections must equal Java's (the columns scripts/synth-check.sh compares). Exit 1 on any difference.
  ci-rowcmp.py agree <names.tsv> <fastsim rows> <java rows> <min verdicts>
      fastsim (an approximation): every build must give a row; at least <min verdicts> of the verdicts must agree
      with Java's; prints the geometric mean and sd of log(fastsim ticks / Java ticks) over builds both pass.

<names.tsv> is what `Gate export` prints: "<name>\t<hash>" per build. Simulator rows start with the hash, then
verdict, status, blocks, ticks, ... (the same layout as the Java harness rows).
"""
import math
import os
import sys


def java_rows(path):
    rows = {}
    for line in open(path):
        if not line.strip() or line.startswith('#'):
            continue
        f = line.rstrip('\n').split('\t')
        rows[f[0]] = f
    return rows


def names(path):
    return dict(line.rstrip('\n').split('\t')[:2] for line in open(path) if line.strip())


def exact(names_tsv, rows_dir, java):
    want, got = java_rows(java), names(names_tsv)
    bad = 0
    missing = sorted(set(want) - set(got))
    for n in missing:
        print(f'missing: the export has no build {n}')
    for name, h in sorted(got.items()):
        if name not in want:
            print(f'extra: build {name} has no recorded Java row'); bad += 1; continue
        p = os.path.join(rows_dir, h + '.row')
        s = open(p).read().rstrip('\n').split('\t') if os.path.exists(p) else []
        jv, sv = want[name][2:13], s[1:12]
        if jv != sv:
            bad += 1
            print(f'differs {name}: java {jv} mcsim {sv or "(no row: see " + h + ".log)"}')
    n = len(got)
    print(f'mcsim matches the Java bot on {n - bad} of {n} gate builds ({len(missing)} recorded builds not exported)')
    return 0 if bad == 0 and not missing and n > 0 else 1


def agree(names_tsv, fs_rows, java, min_verdicts):
    want, got = java_rows(java), names(names_tsv)
    fs = {}
    for line in open(fs_rows):
        f = line.rstrip('\n').split('\t')
        if len(f) > 4:
            fs[f[0]] = f
    same, logs, lost = 0, [], []
    for name, h in sorted(got.items()):
        if h not in fs:
            lost.append(name); continue
        j, s = want[name], fs[h]
        if j[2] == s[1]:
            same += 1
        else:
            print(f'verdict differs {name}: java {j[2]} {j[3]} fastsim {s[1]} {s[2]}')
        if j[2] == 'PASS' and s[1] == 'PASS' and int(j[5]) > 0 and int(s[4]) > 0:
            logs.append(math.log(int(s[4]) / int(j[5])))
    for n in lost:
        print(f'no fastsim row for {n}')
    geo = math.exp(sum(logs) / len(logs)) if logs else float('nan')
    sd = math.sqrt(sum((x - math.log(geo)) ** 2 for x in logs) / len(logs)) if logs else float('nan')
    print(f'fastsim: {len(fs)} rows for {len(got)} gate builds; verdicts agree with Java on {same} '
          f'(floor {min_verdicts}); ticks fastsim/Java over {len(logs)} builds both pass: geo {geo:.3f}, sd(log) {sd:.2f}')
    return 0 if not lost and same >= min_verdicts else 1


if __name__ == '__main__':
    a = sys.argv[1:]
    if len(a) == 4 and a[0] == 'exact':
        sys.exit(exact(a[1], a[2], a[3]))
    if len(a) == 5 and a[0] == 'agree':
        sys.exit(agree(a[1], a[2], a[3], int(a[4])))
    print(__doc__, file=sys.stderr)
    sys.exit(2)
