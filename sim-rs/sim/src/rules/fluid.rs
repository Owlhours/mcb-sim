//! (survival, stage B) Fluids: FluidState as the block states carry it, and the flowing of water and lava as
//! FlowingFluid / WaterFluid / LavaFluid / LiquidBlock / SimpleWaterloggedBlock do it in vanilla 26.2 (overworld:
//! water tick delay 5, drop-off 1, slope distance 4, source conversion on; lava 30, 2, 2, conversion off).
//!
//! Everything here is reached only through `World::survival` gates (the depot env never holds a fluid state:
//! placement there never waterlogs, and nothing places water).
//!
//! Fluid ticks are a list of their own (`World::schedule_fluid_tick`, ServerLevel.fluidTicks), run after the block
//! ticks. The tick type is the exact Fluid (water / flowing_water / lava / flowing_lava), as LevelTicks keys it.
//!
//! Approximations (see NOTES-fluid.md): bubble columns are not made or ticked; lava's random tick (fire) is not
//! modelled; every water-holding block other than a liquid schedules a water tick on any shape update (vanilla does
//! it in nearly every branch of those blocks' updateShape); Shapes.block() identity is read as "the shape is a full
//! cube"; candle / campfire placeLiquid do the plain SimpleWaterloggedBlock thing (no extinguishing).
#![allow(dead_code)]
use crate::geom::*;
use crate::kinds::Kind;
use crate::props::*;
use crate::tables::*;
use crate::world::{World, F_ALL};

/// Fluid types (the Fluid registry entries that matter): 0 empty, 1 water, 2 flowing_water, 3 lava, 4 flowing_lava.
pub const EMPTY: u8 = 0;
pub const WATER: u8 = 1;
pub const FLOWING_WATER: u8 = 2;
pub const LAVA: u8 = 3;
pub const FLOWING_LAVA: u8 = 4;

/// A FluidState: type, amount (1..8), falling.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Fl { pub ty: u8, pub amount: i32, pub falling: bool }
pub const NONE: Fl = Fl { ty: EMPTY, amount: 0, falling: false };

impl Fl {
    #[inline] pub fn is_empty(&self) -> bool { self.ty == EMPTY }
    #[inline] pub fn is_source(&self) -> bool { self.ty == WATER || self.ty == LAVA }
    #[inline] pub fn is_water(&self) -> bool { self.ty == WATER || self.ty == FLOWING_WATER }
    #[inline] pub fn is_lava(&self) -> bool { self.ty == LAVA || self.ty == FLOWING_LAVA }
    /// Fluid.isSame: the same kind of fluid (source and flowing alike)
    #[inline] pub fn same(&self, o: &Fl) -> bool { !self.is_empty() && kind(self.ty) == kind(o.ty) }
    /// FluidState.getOwnHeight
    #[inline] pub fn own_height(&self) -> f32 { if self.is_empty() { 0.0 } else { self.amount as f32 / 9.0f32 } }
    /// FlowingFluid.getLegacyLevel -> createLegacyBlock (Blocks.WATER / LAVA with LEVEL)
    pub fn legacy_block(&self) -> S {
        if self.is_empty() { return 0; }
        let lvl = if self.is_source() { 0 } else { 8 - self.amount.min(8) + if self.falling { 8 } else { 0 } };
        let b = if self.is_water() { t().default_of("water") } else { t().default_of("lava") };
        with(b, P_LEVEL, lvl as u8)
    }
    pub fn source_of(&self) -> u8 { if self.is_water() { WATER } else { LAVA } }
    pub fn flowing_of(&self) -> u8 { if self.is_water() { FLOWING_WATER } else { FLOWING_LAVA } }
}
#[inline] fn kind(ty: u8) -> u8 { match ty { WATER | FLOWING_WATER => 1, LAVA | FLOWING_LAVA => 2, _ => 0 } }
fn flowing(ty: u8, amount: i32, falling: bool) -> Fl { Fl { ty, amount, falling } }
fn source(ty: u8, falling: bool) -> Fl { Fl { ty, amount: 8, falling } }

