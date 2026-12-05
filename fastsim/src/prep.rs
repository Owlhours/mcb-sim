//! `prep`: packs a list of builds into one `.fsb` file in the layout the simulator runs on.
//!
//! Per build: A's normalised schematic (`work/corpus/cache/xx/<hash>.mcb`), A's target normalisation (fluids, technical
//! blocks, waterlogging, floating gravity blocks dropped), and every remaining state reduced to a palette entry of
//! (class bits, item, stack size, items per block). Cells are stored column-major: `((z * sx) + x) * sy + y`.
use crate::mcb::Schem;
use std::collections::HashMap;
use std::io::Write;

// ---- state table flags (bit numbers as written by ref/mcsim-src/src/bin/dump_states.rs)
const F_AIR: u32 = 1 << 0;
const F_FLUID: u32 = 1 << 1;
const F_TECHNICAL: u32 = 1 << 2;
const F_GRAVITY: u32 = 1 << 3;
const F_REPLACEABLE: u32 = 1 << 4;
const F_NO_COLLISION: u32 = 1 << 5;
const F_SECONDARY: u32 = 1 << 9;
const F_LATE: u32 = 1 << 10;
const F_SCAFFOLDING: u32 = 1 << 11;
const F_WALK_THROUGH: u32 = 1 << 12;
const F_GAME_MASTER: u32 = 1 << 13;
const F_PLACEABLE: u32 = 1 << 14;
const F_CLICKABLE: u32 = 1 << 17;
const F_INTERACTIVE: u32 = 1 << 15;
const F_FLOATS: u32 = 1 << 18;
/// second class byte: the block stays where it is with nothing around it
pub const C2_FLOATS: u8 = 1;
/// second class byte: a full cube (anything less does not block the line of sight at level 1)
pub const C2_FULL: u8 = 2;
/// second class byte: part of a piston (A treats builds with pistons as machines: fewer helper tricks)
pub const C2_PISTON: u8 = 4;
const F_FULL_CUBE: u32 = 1 << 6;
const F_STURDY_TOP: u32 = 1 << 7;
/// second class byte: a scaffold column may stand on it (A's `sturdy_top`; files written from 2026-11-18 on, header field `minor` >= 1)
pub const C2_STURDY: u8 = 8;
/// second class byte: a cobweb (Java WEB_LATE: put off until the end game's first clean-up is over)
pub const C2_WEB: u8 = 16;
/// bytes of one click table: 6 faces x 4 quarters x 32 yaw classes x 9 pitch classes x sneaking, one bit each
pub const TAB_BYTES: usize = 6 * 4 * 32 * 9 * 2 / 8;
pub const NO_TAB: u16 = 0xffff;

// ---- palette class bits (what the simulator knows about a target cell)
/// has a collision box: blocks movement, can be stood on
pub const C_SOLID: u8 = 1;
/// not judged (no collision box, or creative-only)
pub const C_EXEMPT: u8 = 2;
/// the bot has no way of placing it by hand
pub const C_UNPLACEABLE: u8 = 4;
/// second half of a two-cell block (door top, bed head): appears with its first half
pub const C_SECONDARY: u8 = 8;
/// falls without support
pub const C_GRAVITY: u8 = 16;
/// A's bot leaves these until the main pass is over
pub const C_LATE: u8 = 32;
/// once it stands, other blocks can be placed against it (it has an outline to click on and is not replaced by a click)
pub const C_CLICK: u8 = 64;
/// a click on it opens or switches it: placing against it needs sneaking
pub const C_INTERACT: u8 = 128;

pub struct States {
    pub n: usize,
    pub flags: Vec<u32>,
    pub dewater: Vec<u16>,
    pub item: Vec<u16>,
    pub item_count: Vec<u8>,
    pub stack: Vec<u8>,
    /// bit (face * 8 + yaw octant): a click on that face of a support block, looking that way, gives the state
    pub click_mask: Vec<u64>,
    pub piston: Vec<bool>,
    pub web: Vec<bool>,
}

pub fn load_states(path: &str) -> States {
    let txt = std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{path}: {e}"));
    let mut s = States { n: 0, flags: vec![], dewater: vec![], item: vec![], item_count: vec![], stack: vec![], click_mask: vec![], piston: vec![], web: vec![] };
    for l in txt.lines().skip(1) {
        let f: Vec<&str> = l.split('\t').collect();
        s.flags.push(f[2].parse().unwrap());
        s.dewater.push(f[3].parse().unwrap());
        s.item.push(f[6].parse().unwrap());
        s.item_count.push(f[7].parse().unwrap());
        s.stack.push(f[8].parse().unwrap());
        s.click_mask.push(f[12].parse().unwrap());
        s.piston.push(f[11].contains("Piston"));
        s.web.push(f[1] == "cobweb");
    }
    s.n = s.flags.len();
    s
}

