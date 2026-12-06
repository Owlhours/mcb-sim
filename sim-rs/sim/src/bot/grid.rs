//! The bot's own picture of the build site (the Java version's `Grid`).
use crate::tables::*;

pub struct Grid {
    pub x0: i32, pub y0: i32, pub z0: i32, pub nx: i32, pub ny: i32, pub nz: i32,
    pub ox: i32, pub oy: i32, pub oz: i32, pub sx: i32, pub sy: i32, pub sz: i32,
    pub cur: Vec<u16>,
    pub tgt: Vec<u16>,
    pub ground_state: u16,
    /// (candidate `walkway`) the bottom of a hanging piece of scaffolding counts as a floor (`stand16`), as it is one
    /// to whoever comes in from the side or from above: from the first walkway piece on
    pub hang_floor: bool,
    /// One record per cell of the padded grid: the route search's facts about the cell (`nav`: the `N_*` bits, with the
    /// `stand16` cache in the low byte) and its search node, side by side so that one cache line serves both.
    pub pc: Vec<PCell>,
    /// The grid is padded (one cell on each side, two rows below, three above) and stored column by column, so that the
    /// search reads neighbours without bounds tests. The stand cache (UNKNOWN = not computed) relies on every write to
    /// `cur` going through `put`.
    /// strides of the padded arrays: columns are contiguous (y is the fastest index), so the cells above and
    /// below one another share cache lines
    /// bit widths for packing a cell's grid-relative (y, z, x) into one integer that sorts like `idx` (see `pk`)
    pub bx: u32,
    pub bz: u32,
    pub pk_ok: bool,
    pub pys: usize,
    pub pzs: usize,
    pub pxs: usize,
    /// content hash of `cur` relative to the initial picture
    pub version: u64,
    /// remembered dry pockets of the route search (MCSIM_DRYMEMO, see dry.rs)
    pub dry: super::dry::Dry,
    /// One bit per cell of `pc`: set only while the cell's `nav` word says "passable, no rung, and known not to be a
    /// place to stand" (`SCAN_ON`) - the cells a step-off scan of the route search passes without doing anything.
    /// Set where the stand cache is filled, cleared where `put_p` resets it; lets the scan jump a run of them at once.
    pub scan: Vec<std::cell::Cell<u64>>,
    /// Java `Grid.outside` (the client sites; None in the depot): what lies outside the grid is the real world, read
    /// live (see `Outside`). The padding of `pc` mirrors it (`set_outside`, `outside_changed`).
    pub outside: Option<Box<Outside>>,
}

/// Java `Grid.Outside` as the survival env sets it up (SurvivalRun: `grid.outside` reads the level, air as 0): a cell
/// outside the grid is read from the world, live, through a pointer to the world's cell array (`World::cells` is never
/// reallocated; the pointer is set again by `Bot::body_tick` every tick, and by whoever replaces the array). Java's
/// OUTSIDE_CACHE (one read per cell between two ticks) gives the same answers, since nothing changes in between.
/// Outside the world's box the rule of the terrain world (`World::get` with `World::terrain`) holds: stone below, air
/// above, beside it the nearest column of the box. (Java reads the real level there; the box is the build +- 72 or
/// more, so no read the bot makes gets that far.)
pub struct Outside {
    pub cells: *const u16,
    pub len: usize,
    pub x0: i32, pub y0: i32, pub z0: i32, pub nx: i32, pub ny: i32, pub nz: i32,
    pub stone: u16,
}
impl Outside {
    pub fn of_world(w: &crate::world::World) -> Outside {
        Outside { cells: w.cells.as_ptr(), len: w.cells.len(), x0: w.x0, y0: w.y0, z0: w.z0, nx: w.nx, ny: w.ny, nz: w.nz, stone: t().default_of("stone") }
    }
    /// Points at the world's cell array again (same box).
    #[inline]
    pub fn repoint(&mut self, w: &crate::world::World) { debug_assert!(w.x0 == self.x0 && w.nx == self.nx && w.ny == self.ny); self.cells = w.cells.as_ptr(); self.len = w.cells.len(); }
    #[inline]
    pub fn get(&self, x: i32, y: i32, z: i32) -> u16 {
        if y < self.y0 { return self.stone; }
        if y >= self.y0 + self.ny { return 0; }
        let x = x.clamp(self.x0, self.x0 + self.nx - 1);
        let z = z.clamp(self.z0, self.z0 + self.nz - 1);
        let i = (((y - self.y0) as usize * self.nz as usize) + (z - self.z0) as usize) * self.nx as usize + (x - self.x0) as usize;
        assert!(i < self.len);
        let s = unsafe { *self.cells.add(i) };
        if t().air[s as usize] { 0 } else { s }
    }
}
/// (the stand cache holds -1, N_PASS, no rung)
pub const SCAN_MASK: u32 = 0xff | N_PASS | 3 << N_RUNG_SHIFT;
pub const SCAN_ON: u32 = 0xff | N_PASS;