/// Whether a state holds any fluid (cheap test before `fluid_of`).
#[inline]
pub fn has_fluid(s: S) -> bool { let tb = t(); tb.fluid[s as usize] || tb.dewater[s as usize] != s }

/// BlockState.getFluidState
pub fn fluid_of(s: S) -> Fl {
    if !has_fluid(s) { return NONE; }
    let k = kind_of(s);
    if k == Kind::LiquidBlock {
        let lava = crate::is_blk!(s, "lava");
        let lvl = val(s, P_LEVEL) as i32;
        let (src, fl) = if lava { (LAVA, FLOWING_LAVA) } else { (WATER, FLOWING_WATER) };
        // LiquidBlock.stateCache: 0 source, 1..7 flowing 8 - level, 8+ flowing 8 falling
        return if lvl == 0 { source(src, false) } else if lvl < 8 { flowing(fl, 8 - lvl, false) } else { flowing(fl, 8, true) };
    }
    // waterlogged blocks, kelp, seagrass, bubble columns: source water
    source(WATER, false)
}

/// LiquidBlock (water or lava blocks: BlockState.liquid())
#[inline]
pub fn is_liquid(s: S) -> bool { kind_of(s) == Kind::LiquidBlock }

/// FluidState.getHeight (FlowingFluid: 1 with the same fluid above)
pub fn height(w: &World, q: P, f: &Fl) -> f32 {
    if f.is_empty() { return 0.0; }
    if f.same(&fluid_of(w.get(q.above()))) { 1.0 } else { f.own_height() }
}

/// BlockBehaviour.blocksMotion: solid, and not cobweb / bamboo sapling
pub fn blocks_motion(s: S) -> bool {
    let k = kind_of(s);
    k != Kind::WebBlock && k != Kind::BambooSaplingBlock && crate::rules::place::is_solid(s)
}

/// Vec3.normalize
fn normalize(v: [f64; 3]) -> [f64; 3] {
    let d = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    if d < 1.0e-5f32 as f64 { [0.0; 3] } else { [v[0] / d, v[1] / d, v[2] / d] }
}

/// FlowingFluid.isSolidFace
fn is_solid_face(w: &World, f: &Fl, q: P, dir: Dir) -> bool {
    let s = w.get(q);
    if fluid_of(s).same(f) { return false; }
    if dir == UP { return true; }
    if crate::is_blk!(s, "ice") || kind_of(s) == Kind::FrostedIceBlock { return false; }
    crate::rules::face_sturdy(s, dir, 0)
}

/// FlowingFluid.getFlow
pub fn flow(w: &World, q: P, f: &Fl) -> [f64; 3] {
    if f.is_empty() { return [0.0; 3]; }
    let (mut fx, mut fz) = (0.0f64, 0.0f64);
    let affects = |n: &Fl| n.is_empty() || n.same(f);
    for d in HORIZONTAL {
        let np = q.rel(d);
        let ns = w.get(np);
        let nf = fluid_of(ns);
        if !affects(&nf) { continue; }
        let mut nh = nf.own_height();
        let mut dist = 0.0f32;
        if nh == 0.0 {
            if !blocks_motion(ns) {
                let bf = fluid_of(w.get(np.below()));
                if affects(&bf) {
                    nh = bf.own_height();
                    if nh > 0.0 { dist = f.own_height() - (nh - 0.8888889f32); }
                }
            }
        } else if nh > 0.0 {
            dist = f.own_height() - nh;
        }
        if dist != 0.0 {
            fx += STEP[d as usize].0 as f64 * dist as f64;
            fz += STEP[d as usize].2 as f64 * dist as f64;
        }
    }
    let mut v = [fx, 0.0, fz];
    if f.falling {
        for d in HORIZONTAL {
            let np = q.rel(d);
            if is_solid_face(w, f, np, d) || is_solid_face(w, f, np.above(), d) {
                let n = normalize(v);
                v = [n[0], n[1] - 6.0, n[2]];
                break;
            }
        }
    }
    normalize(v)
}

