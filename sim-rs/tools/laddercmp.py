#!/usr/bin/env python3
"""mcsim rows against Java rows of either format: the ladder runner's (/work/ladder, Ladder.java: header line, `build seed
rung env pass status blocks missing wrong leftover ticks_real ...`) or the harness's (RunCorpus: `hash PASS|FAIL status
blocks ticks placed ...`). Verdict, then exact = status, ticks, placed, missing, wrong, leftover, scaffolding placed and
left, trips, sections, failed sections all equal.

  laddercmp.py JAVA.tsv[,JAVA2.tsv...] MCSIM.tsv [--list] [--quiet]
"""
import sys, glob

def load_java(paths):
    rows = {}
    for p in paths:
        for path in sorted(glob.glob(p)) or [p]:
            for l in open(path):
                f = l.rstrip('\n').split('\t')
                if not f[0] or f[0] in ('build', 'hash') or f[0].startswith('#'): continue
                if len(f) > 30 and f[3] in ('depot', 'cap', 'client'):   # ladder
                    if f[4] not in ('0', '1'): rows[f[0]] = None; continue    # CRASH / HUNG
                    rows[f[0]] = dict(pass_=f[4] == '1', status=f[5], blocks=int(f[6]), missing=int(f[7]), wrong=int(f[8]), leftover=int(f[9]),
                                      ticks=int(f[10]), placed=int(f[13]), scaf=int(f[15]), left=int(f[17]), trips=int(f[26]), sections=int(f[28]), failed=int(f[29]))
                else:
                    rows[f[0]] = None if len(f) < 16 else dict(pass_=f[1] == 'PASS', status=f[2], blocks=int(f[3]), ticks=int(f[4]), placed=int(f[5]),
                                      missing=int(f[7]), wrong=int(f[8]), leftover=int(f[9]), sections=int(f[10]), failed=int(f[11]), scaf=int(f[13]), left=int(f[14]), trips=int(f[15]), metrics=f[23] if len(f) > 23 else None)
    return rows

def load_sim(p):
    out = {}
    for l in open(p):
        f = l.rstrip('\n').split('\t')
        if len(f) < 16: continue
        out[f[0]] = dict(pass_=f[1] == 'PASS', status=f[2], blocks=int(f[3]), ticks=int(f[4]), placed=int(f[5]), missing=int(f[7]), wrong=int(f[8]),
                         leftover=int(f[9]), sections=int(f[10]), failed=int(f[11]), scaf=int(f[13]), left=int(f[14]), trips=int(f[15]), metrics=f[23] if len(f) > 23 else '')
    return out

KEYS = ['status', 'ticks', 'placed', 'missing', 'wrong', 'leftover', 'scaf', 'left', 'trips', 'sections', 'failed']

def main():
    a = [x for x in sys.argv[1:] if not x.startswith('--')]
    j = load_java(a[0].split(',')); s = load_sim(a[1])
    n = ag = ex = 0; diffs = []; wall = []; mn = ms = 0
    for h, jr in j.items():
        if jr is None or h not in s: continue
        # (the Java runner's wall-clock limit: no tick count to match; listed apart)
        if jr['status'] == 'wall limit': wall.append(h); continue
        sr = s[h]; n += 1
        if jr['pass_'] == sr['pass_']: ag += 1
        if jr.get('metrics') is not None: mn += 1; ms += jr['metrics'] == sr['metrics']
        if jr['pass_'] == sr['pass_'] and all(jr[k] == sr[k] for k in KEYS): ex += 1
        else: diffs.append((h, jr, sr))
    if '--quiet' not in sys.argv:
        for h, jr, sr in diffs:
            d = ' '.join(f"{k}={jr[k]}/{sr[k]}" for k in ['pass_'] + KEYS if jr[k] != sr[k])
            print(h[:8], f"blocks={jr['blocks']}", d)
    print(f"{n} builds: verdict {ag}/{n}, exact {ex}/{n}" + (f" (java rows without sim row: {sum(1 for h in j if j[h] and h not in s)})") + (f"; metrics= {ms}/{mn}" if mn else "") + (f"; Java wall-clock limit (not compared): {' '.join(h[:8] for h in wall)}" if wall else ""))

main()
