#!/usr/bin/env python3
"""mobcmp.py: distributional comparison of survival rows, Java vs mcsim with the mob model (MCSIM_MOBS=1).

  mobcmp.py levels  --java "GLOB[;GLOB]" --sim "GLOB[;GLOB]" [--builds LIST]
      per-run means with 95% bootstrap CIs (resampling builds): deaths, P(a death), pass, damage, damage by source,
      engagements and mobs seen per type; per build: Java deaths vs sim mean / range.
  mobcmp.py arms --ja "GLOB" --jb "GLOB" --sa "GLOB" --sb "GLOB" [--metric deaths,pass,ticks_real,damage]
      the arm effect B - A per build in Java and in the sim (means over the runs of each build), their agreement:
      sign agreement, Spearman rank correlation over builds, and the overall effect with bootstrap CIs.
Rows are matched by build; several runs of a build (seeds, mob seeds) are averaged per build first.
"""
import sys, glob, math, random, argparse, collections

def load(pat):
    runs = []
    for g in pat.split(';'):
        for f in sorted(glob.glob(g)):
            h = None
            for l in open(f):
                v = l.rstrip('\n').split('\t')
                if v[0] == 'build': h = v; continue
                if h and len(v) >= len(h) - 2: runs.append(dict(zip(h, v)))
    return runs

def kv(s):
    out = {}
    for e in filter(None, (s or '').split(',')):
        if '=' in e:
            k, v = e.rsplit('=', 1)
            try: out[k] = float(v)
            except ValueError: pass
    return out

def num(r, k):
    try: return float(r.get(k, '') or 0)
    except ValueError: return 0.0

def by_build(runs):
    d = collections.defaultdict(list)
    for r in runs: d[r['build']].append(r)
    return d

def boot(values_by_build, stat=lambda xs: sum(xs) / len(xs), n=2000, seed=1):
    """values_by_build: list of per-build lists of per-run values; resamples builds, then runs within a build"""
    rng = random.Random(seed)
    b = list(values_by_build)
    if not b: return (float('nan'),) * 3
    est = stat([x for xs in b for x in xs])
    reps = []
    for _ in range(n):
        s = []
        for _ in range(len(b)):
            xs = b[rng.randrange(len(b))]
            s.extend(xs[rng.randrange(len(xs))] for _ in range(len(xs)))
        reps.append(stat(s))
    reps.sort()
    return est, reps[int(0.025 * n)], reps[int(0.975 * n)]

def fmt(t, p=2): return f"{t[0]:.{p}f} [{t[1]:.{p}f}, {t[2]:.{p}f}]"

def spearman(x, y):
    def rank(v):
        o = sorted(range(len(v)), key=lambda i: v[i]); r = [0.0] * len(v); i = 0
        while i < len(v):
            j = i
            while j + 1 < len(v) and v[o[j + 1]] == v[o[i]]: j += 1
            for k in range(i, j + 1): r[o[k]] = (i + j) / 2
            i = j + 1
        return r
    if len(x) < 3: return float('nan')
    rx, ry = rank(x), rank(y)
    mx, my = sum(rx) / len(rx), sum(ry) / len(ry)
    sxy = sum((a - mx) * (b - my) for a, b in zip(rx, ry)); sx = math.sqrt(sum((a - mx) ** 2 for a in rx)); sy = math.sqrt(sum((b - my) ** 2 for b in ry))
    return sxy / (sx * sy) if sx and sy else float('nan')

def src_group(k):
    # damage_by keys: type[:attacker] -> attacker (mobs) or the type
    if ':' in k: return k.split(':')[1]
    return {'magic': 'witch', 'on_fire': 'fire'}.get(k, k)