// ---------------------------------------------------------------------------------------------- shapes
/// getCollisionShape(level, pos) with the empty context, as boxes local to the cell, and whether it is full / empty.
fn col_boxes(s: S, q: P) -> (bool, bool, Vec<[f64; 6]>) {
    let (sh, off) = crate::physics::col_shape(s, q, &crate::physics::CTX_EMPTY);
    let o = [off[0] - q.x as f64, off[1] - q.y as f64, off[2] - q.z as f64];
    let bx = sh.boxes.iter().map(|b| [b[0] + o[0], b[1] + o[1], b[2] + o[2], b[3] + o[0], b[4] + o[1], b[5] + o[2]]).collect();
    (sh.full && o == [0.0; 3], sh.empty, bx)
}

/// Shapes.mergedFaceOccludes for two shapes that are neither full: the top layer of `first` (if it reaches 1) and the
/// bottom layer of `second` (if it starts at 0) along the axis together cover the whole face.
fn merged_face_occludes(src: &[[f64; 6]], tgt: &[[f64; 6]], dir: Dir) -> bool {
    let a = axis(dir) as usize;
    let (first, second) = if is_positive(dir) { (src, tgt) } else { (tgt, src) };
    let (u, v) = match a { 0 => (1, 2), 1 => (0, 2), _ => (0, 1) };
    let mut rects: Vec<[f64; 4]> = Vec::new();
    let fmax = first.iter().map(|b| b[3 + a]).fold(f64::MIN, f64::max);
    if !first.is_empty() && (fmax - 1.0).abs() <= 1.0e-7 {
        for b in first { if (b[3 + a] - fmax).abs() <= 1.0e-7 { rects.push([b[u], b[v], b[3 + u], b[3 + v]]); } }
    }
    let smin = second.iter().map(|b| b[a]).fold(f64::MAX, f64::min);
    if !second.is_empty() && smin.abs() <= 1.0e-7 {
        for b in second { if (b[a] - smin).abs() <= 1.0e-7 { rects.push([b[u], b[v], b[3 + u], b[3 + v]]); } }
    }
    if rects.is_empty() { return false; }
    let mut cu = vec![0.0, 1.0];
    let mut cv = vec![0.0, 1.0];
    for r in &rects { cu.push(r[0].clamp(0.0, 1.0)); cu.push(r[2].clamp(0.0, 1.0)); cv.push(r[1].clamp(0.0, 1.0)); cv.push(r[3].clamp(0.0, 1.0)); }
    cu.sort_by(|a, b| a.partial_cmp(b).unwrap()); cu.dedup();
    cv.sort_by(|a, b| a.partial_cmp(b).unwrap()); cv.dedup();
    for i in 0..cu.len() - 1 { for j in 0..cv.len() - 1 {
        if cu[i + 1] - cu[i] < 1.0e-9 || cv[j + 1] - cv[j] < 1.0e-9 { continue; }
        let (mu, mv) = ((cu[i] + cu[i + 1]) / 2.0, (cv[j] + cv[j + 1]) / 2.0);
        if !rects.iter().any(|r| r[0] <= mu && mu <= r[2] && r[1] <= mv && mv <= r[3]) { return false; }
    } }
    true
}

/// FlowingFluid.canPassThroughWall
fn can_pass_through_wall(dir: Dir, src_pos: P, src: S, tgt_pos: P, tgt: S) -> bool {
    use crate::physics::{col_shape, CTX_EMPTY};
    let (tsh, toff) = col_shape(tgt, tgt_pos, &CTX_EMPTY);
    if tsh.full && toff == [tgt_pos.x as f64, tgt_pos.y as f64, tgt_pos.z as f64] { return false; }
    let (ssh, soff) = col_shape(src, src_pos, &CTX_EMPTY);
    if ssh.full && soff == [src_pos.x as f64, src_pos.y as f64, src_pos.z as f64] { return false; }
    if ssh.empty && tsh.empty { return true; }
    let (_, _, sb) = col_boxes(src, src_pos);
    let (_, _, tb) = col_boxes(tgt, tgt_pos);
    !merged_face_occludes(&sb, &tb, dir)
}