/// One build in memory, as `prep` writes it and `run` reads it.
pub struct Build {
    /// the palette's C2_STURDY bit is filled in (files of an older `prep` do not have it: the rule that needs it is off for them)
    pub sturdy_known: bool,
    pub hash: String,
    pub sx: usize,
    pub sy: usize,
    pub sz: usize,
    pub blocks: u32,
    /// palette: entry 0 is "nothing"
    pub pal: Vec<Pal>,
    /// dense items: 0 = loose scaffold block, 1 = scaffolding (tower), 2.. = the build's items
    pub n_items: usize,
    /// index of the chest stack (A's site layout) that holds the first stack of each item
    pub item_chest: Vec<u16>,
    pub chest_stacks: u32,
    /// palette index per cell, column-major
    pub cells: Vec<u16>,
    /// the same indices for the run (`finish`): 1 << `lb` bytes a cell (one where the palette allows), two spare bytes at the end
    pub packed: Vec<u8>,
    pub lb: u32,
    /// click tables, `TAB_BYTES` each
    pub tables: Vec<u8>,
    // ---- derived when the file is read (`finish`), so that setting up a world is a copy
    /// words per column of the world this build gets (ground layer + build + head room)
    pub w: usize,
    /// per build column and word: TGT, NEED, DEFER, PLACED (second halves), JUDGED bits, world heights
    pub planes: Vec<u64>,
    pub unplaceable: u32,
    pub has_pistons: bool,
    /// per item: what the target needs, and the stack size
    pub item_total: Vec<u32>,
    pub item_stack: Vec<u32>,
}

