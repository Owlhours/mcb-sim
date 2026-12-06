#!/usr/bin/env python3
"""mobex.py: extracts the mob facts of Java survival traces (mobs on) for the mob model fit (mobfit.py).

  mobex.py OUT.jsonl TRACE.mcbt...     (one JSON line per trace; traces already in OUT are skipped)

Per trace: the run (build, seed, arm = MCB_SLEEP on/off, biome, ticks), the bot's state at every 5-tick mob sample
(`cells`: exposure ticks per covariate cell), engagement episodes (a hostile mob targeting the bot within 16 blocks,
as SurvivalRun's `engagements`: start, end, outcome, the cell at the start, hits and damage it dealt), mobs seen
(first time within 16 blocks, per type, with the cell), and every damage row.

Covariate cell (what the simulator knows exactly at the bot): `dark` (Level.isDarkOutside from the clock and rain:
sky light <= 11), `loc` = hut (inside the hut's box) / sky (outdoors, open to the sky: no block above the head in
the grid, else the tick-0 heightmap) / roof (outdoors under a block), `insom` (time since rest >= 72000: phantoms),
`dead`, `reach` (bin of the feet above the tick-0 ground of the column: REACH_BINS). Sky exposure uses the trace's world_initial + blocks stream (exact inside the grid bounds).
"""
import sys, os, json, math, gzip
sys.path.insert(0, '/work/tools')
import mcbt

R = 16.0  # MCB_SURV_MOBR
# reach: the bot's feet above the tick-0 ground of its column (SurvivalRun.groundTop without the hut: the hut's columns
# take the hut's floor), binned: <= 1 (on / just above the terrain), 2-3, 4-7, >= 8 (high on the build / scaffolds)
REACH_BINS = (1, 3, 7)
def reach_bin(dy): return sum(1 for b in REACH_BINS if dy > b)
# groundTop's skipped blocks, by name (the sim uses the block tables: leaves, logs, bamboo, cactus, huge mushrooms and
# blocks without collision; water counts as ground)
NOCOLL = ('short_grass', 'tall_grass', 'fern', 'flower', 'tulip', 'orchid', 'allium', 'bluet', 'daisy', 'poppy', 'dandelion', 'lily_of',
          'rose_bush', 'peony', 'lilac', 'sunflower', 'bush', 'sapling', 'vine', 'torch', 'sweet_berry', 'cobweb', 'sugar_cane',
          'snow[layers=1]', 'pink_petals', 'glow_lichen', 'hanging_roots', 'spore_blossom', 'button', 'pressure_plate', 'rail', 'sign',
          'carpet', 'lever', 'tripwire', 'redstone_wire', 'wheat', 'carrots', 'potatoes', 'beetroots', 'pitcher', 'torchflower', 'kelp', 'seagrass')
def ground_skip(s):
    n = s.split('[')[0].split(':')[-1]
    if n in ('air', 'cave_air', 'void_air') or n.endswith('leaves') or n.endswith('_log') or n.endswith('_wood') or n.endswith('_stem') or n.endswith('_hyphae'): return True
    if n in ('bamboo', 'cactus', 'mushroom_stem', 'brown_mushroom_block', 'red_mushroom_block', 'brown_mushroom', 'red_mushroom'): return True
    if n in ('kelp', 'kelp_plant', 'seagrass', 'tall_seagrass'): return False  # fluid: ground
    return any(w in s for w in NOCOLL)

def lerp(a, x, y): return x + a * (y - x)
def sky_level(tk, rain, thunder):
    K = [(133, 1.0), (11867, 1.0), (13670, 0.26666668), (22330, 0.26666668)]
    tk %= 24000
    segs = [(K[3][0] - 24000, K[3][1], K[0][0], K[0][1])] + [(K[i][0], K[i][1], K[i + 1][0], K[i + 1][1]) for i in range(3)] + [(K[3][0], K[3][1], K[0][0] + 24000, K[0][1])]
    seg = next((s for s in segs if tk < s[2]), segs[-1])
    m = seg[1] if tk <= seg[0] else seg[3] if tk >= seg[2] else lerp((tk - seg[0]) / (seg[2] - seg[0]), seg[1], seg[3])
    v = 15.0 * m
    r = rain - thunder
    if r > 0: v = lerp(r, v, lerp(0.3125, v, 4.0))
    if thunder > 0: v = lerp(thunder, v, lerp(0.52734375, v, 4.0))
    return v