// ---------------------------------------------------------------------------------------------- containers
/// LiquidBlockContainer: waterloggable blocks, kelp, seagrass
fn is_container(s: S) -> bool {
    has(s, P_WATERLOGGED) || matches!(kind_of(s), Kind::KelpBlock | Kind::KelpPlantBlock | Kind::SeagrassBlock | Kind::TallSeagrassBlock)
}
/// LiquidBlockContainer.canPlaceLiquid (only source water, never in a double slab, barrier, kelp, seagrass)
fn can_place_liquid(s: S, ty: u8) -> bool {
    if !has(s, P_WATERLOGGED) { return false; }
    if crate::is_blk!(s, "barrier") { return false; }
    if kind_of(s) == Kind::SlabBlock && get(s, P_TYPE) == Some(V_DOUBLE) { return false; }
    ty == WATER
}
/// FlowingFluid.canHoldAnyFluid
fn can_hold_any_fluid(s: S) -> bool {
    if is_container(s) { return true; }
    if blocks_motion(s) { return false; }
    !(kind_of(s) == Kind::DoorBlock || crate::in_tag!(s, "signs") || crate::is_blk!(s, "ladder") || crate::is_blk!(s, "sugar_cane")
        || crate::is_blk!(s, "bubble_column") || crate::is_blk!(s, "nether_portal") || crate::is_blk!(s, "end_portal")
        || crate::is_blk!(s, "end_gateway") || crate::is_blk!(s, "structure_void"))
}
fn can_hold_specific_fluid(s: S, ty: u8) -> bool { if is_container(s) { can_place_liquid(s, ty) } else { true } }
fn can_hold_fluid(s: S, ty: u8) -> bool { can_hold_any_fluid(s) && can_hold_specific_fluid(s, ty) }

// ---------------------------------------------------------------------------------------------- flowing
fn tick_delay(f: &Fl) -> i32 { if f.is_water() { 5 } else { 30 } }
fn drop_off(f: &Fl) -> i32 { if f.is_water() { 1 } else { 2 } }
fn slope_find_distance(f: &Fl) -> i32 { if f.is_water() { 4 } else { 2 } }
fn can_convert_to_source(f: &Fl) -> bool { f.is_water() }

/// FlowingFluid.canBeReplacedWith (Water: only from above by a non-water; Lava: by water when 4/9 high or more)
fn can_be_replaced_with(w: &World, cur: &Fl, q: P, other: u8, dir: Dir) -> bool {
    match kind(cur.ty) {
        0 => true, // EmptyFluid.canBeReplacedWith
        1 => dir == DOWN && kind(other) != 1,
        _ => height(w, q, cur) >= 0.44444445f32 && kind(other) == 1,
    }
}

fn is_source_of(this: &Fl, f: &Fl) -> bool { f.same(this) && f.is_source() }

fn can_maybe_pass_through(this: &Fl, src_pos: P, src: S, dir: Dir, tp: P, ts: S, tf: &Fl) -> bool {
    !is_source_of(this, tf) && can_hold_any_fluid(ts) && can_pass_through_wall(dir, src_pos, src, tp, ts)
}
fn can_pass_through(this: &Fl, ty: u8, src_pos: P, src: S, dir: Dir, tp: P, ts: S, tf: &Fl) -> bool {
    can_maybe_pass_through(this, src_pos, src, dir, tp, ts, tf) && can_hold_specific_fluid(ts, ty)
}

/// FlowingFluid.getNewLiquid
fn get_new_liquid(w: &World, this: &Fl, q: P, s: S) -> Fl {
    let mut highest = 0;
    let mut sources = 0;
    for d in HORIZONTAL {
        let np = q.rel(d);
        let ns = w.get(np);
        let nf = fluid_of(ns);
        if nf.same(this) && can_pass_through_wall(d, q, s, np, ns) {
            if nf.is_source() { sources += 1; }
            highest = highest.max(nf.amount);
        }
    }
    if sources >= 2 && can_convert_to_source(this) {
        let bs = w.get(q.below());
        if crate::rules::place::is_solid(bs) || is_source_of(this, &fluid_of(bs)) { return source(this.source_of(), false); }
    }
    let ap = q.above();
    let as_ = w.get(ap);
    let af = fluid_of(as_);
    if !af.is_empty() && af.same(this) && can_pass_through_wall(UP, q, s, ap, as_) { return flowing(this.flowing_of(), 8, true); }
    let amount = highest - drop_off(this);
    if amount <= 0 { NONE } else { flowing(this.flowing_of(), amount, false) }
}