def levels(a):
    J = by_build(load(a.java)); S = by_build(load(a.sim))
    bs = sorted(set(J) & set(S))
    if a.builds: keep = set(l.split()[0] for l in open(a.builds) if l.strip()); bs = [b for b in bs if b in keep]
    print(f"builds {len(bs)}; java runs {sum(len(J[b]) for b in bs)}, sim runs {sum(len(S[b]) for b in bs)}   (mean per run, 95% CI over builds)")
    print(f"{'':24s} {'java':>26s} {'sim':>26s}")
    for name, f in [('deaths', lambda r: num(r, 'deaths')), ('P(death>=1)', lambda r: float(num(r, 'deaths') > 0)), ('resets', lambda r: num(r, 'resets')),
                    ('pass', lambda r: num(r, 'pass')), ('damage', lambda r: num(r, 'damage')), ('min_hp<10', lambda r: float(num(r, 'min_hp') < 10)),
                    ('ticks (k)', lambda r: num(r, 'ticks_real') / 1000), ('night_ticks (k)', lambda r: num(r, 'night_ticks') / 1000)]:
        print(f"{name:24s} {fmt(boot([[f(r) for r in J[b]] for b in bs])):>26s} {fmt(boot([[f(r) for r in S[b]] for b in bs])):>26s}")
    srcs = sorted(set(src_group(k) for b in bs for r in J[b] + S[b] for k in kv(r.get('damage_by'))))
    print('damage by source (per run):')
    for s in srcs:
        f = lambda r: sum(v for k, v in kv(r.get('damage_by')).items() if src_group(k) == s)
        print(f"  {s:22s} {fmt(boot([[f(r) for r in J[b]] for b in bs])):>26s} {fmt(boot([[f(r) for r in S[b]] for b in bs])):>26s}")
    print('death causes (total per run):')
    cs = sorted(set(src_group(c) for b in bs for r in J[b] + S[b] for c in filter(None, r.get('death_causes', '').split(','))))
    for s in cs:
        f = lambda r: sum(1 for c in filter(None, r.get('death_causes', '').split(',')) if src_group(c) == s)
        print(f"  {s:22s} {fmt(boot([[f(r) for r in J[b]] for b in bs]), 3):>26s} {fmt(boot([[f(r) for r in S[b]] for b in bs]), 3):>26s}")
    print('engagements per run, by type:')
    ts = sorted(set(k.split(':')[0] for b in bs for r in J[b] + S[b] for k in kv(r.get('engagements'))))
    for s in ts:
        f = lambda r: sum(v for k, v in kv(r.get('engagements')).items() if k.split(':')[0] == s)
        print(f"  {s:22s} {fmt(boot([[f(r) for r in J[b]] for b in bs])):>26s} {fmt(boot([[f(r) for r in S[b]] for b in bs])):>26s}")
    print('mobs seen per run, by type:')
    ts = sorted(set(k for b in bs for r in J[b] + S[b] for k in kv(r.get('mobs_seen'))))
    for s in ts:
        f = lambda r: kv(r.get('mobs_seen')).get(s, 0)
        print(f"  {s:22s} {fmt(boot([[f(r) for r in J[b]] for b in bs])):>26s} {fmt(boot([[f(r) for r in S[b]] for b in bs])):>26s}")
    if a.per_build:
        print('per build: java deaths (runs) | sim deaths mean [min..max] | java pass rate | sim pass rate')
        for b in bs:
            jd = [num(r, 'deaths') for r in J[b]]; sd = [num(r, 'deaths') for r in S[b]]
            jp = sum(num(r, 'pass') for r in J[b]) / len(J[b]); sp = sum(num(r, 'pass') for r in S[b]) / len(S[b])
            print(f"  {b[:8]} {','.join(str(int(x)) for x in jd):>12s} | {sum(sd)/len(sd):5.2f} [{int(min(sd))}..{int(max(sd))}] | {jp:.2f} | {sp:.2f}")

def arms(a):
    JA, JB, SA, SB = (by_build(load(p)) for p in (a.ja, a.jb, a.sa, a.sb))
    bs = sorted(set(JA) & set(JB) & set(SA) & set(SB))
    print(f"builds in all four: {len(bs)}  (java A {sum(len(JA[b]) for b in bs)} runs, B {sum(len(JB[b]) for b in bs)}; sim A {sum(len(SA[b]) for b in bs)}, B {sum(len(SB[b]) for b in bs)})")
    for m in a.metric.split(','):
        f = (lambda r: math.log(max(1.0, num(r, m)))) if m in ('ticks_real',) else (lambda r: num(r, m))
        mean = lambda xs: sum(xs) / len(xs)
        je = [mean([f(r) for r in JB[b]]) - mean([f(r) for r in JA[b]]) for b in bs]
        se = [mean([f(r) for r in SB[b]]) - mean([f(r) for r in SA[b]]) for b in bs]
        nz = [(x, y) for x, y in zip(je, se) if abs(x) > 1e-9 or abs(y) > 1e-9]
        sign = sum(1 for x, y in nz if (x > 0) == (y > 0) and abs(x) > 1e-9 and abs(y) > 1e-9)
        both0 = len(bs) - len(nz)
        # overall effect with CIs (bootstrap over builds)
        rng = random.Random(7)
        def bci(v):
            reps = sorted(mean([v[rng.randrange(len(v))] for _ in v]) for _ in range(2000))
            return (mean(v), reps[50], reps[1949])
        lab = 'log ' + m if m == 'ticks_real' else m
        print(f"{lab:14s} effect B-A per build: java {fmt(bci(je), 3)}  sim {fmt(bci(se), 3)}   spearman {spearman(je, se):.2f}   same sign {sign}/{len(nz)} (both zero {both0})")
        if a.per_build:
            for b, x, y in zip(bs, je, se):
                if abs(x) > 1e-9 or abs(y) > 1e-9: print(f"    {b[:8]} java {x:+.3f} sim {y:+.3f}")

if __name__ == '__main__':
    ap = argparse.ArgumentParser()
    ap.add_argument('mode')
    ap.add_argument('--java'); ap.add_argument('--sim'); ap.add_argument('--builds')
    ap.add_argument('--ja'); ap.add_argument('--jb'); ap.add_argument('--sa'); ap.add_argument('--sb')
    ap.add_argument('--metric', default='deaths,pass,ticks_real,damage')
    ap.add_argument('--per-build', action='store_true')
    a = ap.parse_args()
    {'levels': levels, 'arms': arms}[a.mode](a)
