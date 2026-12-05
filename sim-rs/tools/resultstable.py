#!/usr/bin/env python3
"""Results table of mcsim against MCB Builder Java rows (markdown). Edit SPECS for the runs at hand.
   resultstable.py [--list]   (--list: the differing builds too)"""
import glob, subprocess, sys, os
K = '/work/kit/rows/microint/rows'
S = '/work/srows'
SPECS = [  # (rev, set, site, java glob, sim tsv)
]
for rev in ['q3c', 'sl', 'm0']:
    for st, jl, sl in [('dev130', 'dv', 'dev130'), ('lgfail57', 'lg', 'lg')]:
        for site, js, ss in [('64,64', 'x64', ''), ('4096,-4096', 'x4096', '-x4096'), ('110000,0', 'x110k', '-x110k')]:
            SPECS.append((rev, st, site, f'{K}/depot/{jl}-{rev}-{js}/*.tsv', f'{S}/{rev}-{sl}{ss}.tsv'))
for site, ss in [('64,64', '64,64'), ('4096,-4096', '4096,-4096')]:
    SPECS.append(('micro', 'dev130', site, f'/work/jrows/head/dev130-{"x64" if ss == "64,64" else "x4096"}.tsv', f'{S}/micro-dev130{"" if ss == "64,64" else "-x4096"}.tsv'))
here = os.path.dirname(os.path.abspath(__file__))
print('| rev | set | site | builds | verdict | exact | not exact |')
print('|---|---|---|---|---|---|---|')
for rev, st, site, jg, sp in SPECS:
    if not glob.glob(jg) or not os.path.exists(sp): continue
    out = subprocess.run([sys.executable, f'{here}/laddercmp.py', jg, sp], capture_output=True, text=True).stdout.strip().splitlines()
    last = out[-1]
    diffs = [l.split()[0] for l in out[:-1]]
    n = last.split(' builds')[0]
    v = last.split('verdict ')[1].split(',')[0]; e = last.split('exact ')[1].split(' ')[0]
    extra = ('; wall-limit rows not compared: ' + last.split('not compared): ')[1]) if 'not compared' in last else ''
    print(f'| {rev} | {st} | {site} | {n} | {v} | {e} | {" ".join(diffs)}{extra} |')