/// FlowingFluid.isWaterHole
fn is_water_hole(this: &Fl, top: P, ts: S, bottom: P, bs: S) -> bool {
    if !can_pass_through_wall(DOWN, top, ts, bottom, bs) { return false; }
    if fluid_of(bs).same(this) { true } else { can_hold_fluid(bs, this.flowing_of()) }
}

/// FlowingFluid.SpreadContext (its caches change nothing: the world does not change during getSpread)
fn is_hole(w: &World, this: &Fl, q: P) -> bool { is_water_hole(this, q, w.get(q), q.below(), w.get(q.below())) }

/// FlowingFluid.getSlopeDistance
fn slope_distance(w: &World, this: &Fl, q: P, pass: i32, from: Dir, s: S) -> i32 {
    let mut lowest = 1000;
    for d in HORIZONTAL {
        if d == from { continue; }
        let tp = q.rel(d);
        let ts = w.get(tp);
        let tf = fluid_of(ts);
        if can_pass_through(this, this.flowing_of(), q, s, d, tp, ts, &tf) {
            if is_hole(w, this, tp) { return pass; }
            if pass < slope_find_distance(this) {
                let v = slope_distance(w, this, tp, pass + 1, opposite(d), ts);
                if v < lowest { lowest = v; }
            }
        }
    }
    lowest
}

/// FlowingFluid.getSpread: in EnumMap order (north, south, west, east)
fn get_spread(w: &World, this: &Fl, q: P, s: S) -> Vec<(Dir, Fl)> {
    let mut lowest = 1000;
    let mut res: Vec<(Dir, Fl)> = Vec::new();
    for d in HORIZONTAL {
        let tp = q.rel(d);
        let ts = w.get(tp);
        let tf = fluid_of(ts);
        if !can_maybe_pass_through(this, q, s, d, tp, ts, &tf) { continue; }
        let nf = get_new_liquid(w, this, tp, ts);
        if !can_hold_specific_fluid(ts, nf.ty) { continue; }
        let dist = if is_hole(w, this, tp) { 0 } else { slope_distance(w, this, tp, 1, opposite(d), ts) };
        if dist < lowest { res.clear(); }
        if dist <= lowest {
            if can_be_replaced_with(w, &tf, tp, nf.ty, d) { res.push((d, nf)); }
            lowest = dist;
        }
    }
    res.sort_by_key(|(d, _)| *d);
    res
}

fn source_neighbor_count(w: &World, this: &Fl, q: P) -> i32 {
    HORIZONTAL.iter().filter(|&&d| is_source_of(this, &fluid_of(w.get(q.rel(d))))).count() as i32
}

/// FlowingFluid.spreadTo (LavaFluid: down into water makes stone)
fn spread_to(w: &mut World, this: &Fl, q: P, s: S, dir: Dir, target: Fl) {
    if this.is_lava() && dir == DOWN && fluid_of(w.get(q)).is_water() {
        if is_liquid(s) { w.set_block(q, t().default_of("stone"), F_ALL); }
        return;
    }
    if is_container(s) {
        // LiquidBlockContainer.placeLiquid (SimpleWaterloggedBlock; kelp / seagrass take nothing)
        if has(s, P_WATERLOGGED) && !is_true(s, P_WATERLOGGED) && target.ty == WATER && can_place_liquid(s, WATER) {
            w.set_block(q, with_bool(s, P_WATERLOGGED, true), F_ALL);
            w.schedule_fluid_tick(q, target.ty, tick_delay(&target));
        }
        return;
    }
    if !t().air[s as usize] {
        // beforeDestroyingBlock: water drops the block's loot (Block.dropResources); lava fizzes
        if this.is_water() { w.drop_block(q, s); }
    }
    w.set_block(q, target.legacy_block(), F_ALL);
}

