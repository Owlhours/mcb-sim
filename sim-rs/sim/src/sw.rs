//! The Java bot's switches from MCB Builder's own history (after `covertour`): q-improve (7dc6b91), q3c (28fdee8) and
//! the micro patches. Each keeps its `MCB_*` variable and its default; a switch only exists from the revision that
//! brought it on (`rev().stage`), so `--rev covertour` and earlier behave as before.
//!
//! `Sw.env(name)` (core/src/mcb/bot/Sw.java): a variable that is set wins (`off` = off); else, unless `MCB_STOCK` is set,
//! the baked-in default of that commit's `Sw.DEFAULTS`. Plain `System.getenv` switches (`MCB_NO_X`: on unless set;
//! `MCB_X`: off unless set) read their variable directly.
use std::sync::OnceLock;

pub struct Sw {
    pub stage: u8,
    // ---- q-improve (7dc6b91)
    /// Placing.GATE_FACE (MCB_NO_GATEFACE): a closed fence gate is opened only with a look that keeps its facing
    pub gate_face: bool,
    /// Placing.AIM_GRID (MCB_NO_AIMGRID): aim_at_block also tries the current look, then a 3 x 3 grid on every face
    pub aim_grid: bool,
    /// Placing.SWEEP_ONCE (MCB_NO_SWEEPONCE): no second sweep from the same cell with no tick and no change in between
    pub sweep_once: bool,
    /// Placing.SNEAK_CHECK (MCB_SNEAKCHECK, off)
    pub sneak_check: bool,
    /// Builder.DEPOT_PACE (MCB_NO_DEPOT_PACE) and DEPOT_PACE_MIN (MCB_DEPOT_PACE_MIN, 1000)
    pub depot_pace: bool,
    pub depot_pace_min: i64,
    /// Builder.ROPE_LITTER (MCB_ROPE_LITTER=<n>, default 64, -1 off)
    pub rope_litter: i32,
    /// Site.SET_RIGHT (MCB_NO_SETRIGHT): stillNeeded counts no item for a cell that is there, only set otherwise
    pub set_right: bool,
    // ---- q3c (28fdee8)
    /// Body.GATE_PLACE (MCB_NO_GATEPLACE): an open fence gate goes in with the facing of its target
    pub gate_place: bool,
    /// Scaffolds.TAKE_BACK = Sw.env("MCB_NO_TAKEBACK") == null (default off from q3c on)
    pub take_back: bool,
    /// Moves.KEEP_NEAR (MCB_KEEP2), KEEP_BACK (MCB_KEEP2_BACK), KEEP_NEAR_D (MCB_KEEP2_D, 4), KEEP_MAX (MCB_KEEP_MAX, 160)
    pub keep_near: bool,
    pub keep_back: bool,
    pub keep_near_d: i32,
    pub keep_max: i32,
    /// Moves.EG_KEEP (MCB_EG_KEEP, off)
    pub eg_keep: bool,
    /// Builder.EG_SF2 (MCB_EG_SF2) and its radius
    pub eg_sf2: bool,
    pub eg_sf2_r: i32,
    /// Builder.EG_SWEEP (MCB_EG_SWEEP), EG_CAP (MCB_EG_CAP)
    pub eg_sweep: bool,
    pub eg_cap: bool,
    /// MCB_EG_CAP=best
    pub eg_cap_best: bool,
    /// Builder.EG_HOPE (MCB_EG_HOPE; off; not ported: the simulator refuses it)
    pub eg_hope: bool,
    /// Supplies.PICKUP (MCB_NO_PICKUP) and PICKUP_MIN (MCB_PICKUP_MIN, 1000) ...
    pub pickup: bool,
    pub pickup_min: i64,
    pub pick_rounds: i32,
    pub pick_climb: bool,
    pub pick_climb_min: i32,
    pub pick_rope: bool,
    pub pick_room: i32,
    pub pick_fresh: bool,
    /// Supplies.THRIFT (MCB_NO_THRIFT) and THRIFT_MIN (MCB_THRIFT_MIN, 160); RECLAIM (MCB_NO_RECLAIM); NO_COLLECT
    /// (MCB_NO_COLLECT); SWAP_IN (MCB_NO_SWAPIN): from q-improve on, acting only where the supply is finite
    pub thrift: bool,
    pub thrift_min: i32,
    pub reclaim: bool,
    pub no_collect: bool,
    // ---- micro: leftovers (3f534fb)
    /// Scaffolds.STEP_OFF (MCB_STEPOFF)
    pub step_off: bool,
    // ---- micro: scaffold (a42b682)
    /// Body.ANYFACE (MCB_ANYFACE): any face in reach will do; clicks go as forced hits
    pub anyface: bool,
    /// Body.ANYNEAR (MCB_ANYNEAR, with ANYFACE): the first aim point is the face point nearest the eye
    pub anynear: bool,
    /// Body.ANYLAST (MCB_ANYLAST, with ANYFACE; off)
    pub anylast: bool,
    /// BuildState.WINGS (MCB_WINGS), STILT (MCB_STILT), Moves.FASTTOWER (MCB_FASTTOWER)
    pub wings: bool,
    pub stilt: bool,
    pub fast_tower: bool,
    // ---- micro: climb (26751fa)
    /// Moves.ROPE_STAY (MCB_ROPESTAY; finite supply only unless MCB_ROPESTAY_DEPOT) and its numbers
    pub rope_stay: bool, pub rope_stay_depot: bool, pub rope_stay_back_n: i32,
    /// Scaffolds.SAFE_UNDO (MCB_SAFEUNDO)
    pub safe_undo: bool,
    /// Moves.MINE_FIX (MCB_MINEFIX)
    pub mine_fix: bool,
    /// Moves.CLIMB_SWEEP (MCB_CLIMBSWEEP; finite supply only unless MCB_CLIMBSWEEP_DEPOT)
    pub climb_sweep: bool, pub climb_sweep_depot: bool,
    // ---- micro: bridging (2f18feb)
    /// Builder.ATTACH_FIRST (MCB_ATTACHFIRST) with ATTACH_PEN (MCB_ATTACH_PEN), ATTACH_MINH (MCB_ATTACH_MINH), ATTACH_PER (MCB_ATTACH_PER)
    pub attach_first: bool, pub attach_pen: i32, pub attach_minh: i32, pub attach_per: i32,
    /// Supplies.RESTOCK_GUARD (MCB_NO_RESTOCKGUARD)
    pub restock_guard: bool,
    // ---- 354607e3 (int2: deaths fixes, hugefix supply upkeep, CLIMBH, TOPBAD). The deaths fixes (SAFEPUSH, EDGEGUARD,
    // NARROWGUARD, HANGBREAK, FOOTFIX, LEANFIX, SWEEPGUARD, TOPBAD, QUARRYWALK) act only where falls hurt (client sites):
    // no field here, see port/map.tsv. CATCH and STEPSAFE meet in the rope take-down's step-off fall, which the depot takes.
    /// Body.CATCH (MCB_CATCH) - read only by STEPSAFE here (the catch itself acts only where falls hurt)
    pub catch: bool,
    /// Scaffolds.STEP_SAFE (MCB_STEPSAFE)
    pub step_safe: bool,
    /// Nav.CLIMB_H (MCB_CLIMBH: 1 = C_CLIMB, n = n a level; 0 off), Moves.CLIMB_H_SCOPE (MCB_CLIMBH_SCOPE), Nav.CLIMB_H_CLEAN (MCB_CLIMBH_CLEAN)
    pub climb_h: i32, pub climb_h_scope: bool, pub climb_h_clean: bool,
    /// Supplies BOUND (MCB_BOUND) with BOUND_FRAC, BOUND_LOW, BOUND_R, BOUND_GAP; BOUND_IDLE (MCB_BOUND_IDLE) with BOUND_IDLE_D
    pub bound: bool, pub bound_frac: f64, pub bound_low: f64, pub bound_r: i32, pub bound_gap: i64, pub bound_idle: bool, pub bound_idle_d: i32,
    /// Supplies DROPWATCH (MCB_DROPWATCH) with DW_GAP, DW_R
    pub dropwatch: bool, pub dw_gap: i64, pub dw_r: f64,
    /// Supplies QUARRY (MCB_QUARRY) with QUARRY_MIN, QUARRY_N, QUARRY_GAP; BuildRun's MCB_QUARRY_MARGIN (capped env only)
    pub quarry: bool, pub quarry_min: i32, pub quarry_n: i32, pub quarry_gap: i64, pub quarry_margin: i32,
    /// Supplies STARVE (MCB_STARVE, off) with STARVE_MIN, STARVE_STAND, STARVE_GAP
    pub starve: bool, pub starve_min: i64, pub starve_stand: usize, pub starve_gap: i64,
    /// Scaffolds.UNDO_PICK (MCB_UNDOPICK) with UNDO_PICK_R
    pub undo_pick: bool, pub undo_pick_r: f64,
    /// Scaffolds.FALL_GUARD (MCB_FALLGUARD, off) with FALL_MAX
    pub fall_guard: bool, pub fall_max: i32,
    /// Moves.FUTILE (MCB_FUTILE, off)
    pub futile: bool,
    /// Moves.ROPE_ROOF (MCB_ROPEROOF, off) with ROPE_ROOF_MIN
    pub rope_roof: bool, pub rope_roof_min: usize,
    // ---- 1885a4b7 (int3 + huge round 2 + logistics). The survival switches on by default (EAT, TOOLS, SILK, HUTNIGHT,
    // RECOVER, RECOVER_WAIT) act only on what a survival run hands the planner (food, kit tools, the hut, a death): no
    // field here. The huge round 2 knobs below are plain System.getenv values, armed from a checkpoint's tick
    // (Ckpt.armed: always, without one); at their defaults they change nothing.
    /// Builder.TS_PER (MCB_TS_PER, 45): timeShort's ticks per standing temporary piece
    pub ts_per: i64,
    /// Builder.PICK_DY (MCB_PICK_DY, 0.4), PICK_UP (MCB_PICK_UP, 0): pickNext's weights of the height difference
    pub pick_dy: f64, pub pick_up: f64,
    /// Supplies.RS_LOOSE (MCB_RS_LOOSE), RS_TOWER (MCB_RS_TOWER): at most n stacks of each temporary block per load (-1: no cap)
    pub rs_loose: i32, pub rs_tower: i32,
}

