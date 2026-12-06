#!/usr/bin/env python3
"""gen_kit_drops.py <loot_table/blocks dir> <states.tsv> <items.json> <sim-rs/data>

(survival env) What each block state drops when the bot breaks it with a kit tool: netherite pickaxe (fortune III),
axe / shovel / hoe (silk touch), shears. Evaluates the 26.2 block loot tables (data/minecraft/loot_table/blocks/*.json
from the server jar) for a player break (survives_explosion holds, no explosion decay) with that tool:
  match_tool (items, item tags, silk_touch predicate), block_state_property, alternatives / group / sequence entries,
  set_count with constants, limit_count. Random parts (table_bonus / random_chance with 0 < chance < 1, uniform or
  binomial counts, fortune's apply_bonus with the pickaxe, weighted choices) mark the cell random ('?' suffix): the
  count written is then the deterministic base (chance >= 0.5 taken as passing). The simulator counts a random drop
  as unmodelled.
Writes <data>/drops_kit.tsv (id, pickaxe, axe, shovel, hoe, shears; item:count,... with '?' when random) and appends
to <data>/items.tsv the non-block items those drops (and data/drops.tsv) name that it lacks (after the existing
lines: no item index moves). Blocks without a loot table file (wall torches and the like drop as another block)
take the hand drops of data/drops.tsv for every tool.
"""
import json, os, sys

lt_dir, states_tsv, items_json, data = sys.argv[1:5]
TOOLS = ['pickaxe', 'axe', 'shovel', 'hoe', 'shears']
TOOL_ITEM = {'pickaxe': 'netherite_pickaxe', 'axe': 'netherite_axe', 'shovel': 'netherite_shovel', 'hoe': 'netherite_hoe', 'shears': 'shears'}
SILK = {'axe', 'shovel', 'hoe'}
FORTUNE = {'pickaxe': 3}
# item tags a match_tool predicate may name (enough for block loot tables)
ITEM_TAGS = {'#minecraft:axes': {'netherite_axe'}, '#minecraft:pickaxes': {'netherite_pickaxe'}, '#minecraft:shovels': {'netherite_shovel'},
             '#minecraft:hoes': {'netherite_hoe'}, '#minecraft:swords': set(), '#minecraft:enchantable/mining_loot': {'netherite_pickaxe', 'netherite_axe', 'netherite_shovel', 'netherite_hoe'}}

class Ctx:
    def __init__(self, tool, props):
        self.tool, self.props, self.random = tool, props, False

def strip(n): return n.split(':', 1)[1] if ':' in n else n

def match_tool(pred, ctx):
    item = TOOL_ITEM[ctx.tool]
    if 'items' in pred:
        its = pred['items']
        its = its if isinstance(its, list) else [its]
        ok = False
        for i in its:
            if i.startswith('#'):
                if item in ITEM_TAGS.get(i, set()): ok = True
            elif strip(i) == item: ok = True
        if not ok: return False
    preds = pred.get('predicates', {})
    for e in preds.get('minecraft:enchantments', []):
        ench = e.get('enchantments')
        ench = strip(ench) if isinstance(ench, str) else None
        lvl = 1 if (ench == 'silk_touch' and ctx.tool in SILK) else (FORTUNE.get(ctx.tool, 0) if ench == 'fortune' else 0)
        mn = e.get('levels', {}).get('min', 1) if isinstance(e.get('levels'), dict) else e.get('levels', 1)
        if lvl < mn: return False
    if 'minecraft:enchantments' not in preds and set(preds) - {'minecraft:enchantments'}:
        return False
    return True

def cond(c, ctx):
    t = strip(c['condition'])
    if t == 'survives_explosion': return True
    if t == 'match_tool': return match_tool(c.get('predicate', {}), ctx)
    if t == 'inverted': return not cond(c['term'], ctx)
    if t == 'any_of': return any(cond(x, ctx) for x in c['terms'])
    if t == 'all_of': return all(cond(x, ctx) for x in c['terms'])
    if t == 'block_state_property':
        for k, v in c.get('properties', {}).items():
            if isinstance(v, dict):
                pv = ctx.props.get(k)
                try:
                    if 'min' in v and int(pv) < int(v['min']): return False
                    if 'max' in v and int(pv) > int(v['max']): return False
                except Exception: return False
            elif ctx.props.get(k) != str(v).lower(): return False
        return True
    if t == 'table_bonus':
        lvl = FORTUNE.get(ctx.tool, 0) if strip(c['enchantment']) == 'fortune' else 0
        ch = c['chances'][min(lvl, len(c['chances']) - 1)]
        if 0 < ch < 1: ctx.random = True
        return ch >= 0.5
    if t == 'random_chance':
        ch = c['chance'] if isinstance(c['chance'], (int, float)) else 0.5
        if not isinstance(c['chance'], (int, float)) or 0 < ch < 1: ctx.random = True
        return ch >= 0.5
    if t in ('random_chance_with_enchanted_bonus',):
        ctx.random = True
        return False
    if t == 'entity_properties' and not c.get('predicate'):
        return True   # (the breaking player exists)
    if t in ('location_check', 'entity_properties', 'killed_by_player', 'weather_check', 'time_check', 'value_check', 'damage_source_properties', 'enchantment_active_check', 'reference'):
        ctx.random = True
        return False
    raise Exception('condition ' + t)

