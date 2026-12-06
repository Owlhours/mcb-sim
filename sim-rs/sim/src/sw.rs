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
    /// Scaffolds.HANG_GUARD (MCB_HANGGUARD; on from m0): client sites only (fall-limited searches, `Nav::hang_deep`, `hangs_near`)
    pub hang_guard: bool,
    // ---- survival round 1 (7255be7, revision `surv`): all off unless set
    /// Builder.STRAY_BOX (MCB_STRAYBOX): only blocks inside the build box can become strays (reconcile)
    pub stray_box: bool,
    /// Builder.EAT (MCB_EAT), Builder.SLEEP (MCB_SLEEP)
    pub eat: bool,
    pub sleep: bool,
    /// Body.TOOLS (MCB_TOOLS); SurvivalRun.TOOLS (the clearable rule)
    pub tools: bool,
    /// Grid.LAVA_MARGIN / BlockFacts.LAVA_GUARD (MCB_LAVAGUARD); BlockFacts.SNOW_GUARD (MCB_SNOWGUARD)
    pub lava_guard: bool,
    pub snow_guard: bool,
    /// Builder.CLEAR_STOCK (MCB_CLEARSTOCK)
    pub clear_stock: bool,
    /// Grid.SWIM (MCB_SWIM)
    pub swim: bool,
    /// SurvivalRun.FLOOD_GUARD (MCB_FLOODGUARD; the runner's clearable rule)
    pub flood_guard: bool,
    // ---- survival round 2 (8322467, revision `surv2`): all off unless set
    /// Builder.HUTNIGHT (MCB_HUTNIGHT): nights waited out in the supply hut, doorway walled
    pub hut_night: bool,
    /// Builder.TORCHES (MCB_TORCHES): a torch at the feet where the block light is under 8 (outside the box)
    pub torches: bool,
    /// Builder.FLEE (MCB_FLEE): hurt with hostiles near, into the walled hut until healed
    pub flee: bool,
    /// Body.FLOOD_SEAL (MCB_FLOODSEAL): water sealed before breaking, flooded dips filled, placing into water, bridges
    /// over water, ice with silk touch, unstrand, no jump out of water deeper than a film
    pub flood_seal: bool,
    /// Nav.SNOW_DIG (MCB_SNOWDIG), Nav.SNOW_LAST (MCB_SNOWDIG=last)
    pub snow_dig: bool,
    pub snow_last: bool,
    /// Builder.CELL_CLEAR (MCB_CELLCLEAR): a target cell held by a breakable block is cleared, then placed
    pub cell_clear: bool,
    /// Nav.SWIM_UP (MCB_SWIMUP): the old swim exit onto a bank one block up (gone in round 2 otherwise)
    pub swim_up: bool,
    /// SurvivalRun.RECOVER (MCB_RECOVER), JUDGE_KIT (MCB_RECOVER_JUDGE=kit), RECOVER_WAIT (MCB_RECOVER_WAIT)
    pub recover: bool,
    pub recover_judge_kit: bool,
    pub recover_wait: bool,
}

fn var(name: &str) -> Option<String> { std::env::var(name).ok() }

/// Sw.DEFAULTS of the commit at `stage`.
fn default_of(name: &str, stage: u8) -> Option<&'static str> {
    let d: &[(&str, &str, u8)] = &[
        ("MCB_NO_TAKEBACK", "1", 2), ("MCB_KEEP2", "1", 2), ("MCB_KEEP2_BACK", "1", 2), ("MCB_EG_SF2", "5", 2), ("MCB_EG_CAP", "1", 2), ("MCB_EG_SWEEP", "1", 2),
        ("MCB_STEPOFF", "1", 3), ("MCB_ANYFACE", "1", 3), ("MCB_ANYNEAR", "1", 3), ("MCB_FASTTOWER", "1", 3), ("MCB_WINGS", "1", 3), ("MCB_STILT", "1", 3),
        ("MCB_ROPESTAY", "1", 4), ("MCB_SAFEUNDO", "1", 4), ("MCB_CLIMBSWEEP", "1", 4), ("MCB_MINEFIX", "1", 4),
        ("MCB_ATTACHFIRST", "1", 4), ("MCB_ATTACH_PEN", "1000", 4), ("MCB_ATTACH_MINH", "3", 4), ("MCB_HANGGUARD", "1", 4),
        ("MCB_GAP", "1", 5),
    ];
    d.iter().find(|e| e.0 == name && stage >= e.2).map(|e| e.1)
}

