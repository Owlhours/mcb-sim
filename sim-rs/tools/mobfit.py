#!/usr/bin/env python3
"""mobfit.py: fits mcsim's statistical mob model (sim/src/mobs.rs) to the Java facts mobex.py extracted.

  mobfit.py FACTS.jsonl [--out sim-rs/data/mobs.tsv] [--only 'GLOB'] [--seeds 0-4] [--report]

The model (see NOTES-mob.md): a hostile mob that engages the bot arrives as a Poisson process whose rate depends on
the type, on `dark` (Level.isDarkOutside) and on where the bot is (`loc`: hut / sky = outdoors under open sky / roof
= outdoors under a block; one multiplier per loc, pooled over the types). While present it hits the bot at a rate per
type (x a hut multiplier), each hit a raw (pre-armour, hard-difficulty) damage drawn from the type's fitted amounts;
it leaves at a constant rate, or at sunrise (burning / sun-shy types) or when it explodes (creeper). Mobs that come
within 16 blocks and never engage arrive at their own rates (only for the mobs_seen column). Phantoms follow
vanilla's PhantomSpawner (time since rest), with the hit rate fitted when phantom data exists.

Reach (facts from mobex.py with the 5th cell field): the bot's feet above the tick-0 ground of its column, binned
(REACH_BINS). Java hits concentrate where the bot is reachable (zombies: one hit per ~60 present ticks at reach 0, ~450
at 4-7 blocks up, ~2000+ at 8+), so with reach the model writes `reach.bins`, arrival multipliers `arr.reach` (with the
loc multipliers, fitted jointly) and per-class hit-rate multipliers `reach.<type>` by state (hut, reach 0..3),
calibrated to mean 1 over the bot's dark exposure (see the comment there); the archetype hit rates are then all hits
over all presence.

Output: a TSV of `key<TAB>value` the simulator reads (compiled-in default sim-rs/data/mobs.tsv; MCSIM_MOBS_PARAMS
overrides at run time).
"""
import sys, json, math, fnmatch, collections, argparse

# kit: netherite armour (20 armour, 12 toughness), protection IV x4 (EPF 16)
def armored(d, bypass_armor=False):
    if not bypass_armor:
        tough = 2.0 + 12.0 / 4.0
        real = min(max(20.0 - d / tough, 20.0 * 0.2), 20.0)
        d *= 1.0 - real / 25.0
    return d * (1.0 - 16.0 / 25.0)
def unarmor(a, bypass_armor=False):
    lo, hi = 0.0, 200.0
    for _ in range(80):
        m = (lo + hi) / 2
        if armored(m, bypass_armor) < a: lo = m
        else: hi = m
    return round((lo + hi) / 2, 2)

# types the model knows: name -> group facts. `burn`: leaves at sunrise (burns or turns away in daylight)
TYPES = ['zombie', 'skeleton', 'creeper', 'spider', 'witch', 'pillager', 'phantom', 'husk', 'stray', 'drowned', 'enderman', 'silverfish', 'cave_spider', 'slime']
ALIAS = {'zombie_villager': 'zombie'}
BURN = {'zombie': 1, 'skeleton': 1, 'phantom': 1, 'drowned': 1, 'stray': 1, 'spider': 1, 'husk': 0, 'creeper': 0, 'witch': 0, 'pillager': 0, 'enderman': 0, 'silverfish': 0, 'cave_spider': 0, 'slime': 0}
# damage types of a hit (Java damage_by names); bypasses armour: magic, indirect_magic
DTYPE = {'zombie': 'mob_attack', 'husk': 'mob_attack', 'drowned': 'mob_attack', 'skeleton': 'arrow', 'stray': 'arrow', 'pillager': 'arrow', 'creeper': 'player_explosion',
         'spider': 'mob_attack', 'cave_spider': 'mob_attack', 'witch': 'indirect_magic', 'phantom': 'mob_attack', 'enderman': 'mob_attack', 'silverfish': 'mob_attack', 'slime': 'mob_attack'}
# vanilla raw damage at hard (attack damage x 1.5) where a type has one value; used when no hit was seen
VANILLA_RAW = {'zombie': [4.5], 'husk': [4.5], 'drowned': [4.5], 'spider': [3.0], 'cave_spider': [3.0], 'phantom': [3.0], 'enderman': [10.5], 'silverfish': [1.5], 'slime': [4.5],
               'skeleton': [6.0, 6.0, 4.5], 'stray': [6.0, 4.5], 'pillager': [6.0, 4.5], 'creeper': [20.0], 'witch': [9.0]}