fn var(name: &str) -> Option<String> { std::env::var(name).ok() }

/// Sw.DEFAULTS of the commit at `stage`. (Stage 7, 0387bc02, has the DEFAULTS of stage 6: nothing new. Stage 8, 1885a4b7,
/// adds the int3 survival switches, which act only in a survival run: nothing in mcsim reads them.)
fn default_of(name: &str, stage: u8) -> Option<&'static str> {
    let d: &[(&str, &str, u8)] = &[
        ("MCB_NO_TAKEBACK", "1", 2), ("MCB_KEEP2", "1", 2), ("MCB_KEEP2_BACK", "1", 2), ("MCB_EG_SF2", "5", 2), ("MCB_EG_CAP", "1", 2), ("MCB_EG_SWEEP", "1", 2),
        ("MCB_STEPOFF", "1", 3), ("MCB_ANYFACE", "1", 3), ("MCB_ANYNEAR", "1", 3), ("MCB_FASTTOWER", "1", 3), ("MCB_WINGS", "1", 3), ("MCB_STILT", "1", 3),
        ("MCB_ROPESTAY", "1", 4), ("MCB_SAFEUNDO", "1", 4), ("MCB_CLIMBSWEEP", "1", 4), ("MCB_MINEFIX", "1", 4),
        ("MCB_ATTACHFIRST", "1", 4), ("MCB_ATTACH_PEN", "1000", 4), ("MCB_ATTACH_MINH", "3", 4), ("MCB_HANGGUARD", "1", 4),
        ("MCB_GAP", "1", 5),
        ("MCB_CATCH", "1", 6), ("MCB_SAFEPUSH", "1", 6), ("MCB_EDGEGUARD", "1", 6), ("MCB_NARROWGUARD", "1", 6), ("MCB_HANGBREAK", "1", 6), ("MCB_STEPSAFE", "1", 6),
        ("MCB_FOOTFIX", "1", 6), ("MCB_LEANFIX", "1", 6), ("MCB_BOUND", "1", 6), ("MCB_BOUND_IDLE", "1", 6), ("MCB_DROPWATCH", "1", 6), ("MCB_QUARRY", "1", 6),
        ("MCB_UNDOPICK", "1", 6), ("MCB_CLIMBH", "12", 6), ("MCB_CLIMBH_SCOPE", "1", 6), ("MCB_TOPBAD", "1", 6), ("MCB_TOPBAD_PLAIN", "1", 6), ("MCB_QUARRYWALK", "1", 6),
        ("MCB_EAT", "1", 8), ("MCB_TOOLS", "1", 8), ("MCB_HUTNIGHT", "1", 8), ("MCB_RECOVER", "1", 8), ("MCB_RECOVER_WAIT", "1", 8), ("MCB_SILK", "1", 8),
    ];
    d.iter().find(|e| e.0 == name && stage >= e.2).map(|e| e.1)
}

