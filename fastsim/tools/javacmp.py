#!/usr/bin/env python3
"""fastsim against Java harness rows (the Ladder's TSV rows: build, seed, rung, env, pass, status, blocks, missing, ...,
ticks_real at column 10, ..., acts at column 33).

  javacmp.py agree  <fastsim.tsv> <java dir or file> [...]            game-time and verdict agreement
  javacmp.py effect <fs A.tsv> <fs B.tsv> <java A dir> <java B dir>      does the A->B effect carry over?

A Java dir is read recursively for *.tsv (seed 0 rows only). Builds are matched by hash."""
import sys, os, glob, math

def java(path, seed='0'):
    files = [path] if os.path.isfile(path) else glob.glob(os.path.join(path, '**', '*.tsv'), recursive=True)
    out = {}
    for f in files:
        for l in open(f):
            p = l.rstrip('\n').split('\t')
            if p[0] == 'build' or len(p) < 11 or p[1] != seed: continue
            try: t = int(p[10])
            except ValueError: continue
            acts = {}
            if len(p) > 33:
                for kv in p[33].split(','):
                    if ':' in kv:
                        k, v = kv.split(':', 1)
                        try: acts[k] = float(v)
                        except ValueError: pass
            out[p[0]] = dict(pas=p[4] == '1', t=t, main=acts.get('mainTicks'))
    return out

def fs(path):
    out = {}
    for l in open(path):
        p = l.rstrip('\n').split('\t')
        if len(p) < 5: continue
        ctr = dict(kv.split('=', 1) for kv in p[-1].split(';') if '=' in kv)
        out[p[0]] = dict(pas=p[1] == 'PASS', t=int(p[4]), main=float(ctr.get('main', 0)))
    return out

def corr(a, b):
    n = len(a)
    if n < 3: return float('nan')
    ma, mb = sum(a) / n, sum(b) / n
    sa = math.sqrt(sum((x - ma) ** 2 for x in a)); sb = math.sqrt(sum((y - mb) ** 2 for y in b))
    return sum((x - ma) * (y - mb) for x, y in zip(a, b)) / (sa * sb) if sa * sb else float('nan')

def agree(F, J, label):
    ks = sorted(set(F) & set(J))
    both = [k for k in ks if F[k]['pas'] and J[k]['pas']]
    lr = [math.log(F[k]['t'] / J[k]['t']) for k in both]
    m = sum(lr) / len(lr) if lr else float('nan')
    sd = math.sqrt(sum((x - m) ** 2 for x in lr) / len(lr)) if lr else float('nan')
    sm = sum(F[k]['t'] for k in both) / max(1, sum(J[k]['t'] for k in both))
    mm = [(F[k]['main'], J[k]['main']) for k in both if J[k]['main']]
    main = sum(a for a, _ in mm) / max(1, sum(b for _, b in mm)) if mm else float('nan')
    print(f'{label}: n={len(ks)} verdicts {sum(F[k]["pas"] == J[k]["pas"] for k in ks)}/{len(ks)} (fastsim {sum(F[k]["pas"] for k in ks)} pass, '
          f'Java {sum(J[k]["pas"] for k in ks)}); both pass {len(both)}: summed ticks {sm:.3f}, geo {math.exp(m):.3f}, sd(log) {sd:.2f}, main pass {main:.3f}')

def effect(fa, fb, ja, jb, label):
    ks = [k for k in fa if k in fb and k in ja and k in jb and fa[k]['pas'] and fb[k]['pas'] and ja[k]['pas'] and jb[k]['pas']]
    ef = [math.log(fb[k]['t'] / fa[k]['t']) for k in ks]; ej = [math.log(jb[k]['t'] / ja[k]['t']) for k in ks]
    big = [(a, b) for a, b in zip(ef, ej) if abs(b) > 0.05]
    allk = [k for k in fa if k in fb and k in ja and k in jb]
    fl = lambda A, B: (sum(1 for k in allk if B[k]['pas'] and not A[k]['pas']), sum(1 for k in allk if A[k]['pas'] and not B[k]['pas']))
    print(f'{label}: n={len(ks)} geo B/A fastsim {math.exp(sum(ef) / len(ef)):.3f} Java {math.exp(sum(ej) / len(ej)):.3f}; summed fastsim '
          f'{sum(fb[k]["t"] for k in ks) / sum(fa[k]["t"] for k in ks):.3f} Java {sum(jb[k]["t"] for k in ks) / sum(ja[k]["t"] for k in ks):.3f}; '
          f'per-build corr {corr(ef, ej):.2f}; same sign {sum((a > 0) == (b > 0) for a, b in big)}/{len(big)} where |Java| > 5 %; '
          f'passes won/lost fastsim {fl(fa, fb)} Java {fl(ja, jb)}')

if __name__ == '__main__':
    if len(sys.argv) >= 4 and sys.argv[1] == 'agree':
        F = fs(sys.argv[2])
        for j in sys.argv[3:]: agree(F, java(j), os.path.basename(j.rstrip('/')))
    elif len(sys.argv) == 6 and sys.argv[1] == 'effect':
        effect(fs(sys.argv[2]), fs(sys.argv[3]), java(sys.argv[4]), java(sys.argv[5]), os.path.basename(sys.argv[3]))
    else:
        print(__doc__); sys.exit(2)
