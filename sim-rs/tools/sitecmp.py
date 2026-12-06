#!/usr/bin/env python3
"""sitecmp.py "<java glob>" "<sim glob>" [...more sim globs]: like distcmp.py, but for Java campaigns whose seeds run on
different worlds (wseed = 1000 + seed, so each run has its own site). Sim rows are matched to Java rows by (build, wseed).
Prints per build, pooled over sites: Java pass n/N, sim pass rate, median ticks; then per site: majority verdict and
the sim's pass rate at sites Java passed / failed."""
import csv, glob, math, statistics as st, sys
from collections import defaultdict

def load(globs):
    d = defaultdict(list)
    for g in globs:
        for f in sorted(glob.glob(g)):
            for r in csv.DictReader(open(f), delimiter='\t'):
                if r.get('build'): d[(r['build'], r['wseed'])].append(r)
    return d

J = load([sys.argv[1]]); S = load(sys.argv[2:])
keys = sorted(k for k in J if k in S)
P = lambda r: r['pass'] in ('1', 'true', 'PASS')
T = lambda r: int(r['ticks_real'])
byb = defaultdict(lambda: ([], []))
site_ok = 0; sp_pass = []; sp_fail = []
for k in keys:
    j, s = J[k], S[k]
    byb[k[0]][0].extend(j); byb[k[0]][1].extend(s)
    jp = sum(map(P, j)) / len(j); sp = sum(map(P, s)) / len(s)
    site_ok += (jp >= 0.5) == (sp >= 0.5)
    (sp_pass if jp >= 0.5 else sp_fail).append(sp)
print(f"{'build':9}{'java pass':>10}{'sim pass':>10}{'java med':>10}{'sim med':>10}")
agree = 0; logs = []
for b, (j, s) in sorted(byb.items()):
    jp = sum(map(P, j)) / len(j); sp = sum(map(P, s)) / len(s)
    jm, sm = st.median(map(T, j)), st.median(map(T, s))
    ok = (jp >= 0.5) == (sp >= 0.5) or jp == 0.5; agree += ok; logs.append(math.log(sm / jm))
    print(f"{b[:8]:9}{sum(map(P, j)):>5}/{len(j):<4}{sp:>10.2f}{jm:>10.0f}{sm:>10.0f}{'' if ok else '  <-- verdict'}")
n = len(byb)
print(f"builds {n}: majority verdict {agree}/{n} (Java 50/50 counts as agree); median ticks sim/java geo "
      f"{math.exp(st.mean(logs)):.3f} sd(log) {st.pstdev(logs):.3f}")
print(f"sites {len(keys)}: sim majority = Java's run {site_ok}/{len(keys)}; sim pass rate where Java passed "
      f"{st.mean(sp_pass) if sp_pass else float('nan'):.2f} (n={len(sp_pass)}), where Java failed "
      f"{st.mean(sp_fail) if sp_fail else float('nan'):.2f} (n={len(sp_fail)})")