fn spread_to_sides(w: &mut World, this: &Fl, q: P, f: &Fl, s: S) {
    let mut n = f.amount - drop_off(this);
    if f.falling { n = 7; }
    if n > 0 {
        for (d, nf) in get_spread(w, this, q, s) {
            let np = q.rel(d);
            let ns = w.get(np);
            spread_to(w, this, np, ns, d, nf);
        }
    }
}

/// FlowingFluid.spread
fn spread(w: &mut World, q: P, s: S, f: &Fl) {
    if f.is_empty() { return; }
    let bp = q.below();
    let bs = w.get(bp);
    let bf = fluid_of(bs);
    if can_maybe_pass_through(f, q, s, DOWN, bp, bs, &bf) {
        let nb = get_new_liquid(w, f, bp, bs);
        if can_be_replaced_with(w, &bf, bp, nb.ty, DOWN) && can_hold_specific_fluid(bs, nb.ty) {
            spread_to(w, f, bp, bs, DOWN, nb);
            if source_neighbor_count(w, f, q) >= 3 { spread_to_sides(w, f, q, f, s); }
            return;
        }
    }
    if f.is_source() || !is_water_hole(f, q, s, bp, bs) { spread_to_sides(w, f, q, f, s); }
}

/// FlowingFluid.tick (LavaFluid.getSpreadDelay draws the level random)
pub fn tick(w: &mut World, q: P) {
    let mut s = w.get(q);
    let mut f = fluid_of(s);
    if !f.is_source() {
        let nf = get_new_liquid(w, &f, q, s);
        let mut delay = tick_delay(&f);
        if f.is_lava() && !f.is_empty() && !nf.is_empty() && !f.falling && !nf.falling && height(w, q, &nf) > height(w, q, &f)
            && crate::rules::survival::next_int_bound(&mut w.level_rng, 4) != 0 { delay *= 4; }
        if nf.is_empty() {
            f = nf;
            s = 0;
            w.set_block(q, 0, F_ALL);
        } else if nf != f {
            f = nf;
            s = f.legacy_block();
            w.set_block(q, s, F_ALL);
            w.schedule_fluid_tick(q, f.ty, delay);
        }
    }
    spread(w, q, s, &f);
}

// ---------------------------------------------------------------------------------------------- block hooks
/// LiquidBlock.shouldSpreadLiquid: lava next to water (below it or beside it) hardens; false then.
fn should_spread_liquid(w: &mut World, q: P, s: S) -> bool {
    if !crate::is_blk!(s, "lava") { return true; }
    let soul = crate::is_blk!(w.get(q.below()), "soul_soil");
    // POSSIBLE_FLOW_DIRECTIONS (down, south, north, east, west): the neighbour opposite each
    for d in [UP, NORTH, SOUTH, WEST, EAST] {
        let np = q.rel(d);
        if fluid_of(w.get(np)).is_water() {
            let b = if fluid_of(w.get(q)).is_source() { t().default_of("obsidian") } else { t().default_of("cobblestone") };
            w.set_block(q, b, F_ALL);
            return false;
        }
        if soul && crate::is_blk!(w.get(np), "blue_ice") {
            w.set_block(q, t().default_of("basalt"), F_ALL);
            return false;
        }
    }
    true
}

/// LiquidBlock.onPlace / neighborChanged
pub fn liquid_check(w: &mut World, s: S, q: P) {
    if should_spread_liquid(w, q, s) {
        let f = fluid_of(s);
        w.schedule_fluid_tick(q, f.ty, tick_delay(&f));
    }
}

/// The fluid part of updateShape: LiquidBlock (a source here or beside schedules the fluid's tick) and the
/// water-holding blocks (SimpleWaterloggedBlock and the like: a water tick).
pub fn on_update_shape(w: &mut World, s: S, q: P, ns: S) {
    if is_liquid(s) {
        let f = fluid_of(s);
        if f.is_source() || fluid_of(ns).is_source() { w.schedule_fluid_tick(q, f.ty, tick_delay(&f)); }
    } else if has(s, P_WATERLOGGED) {
        if is_true(s, P_WATERLOGGED) { w.schedule_fluid_tick(q, WATER, 5); }
    } else if has_fluid(s) {
        w.schedule_fluid_tick(q, WATER, 5);
    }
}