def is_dark(daytime, rain, thunder): return int(15.0 - sky_level(daytime, rain, thunder)) >= 4

def short(name): return name.split(':', 1)[1] if ':' in name else name

def extract(path):
    t = mcbt.Trace(path)
    h = t.header
    sv = h.get('survival', {})
    sw = h.get('switches', {})
    txt = h['tables']['text']
    states = h['tables']['states']
    air = [s.split('[')[0] in ('minecraft:air', 'minecraft:cave_air', 'minecraft:void_air') for s in states]
    # passable for sky exposure: air, and blocks that let the sky through for our purpose (none else: leaves count as cover)
    hut = sv.get('hut', {})
    hmin, hmax = hut.get('min', [0, 0, 0]), hut.get('max', [-1, -1, -1])
    bmin = h['bounds']['min']; bsz = h['bounds']['size']
    nx, ny, nz = bsz
    # grid at tick 0
    grid = bytearray(nx * ny * nz)  # 1 = solid (not air)
    i = 0
    for st, run in zip(t.column('world_initial', 'state'), t.column('world_initial', 'run')):
        if not air[st]: grid[i:i + run] = b'\x01' * run
        i += run
    # tick-0 ground per column (for reach)
    gsk = [ground_skip(st) for st in states]
    gnd = {}
    i = 0
    colgnd = [None] * (nx * nz)
    for st, run in zip(t.column('world_initial', 'state'), t.column('world_initial', 'run')):
        if not gsk[st]:
            for k in range(i, i + run):
                c = k % (nx * nz)
                gy = k // (nx * nz)
                if colgnd[c] is None or colgnd[c] < gy: colgnd[c] = gy
        i += run
    for c, gy in enumerate(colgnd):
        gx, gz = c % nx, c // nx
        x, z = gx + bmin[0], gz + bmin[2]
        if hmin[0] - 1 <= x <= hmax[0] + 1 and hmin[2] - 1 <= z <= hmax[2] + 1: gnd[(x, z)] = hmin[1]
        else: gnd[(x, z)] = gy + bmin[1] if gy is not None else bmin[1] - 1
    blocks = list(zip(t.column('blocks', 'tick'), t.column('blocks', 'x'), t.column('blocks', 'y'), t.column('blocks', 'z'), t.column('blocks', 'state')))
    bi = 0
    top = {}
    if 'surroundings' in t.streams:
        for x, z, y in zip(t.column('surroundings', 'x'), t.column('surroundings', 'z'), t.column('surroundings', 'y')): top[(x, z)] = y; gnd.setdefault((x, z), y)
    def idx(x, y, z):
        gx, gy, gz = x - bmin[0], y - bmin[1], z - bmin[2]
        if 0 <= gx < nx and 0 <= gy < ny and 0 <= gz < nz: return gx + nx * (gz + nz * gy)
        return -1
    def exposed(x, y, z):
        # head cell y+1 upwards
        gx, gz = x - bmin[0], z - bmin[2]
        yy = y + 2
        if 0 <= gx < nx and 0 <= gz < nz:
            while yy - bmin[1] < ny:
                if yy >= bmin[1] and grid[gx + nx * (gz + nz * (yy - bmin[1]))]: return False
                yy += 1
            return True
        tp = top.get((x, z))
        return tp is None or tp < y + 2
    # world clock (every 100 ticks)
    wt = list(zip(t.column('world', 'tick'), t.column('world', 'daytime'), t.column('world', 'rain'), t.column('world', 'thunder')))
    # player: per tick (gaps: unchanged)
    pt = t.column('player', 'tick'); px = t.column('player', 'x'); py = t.column('player', 'y'); pz = t.column('player', 'z'); pf = t.column('player', 'flags'); ph = t.column('player', 'hp')
    # events
    evs = [(r['tick'], txt[r['kind']] if r['kind'] < len(txt) else '?', txt[r['detail']] if r['detail'] < len(txt) else '') for r in t.rows('events')]
    # rest: sleeping - the 'morning' after 'to the bed' with a night skip; deaths reset time since rest too (ServerPlayer.die)
    dmg = []
    for r in t.rows('damage'):
        dmg.append((r['tick'], r['amount'], short(txt[r['type']]), r['health'], short(txt[r['source']]) if r['source'] < len(txt) and txt[r['source']] else ''))
    # mobs
    mt = t.column('mobs', 'tick'); mid = t.column('mobs', 'id'); mty = t.column('mobs', 'type'); mx = t.column('mobs', 'x'); my = t.column('mobs', 'y'); mz = t.column('mobs', 'z'); mfl = t.column('mobs', 'flags')
    end = int(h['final']['bot_ticks']) if 'final' in h else (pt[-1] if pt else 0)
    # sample loop at ticks multiple of 5
    cells = {}  # key "dark,loc,insom,dead" -> ticks
    tl = []  # the cell at every sample (tick 5, 10, ...)
    edges = []  # [tick, dark] where dark changes
    mobs = {}
    open_ = {}  # id -> [start, hurt]
    pi = 0; wi = 0; mi = 0; di = 0
    since_rest = 0; last_t = 0
    day_prev = None
    deaths = [d[0] for d in dmg if d[3] <= 0.0]
    for tick in range(5, end + 1, 5):
        while pi + 1 < len(pt) and pt[pi + 1] <= tick: pi += 1
        while wi + 1 < len(wt) and wt[wi + 1][0] <= tick: wi += 1
        while bi < len(blocks) and blocks[bi][0] <= tick:
            _, x, y, z, st = blocks[bi]; k = idx(x, y, z)
            if k >= 0: grid[k] = 0 if air[st] else 1
            bi += 1
        w = wt[wi]
        day = (w[1] + tick - w[0]) % 24000
        # sleeping: a night skip shows as the clock jumping; between samples (100 ticks) we see the jump only later.
        if day_prev is not None and (day - day_prev) % 24000 > 400: since_rest = 0
        day_prev = day
        dark = is_dark(day, w[2], w[3])
        x, y, z = px[pi], py[pi], pz[pi]
        dead = bool(pf[pi] & 128) or ph[pi] <= 0
        bx, by, bz = math.floor(x), math.floor(y), math.floor(z)
        if hmin[0] <= bx <= hmax[0] and hmin[1] <= by <= hmax[1] and hmin[2] <= bz <= hmax[2]: loc = 'hut'
        elif exposed(bx, by, bz): loc = 'sky'
        else: loc = 'roof'
        since_rest += 5
        while di < len(deaths) and deaths[di] <= tick: since_rest = 0; di += 1
        insom = since_rest >= 72000
        rch = reach_bin(by - gnd.get((bx, bz), bmin[1] - 1) - 1)
        cell = f"{int(dark)},{loc},{int(insom)},{int(dead)},{rch}"
        cells[cell] = cells.get(cell, 0) + 5
        if tl and tl[-1][0] != cell[0]: edges.append([tick, int(dark)])
        tl.append(cell)
        # mobs at this sample
        still = set()
        while mi < len(mt) and mt[mi] < tick: mi += 1
        while mi < len(mt) and mt[mi] == tick:
            k = mid[mi]
            typ = short(txt[mty[mi]])
            d = math.sqrt((mx[mi] - x) ** 2 + (my[mi] - y) ** 2 + (mz[mi] - z) ** 2)
            m = mobs.get(k)
            if m is None and d <= R:
                m = mobs[k] = {'id': k, 'type': typ, 'enemy': bool(mfl[mi] & 1), 'seen': tick, 'seen_cell': cell, 'eng': None, 'eng_cell': None, 'last': tick, 'eps': [], 'hits': [], 'died': False}
            if m is not None:
                if mfl[mi] & 4: m['died'] = True
                if d <= R + 16: m['last'] = tick
                if d <= R and (mfl[mi] & 1) and (mfl[mi] & 2) and not (mfl[mi] & 4) and not dead:
                    still.add(k)
                    if m['eng'] is None: m['eng'] = tick; m['eng_cell'] = cell
                    if k not in open_: open_[k] = [tick, False]
            mi += 1
        for k in list(open_):
            if k in still and not dead: continue
            s0 = open_.pop(k)
            mobs[k]['eps'].append([s0[0], tick, 'bot_died' if dead else ('mob_died' if mobs[k]['died'] else 'left')])
    for k, o in open_.items(): mobs[k]['eps'].append([o[0], end, 'left'])
    # hits: a damage row with source type T goes to the engaged mob of type T whose episodes cover it (else the
    # nearest-in-time engaged mob of that type, else unattributed)
    unattr = []
    eng = [m for m in mobs.values() if m['eps']]
    for (tk, amt, ty, hp, src) in dmg:
        if not src: continue
        cand = [m for m in eng if m['type'] == src]
        if not cand: unattr.append([tk, amt, ty, src, hp]); continue
        def gap(m):
            g = min(max(e[0] - tk, tk - e[1], 0) for e in m['eps'])
            return g
        m = min(cand, key=gap)
        if gap(m) > 600: unattr.append([tk, amt, ty, src, hp]); continue
        hc = tl[min(len(tl) - 1, max(0, tk // 5 - 1))].split(',') if tl else ['0', 'sky', '0', '0', '0']
        m['hits'].append([tk, amt, ty, hp, hc[1], 'hut' if hc[1] == 'hut' else hc[4]])
        for e in m['eps']:
            if e[0] - 10 <= tk <= e[1] + 5:
                if hp <= 0: e[2] = 'bot_died'
                elif e[2] == 'left': e[2] = 'bot_hurt'
                break
    # presence of an engaged mob per loc (alive ticks between its first engagement and the end of its last episode)
    for m in eng:
        t1 = max(e[1] for e in m['eps']); pl = {}; pr = {}
        for i in range(m['eng'] // 5 - 1, min(len(tl), t1 // 5)):
            d, loc, ins, dd, rch = tl[i].split(',')
            if dd == '1': continue
            pl[loc] = pl.get(loc, 0) + 5
            st = 'hut' if loc == 'hut' else rch
            pr[st] = pr.get(st, 0) + 5
        m['pres'] = pl; m['pres_r'] = pr
    return {'file': os.path.basename(path), 'build': h.get('build'), 'seed': str(h.get('seed')), 'rung': h.get('rung'), 'sleep': sw.get('MCB_SLEEP') == '1', 'hutnight': sw.get('MCB_HUTNIGHT') == '1', 'arm': (h.get('run') or {}).get('arm', '') if isinstance(h.get('run'), dict) else '',
            'biome': sv.get('biome', ''), 'ticks': end, 'cells': cells, 'mobs': list(mobs.values()), 'deaths': deaths, 'edges': edges, 'dmg': dmg, 'unattr': unattr,
            'row': {k: sv.get(k, '') for k in ('deaths', 'death_causes', 'damage', 'damage_by', 'mobs_seen', 'engagements', 'night_ticks', 'sleeps', 'resets')},
            'events': [e for e in evs if e[1] in ('night', 'morning', 'death_cause', 'reset', 'recovered', 'hurt')]}

if __name__ == '__main__':
    out = sys.argv[1]
    done = set()
    if os.path.exists(out):
        for l in open(out):
            try: done.add(json.loads(l)['file'])
            except Exception: pass
    with open(out, 'a') as f:
        for p in sys.argv[2:]:
            if os.path.basename(p) in done or not p.endswith('.mcbt'): continue
            try: r = extract(p)
            except Exception as e: print(f'{p}: {e}', file=sys.stderr); continue
            f.write(json.dumps(r) + '\n'); f.flush()
            print(f"{os.path.basename(p)[:8]} s{r['seed']} mobs={len(r['mobs'])} engaged={sum(1 for m in r['mobs'] if m['eps'])} dmg={len(r['dmg'])} unattr={len(r['unattr'])}", file=sys.stderr)