/// Sw.env(name) at `stage` (None = off); Sw.resolve (0387bc02) is the same rule without the process environment.
pub fn env_at(name: &str, stage: u8) -> Option<String> {
    if let Some(v) = var(name) { return if v == "off" { None } else { Some(v) }; }
    if var("MCB_STOCK").is_some() { return None; }
    default_of(name, stage).map(|s| s.to_string())
}

fn int_or(name: &str, d: i64) -> i64 { var(name).and_then(|v| v.trim().parse().ok()).unwrap_or(d) }
fn flt_or(name: &str, d: f64) -> f64 { var(name).and_then(|v| v.trim().parse().ok()).unwrap_or(d) }

fn make(stage: u8) -> Sw {
    let off = |n: &str| var(n).is_none();   // MCB_NO_X: on unless set
    let set = |n: &str| var(n).is_some();   // MCB_X: off unless set
    let e = |n: &str| env_at(n, stage);
    let qi = stage >= 1;
    let q3 = stage >= 2;
    let s6 = stage >= 6;
    let s8 = stage >= 8;
    let eg_sf2v = if q3 { e("MCB_EG_SF2") } else { None };
    let s = Sw {
        stage,
        gate_face: qi && off("MCB_NO_GATEFACE"),
        aim_grid: qi && off("MCB_NO_AIMGRID"),
        sweep_once: qi && off("MCB_NO_SWEEPONCE"),
        sneak_check: qi && set("MCB_SNEAKCHECK"),
        depot_pace: qi && off("MCB_NO_DEPOT_PACE"),
        depot_pace_min: int_or("MCB_DEPOT_PACE_MIN", 1000),
        rope_litter: if qi { int_or("MCB_ROPE_LITTER", 64) as i32 } else { -1 },
        set_right: qi && off("MCB_NO_SETRIGHT"),
        gate_place: q3 && off("MCB_NO_GATEPLACE"),
        // (before q3c TAKE_BACK did not exist; PICKUP neither, so it never acts)
        take_back: q3 && e("MCB_NO_TAKEBACK").is_none(),
        keep_near: q3 && e("MCB_KEEP2").is_some(),
        keep_back: q3 && e("MCB_KEEP2_BACK").is_some(),
        keep_near_d: int_or("MCB_KEEP2_D", 4) as i32,
        keep_max: int_or("MCB_KEEP_MAX", 160) as i32,
        eg_keep: q3 && set("MCB_EG_KEEP"),
        eg_sf2: eg_sf2v.is_some(),
        eg_sf2_r: match &eg_sf2v { Some(v) if v.chars().all(|c| c.is_ascii_digit()) && !v.is_empty() && v.parse::<i64>().map(|n| n >= 3).unwrap_or(false) => v.parse().unwrap(), _ => 2 },
        eg_sweep: q3 && e("MCB_EG_SWEEP").is_some(),
        eg_cap: q3 && e("MCB_EG_CAP").is_some(),
        eg_cap_best: q3 && e("MCB_EG_CAP").as_deref() == Some("best"),
        eg_hope: q3 && set("MCB_EG_HOPE"),
        pickup: q3 && off("MCB_NO_PICKUP"),
        pickup_min: int_or("MCB_PICKUP_MIN", 1000),
        pick_rounds: int_or("MCB_PICK_ROUNDS", 48) as i32,
        pick_climb: off("MCB_NO_PICKCLIMB"),
        pick_climb_min: int_or("MCB_PICK_CLIMB_MIN", 1) as i32,
        pick_rope: off("MCB_NO_PICKROPE"),
        pick_room: if set("MCB_NO_PICKROOM") { 0 } else { int_or("MCB_PICK_ROOM", 4) as i32 },
        pick_fresh: off("MCB_NO_PICKFRESH"),
        thrift: qi && off("MCB_NO_THRIFT"),
        thrift_min: int_or("MCB_THRIFT_MIN", 160) as i32,
        reclaim: qi && off("MCB_NO_RECLAIM"),
        no_collect: set("MCB_NO_COLLECT"),
        step_off: stage >= 3 && e("MCB_STEPOFF").is_some(),
        wings: stage >= 3 && e("MCB_WINGS").is_some(),
        stilt: stage >= 3 && e("MCB_STILT").is_some(),
        fast_tower: stage >= 3 && e("MCB_FASTTOWER").is_some(),
        rope_stay: stage >= 4 && e("MCB_ROPESTAY").is_some(),
        rope_stay_depot: set("MCB_ROPESTAY_DEPOT"),
        rope_stay_back_n: int_or("MCB_ROPESTAY_BACKN", 20000) as i32,
        safe_undo: stage >= 4 && e("MCB_SAFEUNDO").is_some(),
        mine_fix: stage >= 4 && e("MCB_MINEFIX").is_some(),
        climb_sweep: stage >= 4 && e("MCB_CLIMBSWEEP").is_some(),
        climb_sweep_depot: set("MCB_CLIMBSWEEP_DEPOT"),
        attach_first: stage >= 4 && e("MCB_ATTACHFIRST").is_some(),
        attach_pen: if stage >= 4 { e("MCB_ATTACH_PEN").and_then(|v| v.parse().ok()).unwrap_or(300) } else { 300 },
        attach_minh: if stage >= 4 { e("MCB_ATTACH_MINH").and_then(|v| v.parse().ok()).unwrap_or(0) } else { 0 },
        attach_per: if stage >= 4 { e("MCB_ATTACH_PER").and_then(|v| v.parse().ok()).unwrap_or(0) } else { 0 },
        restock_guard: stage >= 4 && off("MCB_NO_RESTOCKGUARD"),
        anyface: stage >= 3 && e("MCB_ANYFACE").is_some(),
        anynear: stage >= 3 && e("MCB_ANYFACE").is_some() && e("MCB_ANYNEAR").is_some(),
        anylast: stage >= 3 && e("MCB_ANYFACE").is_some() && e("MCB_ANYLAST").is_some(),
        catch: s6 && e("MCB_CATCH").is_some(),
        step_safe: s6 && e("MCB_STEPSAFE").is_some(),
        climb_h: if !s6 { 0 } else { match e("MCB_CLIMBH") { None => 0, Some(v) if v == "1" => crate::bot::nav::C_CLIMB, Some(v) => v.trim().parse().expect("MCB_CLIMBH=<n>") } },
        climb_h_scope: s6 && e("MCB_CLIMBH_SCOPE").is_some(),
        climb_h_clean: s6 && e("MCB_CLIMBH_CLEAN").is_some(),
        bound: s6 && e("MCB_BOUND").is_some(),
        bound_frac: flt_or("MCB_BOUND_FRAC", 0.4), bound_low: flt_or("MCB_BOUND_LOW", 0.2),
        bound_r: int_or("MCB_BOUND_R", 12) as i32, bound_gap: int_or("MCB_BOUND_GAP", 1500),
        bound_idle: s6 && e("MCB_BOUND_IDLE").is_some(), bound_idle_d: int_or("MCB_BOUND_IDLE_D", 4) as i32,
        dropwatch: s6 && e("MCB_DROPWATCH").is_some(), dw_gap: int_or("MCB_DW_GAP", 2500), dw_r: flt_or("MCB_DW_R", 96.0),
        quarry: s6 && e("MCB_QUARRY").is_some(), quarry_min: int_or("MCB_QUARRY_MIN", 32) as i32, quarry_n: int_or("MCB_QUARRY_N", 192) as i32,
        quarry_gap: int_or("MCB_QUARRY_GAP", 4000), quarry_margin: int_or("MCB_QUARRY_MARGIN", 20) as i32,
        starve: s6 && e("MCB_STARVE").is_some(), starve_min: int_or("MCB_STARVE_MIN", 24), starve_stand: int_or("MCB_STARVE_STAND", 40) as usize, starve_gap: int_or("MCB_STARVE_GAP", 20000),
        undo_pick: s6 && e("MCB_UNDOPICK").is_some(), undo_pick_r: int_or("MCB_UNDOPICK_R", 24) as f64,
        fall_guard: s6 && e("MCB_FALLGUARD").is_some(), fall_max: int_or("MCB_FALL_MAX", 3) as i32,
        futile: s6 && e("MCB_FUTILE").is_some(),
        rope_roof: s6 && e("MCB_ROPEROOF").is_some(), rope_roof_min: int_or("MCB_ROPEROOF_MIN", 6) as usize,
        ts_per: if s8 { int_or("MCB_TS_PER", 45) } else { 45 },
        pick_dy: if s8 { flt_or("MCB_PICK_DY", 0.4) } else { 0.4 }, pick_up: if s8 { flt_or("MCB_PICK_UP", 0.0) } else { 0.0 },
        rs_loose: if s8 { int_or("MCB_RS_LOOSE", -1) as i32 } else { -1 }, rs_tower: if s8 { int_or("MCB_RS_TOWER", -1) as i32 } else { -1 },
    };
    // switches that are off by default and not ported: a run that asks for one is refused rather than predicted wrongly
    let not_ported: &[(&str, u8)] = &[("MCB_SNEAKCHECK", 1), ("MCB_CHEAT", 2), ("MCB_EG_HOPE", 2), ("MCB_EG_KEEP", 2), ("MCB_ANYLAST", 3), ("MCB_RECYCLE", 3),
        ("MCB_COLREUSE", 4), ("MCB_ROPESEAL", 4), ("MCB_FASTUNDO", 4), ("MCB_RIDE", 4), ("MCB_SLIDE", 4), ("MCB_DROPCOST", 4), ("MCB_TBRIDGE", 4), ("MCB_REACHDOWN", 4), ("MCB_ONMOVE", 4),
        ("MCB_KINDFIX", 6),
        // 1885a4b7 (int3 survival, off): water, lava, powder snow, the night, strays outside the box, box clearing;
        // MCB_SHULKER (logistics, off: SHULKER_N = 0 also for "0") and the adapter's MCB_BOXTOOL (tools into the depot's chests)
        ("MCB_FLOODSEAL", 8), ("MCB_SWIM", 8), ("MCB_LAVAGUARD", 8), ("MCB_SNOWDIG", 8), ("MCB_CLEARSTOCK", 8),
        ("MCB_CELLCLEAR", 8), ("MCB_STRAYBOX", 8), ("MCB_SLEEP", 8), ("MCB_TORCHES", 8), ("MCB_FLEE", 8), ("MCB_SHULKER", 8)];
    for &(n, st) in not_ported {
        if stage >= st && env_at(n, stage).map_or(false, |v| !(n == "MCB_SHULKER" && v.trim() == "0")) { eprintln!("{n} is not ported to the simulator (see port/map.tsv)"); std::process::exit(2); }
    }
    // (1885a4b7, Depot.addBoxSupply: a plain System.getenv) the owner's box tools go into the depot's chests
    if stage >= 8 && var("MCB_BOXTOOL").map_or(false, |v| !v.is_empty()) { eprintln!("MCB_BOXTOOL is not ported to the simulator (see port/map.tsv)"); std::process::exit(2); }
    s
}

static SW: OnceLock<Sw> = OnceLock::new();

#[inline]
pub fn sw() -> &'static Sw { SW.get_or_init(|| make(crate::rev::rev().stage)) }