# what a type is called in another biome (vanilla spawn replacements the sim applies: husk in deserts, stray in snowy plains / ice spikes / frozen biomes)
LOCS = ['hut', 'sky', 'roof']
# reach (mobex.py REACH_BINS): the bot's feet above the tick-0 ground of its column, binned <= 1 / 2-3 / 4-7 / >= 8.
# Hit states: hut, then the 4 outdoor reach bins. Hit-rate multipliers per state are fitted per class (pooled types);
# phantoms fly (their own rule: only a bot open to the sky).
REACH_BINS = (1, 3, 7)
NR = len(REACH_BINS) + 1
STATES = ['hut'] + [str(r) for r in range(NR)]
CLASS = {'zombie': 'melee', 'husk': 'melee', 'drowned': 'melee', 'enderman': 'melee', 'silverfish': 'melee', 'slime': 'melee', 'cave_spider': 'melee',
         'spider': 'spider', 'skeleton': 'ranged', 'stray': 'ranged', 'pillager': 'ranged', 'witch': 'ranged', 'creeper': 'creeper', 'phantom': 'phantom'}

def canon(t): return ALIAS.get(t, t)

def main():
    ap = argparse.ArgumentParser()
    ap.add_argument('facts')
    ap.add_argument('--out', default=None)
    ap.add_argument('--only', default=None, help='file glob of traces to fit on')
    ap.add_argument('--seeds', default=None, help='seed range a-b to fit on')
    ap.add_argument('--sleep', default=None, help='1: only MCB_SLEEP runs, 0: only runs without it')
    ap.add_argument('--report', action='store_true')
    a = ap.parse_args()
    R = [json.loads(l) for l in open(a.facts)]
    if a.only: R = [r for r in R if fnmatch.fnmatch(r['file'], a.only)]
    if a.seeds:
        lo, hi = map(int, a.seeds.split('-')); R = [r for r in R if lo <= int(r['seed']) <= hi]
    if a.sleep is not None: R = [r for r in R if r['sleep'] == (a.sleep == '1')]
    # exposure (alive ticks) per (dark, loc), and per loc with insomnia for phantoms
    exp = collections.Counter(); exp_dark = collections.Counter(); exp_r = collections.Counter()
    for r in R:
        for c, v in r['cells'].items():
            f = c.split(',')
            d, loc, ins, dead = f[:4]
            rch = int(f[4]) if len(f) > 4 else 0
            if dead == '1': continue
            exp[(int(d), loc)] += v; exp_dark[int(d)] += v; exp_r[(int(d), loc, rch if loc != 'hut' else 0)] += v
    # hit-rate multipliers per state and class: hits / present ticks per state (relative to reach 0, then calibrated)
    cpres = collections.Counter(); chits = collections.Counter()
    for r in R:
        for m in r['mobs']:
            if not m['eps'] or 'pres_r' not in m: continue
            c = CLASS.get(canon(m['type']), 'melee')
            # (the walled hut of MCB_HUTNIGHT runs is fitted apart: hit.hutmult_walled)
            for st, v in m['pres_r'].items():
                if not (st == 'hut' and r.get('hutnight')): cpres[(c, st)] += v
            for h in m['hits']:
                if len(h) >= 6 and not (h[5] == 'hut' and r.get('hutnight')): chits[(c, h[5])] += 1
    rmult = {}
    for c in set(CLASS.values()):
        if c == 'phantom' or cpres[(c, '0')] == 0 or chits[(c, '0')] == 0: rmult[c] = None; continue
        r0 = chits[(c, '0')] / cpres[(c, '0')]
        # (+0.5 hit: a state with no hits seen is rare, not impossible)
        rmult[c] = [min(1.5, ((chits[(c, st)] + 0.5) / cpres[(c, st)]) / r0) if cpres[(c, st)] else 1.0 for st in STATES]
        rmult[c][1] = 1.0
    # calibration: the simulator's bot is where it is regardless of the mobs, while in Java a present mob finds the bot
    # reachable more often than the bot's own time share says (zombies: 67% of present ticks at reach 0 vs 48% of the
    # dark outdoor ticks): normalising the multipliers to the reach-0 rate loses half the hits in the sim. So they are
    # scaled to mean 1 over the bot's dark alive exposure per state: a mob's average hit rate stays its Java one (hits
    # per present tick), only moved to the ticks where the bot is reachable.
    pi = collections.Counter()
    for (d, loc, rch), v in exp_r.items():
        if d == 1: pi['hut' if loc == 'hut' else str(rch)] += v
    tot = sum(pi.values())
    for c in rmult:
        if rmult[c] is None or not tot: continue
        mbar = sum(pi[st] / tot * rmult[c][i] for i, st in enumerate(STATES))
        rmult[c] = [x / mbar for x in rmult[c]]
    def mult_of(ty): return rmult.get(CLASS.get(ty, 'melee'))
    eng = collections.Counter(); seen_only = collections.Counter(); eng_loc = collections.Counter()
    pres = collections.Counter(); ends = collections.Counter(); sunrise_end = collections.Counter(); hits = collections.Counter()
    eng_r = collections.Counter()
    eps = collections.Counter(); raws = collections.defaultdict(list); nmobs = collections.Counter()
    hut_hits = 0; hut_pres = 0; out_hits = 0; out_pres = 0
    pres_out = collections.Counter(); hits_out = collections.Counter()
    arch = collections.defaultdict(list)
    for r in R:
        light = [e[0] for e in r.get('edges', []) if e[1] == 0]
        for m in r['mobs']:
            if not m['eps']: continue
            ty = canon(m['type'])
            t1 = max(e[1] for e in m['eps'])
            po = sum(v for k, v in m.get('pres', {}).items() if k != 'hut')
            ho = sum(1 for h in m['hits'] if len(h) < 5 or h[4] != 'hut')
            rate = ho / po if po > 0 else 0.0
            mu = mult_of(ty)
            if mu is not None and 'pres_r' in m:
                # with reach: all its hits over all its presence (the hut too); the state multipliers redistribute them
                pr = sum(m['pres_r'].values())
                rate = len(m['hits']) / pr if pr > 0 else 0.0
            dur = max(5, t1 - m['eng'])
            censored = any(t1 - 50 <= e <= t1 + 400 for e in light) or t1 >= r['ticks'] - 50
            loss = 0.0 if (censored and BURN.get(ty)) else 1.0 / dur
            arch[ty].append((rate, loss))
    for r in R:
        # unarmoured stretches: from a death to the next recovered / reset event
        bare = []
        evs = sorted(r['events'])
        for dt in r['deaths']:
            nxt = next((e[0] for e in evs if e[0] > dt and e[1] in ('recovered', 'reset')), dt + 3000)
            bare.append((dt, nxt))
        for m in r['mobs']:
            ty = canon(m['type'])
            if not m['eps']:
                if m['enemy'] or True: seen_only[(ty, int(m['seen_cell'][0]))] += 1
                continue
            ec = m['eng_cell'].split(',')
            d, loc = int(ec[0]), ec[1]
            eng[(ty, d)] += 1; eng_loc[loc] += 1; nmobs[ty] += 1
            eng_r[(loc, int(ec[4]) if len(ec) > 4 and loc != 'hut' else 0)] += 1
            t0 = m['eng']; t1 = max(e[1] for e in m['eps'])
            dur = max(5, t1 - t0)
            pres[ty] += dur; eps[ty] += len(m['eps'])
            hits[ty] += len(m['hits'])
            po = sum(v for k, v in m.get('pres', {}).items() if k != 'hut'); ph = m.get('pres', {}).get('hut', 0)
            pres_out[ty] += po; hits_out[ty] += sum(1 for h in m['hits'] if len(h) < 5 or h[4] != 'hut')
            hut_pres += ph; hut_hits += sum(1 for h in m['hits'] if len(h) >= 5 and h[4] == 'hut')
            out_pres += po; out_hits += sum(1 for h in m['hits'] if len(h) < 5 or h[4] != 'hut')
            for h in m['hits']:
                tk, amt, dty, hp = h[:4]
                if hp <= 0: continue  # the killing blow is capped by the health left
                is_bare = any(b0 < tk <= b1 for b0, b1 in bare)
                byp = dty in ('magic', 'indirect_magic')
                raws[ty].append((dty, round(amt, 3) if is_bare else unarmor(amt, byp)))
    out = collections.OrderedDict()
    out['# fitted on'] = f"{len(R)} runs, {sum(exp.values())} alive ticks ({exp_dark[1]} dark)"
    # loc multipliers (pooled over types and dark): engagements per exposure tick by loc, relative to sky
    def rate_loc(loc):
        e = sum(exp[(d, loc)] for d in (0, 1))
        return (eng_loc[loc] + 0.5) / max(1, e)
    base = rate_loc('sky')
    for loc in LOCS: out[f'loc.{loc}'] = round(rate_loc(loc) / base, 4)
    # with reach: loc x reach multipliers of the arrivals (outdoors; the hut has no reach), fitted by iterative
    # proportional fitting on the pooled engagements per (loc, reach) cell (dark and day pooled, as the loc multipliers)
    has_r = any(k[2] for k in exp_r)
    if has_r:
        lm = {l: 1.0 for l in LOCS}; rm = [1.0] * NR
        E = collections.Counter()
        for (d, loc, rch), v in exp_r.items(): E[(loc, rch)] += v
        for _ in range(50):
            for l in LOCS:
                e = sum(E[(l, k)] * (rm[k] if l != 'hut' else 1.0) for k in range(NR))
                lm[l] = (sum(eng_r[(l, k)] for k in range(NR)) + 0.5) / max(1, e)
            for k in range(NR):
                e = sum(E[(l, k)] * lm[l] for l in ('sky', 'roof'))
                rm[k] = (sum(eng_r[(l, k)] for l in ('sky', 'roof')) + 0.5) / max(1, e)
            s0 = rm[0]; rm = [x / s0 for x in rm]
        b = lm['sky']
        for loc in LOCS: out[f'loc.{loc}'] = round(lm[loc] / b, 4)
        out['arr.reach'] = ','.join(f'{x:.4f}' for x in rm)
        out['reach.bins'] = ','.join(map(str, REACH_BINS))
    # per type and dark: engagements / (sum over loc of exposure x loc multiplier)
    for ty in TYPES:
        for d in (0, 1):
            if has_r: eff = sum(v * out[f'loc.{loc}'] * (rm[k] if loc != 'hut' else 1.0) for (dd, loc, k), v in exp_r.items() if dd == d)
            else: eff = sum(exp[(d, loc)] * out[f'loc.{loc}'] for loc in LOCS)
            n = eng[(ty, d)]
            out[f'rate.{ty}.{d}'] = f"{n / max(1, eff):.4e}"
            pass
        # presence: leaves at a constant rate (1 / mean presence), hits at a constant rate while present
        n = nmobs[ty]
        out[f'loss.{ty}'] = f"{(n / pres[ty]) if pres[ty] else 1 / 600:.4e}"
        out[f'hit.{ty}'] = f"{(hits_out[ty] / pres_out[ty]) if pres_out[ty] else 1 / 150:.4e}"
        out[f'eps.{ty}'] = f"{((eps[ty] - n) / pres[ty]) if pres[ty] else 0:.4e}"
        out[f'burn.{ty}'] = BURN.get(ty, 0)
        if has_r and mult_of(ty) is not None: out[f'reach.{ty}'] = ','.join(f'{x:.4f}' for x in mult_of(ty))
        if arch[ty]: out[f'arch.{ty}'] = ','.join(f'{h:.4e}:{l:.4e}' for h, l in arch[ty])
        out[f'dtype.{ty}'] = DTYPE.get(ty, 'mob_attack')
        rv = [x[1] for x in raws[ty] if x[0] == DTYPE.get(ty)] or VANILLA_RAW.get(ty, [3.0])
        out[f'raw.{ty}'] = ','.join(f'{v}:{c}' for v, c in sorted(collections.Counter(rv).items()))
        out[f'n.{ty}'] = f"{n} mobs, {hits[ty]} hits, {pres[ty]} present ticks, {eps[ty]} episodes"
    # walled hut (round 2, MCB_HUTNIGHT: the bot waits out the night in the hut with its doorway walled): the hut's hits
    # per present tick in those runs relative to all hits per present tick (pooled types: the units of reach.<type>, a
    # multiplier of a mob's mean hit rate); written only when such runs exist
    wh = sum(1 for r in R if r.get('hutnight') for m in r['mobs'] if m['eps'] for h in m['hits'] if len(h) >= 6 and h[5] == 'hut')
    wp = sum(m.get('pres_r', {}).get('hut', 0) for r in R if r.get('hutnight') for m in r['mobs'] if m['eps'])
    h0 = sum(chits.values()); p0 = sum(cpres.values())
    if wp and h0: out['hit.hutmult_walled'] = round(((wh + 0.5) / wp) / (h0 / p0), 4)
    out['hit.hutmult'] = round(((hut_hits + 0.5) / max(1, hut_pres)) / (out_hits / max(1, out_pres)), 4) if out_hits else 0.1
    # witch: the poison that follows a harming/poison potion (magic, 1 per 25 ticks, never below 1 hp): magic hits per witch hit
    mg = sum(1 for r in R for d in r['dmg'] if d[2] == 'magic')
    wh = hits['witch']
    out['witch.poison'] = round(mg / wh, 3) if wh else 3.0
    # phantoms (vanilla PhantomSpawner; hit rate fitted when seen)
    out['phantom.vanilla'] = 1
    seen_types = sorted(set(k[0] for k in seen_only) | set(TYPES))
    for ty in seen_types:
        for d in (0, 1): out[f'seen.{ty}.{d}'] = f"{seen_only[(ty, d)] / max(1, exp_dark[d]):.4e}"
    out['seen.types'] = ','.join(t for t in seen_types if t not in TYPES or True)
    if a.report:
        for k, v in out.items(): print(f'{k}\t{v}')
    if a.out:
        with open(a.out, 'w') as f:
            f.write('# mcsim mob model parameters (sim-rs/tools/mobfit.py; see NOTES-mob.md). key<TAB>value\n')
            for k, v in out.items():
                if k.startswith('#'): f.write(f'{k}: {v}\n')
                else: f.write(f'{k}\t{v}\n')
        print(f'wrote {a.out}', file=sys.stderr)

if __name__ == '__main__':
    main()