extern "C" { fn madvise(addr: *mut u8, len: usize, advice: i32) -> i32; }
/// A vector of `n` copies of `v`; large ones ask for transparent huge pages (the searches walk these arrays at random,
/// and on big grids address translation misses cost about as much as the cache misses).
pub fn huge_vec<T: Clone>(n: usize, v: T) -> Vec<T> {
    let mut out: Vec<T> = Vec::with_capacity(n);
    let bytes = n * std::mem::size_of::<T>();
    const HUGE: usize = 2 << 20;
    if bytes >= 2 * HUGE && std::env::var_os("MCSIM_NOHUGE").is_none() {
        let a = out.as_mut_ptr() as usize;
        let lo = (a + HUGE - 1) & !(HUGE - 1);
        let hi = (a + bytes) & !(HUGE - 1);
        if hi > lo { unsafe { madvise(lo as *mut u8, hi - lo, 14); } }
    }
    out.resize(n, v);
    out
}

const UNKNOWN: i8 = -2;

thread_local! {
    /// (survival) Grid.LAVA_MARGIN (MCB_LAVAGUARD), Grid.SWIM (MCB_SWIM): read on every standing test, so kept at hand
    static LAVA_MARGIN: bool = crate::sw::sw().lava_guard;
    static SWIM: bool = crate::sw::sw().swim;
}
const UNKNOWN_BITS: u32 = 0xFE;

#[repr(C)]
#[derive(Clone)]
pub struct PCell {
    pub nav: std::cell::Cell<u32>,
    pub cost: i32,
    pub parent: i32,
    pub stamp: u16,
    pub how: u8,
    pub pad: u8,
}

pub const N_PASS: u32 = 1 << 8;
pub const N_AIR: u32 = 1 << 9;
pub const N_TOWER: u32 = 1 << 10;
pub const N_OUT_FULL: u32 = 1 << 11;
pub const N_FLAT_TOP: u32 = 1 << 12;
pub const N_STURDY_TOP: u32 = 1 << 13;
pub const N_COL16: u32 = 1 << 14;
pub const N_COLNZ: u32 = 1 << 15;
pub const N_FLOOR16: u32 = 1 << 16;
pub const N_RUNG_SHIFT: u32 = 17;
pub const N_RFACE_SHIFT: u32 = 19;
pub const N_DOOR_SHIFT: u32 = 22;
pub const N_DOOR_MASK: u32 = 15 << 22;
pub const N_CLOSED_GATE: u32 = 1 << 26;
pub const N_HAND_DOOR: u32 = 1 << 27;
/// the cell holds one of the bot's temporary blocks (mirrors the scaffold set)
pub const N_SCAF: u32 = 1 << 28;
/// nothing of the target here, not in front of a piston, not among the chests: temporary blocks may always go here
pub const N_OPEN: u32 = 1 << 29;
/// the cell holds a full cube (nothing can ever stand in or pass through it without breaking it)
pub const N_FULL: u32 = 1 << 30;
/// a cell of the padding around the grid (never changes; the route search's test for "outside")
pub const N_OUT: u32 = 1 << 31;
const N_KEEP: u32 = N_SCAF | N_OPEN;

/// Per-state bits of `PCell::nav` (bits 8 and up; the low byte is the stand cache).
fn nav_bits() -> &'static Vec<u32> {
    static V: std::sync::OnceLock<Vec<u32>> = std::sync::OnceLock::new();
    V.get_or_init(|| {
        let tb = t();
        (0..tb.n).map(|s| {
            let mut b = 0u32;
            if crate::bot::surv::wt()[s] { b |= N_PASS; }
            if s == 0 { b |= N_AIR; }
            if tb.scaffolding[s] { b |= N_TOWER; }
            if tb.out_full[s] { b |= N_OUT_FULL; }
            if crate::bot::nav::pillar_floor(s as u16) { b |= N_FLAT_TOP; }
            if tb.sturdy_top[s] { b |= N_STURDY_TOP; }
            let (ct, at) = tops(s);
            // (candidate `nostand2`, variant MCSIM_NOSTAND2=1, off: a hopper is a floor to walk on, but not one to break
            // a way down to - the blocks of the build that are broken for that mostly drop nothing, and the stock has
            // no spare ones. Screened on three builds: fewer blocks broken, but more failed sections in all three.)
            if (if bowl_floor() && crate::cand::num("MCSIM_NOSTAND2", 0) & 1 != 0 { tb.col_top[s] } else { ct }) >= 16 { b |= N_COL16; }
            if ct != 0 { b |= N_COLNZ; }
            if ct == 16 && at == 16 { b |= N_FLOOR16; }
            b |= (tb.rung[s] as u32 & 3) << N_RUNG_SHIFT;
            b |= (tb.rung_facing[s] as u32 & 7) << N_RFACE_SHIFT;
            b |= (tb.door_edges[s] as u32 & 15) << N_DOOR_SHIFT;
            if tb.closed_gate[s] { b |= N_CLOSED_GATE; }
            if tb.hand_door[s] { b |= N_HAND_DOOR; }
            if tb.full_cube[s] { b |= N_FULL; }
            b
        }).collect()
    })
}

/// The per-state `N_*` bits of a block state.
#[inline]
pub fn state_bits(s: u16) -> u32 { nav_bits()[s as usize] }