/// Level.removeBlock / destroyBlock: what stays in the cell (the fluid's legacy block, else air)
#[inline]
pub fn leftover(s: S) -> S { if has_fluid(s) { fluid_of(s).legacy_block() } else { 0 } }

/// BlockItem placement into a cell: `.setValue(WATERLOGGED, level.getFluidState(pos).getType() == Fluids.WATER)`
/// (a double slab never)
pub fn placed_waterlogged(w: &World, pos: P, placed: S) -> bool {
    if kind_of(placed) == Kind::SlabBlock && get(placed, P_TYPE) == Some(V_DOUBLE) { return false; }
    fluid_of(w.get(pos)).ty == WATER
}

// ---------------------------------------------------------------------------------------------- entities
/// What EntityFluidInteraction.update finds for one fluid kind: the highest surface above the feet, the eyes inside,
/// the summed current and the number of cells that added to it.
#[derive(Clone, Copy, Debug, Default)]
pub struct Tracker { pub height: f64, pub eyes: bool, pub current: [f64; 3], pub n: i32 }

/// EntityFluidInteraction.update over an entity box (`bb`: its bounding box; the fluid box is it deflated by 0.001),
/// eye height `eye_y` in the column (`ex`, `ez`). Returns (water, lava).
pub fn interaction(w: &World, bb: &crate::geom::Aabb, eye_y: f64, ex: i32, ez: i32) -> (Tracker, Tracker) {
    let b = bb.deflate(0.001);
    let (x0, y0, z0) = (b.min[0].floor() as i32, b.min[1].floor() as i32, b.min[2].floor() as i32);
    let (x1, y1, z1) = (b.max[0].ceil() as i32 - 1, b.max[1].ceil() as i32 - 1, b.max[2].ceil() as i32 - 1);
    let (mut tw, mut tl) = (Tracker::default(), Tracker::default());
    for x in x0..=x1 { for y in y0..=y1 { for z in z0..=z1 {
        let q = p(x, y, z);
        let s = w.get(q);
        if !has_fluid(s) { continue; }
        let f = fluid_of(s);
        let bottom = y as f64;
        let top = bottom + height(w, q, &f) as f64;
        if top < b.min[1] { continue; }
        let tr = if f.is_lava() { &mut tl } else { &mut tw };
        if x == ex && z == ez && eye_y >= bottom && eye_y <= top { tr.eyes = true; }
        tr.height = (top - bb.min[1]).max(tr.height);
        let mut v = flow(w, q, &f);
        if tr.height < 0.4 { v = [v[0] * tr.height, v[1] * tr.height, v[2] * tr.height]; }
        tr.current = [tr.current[0] + v[0], tr.current[1] + v[1], tr.current[2] + v[2]];
        tr.n += 1;
    } } }
    (tw, tl)
}

/// Tracker.applyCurrentTo: the impulse added to `vel` (a player takes the average, anything else the direction)
pub fn apply_current(tr: &Tracker, vel: &mut [f64; 3], scale: f64, player: bool) {
    let a = tr.current;
    if tr.n == 0 || a[0] * a[0] + a[1] * a[1] + a[2] * a[2] < 1.0e-5f32 as f64 { return; }
    let base = if player { let k = 1.0 / tr.n as f64; [a[0] * k, a[1] * k, a[2] * k] } else { normalize(a) };
    let mut imp = [base[0] * scale, base[1] * scale, base[2] * scale];
    let len = (imp[0] * imp[0] + imp[1] * imp[1] + imp[2] * imp[2]).sqrt();
    if vel[0].abs() < 0.003 && vel[2].abs() < 0.003 && len < 0.0045000000000000005 {
        let n = normalize(imp);
        imp = [n[0] * 0.0045000000000000005, n[1] * 0.0045000000000000005, n[2] * 0.0045000000000000005];
    }
    *vel = [vel[0] + imp[0], vel[1] + imp[1], vel[2] + imp[2]];
}
/// EntityFluidInteraction currents: water x0.014, lava x0.0023333 (overworld)
pub const WATER_PUSH: f64 = 0.014;
pub const LAVA_PUSH: f64 = 0.0023333333333333335;