/// Sw.env(name) at `stage` (None = off).
pub fn env_at(name: &str, stage: u8) -> Option<String> {
    if let Some(v) = var(name) { return if v == "off" { None } else { Some(v) }; }
    if var("MCB_STOCK").is_some() { return None; }
    default_of(name, stage).map(|s| s.to_string())
}

fn int_or(name: &str, d: i64) -> i64 { var(name).and_then(|v| v.trim().parse().ok()).unwrap_or(d) }

fn make(stage: u8) -> Sw {
    let off = |n: &str| var(n).is_none();   // MCB_NO_X: on unless set
    let set = |n: &str| var(n).is_some();   // MCB_X: off unless set
    let e = |n: &str| env_at(n, stage);
    let qi = stage >= 1;
    let q3 = stage >= 2;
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
        hang_guard: stage >= 4 && e("MCB_HANGGUARD").is_some(),
        stray_box: stage >= 6 && e("MCB_STRAYBOX").is_some(),
        eat: stage >= 6 && e("MCB_EAT").is_some(),
        sleep: stage >= 6 && e("MCB_SLEEP").is_some(),
        tools: stage >= 6 && e("MCB_TOOLS").is_some(),
        lava_guard: stage >= 6 && e("MCB_LAVAGUARD").is_some(),
        snow_guard: stage >= 6 && e("MCB_SNOWGUARD").is_some(),
        clear_stock: stage >= 6 && e("MCB_CLEARSTOCK").is_some(),
        swim: stage >= 6 && e("MCB_SWIM").is_some(),
        flood_guard: stage >= 6 && e("MCB_FLOODGUARD").is_some(),
        hut_night: stage >= 7 && e("MCB_HUTNIGHT").is_some(),
        torches: stage >= 7 && e("MCB_TORCHES").is_some(),
        flee: stage >= 7 && e("MCB_FLEE").is_some(),
        flood_seal: stage >= 7 && e("MCB_FLOODSEAL").is_some(),
        snow_dig: stage >= 7 && e("MCB_SNOWDIG").is_some(),
        snow_last: stage >= 7 && e("MCB_SNOWDIG").as_deref() == Some("last"),
        cell_clear: stage >= 7 && e("MCB_CELLCLEAR").is_some(),
        swim_up: stage >= 7 && e("MCB_SWIMUP").is_some(),
        recover: stage >= 7 && e("MCB_RECOVER").is_some(),
        recover_judge_kit: stage >= 7 && e("MCB_RECOVER").is_some() && e("MCB_RECOVER_JUDGE").as_deref() == Some("kit"),
        recover_wait: stage >= 7 && e("MCB_RECOVER").is_some() && e("MCB_RECOVER_WAIT").is_some(),
        anyface: stage >= 3 && e("MCB_ANYFACE").is_some(),
        anynear: stage >= 3 && e("MCB_ANYFACE").is_some() && e("MCB_ANYNEAR").is_some(),
        anylast: stage >= 3 && e("MCB_ANYFACE").is_some() && e("MCB_ANYLAST").is_some(),
    };
    // switches that are off by default and not ported: a run that asks for one is refused rather than predicted wrongly
    let not_ported: &[(&str, u8)] = &[("MCB_SNEAKCHECK", 1), ("MCB_CHEAT", 2), ("MCB_EG_HOPE", 2), ("MCB_EG_KEEP", 2), ("MCB_ANYLAST", 3), ("MCB_RECYCLE", 3),
        ("MCB_COLREUSE", 4), ("MCB_ROPESEAL", 4), ("MCB_FASTUNDO", 4), ("MCB_RIDE", 4), ("MCB_SLIDE", 4), ("MCB_DROPCOST", 4), ("MCB_TBRIDGE", 4), ("MCB_REACHDOWN", 4), ("MCB_ONMOVE", 4)];
    for &(n, st) in not_ported {
        if stage >= st && env_at(n, stage).is_some() { eprintln!("{n} is not ported to the simulator (see port/map.tsv)"); std::process::exit(2); }
    }
    s
}

static SW: OnceLock<Sw> = OnceLock::new();

#[inline]
pub fn sw() -> &'static Sw { SW.get_or_init(|| make(crate::rev::rev().stage)) }