def number(n, ctx):
    if isinstance(n, (int, float)): return n
    t = strip(n.get('type', 'minecraft:uniform'))
    if t == 'constant': return n['value']
    ctx.random = True
    if t == 'uniform': return number(n['min'], ctx)
    if t == 'binomial': return 0
    return 1

def apply_functions(fs, cnt, ctx):
    for f in fs or []:
        if not all(cond(c, ctx) for c in f.get('conditions', [])): continue
        t = strip(f['function'])
        if t == 'set_count':
            v = number(f['count'], ctx)
            cnt = cnt + v if f.get('add') else v
        elif t == 'apply_bonus':
            if FORTUNE.get(ctx.tool, 0) > 0 and strip(f['enchantment']) == 'fortune': ctx.random = True
        elif t == 'limit_count':
            lim = f['limit']
            if 'min' in lim: cnt = max(cnt, number(lim['min'], ctx))
            if 'max' in lim: cnt = min(cnt, number(lim['max'], ctx))
        elif t in ('explosion_decay', 'copy_components', 'copy_state', 'copy_name', 'set_components', 'set_contents', 'copy_custom_data', 'set_name', 'set_lore', 'set_banner_pattern', 'set_potion', 'copy_nbt', 'set_nbt'):
            pass
        else:
            ctx.random = True
    return cnt

def entry(e, ctx, out):
    """returns True if the entry 'succeeded' (for alternatives / sequence / group)"""
    if not all(cond(c, ctx) for c in e.get('conditions', [])): return False
    t = strip(e['type'])
    if t == 'item':
        cnt = apply_functions(e.get('functions'), 1, ctx)
        cnt = int(cnt)
        if cnt > 0: out.append((strip(e['name']), cnt))
        return True
    if t == 'alternatives':
        for ch in e['children']:
            if entry(ch, ctx, out): return True
        return False
    if t == 'sequence':
        for ch in e['children']:
            if not entry(ch, ctx, out): return False
        return True
    if t == 'group':
        for ch in e['children']: entry(ch, ctx, out)
        return True
    if t == 'empty': return True
    if t in ('tag', 'loot_table', 'dynamic'):
        ctx.random = True
        return True
    raise Exception('entry ' + t)

def table(js, ctx):
    out = []
    for pool in js.get('pools', []):
        if not all(cond(c, ctx) for c in pool.get('conditions', [])): continue
        rolls = int(number(pool.get('rolls', 1), ctx))
        ents = pool['entries']
        for _ in range(rolls):
            got = []
            # LootPool: the entries whose conditions hold; one of them by weight (one alone: that one)
            live = [e for e in ents if all(cond(c, Ctx(ctx.tool, ctx.props)) for c in e.get('conditions', []))]
            if len(live) > 1: ctx.random = True
            for e in live[:1]: entry(e, ctx, got)
            got = [(n, apply_functions(pool.get('functions'), c, ctx)) for n, c in got]
            out += [(n, int(c)) for n, c in got if int(c) > 0]
    # merge equal items
    m = {}
    for n, c in out: m[n] = m.get(n, 0) + c
    return list(m.items())

# ---- states
hdr = None
states = []
for line in open(states_tsv):
    f = line.rstrip('\n').split('\t')
    if hdr is None: hdr = f; continue
    props = dict(kv.split('=') for kv in f[2].split(',') if kv) if f[2] else {}
    states.append((int(f[0]), f[1], props))
hand = {}
for line in list(open(os.path.join(data, 'drops.tsv')))[1:]:
    f = line.rstrip('\n').split('\t')
    hand[int(f[0])] = (f[2], f[3] == '1')
names = set()
rows = []
cache = {}
for sid, blk, props in states:
    p = os.path.join(lt_dir, blk + '.json')
    cols = []
    if not os.path.exists(p):
        h, r = hand.get(sid, ('', False))
        cols = [h + ('?' if r else '')] * 5
        for e in h.split(','):
            if e: names.add(e.split(':')[0])
    else:
        if blk not in cache: cache[blk] = json.load(open(p))
        for tl in TOOLS:
            ctx = Ctx(tl, props)
            try:
                d = table(cache[blk], ctx)
            except Exception as ex:
                print(blk, tl, 'ERR', ex, file=sys.stderr); d = []; ctx.random = True
            for n, _ in d: names.add(n)
            cols.append(','.join(f'{n}:{c}' for n, c in d) + ('?' if ctx.random else ''))
    rows.append((sid, cols))
with open(os.path.join(data, 'drops_kit.tsv'), 'w') as f:
    f.write('id\t' + '\t'.join(TOOLS) + '\n')
    # a cell equal to the one before it is written "=" (the loader, rules/survival.rs kit_drops, repeats that cell): most
    # states drop the same with every tool, and the file stays under the public tree's 2 MB limit
    for sid, cols in rows:
        f.write(f'{sid}\t' + '\t'.join('=' if k > 0 and c and c == cols[k - 1] else c for k, c in enumerate(cols)) + '\n')
# ---- items the drops name (hand drops too)
for v in hand.values():
    for e in v[0].split(','):
        if e: names.add(e.split(':')[0])
have = [l.split('\t')[0] for l in open(os.path.join(data, 'items.tsv'))]
stack = {e['name']: e['stackSize'] for e in json.load(open(items_json))}
new = sorted(n for n in names if n not in have and n != 'air')
with open(os.path.join(data, 'items.tsv'), 'a') as f:
    for n in new: f.write(f'{n}\t{stack.get(n, 64)}\n')
print(len(rows), 'states;', len(new), 'items appended:', ' '.join(new), file=sys.stderr)
