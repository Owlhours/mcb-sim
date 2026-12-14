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
    // ---- 127c323d (release 1.3.0: switches fold, reach, default3, survmid, despawn, variance). reach's switches read
    // Sw.env in cand.rs (free_look, sweep_back, seal_ground, low_col, aim_x) and rev.rs (hopper_floor).
    /// Supplies.CHEST_DIRECT (MCB_CHESTDIRECT, on everywhere): a container click is a forced hit on the container's own
    /// block, the face toward the eye, without a turn
    pub chest_direct: bool,
    /// (ckpt-resume fix c045939) BOUND, DROPWATCH and QUARRY no longer wait for Ckpt.armed
    pub upkeep_unarmed: bool,
    /// (f47a472a) Placing.EXACT_SELF (MCB_EXACTSELF, on by default): after the main programme, exactClick answers from the
    /// placement table when the bot's own body is in the target cell
    pub exact_self: bool,
}

fn var(name: &str) -> Option<String> { std::env::var(name).ok() }

/// (127c323d, switches e1957a2: 82 dead switches removed, 100 proven ones folded into permanent code) Every `MCB_*`
/// variable the Java tree of 127c323d (= e0fe6844 in core and adapter) still reads (core + adapter). From stage 9 on any other one is not read: as unset.
const READ_9: [&str; 228] = ["MCB_AIMX", "MCB_ANYFACE", "MCB_ATTACHFIRST", "MCB_ATTACH_MINH", "MCB_ATTACH_PEN", "MCB_ATTACKREL", "MCB_BOUND_FRAC", "MCB_BOUND_GAP", "MCB_BOUND_IDLE_D", "MCB_BOUND_LOW", "MCB_BOUND_R", "MCB_BOXTOOL", "MCB_BOX_ALL", "MCB_BOX_FAR", "MCB_BOX_MIN", "MCB_BOX_R", "MCB_BOX_RELOAD", "MCB_BOX_RIM", "MCB_BOX_STAND_DOWN", "MCB_BOX_STAND_R", "MCB_BOX_WALK", "MCB_CATCH", "MCB_CATCH_MIN", "MCB_CATCH_RESERVE", "MCB_CELLCLEAR", "MCB_CHEAT", "MCB_CHESTAIM", "MCB_CHESTDIRECT", "MCB_CKPT_AT", "MCB_CKPT_LOG", "MCB_CKPT_SAVE", "MCB_CKPT_STOP", "MCB_CLEARSTOCK", "MCB_CLIENT_FREEFALL", "MCB_CLIMBH", "MCB_CLIMBH_SCOPE", "MCB_CREEPER", "MCB_CREEPER_WAIT", "MCB_CURDUMP", "MCB_CURDUMP_AT", "MCB_DEPOT_PACE_MIN", "MCB_DETPROBE", "MCB_DETPROBE_DUMP", "MCB_DETRAND", "MCB_DETRAND_SALT", "MCB_DET_HTRACE", "MCB_DW_GAP", "MCB_DW_R", "MCB_EAT", "MCB_EAT_HP", "MCB_EGESCAPE", "MCB_FASTUNDO", "MCB_FIGHT", "MCB_FIGHTSTALE", "MCB_FIGHTWATER", "MCB_FIGHT_IGNORE", "MCB_FIGHT_JITTER", "MCB_FIGHT_MAX", "MCB_FIGHT_R", "MCB_FIGHT_TURN", "MCB_FLEE", "MCB_FLOODGUARD", "MCB_FLOODSEAL", "MCB_FLUIDJUDGE", "MCB_FLUIDS", "MCB_FLUIDS_EARLY", "MCB_FLUIDS_LCAP", "MCB_FLUIDS_SCAFMAX", "MCB_FLUIDS_STRICT", "MCB_FLUIDS_WCAP", "MCB_FOOTMEMO_CHECK", "MCB_FREELOOK", "MCB_FREELOOK_LOG", "MCB_FROM_TICK", "MCB_GAP_COST", "MCB_GAP_DOWNMAX", "MCB_GAP_MAX", "MCB_GIVE_COST", "MCB_GRASSDIRT", "MCB_HARNESS_FALLS", "MCB_HARVEST", "MCB_HELPEARLY", "MCB_HOPPERFLOOR", "MCB_HOTFLOOR", "MCB_HOTFLOOR_COST", "MCB_HUTNIGHT", "MCB_KEEP2_D", "MCB_KEEP_MAX", "MCB_LAVAGUARD", "MCB_LEFTCLEAR", "MCB_LEFTPAIR", "MCB_LEVEL", "MCB_LEVELGAP", "MCB_LEVEL_CARRY", "MCB_LEVEL_KEEP", "MCB_LEVEL_MAX", "MCB_LOGOFF", "MCB_LOWCOL", "MCB_MTRACE", "MCB_NAVQ_CHECK", "MCB_NEARCLEAN_W", "MCB_NOT_A_SWITCH", "MCB_OOSMEMO", "MCB_PARANOID", "MCB_PASSFULL", "MCB_PICKUP_MIN", "MCB_PICK_CLIMB_MIN", "MCB_PICK_DY", "MCB_PICK_ROOM", "MCB_PICK_ROUNDS", "MCB_PICK_UP", "MCB_PINALL", "MCB_PITESCAPE", "MCB_PITESCAPE_MAX", "MCB_PUTSPARE", "MCB_QUARRY_GAP", "MCB_QUARRY_MARGIN", "MCB_QUARRY_MIN", "MCB_QUARRY_N", "MCB_REACHDIAG", "MCB_RECOVER", "MCB_RECOVER_JUDGE", "MCB_RECOVER_WAIT", "MCB_REPAIR", "MCB_REPAIR_AT", "MCB_REPLAY", "MCB_REPLAY_ARM", "MCB_REPLAY_BOX", "MCB_REPLAY_BRANCH", "MCB_REPLAY_CAMPAIGN", "MCB_REPLAY_CLASSES", "MCB_REPLAY_DETAIL", "MCB_REPLAY_DIRTY", "MCB_REPLAY_HARNESS", "MCB_REPLAY_SHA", "MCB_RESUME", "MCB_ROPEKEEP_D", "MCB_ROPEKEEP_MAX", "MCB_ROPENIGHT", "MCB_ROPEOUT_D", "MCB_ROPEOUT_H", "MCB_ROPEOUT_N", "MCB_ROPESTAY_BACKN", "MCB_ROPESTAY_DOWN", "MCB_ROPESTAY_DY", "MCB_ROPESTAY_MAX", "MCB_ROPESTAY_MIN", "MCB_ROPESTAY_N", "MCB_ROPE_LITTER", "MCB_RS_LOOSE", "MCB_RS_TOWER", "MCB_SAFEPUSH", "MCB_SAFETY40", "MCB_SCAFDUMP", "MCB_SCAFDUMP_EVERY", "MCB_SEALGROUND", "MCB_SEED", "MCB_SHULKER", "MCB_SITE", "MCB_SLEEP", "MCB_SNOWDIG", "MCB_SNOWDIG_COST", "MCB_SNOWDIG_PIT", "MCB_SNOWGUARD", "MCB_STEPOFF_FALL16", "MCB_STOCK", "MCB_STRANDDIAG", "MCB_STRANDHOLD", "MCB_STRANDHOLD_MAX", "MCB_STRANDHOLD_ROUNDS", "MCB_STRANDHOLD_WAIT", "MCB_STRAYBOX", "MCB_SUPPLYFIX", "MCB_SUPPLYFIX_ROUNDS", "MCB_SUPPLYFIX_TRIES", "MCB_SUPPLYFIX_WAIT", "MCB_SUPPLYFIX_WAITS", "MCB_SUPPLYWAITCAP", "MCB_SURVEYDIAG", "MCB_SURV_BOTTLES", "MCB_SURV_BREAKABLE", "MCB_SURV_DET", "MCB_SURV_DET_NOORDER", "MCB_SURV_DET_ORDERED", "MCB_SURV_ENV", "MCB_SURV_FORTUNE", "MCB_SURV_LOOSE", "MCB_SURV_MAXDEATHS", "MCB_SURV_MOAT", "MCB_SURV_MOBR", "MCB_SURV_MOVECHEST", "MCB_SURV_NOMOBS", "MCB_SURV_NOSKIP", "MCB_SURV_RELIEF", "MCB_SURV_SCAF", "MCB_SURV_SLACK", "MCB_SURV_SPARE", "MCB_SURV_TERRAIN", "MCB_SURV_TICKS", "MCB_SURV_TIME", "MCB_SURV_TORCHES", "MCB_SURV_WATER", "MCB_SWEEPBACK", "MCB_SWIM", "MCB_SWIMUP", "MCB_THRIFT_MIN", "MCB_TILL", "MCB_TIMELINE", "MCB_TIMER", "MCB_TIMER_SITE", "MCB_TIMER_WHEN", "MCB_TL_EVERY", "MCB_TOOLS", "MCB_TORCHES", "MCB_TOWERSTRIP", "MCB_TRACE", "MCB_TRACE2", "MCB_TREEFELL", "MCB_TREEFELL_WAIT", "MCB_TS_PER", "MCB_UNDOPICK_R", "MCB_UNTRAP", "MCB_UNTRAP_MAX", "MCB_VERBOSE", "MCB_VERBOSE_FROM", "MCB_VERBOSE_TO", "MCB_WATCH", "MCB_WORK"];
/// The process environment as the Java bot of `stage` reads it: from stage 9 on, a variable it no longer reads is unset.
pub fn var_at(name: &str, stage: u8) -> Option<String> {
    if !read_at(name, stage) { return None; }
    var(name)
}
/// (79e6d2a4 = b5449854) the variables the Java tree reads from stage 10 on besides READ_9: default3's catch fix (Body.CATCH_SIDE,
/// CATCH_SIDE_MIN, BLOCK_DOWN).
const READ_10: [&str; 3] = ["MCB_BLOCKDOWN", "MCB_CATCHSIDE", "MCB_CATCHSIDE_MIN"];
/// (f47a472a) read from stage 11 on besides READ_10: default3's straggler repair (Placing.EXACT_SELF, Builder.END_DOWN /
/// Body.BD_HALF).
const READ_11: [&str; 2] = ["MCB_ENDDOWN", "MCB_EXACTSELF"];
/// Does the Java tree of `stage` read the variable `name`? (Before stage 9 every one counts as read.)
fn read_at(name: &str, stage: u8) -> bool {
    stage < 9 || READ_9.contains(&name) || (stage >= 10 && READ_10.contains(&name)) || (stage >= 11 && READ_11.contains(&name))
}
/// rev.rs: the stage whose environment the revision flags read while `make` builds a revision after covertour (0 = as set).
pub static ENV_STAGE: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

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
        // ---- 127c323d (release 1.3.0). The entries above whose switch was folded stay: Java runs their default path for
        // good (var_at hides the variable). reach: HOPPERFLOOR, SWEEPBACK, SEALGROUND, FREELOOK=5; survmid: CHESTDIRECT
        // (every env), default3's TOWERSTRIP (the depot keeps the old strip rule); the timer (no gate in the depot: it acts
        // only when MCB_TIMER is set, refused below)
        ("MCB_HOPPERFLOOR", "1", 9), ("MCB_SWEEPBACK", "1", 9), ("MCB_SEALGROUND", "1", 9), ("MCB_FREELOOK", "5", 9),
        ("MCB_CHESTDIRECT", "1", 9), ("MCB_TOWERSTRIP", "1", 9), ("MCB_TIMER", "customv2", 9), ("MCB_TIMER_WHEN", "travel", 9),
        // Sw.SURVIVAL_ONLY: defaults in a survival world only - mcsim has none (depot and capped envs), so never here
        ("MCB_STRAYBOX", "1", 9), ("MCB_LAVAGUARD", "1", 9), ("MCB_SNOWGUARD", "1", 9), ("MCB_SWIM", "1", 9), ("MCB_CLEARSTOCK", "1", 9),
        ("MCB_FLOODSEAL", "1", 9), ("MCB_CELLCLEAR", "1", 9), ("MCB_SNOWDIG", "last", 9), ("MCB_FIGHT", "1", 9), ("MCB_SURV_SLACK", "3%,1", 9),
        ("MCB_TILL", "1", 9), ("MCB_EAT_HP", "18", 9), ("MCB_HARVEST", "1", 9), ("MCB_GRASSDIRT", "1", 9), ("MCB_LEVEL", "4", 9),
        ("MCB_LOGOFF", "night", 9), ("MCB_LEFTCLEAR", "1", 9), ("MCB_SUPPLYFIX", "1", 9), ("MCB_SUPPLYWAITCAP", "1", 9), ("MCB_PITESCAPE", "1", 9),
        ("MCB_STRANDHOLD", "1", 9), ("MCB_ATTACKREL", "1", 9), ("MCB_CREEPER", "7", 9), ("MCB_UNTRAP", "1", 9), ("MCB_EGESCAPE", "1", 9),
        ("MCB_FIGHTWATER", "1", 9), ("MCB_LEFTPAIR", "1", 9), ("MCB_PUTSPARE", "1", 9), ("MCB_TREEFELL", "2", 9), ("MCB_LEVELGAP", "1", 9),
        ("MCB_OOSMEMO", "1", 9), ("MCB_FIGHTSTALE", "1", 9),
        // ---- 79e6d2a4 (= b5449854: default3's catch fix, every env). Nothing in mcsim reads them: MCB_CATCHSIDE (Body.catchSide, the
        // side catch onto a neighbouring column) lives inside the catch, which acts only where falls hurt
        // (Rules.fallDamage: not in the depot or capped env); MCB_BLOCKDOWN (Body.blockDown via Builder.blockDownStrand,
        // and the bdOwned test of mayBreak, true only for blocks blockDown put down) runs only inside strandHold, which
        // MCB_STRANDHOLD (survival world only, refused here) turns on.
        ("MCB_CATCHSIDE", "1", 10), ("MCB_BLOCKDOWN", "1", 10),
        // ---- f47a472a (default3's straggler repair, every env): Placing.exactClick trusts the table when the bot's own
        // body is in the target cell, once the main programme is over (Sw.exact_self, placing.rs). MCB_ENDDOWN stays off
        // (refused below).
        ("MCB_EXACTSELF", "1", 11),
    ];
    if stage >= 9 && SURVIVAL_ONLY_9.contains(&name) { return None; }
    d.iter().find(|e| e.0 == name && stage >= e.2).map(|e| e.1)
}