impl Build {
    pub fn finish(&mut self) {
        let ny = self.sy + 1 + crate::world::TOP_PAD;
        self.w = ny.div_ceil(64);
        let w = self.w;
        self.planes = vec![0u64; self.sx * self.sz * w * 5];
        self.item_total = vec![0; self.n_items];
        self.item_stack = vec![64; self.n_items];
        self.unplaceable = 0;
        self.has_pistons = self.pal.iter().any(|p| p.class2 & C2_PISTON != 0);
        // palette indices as bytes where the palette has at most 256 entries, else two bytes (FS_WIDE=1: always two, as before 2026-11-19)
        self.lb = if self.pal.len() > 256 || std::env::var_os("FS_WIDE").is_some() { 1 } else { 0 };
        self.packed = vec![0u8; (self.cells.len() << self.lb) + 2];
        for (i, &p) in self.cells.iter().enumerate() { self.packed[i << self.lb] = p as u8; if self.lb == 1 { self.packed[i * 2 + 1] = (p >> 8) as u8; } }
        for col in 0..self.sx * self.sz {
            for by in 0..self.sy {
                let p = self.cells[col * self.sy + by];
                if p == 0 { continue; }
                let e = self.pal[p as usize];
                let y = by + 1;
                let base = (col * w + (y >> 6)) * 5;
                let bit = 1u64 << (y & 63);
                self.planes[base] |= bit;
                if e.class & C_EXEMPT == 0 { self.planes[base + 4] |= bit; }
                if e.class & C_SECONDARY != 0 { self.planes[base + 3] |= bit; }
                else if e.class & C_UNPLACEABLE != 0 { self.unplaceable += 1; }
                else {
                    if e.class & C_LATE != 0 || e.class2 & C2_WEB != 0 { self.planes[base + 2] |= bit; } else { self.planes[base + 1] |= bit; }
                    self.item_total[e.item as usize] += e.icount.max(1) as u32;
                    self.item_stack[e.item as usize] = e.stack as u32;
                }
            }
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct Pal {
    pub class: u8,
    pub class2: u8,
    pub stack: u8,
    pub icount: u8,
    pub item: u16,
    /// which faces and view directions give this block (see `States::click_mask`)
    pub mask: u64,
    /// A's full click table for this state (index into `Build::tables`), or `NO_TAB` when any click will do
    pub tab: u16,
}

pub fn pack(st: &States, click: &HashMap<u16, Vec<u8>>, hash: &str, s: &Schem) -> Build {
    let (sx, sy, sz) = (s.sx as usize, s.sy as usize, s.sz as usize);
    let layer = sx * sz;
    // A's Target::new (ids in y, z, x order)
    let mut ids = vec![0u16; s.ids.len()];
    let mut blocks = 0u32;
    for i in 0..ids.len() {
        let mut id = s.ids[i] as usize;
        if id >= st.n || id == 0 { continue; }
        let f = st.flags[id];
        if f & (F_AIR | F_FLUID | F_TECHNICAL) != 0 { continue; }
        id = st.dewater[id] as usize;
        if st.flags[id] & F_GRAVITY != 0 && i >= layer {
            let below = ids[i - layer] as usize;
            if below == 0 || st.flags[below] & F_REPLACEABLE != 0 { continue; }
        }
        ids[i] = id as u16;
        blocks += 1;
    }
    // items in A's order (state id ascending), and the chest stacks they start in
    let mut per_state: HashMap<u16, u64> = HashMap::new();
    for &c in &ids { if c != 0 { *per_state.entry(c).or_insert(0) += 1; } }
    let mut used: Vec<u16> = per_state.keys().cloned().collect();
    used.sort();
    let mut need: Vec<(u16, u64)> = Vec::new();
    for &id in &used {
        let (it, ic) = (st.item[id as usize], st.item_count[id as usize]);
        if it == 0 || ic == 0 { continue; }
        let n = per_state[&id] * ic as u64;
        if let Some(e) = need.iter_mut().find(|e| e.0 == it) { e.1 += n; } else { need.push((it, n)); }
    }
    let scaffold_count = (64u64 * 54 * 20).min(64 * 27 + blocks as u64 * 3 + 64 * sy as u64 * 2);
    let tower_count = (64u64 * 54 * 20).min(64 * 27 + blocks as u64 * 3 + 64 * sy as u64 * 8);
    let mut dense: HashMap<u16, u16> = HashMap::new();
    let mut item_chest: Vec<u16> = vec![0, 0];
    let mut stacks = 0u64;
    stacks += scaffold_count.div_ceil(64);
    item_chest[1] = (stacks / 135) as u16;
    stacks += tower_count.div_ceil(64);
    for &(it, n) in &need {
        // (stack size from any state of that item)
        let stack = used.iter().find(|&&id| st.item[id as usize] == it).map(|&id| st.stack[id as usize]).unwrap_or(64).max(1) as u64;
        dense.insert(it, item_chest.len() as u16);
        item_chest.push((stacks / 135) as u16);
        stacks += (n + 4.max(n / 20)).div_ceil(stack);
    }
    let chest_stacks = stacks.div_ceil(135).max(1) as u32;
    // palette
    let mut pal: Vec<Pal> = vec![Pal { tab: NO_TAB, ..Pal::default() }];
    let mut tables: Vec<u8> = Vec::new();
    let mut pal_of: HashMap<Pal, u16> = HashMap::new();
    let mut state_pal: HashMap<u16, u16> = HashMap::new();
    for &id in &used {
        let f = st.flags[id as usize];
        let mut class = 0u8;
        let gm = f & F_GAME_MASTER != 0;
        if f & F_NO_COLLISION == 0 && f & F_WALK_THROUGH == 0 { class |= C_SOLID; }
        if f & F_NO_COLLISION != 0 || gm { class |= C_EXEMPT; }
        if f & F_SECONDARY != 0 { class |= C_SECONDARY; }
        else if f & F_PLACEABLE == 0 || gm || f & F_SCAFFOLDING != 0 { class |= C_UNPLACEABLE; }
        if f & F_GRAVITY != 0 { class |= C_GRAVITY; }
        if f & F_LATE != 0 { class |= C_LATE; }
        if f & F_CLICKABLE != 0 { class |= C_CLICK; }
        if f & F_INTERACTIVE != 0 { class |= C_INTERACT; }
        let item = if class & (C_UNPLACEABLE | C_SECONDARY) != 0 { 0 } else { dense[&st.item[id as usize]] };
        let tab = match click.get(&id) {
            Some(bits) if class & (C_UNPLACEABLE | C_SECONDARY) == 0 => { tables.extend_from_slice(bits); (tables.len() / TAB_BYTES - 1) as u16 }
            _ => NO_TAB,
        };
        let p = Pal { class, class2: (if f & F_FLOATS != 0 { C2_FLOATS } else { 0 }) | (if f & F_FULL_CUBE != 0 { C2_FULL } else { 0 }) | (if st.piston[id as usize] { C2_PISTON } else { 0 }) | (if f & F_STURDY_TOP != 0 { C2_STURDY } else { 0 }) | (if st.web[id as usize] { C2_WEB } else { 0 }), stack: st.stack[id as usize].max(1), icount: st.item_count[id as usize], item, mask: st.click_mask[id as usize], tab };
        let k = *pal_of.entry(p).or_insert_with(|| { pal.push(p); (pal.len() - 1) as u16 });
        state_pal.insert(id, k);
    }
    let mut cells = vec![0u16; sx * sy * sz];
    for y in 0..sy { for z in 0..sz { for x in 0..sx {
        let id = ids[(y * sz + z) * sx + x];
        if id != 0 { cells[(z * sx + x) * sy + y] = state_pal[&id]; }
    } } }
    Build { sturdy_known: true, hash: hash.to_string(), sx, sy, sz, blocks, pal, n_items: item_chest.len(), item_chest, chest_stacks, cells, packed: vec![], lb: 1, tables, w: 0, planes: vec![], unplaceable: 0, has_pistons: false, item_total: vec![], item_stack: vec![] }
}

fn w16(o: &mut Vec<u8>, v: u16) { o.extend_from_slice(&v.to_le_bytes()); }
fn w32(o: &mut Vec<u8>, v: u32) { o.extend_from_slice(&v.to_le_bytes()); }

pub fn write_build(o: &mut Vec<u8>, b: &Build) {
    let mut h = [b' '; 20];
    h[..b.hash.len().min(20)].copy_from_slice(&b.hash.as_bytes()[..b.hash.len().min(20)]);
    o.extend_from_slice(&h);
    w16(o, b.sx as u16); w16(o, b.sy as u16); w16(o, b.sz as u16); w16(o, b.pal.len() as u16);
    w32(o, b.blocks); w32(o, b.chest_stacks); w16(o, b.n_items as u16); w16(o, 1);
    for p in &b.pal { o.push(p.class); o.push(p.stack); o.push(p.icount); o.push(p.class2); w16(o, p.item); w16(o, p.tab); o.extend_from_slice(&p.mask.to_le_bytes()); }
    w32(o, (b.tables.len() / TAB_BYTES) as u32);
    o.extend_from_slice(&b.tables);
    for &c in &b.item_chest { w16(o, c); }
    if b.pal.len() <= 256 { for &c in &b.cells { o.push(c as u8); } } else { for &c in &b.cells { w16(o, c); } }
}

pub struct Reader<'a> { pub d: &'a [u8], pub p: usize }
impl<'a> Reader<'a> {
    fn r16(&mut self) -> u16 { let v = u16::from_le_bytes([self.d[self.p], self.d[self.p + 1]]); self.p += 2; v }
    fn r32(&mut self) -> u32 { let v = u32::from_le_bytes([self.d[self.p], self.d[self.p + 1], self.d[self.p + 2], self.d[self.p + 3]]); self.p += 4; v }
    pub fn header(&mut self) -> usize { assert_eq!(&self.d[0..4], b"FSB3", "not a packed build file"); self.p = 4; self.r32() as usize }
    #[inline(never)]
    pub fn build(&mut self) -> Build {
        let hash = String::from_utf8_lossy(&self.d[self.p..self.p + 20]).trim().to_string();
        self.p += 20;
        let (sx, sy, sz, np) = (self.r16() as usize, self.r16() as usize, self.r16() as usize, self.r16() as usize);
        let (blocks, chest_stacks, n_items, minor) = (self.r32(), self.r32(), self.r16() as usize, self.r16());
        let mut pal = Vec::with_capacity(np);
        for _ in 0..np { let (class, stack, icount, class2) = (self.d[self.p], self.d[self.p + 1], self.d[self.p + 2], self.d[self.p + 3]); self.p += 4; let item = self.r16(); let tab = self.r16(); let mask = u64::from_le_bytes(self.d[self.p..self.p + 8].try_into().unwrap()); self.p += 8; let mask = if mask == (1u64 << 48) - 1 && tab == NO_TAB { !0 } else { mask }; pal.push(Pal { class, class2, stack, icount, item, mask, tab }); }
        let nt = self.r32() as usize;
        let tables = self.d[self.p..self.p + nt * TAB_BYTES].to_vec();
        self.p += nt * TAB_BYTES;
        let mut item_chest = Vec::with_capacity(n_items);
        for _ in 0..n_items { item_chest.push(self.r16()); }
        let n = sx * sy * sz;
        let mut cells = Vec::with_capacity(n);
        if np <= 256 { cells.extend(self.d[self.p..self.p + n].iter().map(|&c| c as u16)); self.p += n; } else { for _ in 0..n { cells.push(self.r16()); } }
        let mut b = Build { sturdy_known: minor >= 1, hash, sx, sy, sz, blocks, pal, n_items, item_chest, chest_stacks, cells, packed: vec![], lb: 1, tables, w: 0, planes: vec![], unplaceable: 0, has_pistons: false, item_total: vec![], item_stack: vec![] };
        b.finish();
        b
    }
}

/// `kinds <list>`: for every build of the list, the block states of its target cells (as A counts them) with their
/// number: `hash <tab> state id <tab> cells`, and per build a line `hash <tab> size <tab> sx <tab> sy <tab> sz`.
/// (For the failure model: tools/risk_fit.py joins these with A's rows.)
pub fn kinds(list: &str, corpus: &str, states: &str) {
    let st = load_states(states);
    let txt = std::fs::read_to_string(list).unwrap_or_else(|e| panic!("{list}: {e}"));
    let click: HashMap<u16, Vec<u8>> = HashMap::new();
    let mut out = String::new();
    for h in txt.lines().filter_map(|l| l.split_whitespace().next()) {
        let s = match Schem::load(&Schem::cache_file(corpus, h)) { Ok(s) => s, Err(e) => { eprintln!("{h}: {e}"); continue; } };
        let b = pack(&st, &click, h, &s);
        out.push_str(&format!("{h}\tsize\t{}\t{}\t{}\n", b.sx, b.sy, b.sz));
        // the same filter as pack (A's Target::new)
        let (sx, sz) = (s.sx as usize, s.sz as usize);
        let layer = sx * sz;
        let mut ids = vec![0u16; s.ids.len()];
        let mut cnt: std::collections::BTreeMap<u16, u32> = Default::default();
        for i in 0..ids.len() {
            let mut id = s.ids[i] as usize;
            if id >= st.n || id == 0 { continue; }
            let f = st.flags[id];
            if f & (F_AIR | F_FLUID | F_TECHNICAL) != 0 { continue; }
            id = st.dewater[id] as usize;
            if st.flags[id] & F_GRAVITY != 0 && i >= layer {
                let below = ids[i - layer] as usize;
                if below == 0 || st.flags[below] & F_REPLACEABLE != 0 { continue; }
            }
            ids[i] = id as u16;
            *cnt.entry(id as u16).or_insert(0) += 1;
        }
        for (id, n) in cnt { out.push_str(&format!("{h}\t{id}\t{n}\n")); }
    }
    print!("{out}");
}

/// `prep <list> <out.fsb>`: the list has a hash per line (anything after the first blank is ignored).
pub fn prep(list: &str, out: &str, corpus: &str, states: &str) {
    let st = load_states(states);
    // A's click tables (data/click.bin, written by ref/mcsim-src/src/bin/dump_click.rs): state id -> bits
    let mut click: HashMap<u16, Vec<u8>> = HashMap::new();
    if let Ok(raw) = std::fs::read(states.replace("states.tsv", "click.bin")) {
        let rec = 2 + TAB_BYTES;
        for k in 0..raw.len() / rec { click.insert(u16::from_le_bytes([raw[k * rec], raw[k * rec + 1]]), raw[k * rec + 2..(k + 1) * rec].to_vec()); }
    } else { eprintln!("no click.bin beside the state table: builds are packed without click tables (fidelity level 0 only)"); }
    let txt = std::fs::read_to_string(list).unwrap_or_else(|e| panic!("{list}: {e}"));
    let mut o: Vec<u8> = Vec::new();
    o.extend_from_slice(b"FSB3");
    let hashes: Vec<&str> = txt.lines().filter_map(|l| l.split_whitespace().next()).collect();
    let mut n = 0u32;
    w32(&mut o, 0);
    for h in hashes {
        let s = match Schem::load(&Schem::cache_file(corpus, h)) { Ok(s) => s, Err(e) => { eprintln!("{h}: {e}"); continue; } };
        let b = pack(&st, &click, h, &s);
        write_build(&mut o, &b);
        n += 1;
    }
    o[4..8].copy_from_slice(&n.to_le_bytes());
    std::fs::File::create(out).and_then(|mut f| f.write_all(&o)).unwrap_or_else(|e| panic!("{out}: {e}"));
    eprintln!("{out}: {n} builds, {} bytes", o.len());
}