#[inline]
fn cell_hash(i: usize, v: u16) -> u64 {
    let mut h = (i as u64) << 16 | v as u64;
    h = (h ^ (h >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
    h = (h ^ (h >> 27)).wrapping_mul(0x94d049bb133111eb);
    h ^ (h >> 31)
}

/// Per-state facts the standing test needs, packed: bit 0 walkThrough, 1-5 colTop, 6-10 anyTop, 11-15 anyBottom + 8 (it can be negative), 16 colBottom == 0,
/// 17 hazard (only where the revision has `X_HAZ`).
/// The top of a block's collision shape over its whole column, and its highest point, in sixteenths.
/// (revision "hopperfloor") A hopper counts as a full block to stand on: its top is a rim at 16 around a bowl at 11,
/// and a player walks across a floor of hoppers like across any other - but as an uneven top it was nowhere to stand,
/// and a bot that came down on one (it took the chest away that it stood on) had no move left.
/// (candidate `nostand2`) A hopper is a floor the bot walks on, and the bot knows that it comes to rest in the bowl:
/// over the rim it walks at full height, in the middle of the block its feet sink 5/16 into the bowl (the rim leaves
/// 0.75 of a block open, the body is 0.6 wide). The footing table has the place above a hopper as a place to stand
/// (as `hopperfloor` had); what `hopperfloor` lacked is in body.rs (`in_bowl`, `cy`, `at_feet`) and stances.rs (the
/// eye). The tables are made once, so this part is not switched by the tick a checkpoint arms candidates at.
pub fn bowl_floor() -> bool {
    static V: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *V.get_or_init(|| crate::cand::on("nostand2"))
}
/// How far the feet sink into a hopper's bowl.
pub const BOWL: f64 = 5.0 / 16.0;

/// Grid.colTopS / anyTopS: the top of a state's collision shape over its whole column / its highest point, in sixteenths,
/// as the bot's footing sees them.
pub fn col_top_s(s: u16) -> i32 { tops(s as usize).0 as i32 }
pub fn any_top_s(s: u16) -> i32 { tops(s as usize).1 as i32 }

fn tops(s: usize) -> (i8, i8) {
    let tb = t();
    if (crate::rev::rev().hopper_floor || bowl_floor()) &&tb.kind(s as u16) == crate::kinds::Kind::HopperBlock { return (16, 16); }
    (tb.col_top[s], tb.any_top[s])
}

fn stand_info() -> &'static Vec<u32> {
    static V: std::sync::OnceLock<Vec<u32>> = std::sync::OnceLock::new();
    V.get_or_init(|| {
        let tb = t();
        let haz = crate::rev::rev().x_haz;
        (0..tb.n).map(|s| {
            let (ct, at) = tops(s);
            (crate::bot::surv::wt()[s] as u32) | ((ct as u32 & 31) << 1) | ((at as u32 & 31) << 6) | (((tb.any_bottom[s] as i32 + 8) as u32 & 31) << 11) | (((tb.col_bottom[s] == 0) as u32) << 16)
                | (((haz && crate::bot::surv::haz(s as u16)) as u32) << 17)
                // (candidate `walkway`) a piece of scaffolding that hangs on its neighbours: its bottom is a thin floor
                // to whoever comes in from the side or from above
                | (((tb.scaffolding[s] && val(s as u16, crate::props::P_DISTANCE) != 0 && is_true(s as u16, crate::props::P_BOTTOM)) as u32) << 18)
                // (survival) StateInfo.lava, StateInfo.water (LAVAGUARD's margin, SWIM)
                | ((crate::bot::surv::lava(s as u16) as u32) << 19) | ((crate::bot::surv::water(s as u16) as u32) << 20)
        }).collect()
    })
}

impl Grid {
    #[allow(clippy::too_many_arguments)]
    pub fn new(ox: i32, oy: i32, oz: i32, sx: i32, sy: i32, sz: i32, target: &[u16], margin_x: i32, margin_north: i32, margin_south: i32, margin_top: i32, ground_state: u16) -> Grid {
        let (x0, z0, y0) = (ox - margin_x, oz - margin_north, oy - 1);
        let (nx, nz, ny) = (sx + 2 * margin_x, sz + margin_north + margin_south, sy + 1 + margin_top);
        Grid::with_bounds(ox, oy, oz, sx, sy, sz, target, x0, y0, z0, nx, nz, ny, ground_state, true)
    }

    /// (survival env) Java `Grid(ox, oy, oz, sx, sy, sz, target, x0, y0, z0, nx, nz, ny, groundState, flatGround)`: a grid
    /// with explicit bounds (x0 .. x0+nx-1, y0 .. y0+ny-1, z0 .. z0+nz-1, y0 <= oy - 1) that must hold the target box;
    /// `flat_ground` fills the bottom layer with ground (the headless runs); without it the caller fills `cur` (with
    /// `put`) and sets `outside`.
    #[allow(clippy::too_many_arguments)]
    pub fn with_bounds(ox: i32, oy: i32, oz: i32, sx: i32, sy: i32, sz: i32, target: &[u16], x0: i32, y0: i32, z0: i32, nx: i32, nz: i32, ny: i32, ground_state: u16, flat_ground: bool) -> Grid {
        assert!(!(ox < x0 || oz < z0 || ox + sx > x0 + nx || oz + sz > z0 + nz || y0 > oy - 1 || oy + sy > y0 + ny), "grid does not hold the box");
        let vol = nx as usize * ny as usize * nz as usize;
        let mut g = Grid { x0, y0, z0, nx, ny, nz, ox, oy, oz, sx, sy, sz, cur: huge_vec(vol, 0), tgt: huge_vec(vol, 0), ground_state, hang_floor: false, pc: Vec::new(), version: 0, dry: Default::default(), scan: Vec::new(), bx: 0, bz: 0, pk_ok: false, pys: 1, pzs: ny as usize + 5, pxs: (ny as usize + 5) * (nz as usize + 2), outside: None };
        let pvol = g.pxs * (nx as usize + 2);
        let bits = |n: i32| 32 - ((n - 1).max(1) as u32).leading_zeros();
        g.bx = bits(nx); g.bz = bits(nz);
        g.pk_ok = g.bx + g.bz + bits(ny) <= 31;
        let nb = nav_bits();
        let mk = |bits: u32| PCell { nav: std::cell::Cell::new(bits | UNKNOWN_BITS), cost: 0, parent: -1, stamp: 0, how: 0, pad: 0 };
        g.pc = huge_vec(pvol, mk(nb[0]));
        g.scan = vec![std::cell::Cell::new(0); pvol / 64 + 1];
        // below the grid everything is ground (two padding rows), and so is the grid's own bottom layer
        let mut c = 0;
        while c < pvol { g.pc[c] = mk(nb[ground_state as usize]); g.pc[c + 1] = mk(nb[ground_state as usize]); c += g.pzs; }
        if flat_ground { for z in 0..nz { for x in 0..nx { let pi = g.pidx(x0 + x, y0, z0 + z); g.pc[pi] = mk(nb[ground_state as usize]); } } }
        for x in -1..=nx { for z in -1..=nz { for y in -2..ny + 3 {
            if !g.inside(x0 + x, y0 + y, z0 + z) { let c = &g.pc[g.pidx(x0 + x, y0 + y, z0 + z)].nav; c.set(c.get() | N_OUT); }
        } } }
        if flat_ground { for i in 0..(nx * nz) as usize { g.cur[i] = ground_state; } }
        for y in 0..sy { for z in 0..sz {
            let src = ((y * sz + z) * sx) as usize;
            let dst = g.idx(ox, oy + y, oz + z);
            g.tgt[dst..dst + sx as usize].copy_from_slice(&target[src..src + sx as usize]);
        } }
        g
    }
    #[inline]
    pub fn idx(&self, x: i32, y: i32, z: i32) -> usize { (((y - self.y0) * self.nz + (z - self.z0)) * self.nx + (x - self.x0)) as usize }
    /// The index arithmetic without a bounds check, as the original computes it (used as a set key only).
    #[inline]
    pub fn idx_raw(&self, x: i32, y: i32, z: i32) -> i32 { ((y - self.y0).wrapping_mul(self.nz).wrapping_add(z - self.z0)).wrapping_mul(self.nx).wrapping_add(x - self.x0) }
    #[inline]
    pub fn inside(&self, x: i32, y: i32, z: i32) -> bool { x >= self.x0 && x < self.x0 + self.nx && y >= self.y0 && y < self.y0 + self.ny && z >= self.z0 && z < self.z0 + self.nz }
    #[inline]
    pub fn x_of(&self, i: usize) -> i32 { self.x0 + (i as i32) % self.nx }
    #[inline]
    pub fn z_of(&self, i: usize) -> i32 { self.z0 + ((i as i32) / self.nx) % self.nz }
    #[inline]
    pub fn y_of(&self, i: usize) -> i32 { self.y0 + (i as i32) / (self.nx * self.nz) }
    #[inline]
    pub fn get(&self, x: i32, y: i32, z: i32) -> u16 {
        if !self.inside(x, y, z) {
            if let Some(o) = &self.outside { return o.get(x, y, z); }
            return if y < self.y0 { self.ground_state } else { 0 };
        }
        self.cur[self.idx(x, y, z)]
    }

    /// A grid handed from one builder to the next (Java keeps one Grid for a whole survival run and makes a new Builder
    /// per segment): what a builder kept in the grid's records goes - the scaffold marks (`N_SCAF`: the new builder's
    /// scaffold set is empty), the search stamps of the cells, the dry pockets. The picture itself (`cur`) stays.
    pub fn forget_bot(&mut self) {
        for c in self.pc.iter_mut() { let n = c.nav.get(); c.nav.set(n & !N_SCAF); c.stamp = 0; c.cost = 0; c.parent = -1; c.how = 0; c.pad = 0; }
        self.dry = Default::default();
        self.version ^= 0x5bd1_e995_0000_0001;
    }

    /// Sets `outside` (Java `grid.outside = ...`) and mirrors it into the padding of `pc`; every cached `stand16` is
    /// forgotten.
    pub fn set_outside(&mut self, o: Outside) {
        self.outside = Some(Box::new(o));
        self.refresh_padding();
    }
    /// The padding of `pc` read again from `outside` (after a reset of the world, say).
    pub fn refresh_padding(&mut self) {
        let nb = nav_bits();
        let (x0, y0, z0, nx, ny, nz) = (self.x0, self.y0, self.z0, self.nx, self.ny, self.nz);
        for x in -1..=nx { for z in -1..=nz { for y in -2..ny + 3 {
            let (wx, wy, wz) = (x0 + x, y0 + y, z0 + z);
            if self.inside(wx, wy, wz) { continue; }
            let v = self.get(wx, wy, wz);
            let pi = self.pidx(wx, wy, wz);
            self.pc[pi].nav.set(N_OUT | nb[v as usize] | UNKNOWN_BITS);
        } } }
        for c in self.pc.iter() { let n = &c.nav; n.set((n.get() & !0xff) | UNKNOWN_BITS); }
        for w in self.scan.iter() { w.set(0); }
        for p in self.dry.pockets.iter_mut() { p.live = false; }
        self.dry.nlive = 0;
        self.version ^= 0x9e37_79b9_7f4a_7c15;
    }
    /// A cell outside the grid changed in the world (the client was told): its mirror in the padding of `pc`, if it
    /// has one, is updated, and the stand cache of the cells that read it forgotten. (The mirror follows the changes
    /// the client is told of; `get` reads the world live - they differ only for a change made after the server
    /// broadcast its changes in a tick, until the next tick.)
    pub fn outside_changed(&mut self, x: i32, y: i32, z: i32) {
        if self.outside.is_none() || self.inside(x, y, z) { return; }
        if x < self.x0 - 1 || x > self.x0 + self.nx || z < self.z0 - 1 || z > self.z0 + self.nz || y < self.y0 - 2 || y >= self.y0 + self.ny + 3 { return; }
        let v = self.get(x, y, z);
        let pi = self.pidx(x, y, z);
        let old = self.pc[pi].nav.get();
        let new = N_OUT | nav_bits()[v as usize] | UNKNOWN_BITS;
        if (old & !0xff) == (new & !0xff) { return; }
        self.version ^= cell_hash(self.cur.len() + pi, (old >> 8) as u16) ^ cell_hash(self.cur.len() + pi, (new >> 8) as u16);
        self.pc[pi].nav.set(new);
        if LAVA_MARGIN.with(|g| *g) { self.lava_touch(pi); }
        for q in [pi.wrapping_sub(1), pi.wrapping_sub(2), pi + 1] { if q < self.pc.len() { let c = &self.pc[q].nav; c.set((c.get() & !0xff) | UNKNOWN_BITS); } }
        for q in [pi.wrapping_sub(2), pi.wrapping_sub(1), pi, pi + 1] { if q < self.pc.len() { let w = &self.scan[q >> 6]; w.set(w.get() & !(1 << (q & 63))); } }
        for p in self.dry.pockets.iter_mut() { p.live = false; }
        self.dry.nlive = 0;
    }
    pub fn target(&self, x: i32, y: i32, z: i32) -> u16 { if self.inside(x, y, z) { self.tgt[self.idx(x, y, z)] } else { 0 } }
    pub fn set(&mut self, x: i32, y: i32, z: i32, state: u16) {
        if self.inside(x, y, z) { self.put_at(x, y, z, if t().air[state as usize] { 0 } else { state }); }
    }
    pub fn in_box(&self, x: i32, y: i32, z: i32) -> bool { x >= self.ox && x < self.ox + self.sx && y >= self.oy && y < self.oy + self.sy && z >= self.oz && z < self.oz + self.sz }

    /// Writes a cell of the picture (all writes go through here: the standing cache depends on it).
    #[inline]
    /// (candidate `walkway`) switches `hang_floor`; every cached `stand16` is forgotten
    pub fn set_hang_floor(&mut self, on: bool) {
        self.hang_floor = on;
        for c in self.pc.iter() { let n = &c.nav; n.set((n.get() & !0xff) | UNKNOWN_BITS); }
        for w in self.scan.iter() { w.set(0); }
        for p in self.dry.pockets.iter_mut() { p.live = false; }
        self.dry.nlive = 0;
    }
    pub fn put(&mut self, i: usize, v: u16) {
        if self.cur[i] == v { return; }
        let pi = self.pidx(self.x_of(i), self.y_of(i), self.z_of(i));
        self.put_p(i, pi, v);
    }
    /// `put` for a caller that has the coordinates at hand (must be inside the grid).
    #[inline]
    pub fn put_at(&mut self, x: i32, y: i32, z: i32, v: u16) {
        let i = self.idx(x, y, z);
        if self.cur[i] == v { return; }
        let pi = self.pidx(x, y, z);
        self.put_p(i, pi, v);
    }
    #[inline]
    fn put_p(&mut self, i: usize, pi: usize, v: u16) {
        // content hash (the same picture gives the same value, however it was reached)
        self.version ^= cell_hash(i, self.cur[i]) ^ cell_hash(i, v);
        if self.dry.nlive != 0 { let sc = (self.pc[pi].nav.get() & N_SCAF != 0) as u32; self.dry_edit(i, self.cur[i] as u32 | sc << 16, v as u32 | sc << 16); }
        if LAVA_MARGIN.with(|g| *g) && (crate::bot::surv::lava(self.cur[i]) || crate::bot::surv::lava(v)) { self.lava_touch(pi); }
        self.cur[i] = v;
        let c = &self.pc[pi].nav;
        c.set((c.get() & N_KEEP) | nav_bits()[v as usize] | UNKNOWN_BITS);
        // stand16 of a cell reads the cells one below to two above it
        for q in [pi - 1, pi - 2, pi + 1] { let c = &self.pc[q].nav; c.set((c.get() & !0xff) | UNKNOWN_BITS); }
        for q in [pi - 2, pi - 1, pi, pi + 1] { let w = &self.scan[q >> 6]; w.set(w.get() & !(1 << (q & 63))); }
    }

    /// A cell as one integer, (y, z, x) packed by bits: sorts exactly like `idx` and unpacks without divisions.
    /// The fast route search names its nodes this way.
    #[inline]
    pub fn pk(&self, x: i32, y: i32, z: i32) -> i32 { (((y - self.y0) << self.bz | (z - self.z0)) << self.bx) | (x - self.x0) }
    #[inline]
    pub fn unpk(&self, k: i32) -> (i32, i32, i32) {
        (self.x0 + (k & ((1 << self.bx) - 1)), self.y0 + (k >> (self.bx + self.bz)), self.z0 + ((k >> self.bx) & ((1 << self.bz) - 1)))
    }

    /// The `N_*` bits of a cell by padded index.
    #[inline]
    pub fn nv(&self, pi: usize) -> u32 { self.pc[pi].nav.get() }

    /// `nv` for the route search, which only asks for cells the padding covers (up to one outside the grid sideways,
    /// two below, three above a cell of the grid): no bounds test.
    #[inline(always)]
    pub fn nvu(&self, pi: usize) -> u32 { debug_assert!(pi < self.pc.len()); unsafe { self.pc.get_unchecked(pi).nav.get() } }
    /// `p_stand`, `p_rung`, `p_hang` likewise.
    #[inline(always)]
    pub fn p_stand_u(&self, pi: usize, x: i32, y: i32, z: i32) -> i32 {
        let c = self.nvu(pi) as u8 as i8;
        if c != UNKNOWN {
            #[cfg(debug_assertions)]
            { let v = self.stand16_compute(x, y, z); if v != c as i32 { panic!("stale stand cache at {x},{y},{z}: {c} vs {v}"); } }
            return c as i32;
        }
        self.p_stand_fill(pi, x, y, z)
    }
    #[cold]
    #[inline(never)]
    fn p_stand_fill(&self, pi: usize, x: i32, y: i32, z: i32) -> i32 {
        let v = self.stand16_compute(x, y, z);
        let cell = &self.pc[pi].nav;
        let bits = (cell.get() & !0xff) | (v as i8 as u8 as u32);
        cell.set(bits);
        if bits & SCAN_MASK == SCAN_ON { let w = &self.scan[pi >> 6]; w.set(w.get() | 1 << (pi & 63)); }
        v
    }
    /// How many cells from padded index `pi` downwards (as far as its word of `scan` goes) are marked: a step-off scan
    /// passes them all.
    #[inline(always)]
    pub fn scan_run(&self, pi: usize) -> usize {
        debug_assert!(pi >> 6 < self.scan.len());
        let w = unsafe { self.scan.get_unchecked(pi >> 6).get() };
        let b = pi & 63;
        let open = !w << (63 - b);
        // (`open` has its lowest 63 - b bits clear: if any bit is set there are at most b zeros in front; if none, 64)
        let n = (open.leading_zeros() as usize).min(b + 1);
        #[cfg(debug_assertions)]
        for k in 0..n { assert!(self.pc[pi - k].nav.get() & SCAN_MASK == SCAN_ON, "scan mark on a cell that is not passed"); }
        n
    }
    #[inline(always)]
    pub fn p_rung_u(&self, pi: usize) -> i32 {
        let c = self.nvu(pi);
        let k = (c >> N_RUNG_SHIFT & 3) as i32;
        if k <= 1 { return k; }
        let b = self.nvu(pi - self.pys);
        if (b >> N_RUNG_SHIFT & 3) == 1 && (b >> N_RFACE_SHIFT & 7) == (c >> N_RFACE_SHIFT & 7) { k } else { 0 }
    }
    #[inline(always)]
    pub fn p_hang_u(&self, pi: usize) -> bool {
        if self.nvu(pi) >> N_RUNG_SHIFT & 3 == 0 { return false; }
        if self.p_rung_u(pi) == 0 { return false; }
        let s1 = self.nvu(pi + self.pys);
        s1 & N_PASS != 0 || (s1 >> N_RUNG_SHIFT & 3) != 0
    }

    /// Index into the padded array (`pc`); valid for cells up to one outside the grid sideways, two below, three above.
    #[inline]
    pub fn pidx(&self, x: i32, y: i32, z: i32) -> usize { (x - self.x0 + 1) as usize * self.pxs + (z - self.z0 + 1) as usize * self.pzs + (y - self.y0 + 2) as usize }
    pub fn set_nav_flag(&mut self, i: usize, flag: u32, on: bool) {
        let pi = self.pidx(self.x_of(i), self.y_of(i), self.z_of(i));
        if flag == N_SCAF && self.dry.nlive != 0 && (self.pc[pi].nav.get() & N_SCAF != 0) != on { let v = self.cur[i] as u32; self.dry_edit(i, v | (!on as u32) << 16, v | (on as u32) << 16); }
        let c = &self.pc[pi].nav;
        if on { c.set(c.get() | flag); } else { c.set(c.get() & !flag); }
    }
    /// `stand16` by padded index (the coordinates are only needed when the value is not cached yet).
    #[inline]
    pub fn p_stand(&self, pi: usize, x: i32, y: i32, z: i32) -> i32 {
        let cell = &self.pc[pi].nav;
        let bits = cell.get();
        let c = bits as u8 as i8;
        if c != UNKNOWN {
            #[cfg(debug_assertions)]
            { let v = self.stand16_compute(x, y, z); if v != c as i32 { panic!("stale stand cache at {x},{y},{z}: {c} vs {v}"); } }
            return c as i32;
        }
        self.p_stand_fill(pi, x, y, z)
    }
    /// `rung` by padded index
    #[inline]
    pub fn p_rung(&self, pi: usize) -> i32 {
        let c = self.nv(pi);
        let k = (c >> N_RUNG_SHIFT & 3) as i32;
        if k <= 1 { return k; }
        let b = self.nv(pi - self.pys);
        if (b >> N_RUNG_SHIFT & 3) == 1 && (b >> N_RFACE_SHIFT & 7) == (c >> N_RFACE_SHIFT & 7) { k } else { 0 }
    }
    /// `hang` by padded index
    #[inline]
    pub fn p_hang(&self, pi: usize) -> bool {
        if self.nv(pi) >> N_RUNG_SHIFT & 3 == 0 { return false; }
        if self.p_rung(pi) == 0 { return false; }
        let s1 = self.nv(pi + self.pys);
        s1 & N_PASS != 0 || (s1 >> N_RUNG_SHIFT & 3) != 0
    }

    /// Height of the feet above the bottom of the cell in 1/16 when standing centred there, or -1.
    #[inline]
    pub fn stand16(&self, x: i32, y: i32, z: i32) -> i32 {
        if !self.inside(x, y, z) { return self.stand16_compute(x, y, z); }
        self.p_stand(self.pidx(x, y, z), x, y, z)
    }

    /// Java `Grid.stand16`.
    pub fn stand16_compute(&self, x: i32, y: i32, z: i32) -> i32 {
        const HAZ: u32 = 1 << 17;
        let si = stand_info();
        let (a, b) = (si[self.get(x, y, z) as usize], si[self.get(x, y - 1, z) as usize]);
        if (a | b) & HAZ != 0 { return -1; }   // (a lit campfire, cactus ...: it would hurt)
        if LAVA_MARGIN.with(|v| *v) && self.lava_near(x, y, z) { return -1; }
        // (survival) SWIM: no wading along the bottom with the head under water
        if SWIM.with(|v| *v) && a & (1 << 20) != 0 && si[self.get(x, y + 1, z) as usize] & (1 << 20) != 0 { return -1; }
        let mut h: i32;
        let ta = (a >> 1 & 31) as i32;
        let tbb = (b >> 1 & 31) as i32;
        if a & (1 << 18) != 0 && self.hang_floor {
            h = 2;                                                      // (candidate `walkway`) inside a hanging piece of scaffolding, on its bottom
        } else if a & 1 != 0 {
            if tbb < 16 || (b >> 6 & 31) as i32 != tbb { return -1; }   // nothing to stand on, or an uneven top (stairs ...)
            h = tbb - 16;
        } else if ta > 0 && ta < 16 && a & (1 << 16) != 0 && (a >> 6 & 31) as i32 == ta {
            h = ta;                                                     // a slab, carpet, snow layer ... in the feet cell
            // (a carpet on a fence: the fence reaches up through it, and that is what carries the feet)
            let over = tbb - 16;
            if over > h && crate::rev::rev().x_carpet { if (b >> 6 & 31) as i32 != tbb { return -1; } h = over; }
        } else { return -1; }
        // head room: the body occupies [h, h + 28.8] sixteenths above the cell bottom
        let top = h + 29;
        let s1 = si[self.get(x, y + 1, z) as usize];
        if s1 & HAZ != 0 { return -1; }
        if s1 & 1 == 0 && 16 + ((s1 >> 11 & 31) as i32 - 8) < top { return -1; }
        if top > 32 {
            let s2 = si[self.get(x, y + 2, z) as usize];
            if s2 & 1 == 0 && 32 + ((s2 >> 11 & 31) as i32 - 8) < top { return -1; }
        }
        h
    }
    /// (candidate `nostand`) `stand16` of a cell in the world as it would be with the block at (gx,gy,gz) gone.
    /// The same rules as `stand16_compute`, read with that one cell as air; nothing is changed or cached.
    pub fn stand16_gone(&self, x: i32, y: i32, z: i32, gx: i32, gy: i32, gz: i32) -> i32 {
        let get = |qx: i32, qy: i32, qz: i32| -> u16 { if qx == gx && qy == gy && qz == gz { 0 } else { self.get(qx, qy, qz) } };
        const HAZ: u32 = 1 << 17;
        let si = stand_info();
        let (a, b) = (si[get(x, y, z) as usize], si[get(x, y - 1, z) as usize]);
        if (a | b) & HAZ != 0 { return -1; }   // (a lit campfire, cactus ...: it would hurt)
        if LAVA_MARGIN.with(|v| *v) {
            for dy in -1..=1 { for (dx, dz) in [(0, 0), (1, 0), (-1, 0), (0, 1), (0, -1)] { if crate::bot::surv::lava(get(x + dx, y + dy, z + dz)) { return -1; } } }
        }
        if SWIM.with(|v| *v) && a & (1 << 20) != 0 && si[get(x, y + 1, z) as usize] & (1 << 20) != 0 { return -1; }
        let mut h: i32;
        let ta = (a >> 1 & 31) as i32;
        let tbb = (b >> 1 & 31) as i32;
        if a & 1 != 0 {
            if tbb < 16 || (b >> 6 & 31) as i32 != tbb { return -1; }   // nothing to stand on, or an uneven top (stairs ...)
            h = tbb - 16;
        } else if ta > 0 && ta < 16 && a & (1 << 16) != 0 && (a >> 6 & 31) as i32 == ta {
            h = ta;                                                     // a slab, carpet, snow layer ... in the feet cell
            // (a carpet on a fence: the fence reaches up through it, and that is what carries the feet)
            let over = tbb - 16;
            if over > h && crate::rev::rev().x_carpet { if (b >> 6 & 31) as i32 != tbb { return -1; } h = over; }
        } else { return -1; }
        // head room: the body occupies [h, h + 28.8] sixteenths above the cell bottom
        let top = h + 29;
        let s1 = si[get(x, y + 1, z) as usize];
        if s1 & HAZ != 0 { return -1; }
        if s1 & 1 == 0 && 16 + ((s1 >> 11 & 31) as i32 - 8) < top { return -1; }
        if top > 32 {
            let s2 = si[get(x, y + 2, z) as usize];
            if s2 & 1 == 0 && 32 + ((s2 >> 11 & 31) as i32 - 8) < top { return -1; }
        }
        h
    }
    /// (survival, LAVAGUARD) Grid.lavaNear: lava beside the feet, the head or the floor, or in them.
    pub fn lava_near(&self, x: i32, y: i32, z: i32) -> bool {
        use crate::bot::surv::lava;
        for dy in -1..=1 {
            if lava(self.get(x, y + dy, z)) { return true; }
            if lava(self.get(x + 1, y + dy, z)) || lava(self.get(x - 1, y + dy, z)) || lava(self.get(x, y + dy, z + 1)) || lava(self.get(x, y + dy, z - 1)) { return true; }
        }
        false
    }
    /// (SWIM) Grid.swimCell: a cell to swim in at the surface - water in it, air (no water, nothing solid) above, nowhere to wade.
    pub fn swim_cell(&self, x: i32, y: i32, z: i32) -> bool {
        use crate::bot::surv::{lava, water};
        let a = self.get(x, y, z);
        if !water(a) { return false; }
        let b = self.get(x, y + 1, z);
        if water(b) || !crate::bot::surv::wt()[b as usize] || lava(b) { return false; }
        self.stand16(x, y, z) < 0 && !(LAVA_MARGIN.with(|v| *v) && self.lava_near(x, y, z))
    }
    /// (LAVAGUARD) a cell that is or was lava changed: the stand cache of the cells whose margin reads it (beside it,
    /// one level up or down) is forgotten (the cache otherwise only follows the cell's own column).
    fn lava_touch(&self, pi: usize) {
        for base in [pi.wrapping_add(self.pxs), pi.wrapping_sub(self.pxs), pi.wrapping_add(self.pzs), pi.wrapping_sub(self.pzs)] {
            for q in [base.wrapping_sub(1), base, base.wrapping_add(1)] {
                if q >= self.pc.len() { continue; }
                let c = &self.pc[q].nav; c.set((c.get() & !0xff) | UNKNOWN_BITS);
                let w = &self.scan[q >> 6]; w.set(w.get() & !(1 << (q & 63)));
            }
        }
    }
    #[inline]
    pub fn passable(&self, x: i32, y: i32, z: i32) -> bool { crate::bot::surv::wt()[self.get(x, y, z) as usize] }
    pub fn rung(&self, x: i32, y: i32, z: i32) -> i32 {
        let tb = t();
        let s = self.get(x, y, z) as usize;
        let k = tb.rung[s] as i32;
        if k <= 1 { return k; }
        let b = self.get(x, y - 1, z) as usize;
        if tb.rung[b] == 1 && tb.rung_facing[b] == tb.rung_facing[s] { k } else { 0 }
    }
    pub fn hang(&self, x: i32, y: i32, z: i32) -> bool {
        if self.rung(x, y, z) == 0 { return false; }
        let s1 = self.get(x, y + 1, z) as usize;
        crate::bot::surv::wt()[s1] || t().rung[s1] != 0
    }
    #[inline]
    pub fn is_tower(&self, x: i32, y: i32, z: i32) -> bool { t().scaffolding[self.get(x, y, z) as usize] }
    #[inline]
    pub fn solid_cube(&self, x: i32, y: i32, z: i32) -> bool { t().full_cube[self.get(x, y, z) as usize] }
    #[inline]
    pub fn is_air(&self, x: i32, y: i32, z: i32) -> bool { self.get(x, y, z) == 0 }
}