/// Sw.SURVIVAL_ONLY of 127c323d: their defaults apply in a survival world only (Sw.survivalWorld), and mcsim runs none.
/// (Sw.CLIENT_TOO - the recovery switches also in a client world - does not matter either: mcsim has no client env.)
const SURVIVAL_ONLY_9: [&str; 32] = ["MCB_STRAYBOX", "MCB_LAVAGUARD", "MCB_SNOWGUARD", "MCB_SWIM", "MCB_CLEARSTOCK", "MCB_FLOODSEAL", "MCB_CELLCLEAR",
    "MCB_SNOWDIG", "MCB_FIGHT", "MCB_SURV_SLACK", "MCB_TILL", "MCB_EAT_HP", "MCB_HARVEST", "MCB_GRASSDIRT", "MCB_LEVEL",
    "MCB_LOGOFF", "MCB_LEFTCLEAR", "MCB_SUPPLYFIX", "MCB_SUPPLYWAITCAP", "MCB_PITESCAPE", "MCB_STRANDHOLD", "MCB_ATTACKREL", "MCB_CREEPER",
    "MCB_UNTRAP", "MCB_EGESCAPE", "MCB_TREEFELL", "MCB_LEVELGAP", "MCB_OOSMEMO", "MCB_FIGHTSTALE", "MCB_FIGHTWATER", "MCB_LEFTPAIR", "MCB_PUTSPARE"];

/// Sw.env(name) at `stage` (None = off); Sw.resolve (0387bc02) is the same rule without the process environment.
/// (From stage 9 a switch Java no longer reads is not read here either: a folded one keeps its default even under
/// MCB_STOCK, a removed one is off.)
pub fn env_at(name: &str, stage: u8) -> Option<String> {
    if !read_at(name, stage) { return default_of(name, stage).map(|s| s.to_string()); }
    if let Some(v) = var(name) { return if v == "off" { None } else { Some(v) }; }
    if var("MCB_STOCK").is_some() { return None; }
    default_of(name, stage).map(|s| s.to_string())
}

fn make(stage: u8) -> Sw {
    let int_or = |name: &str, d: i64| -> i64 { var_at(name, stage).and_then(|v| v.trim().parse().ok()).unwrap_or(d) };
    let flt_or = |name: &str, d: f64| -> f64 { var_at(name, stage).and_then(|v| v.trim().parse().ok()).unwrap_or(d) };
    let off = |n: &str| var_at(n, stage).is_none();   // MCB_NO_X: on unless set
    let set = |n: &str| var_at(n, stage).is_some();   // MCB_X: off unless set
    let e = |n: &str| env_at(n, stage);
    let qi = stage >= 1;
    let q3 = stage >= 2;
    let s6 = stage >= 6;
    let s8 = stage >= 8;
    let s9 = stage >= 9;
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
        chest_direct: s9 && e("MCB_CHESTDIRECT").is_some(),
        upkeep_unarmed: s9,
        exact_self: stage >= 11 && e("MCB_EXACTSELF").is_some(),
    };
    // switches that are off by default and not ported: a run that asks for one is refused rather than predicted wrongly
    let not_ported: &[(&str, u8)] = &[("MCB_SNEAKCHECK", 1), ("MCB_CHEAT", 2), ("MCB_EG_HOPE", 2), ("MCB_EG_KEEP", 2), ("MCB_ANYLAST", 3), ("MCB_RECYCLE", 3),
        ("MCB_COLREUSE", 4), ("MCB_ROPESEAL", 4), ("MCB_FASTUNDO", 4), ("MCB_RIDE", 4), ("MCB_SLIDE", 4), ("MCB_DROPCOST", 4), ("MCB_TBRIDGE", 4), ("MCB_REACHDOWN", 4), ("MCB_ONMOVE", 4),
        ("MCB_KINDFIX", 6),
        // 1885a4b7 (int3 survival, off): water, lava, powder snow, the night, strays outside the box, box clearing;
        // MCB_SHULKER (logistics, off: SHULKER_N = 0 also for "0") and the adapter's MCB_BOXTOOL (tools into the depot's chests)
        ("MCB_FLOODSEAL", 8), ("MCB_SWIM", 8), ("MCB_LAVAGUARD", 8), ("MCB_SNOWDIG", 8), ("MCB_CLEARSTOCK", 8),
        ("MCB_CELLCLEAR", 8), ("MCB_STRAYBOX", 8), ("MCB_SLEEP", 8), ("MCB_TORCHES", 8), ("MCB_FLEE", 8), ("MCB_SHULKER", 8),
        // 127c323d: survival3 / default3 / survmid / despawn / variance switches (survival-world defaults; set by hand they
        // would act here too), idea-fluids (off), reach's HELPEARLY (off), the CHESTAIM click (off; acts only with
        // MCB_CHESTDIRECT=off), the DetRand placebo salt
        ("MCB_SNOWGUARD", 9), ("MCB_FIGHT", 9), ("MCB_FIGHTSTALE", 9), ("MCB_FIGHTWATER", 9), ("MCB_CREEPER", 9), ("MCB_TILL", 9),
        ("MCB_EAT_HP", 9), ("MCB_HARVEST", 9), ("MCB_GRASSDIRT", 9), ("MCB_LEVEL", 9), ("MCB_LEVELGAP", 9), ("MCB_LOGOFF", 9),
        ("MCB_LEFTCLEAR", 9), ("MCB_LEFTPAIR", 9), ("MCB_SUPPLYFIX", 9), ("MCB_SUPPLYWAITCAP", 9), ("MCB_PITESCAPE", 9), ("MCB_STRANDHOLD", 9),
        ("MCB_ATTACKREL", 9), ("MCB_UNTRAP", 9), ("MCB_EGESCAPE", 9), ("MCB_TREEFELL", 9), ("MCB_OOSMEMO", 9), ("MCB_PUTSPARE", 9),
        ("MCB_ROPENIGHT", 9), ("MCB_REPAIR", 9), ("MCB_HOTFLOOR", 9), ("MCB_SAFETY40", 9), ("MCB_FLUIDS", 9), ("MCB_FLUIDJUDGE", 9),
        ("MCB_PASSFULL", 9), ("MCB_HELPEARLY", 9), ("MCB_CHESTAIM", 9), ("MCB_DETRAND_SALT", 9),
        // f47a472a: MCB_ENDDOWN (off; Builder.endGame's descend when the first clean-up found the bot stranded, Body.BD_HALF,
        // blockDownStrand's walk to a free side) - it runs Body.blockDown, which mcsim does not model
        ("MCB_ENDDOWN", 11)];
    for &(n, st) in not_ported {
        if stage >= st && env_at(n, stage).map_or(false, |v| !(n == "MCB_SHULKER" && v.trim() == "0")) { eprintln!("{n} is not ported to the simulator (see port/map.tsv)"); std::process::exit(2); }
    }
    // (1885a4b7, Depot.addBoxSupply: a plain System.getenv) the owner's box tools go into the depot's chests
    // (127c323d) the timer has no gate in the depot: it runs only when MCB_TIMER is set (BotClient.TIMER_SET); not ported
    if s9 && var("MCB_TIMER").map_or(false, |v| v != "off") { eprintln!("MCB_TIMER is not ported to the simulator (see port/map.tsv)"); std::process::exit(2); }
    // (127c323d) MCB_HOPPERFLOOR=2 (Grid.HOPPER_BOWL: a bot sunk in a hopper's bowl stands on its rim): not ported
    if s9 && env_at("MCB_HOPPERFLOOR", stage).as_deref() == Some("2") { eprintln!("MCB_HOPPERFLOOR=2 is not ported to the simulator (see port/map.tsv)"); std::process::exit(2); }
    if stage >= 8 && var("MCB_BOXTOOL").map_or(false, |v| !v.is_empty()) { eprintln!("MCB_BOXTOOL is not ported to the simulator (see port/map.tsv)"); std::process::exit(2); }
    s
}

static SW: OnceLock<Sw> = OnceLock::new();

#[inline]
pub fn sw() -> &'static Sw { SW.get_or_init(|| make(crate::rev::rev().stage)) }
