//! Which commit of the Java bot is being predicted.
//!
//! The port follows the newest Java commit it has been brought to (`port/java/COMMIT`); earlier behaviour that
//! still has reference results stays reachable (`--rev` or `MCSIM_REV`). A change that came with a Java switch
//! (`MCB_NO_...`) is guarded by that switch here, under the same environment variable; one that came without is
//! guarded by the revision (`a1`).
//!
//! From `mend` on the simulator leads: a change is made and judged here first and the Java bot follows (ported and
//! checked by another party), so those revisions are named after what they change, not after a Java commit.
//!
//! Adding a revision: a new flag (`a2` ...) that is true from that commit on, a new arm in `make` (with the flags
//! of all earlier revisions on), its name in `NAMES`, and the "latest" alias moved to it. Dropping one: delete
//! its arm, then follow the compiler / grep for its flags and keep the newer branch.
use std::sync::OnceLock;

pub struct Rev {
    pub name: &'static str,
    /// The Java commits after `covertour` (= MCB Builder 7250ad0 / eb9b62d, where the bot moved to its own repository):
    /// 0 = covertour, 1 = `qimprove` (7dc6b91), 2 = `q3c` (28fdee8), 3 = `sl` (a42b682: + leftovers + scaffold), 4 = `m0`
    /// (7218257: + climb, descent, bridging, gaps, onmove, determinism, HANGGUARD), 5 = `micro` (4f45fa8 / dfdcf6c: GAP on), 6 = `354607e3` (micro
    /// head of 2026-12-06: int2 - deaths fixes, hugefix supply upkeep, CLIMBH scoped to the capped depot, TOPBAD), 7 = `0387bc02` (tests only: Scaffolds.ropeTaken / ropeDropSince and Sw.resolve are
    /// extractions with the same behaviour; Sw.DEFAULTS as at 6), 8 = `1885a4b7` (int3 survival switches, shulker-box logistics,
    /// huge round 2 knobs: in the depot and capped envs only MCB_TS_PER / PICK_DY / PICK_UP / RS_LOOSE / RS_TOWER act, when set), 9 = `127c323d` (alias e0fe6844; release 1.3.0 + gate re-record: the switch fold - folded and removed
    /// switches are not read; reach's HOPPERFLOOR, SWEEPBACK, SEALGROUND, FREELOOK=5 and CHESTDIRECT on everywhere; the
    /// survival bundle on in a survival world only, which mcsim does not model), 10 = `79e6d2a4` (alias b5449854 - b544985..79e6d2a changes the README only; default3's catch fix:
    /// MCB_CATCHSIDE and MCB_BLOCKDOWN on by default; the side catch acts only where falls hurt and the loose-block
    /// descend only inside STRANDHOLD, a survival-world switch: neither acts in the depot or capped env), 11 = `f47a472a`
    /// (default3's straggler repair: MCB_EXACTSELF on by default - after the main programme exactClick trusts the table when
    /// the bot's body is in the target cell; MCB_ENDDOWN off, refused).
    /// The switches these commits brought are in `sw.rs` (`Sw.env` defaults by stage).
    pub stage: u8,
    /// at or after 2d9a193 (a's master of 2026-11-13: remembered ways out, hazards, last-resort placements, end game)
    pub a1: bool,
    /// at or after `mend` (the first change made in the simulator before the Java bot had it): after the last
    /// clean-up turns, one more pass over the cells the bot broke out itself - nothing new put up, no breaking out
    pub mend: bool,
    /// at or after `orphan`: a cell the main pass is about to put off gets one try with the helper on a second helper
    pub orphan: bool,
    /// at or after `close`: a helper block on every side of the cell in turn, the fine search of place_close with the
    /// helper standing, and that search over a wider range of places
    pub close: bool,
    /// at or after `chain`: the helper on a second helper also in builds with pistons, after the main pass
    pub chain: bool,
    /// at or after `careful`: the careful clean-up is on (unless MCB_NO_CAREFUL), and its question "is there a
    /// plain way to the chests" joins and feeds the remembered way out
    pub careful_join: bool,
    /// at or after `fewfloat`: in the careful clean-up the stance planner tries at most two stands hung in the air,
    /// each with a small search (MCB_FLOAT_CAREFUL=1: as before)
    pub few_float: bool,
    /// at or after `escape` (unless MCB_NO_ESCAPE): a bot that is enclosed - the search that may break through has
    /// looked at every place it can get to, 64 at most, and none is the way - may on its last try break a block
    /// unless a neighbour would really come off with it (before: unless any neighbour is of a kind that needs support)
    pub escape: bool,
    /// at or after `askonce` (unless MCB_NO_PFHEUR): the searches of `way_out` that are not settled after 1000 cells go
    /// on looking at every place once (`Bot::nav_ask`)
    pub pf_heur: bool,
    /// at or after `askonce` (unless MCB_NO_PFTUN): `tunnel_to` first asks once for a way to any of the places next
    /// to the cell (`Bot::tunnel_hopeless`)
    pub pf_tun: bool,
    /// at or after `plankeep` (unless MCB_NO_PLANKEEP): in one stance plan the route search for the first column or
    /// hung block is kept, and the later candidates are first put to it, continued; only one it reaches gets the
    /// search from zero (which decides, as before)
    pub plan_keep: bool,
    /// at or after `thoughtway` (unless MCB_NO_THOUGHTWAY): the clean-up's "can I still get away with these pieces
    /// gone" keeps the way it finds for as long as the same world-in-thought is asked about, and later candidate
    /// stands only have to reach a place on it (`Bot::safe_after_removal`)
    pub thought_way: bool,
    /// MCB_OWNDOWN (a measurement, off: not taken on 2026-11-18 - within noise over the seeds): in the clean-up, what
    /// the tries at one place put up to get at their pieces is taken down when the next piece lies somewhere else,
    /// while the bot is still there (`Bot::own_down_now`)
    pub own_down: bool,
    /// at or after `repair` (unless MCB_NO_REPAIR): when the programme is over and sections still fail by the bot's own
    /// picture, it takes them up again - up to three rounds of main loop, helper and trap rules and the end game
    /// (`Bot::repair`, bot/repair.rs)
    pub repair: bool,
    /// at or after `ropefar` (unless MCB_NO_ROPEFAR): while it builds, the bot does not walk back for pieces of its own
    /// way (pillar, bridge) that lie 6 or more blocks behind it; they stand as ordinary scaffolding for the clean-up
    /// (`Bot::undo_rope_impl`)
    pub rope_far: bool,
    /// at or after `excavate` (unless MCB_NO_EXCAVATE): in the repair pass, cells still bad and shut in by standing
    /// blocks are reached by a short shaft that is closed again (`Bot::excavate`)
    pub excavate: bool,
    /// at or after `minefence` (unless MCB_NO_MINEFENCE): a search that may break through may break through a block
    /// that can be stood on but is too high to get onto (a fence, a wall) (`Bot::nav_search_g`)
    pub mine_fence: bool,
    /// at or after `lastbreak` (unless MCB_NO_LASTBREAK): an enclosed bot whose last-resort search has failed makes one
    /// more in which a block may be broken whatever comes off with it (`Bot::mine_ticks`)
    pub last_break: bool,
    /// at or after `samefail` (unless MCB_NO_SAMEFAIL): after the main pass a put-off cell that failed is not tried
    /// again under the same rules until something within two cells of it has changed (`Bot::deferred_pass`)
    pub same_fail: bool,
    /// at or after `weblate` (unless MCB_NO_WEBLATE): cobwebs are late blocks, and wait until the first clean-up is over
    /// (`Bot::is_late`, `Bot::deferred_pass`) - the bot cannot move in them
    pub web_late: bool,
    /// at or after `nearclean` (unless MCB_NO_NEARCLEAN; the candidate `huge`): in a build behind its pace or past half its
    /// time the clean-up's next piece is the cheapest to walk to (+4 blocks a level below the highest), not the highest anywhere
    pub near_clean: bool,
    /// at or after `hungtower` (unless MCB_NO_HUNG; the candidate `hung`): in the clean-up of a build behind its pace, the bot
    /// climbs back to its own given-up way instead of giving it up (`undo_rope`)
    pub hung_back: bool,
    /// at or after `hungtower` (unless MCB_NO_HUNGTOWER): after a clean-up try that put up 6+ pieces, every other piece
    /// within reach of its stands is taken before its way comes down (`tower_serve`)
    pub tower_serve: bool,
    /// at or after `magmasneak` (unless MCB_NO_MAGMASNEAK): while the health guard waits on magma the bot crouches (no magma
    /// damage), and the clean-up runs the health guard each round (`guard_health`)
    pub magma_sneak: bool,
    /// at or after `nostrand` (unless MCB_NO_NOSTRAND): before the bot breaks the block it stands on, it checks in thought
    /// where it would land and whether a way out remains (`strands_without`); if not, it breaks it from another stand or
    /// leaves it to the clean-up
    pub no_strand: bool,
    /// at or after `dearbreak` (unless MCB_NO_DEARBREAK; candidates `reuse` + `dearbreak`): the clean-up's break-through
    /// spends less of a scarce kind - a way it has broken open is tried once more before another side is broken, and in
    /// the last-resort searches a finished block of a kind with no spare left costs as much as many others
    pub dear_break: bool,
    /// at or after `nostand` (unless MCB_NO_NOSTAND; candidate `nostand`, both parts): the bot keeps the block under its
    /// feet when it would come down where it cannot stand (a floor of hoppers or cauldrons): its bridge end, column top,
    /// a temporary block in the way of a cell
    pub no_stand: bool,
    /// at or after `walkway` (unless MCB_NO_WALKWAY; candidate `walkway`, first round): in the main pass of a build behind
    /// its pace, from the top of a scaffolding column the bot puts up to 6 pieces out sideways and walks on them, instead
    /// of going down and putting up a fresh column; the bottom of a hanging piece counts as a thin floor, and the
    /// clean-up leaves hanging pieces to the last and tries each once
    pub walk_way: bool,
    /// at or after `covertour` (unless MCB_NO_COVERTOUR; candidate `covertour`): in the main pass of a build behind its
    /// pace, before the next cell is picked the bot walks (nothing new put up) to the spot within 4 blocks that would
    /// place the most cells now (3 or more), and places them there (`cover.rs`)
    pub cover_tour: bool,
    /// MCB_HOPPERFLOOR (a measurement, off: on the first seed of its decision set it lost three passing builds, two
    /// of them outright): a hopper counts as a full block to stand on (`grid::tops`)
    pub hopper_floor: bool,
    // ---- the Java version's switches (2d9a193), all on unless the variable is set
    /// `BuildState.X_EXIT` (MCB_NO_EXIT): the trap check searches for a real way to the chests and remembers it
    pub x_exit: bool,
    /// `X_REL` (MCB_NO_REL): a block that wedges the bot in is refused; one that shuts in a bot already shut in is not
    pub x_rel: bool,
    /// `X_UNSTICK` (MCB_NO_UNSTICK): takes a thin thing out of the bot's own cell
    pub x_unstick: bool,
    /// `X_LOOP` (MCB_NO_LOOP): the clean-up comes back to what it set aside
    pub x_loop: bool,
    /// `X_KEEP` (MCB_NO_KEEP): a temporary block that is the only way out stays for now
    pub x_keep: bool,
    /// `X_NEXT` (MCB_NO_NEXT): temporary blocks in a column's next cell, for ways out and routes not to be had otherwise
    pub x_next: bool,
    /// `Grid.X_HAZ` (MCB_NO_HAZ): never stand on or in what hurts
    pub x_haz: bool,
    /// `Grid.X_CARPET` (MCB_NO_CARPET): a carpet on a fence stands as high as the fence
    pub x_carpet: bool,
    /// `Nav.X_FPILLAR` (MCB_NO_FPILLAR): pillar up from the top of a fence or wall
    pub x_fpillar: bool,
    /// `Builder.MONITOR` (MCB_NO_MONITOR): the sampled "is there a way back to the chests" check (statistics only)
    pub monitor: bool,
    /// `Scaffolds.CAREFUL` (MCB_CAREFUL, off unless set): clean-up only from where the bot can walk away afterwards
    pub careful: bool,
    /// `MCB_NO_HELPER` not set: the trap check takes the helper block away in thought
    pub helper: bool,
}

static REV: OnceLock<Rev> = OnceLock::new();

pub const NAMES: [&str; 38] = ["f6b21f4", "2d9a193", "mend", "orphan", "close", "chain", "careful", "fewfloat", "escape", "askonce", "plankeep", "thoughtway", "repair", "ropefar", "excavate", "minefence", "lastbreak", "samefail", "weblate", "nearclean", "hungtower", "magmasneak", "nostrand", "dearbreak", "nostand", "walkway", "covertour", "qimprove", "q3c", "sl", "m0", "micro", "354607e3", "0387bc02", "1885a4b7", "127c323d", "79e6d2a4", "f47a472a"];

fn make(name: &str) -> Rev {
    // (the revisions after covertour have every flag of covertour; what they change is in sw.rs, by stage)
    let (stage, sname): (u8, &'static str) = match name { "qimprove" | "7dc6b91" => (1, "qimprove"), "q3c" | "28fdee8" => (2, "q3c"), "sl" | "a42b682" => (3, "sl"),
        "m0" | "7218257" => (4, "m0"), "micro" | "4f45fa8" | "dfdcf6c" => (5, "micro"),
        "354607e3" | "354607e" => (6, "354607e3"),
        "0387bc02" | "0387bc0" => (7, "0387bc02"),
        "1885a4b7" | "1885a4b" => (8, "1885a4b7"),
        "127c323d" | "127c323" | "e0fe6844" | "e0fe684" => (9, "127c323d"),
        "79e6d2a4" | "79e6d2a" | "b5449854" | "b544985" => (10, "79e6d2a4"),
        "f47a472a" | "f47a472" | "latest" => (11, "f47a472a"), _ => (0, "") };
    if stage > 0 {
        // (127c323d, switches e1957a2) the folded and removed switches are not read any more: their variables are ignored
        crate::sw::ENV_STAGE.store(stage, std::sync::atomic::Ordering::Relaxed);
        let mut r = make("covertour");
        crate::sw::ENV_STAGE.store(0, std::sync::atomic::Ordering::Relaxed);
        r.stage = stage; r.name = sname;
        // (127c323d, reach) Grid.HOPPER_FLOOR = Sw.env("MCB_HOPPERFLOOR") != null, on by default
        if stage >= 9 { r.hopper_floor = crate::sw::env_at("MCB_HOPPERFLOOR", stage).is_some(); }
        return r;
    }
    let es = crate::sw::ENV_STAGE.load(std::sync::atomic::Ordering::Relaxed);
    let on = |v: &str| crate::sw::var_at(v, es).is_none();
    match name {
        "f6b21f4" | "base" => Rev { name: "f6b21f4", stage: 0, a1: false, mend: false, orphan: false, close: false, chain: false, careful_join: false, few_float: false, escape: false, pf_heur: false, pf_tun: false, plan_keep: false, thought_way: false, own_down: false, repair: false, rope_far: false, excavate: false, mine_fence: false, last_break: false, same_fail: false, web_late: false, near_clean: false, hung_back: false, tower_serve: false, magma_sneak: false, no_strand: false, dear_break: false, no_stand: false, walk_way: false, cover_tour: false, hopper_floor: false, x_exit: false, x_rel: false, x_unstick: false, x_loop: false, x_keep: false, x_next: false, x_haz: false, x_carpet: false, x_fpillar: false, monitor: false, careful: false, helper: false },
        "2d9a193" | "a1" | "mend" | "orphan" | "close" | "chain" | "careful" | "fewfloat" | "escape" | "askonce" | "plankeep" | "thoughtway" | "repair" | "ropefar" | "excavate" | "minefence" | "lastbreak" | "samefail" | "weblate" | "nearclean" | "hungtower" | "magmasneak" | "nostrand" | "dearbreak" | "nostand" | "walkway" | "covertour" => Rev {
            name: match name { "2d9a193" | "a1" => "2d9a193", "mend" => "mend", "orphan" => "orphan", "close" => "close", "chain" => "chain", "careful" => "careful", "fewfloat" => "fewfloat", "escape" => "escape", "askonce" => "askonce", "plankeep" => "plankeep", "thoughtway" => "thoughtway", "repair" => "repair", "ropefar" => "ropefar", "excavate" => "excavate", "minefence" => "minefence", "lastbreak" => "lastbreak", "samefail" => "samefail", "weblate" => "weblate", "nearclean" => "nearclean", "hungtower" => "hungtower", "magmasneak" => "magmasneak", "nostrand" => "nostrand", "dearbreak" => "dearbreak", "nostand" => "nostand", "walkway" => "walkway", _ => "covertour" }, stage: 0, a1: true, mend: !(name == "2d9a193" || name == "a1"),
            chain: !matches!(name, "2d9a193" | "a1" | "mend" | "orphan" | "close"), careful_join: !matches!(name, "2d9a193" | "a1" | "mend" | "orphan" | "close" | "chain"), few_float: !matches!(name, "2d9a193" | "a1" | "mend" | "orphan" | "close" | "chain" | "careful"), escape: matches!(name, "escape" | "askonce" | "plankeep" | "thoughtway" | "repair" | "ropefar" | "excavate" | "minefence" | "lastbreak" | "samefail" | "weblate" | "nearclean" | "hungtower" | "magmasneak" | "nostrand" | "dearbreak" | "nostand" | "walkway" | "covertour" | "latest") && on("MCB_NO_ESCAPE") && on("MCB_FLOAT_CAREFUL"),
            pf_heur: matches!(name, "askonce" | "plankeep" | "thoughtway" | "repair" | "ropefar" | "excavate" | "minefence" | "lastbreak" | "samefail" | "weblate" | "nearclean" | "hungtower" | "magmasneak" | "nostrand" | "dearbreak" | "nostand" | "walkway" | "covertour" | "latest") && on("MCB_NO_PFHEUR"), pf_tun: matches!(name, "askonce" | "plankeep" | "thoughtway" | "repair" | "ropefar" | "excavate" | "minefence" | "lastbreak" | "samefail" | "weblate" | "nearclean" | "hungtower" | "magmasneak" | "nostrand" | "dearbreak" | "nostand" | "walkway" | "covertour" | "latest") && on("MCB_NO_PFTUN"), plan_keep: matches!(name, "plankeep" | "thoughtway" | "repair" | "ropefar" | "excavate" | "minefence" | "lastbreak" | "samefail" | "weblate" | "nearclean" | "hungtower" | "magmasneak" | "nostrand" | "dearbreak" | "nostand" | "walkway" | "covertour" | "latest") && on("MCB_NO_PLANKEEP"), thought_way: matches!(name, "thoughtway" | "repair" | "ropefar" | "excavate" | "minefence" | "lastbreak" | "samefail" | "weblate" | "nearclean" | "hungtower" | "magmasneak" | "nostrand" | "dearbreak" | "nostand" | "walkway" | "covertour" | "latest") && on("MCB_NO_THOUGHTWAY"), own_down: crate::sw::var_at("MCB_OWNDOWN", es).is_some(), repair: matches!(name, "repair" | "ropefar" | "excavate" | "minefence" | "lastbreak" | "samefail" | "weblate" | "nearclean" | "hungtower" | "magmasneak" | "nostrand" | "dearbreak" | "nostand" | "walkway" | "covertour" | "latest") && on("MCB_NO_REPAIR"), rope_far: matches!(name, "ropefar" | "excavate" | "minefence" | "lastbreak" | "samefail" | "weblate" | "nearclean" | "hungtower" | "magmasneak" | "nostrand" | "dearbreak" | "nostand" | "walkway" | "covertour" | "latest") && on("MCB_NO_ROPEFAR"), excavate: matches!(name, "excavate" | "minefence" | "lastbreak" | "samefail" | "weblate" | "nearclean" | "hungtower" | "magmasneak" | "nostrand" | "dearbreak" | "nostand" | "walkway" | "covertour" | "latest") && on("MCB_NO_EXCAVATE"), mine_fence: matches!(name, "minefence" | "lastbreak" | "samefail" | "weblate" | "nearclean" | "hungtower" | "magmasneak" | "nostrand" | "dearbreak" | "nostand" | "walkway" | "covertour" | "latest") && on("MCB_NO_MINEFENCE"), last_break: matches!(name, "lastbreak" | "samefail" | "weblate" | "nearclean" | "hungtower" | "magmasneak" | "nostrand" | "dearbreak" | "nostand" | "walkway" | "covertour" | "hopperfloor" | "latest") && on("MCB_NO_LASTBREAK"), hopper_floor: crate::sw::var_at("MCB_HOPPERFLOOR", es).is_some(), same_fail: matches!(name, "samefail" | "weblate" | "nearclean" | "hungtower" | "magmasneak" | "nostrand" | "dearbreak" | "nostand" | "walkway" | "covertour" | "latest") && on("MCB_NO_SAMEFAIL"), web_late: matches!(name, "weblate" | "nearclean" | "hungtower" | "magmasneak" | "nostrand" | "dearbreak" | "nostand" | "walkway" | "covertour" | "latest") && on("MCB_NO_WEBLATE"), near_clean: matches!(name, "nearclean" | "hungtower" | "magmasneak" | "nostrand" | "dearbreak" | "nostand" | "walkway" | "covertour" | "latest") && on("MCB_NO_NEARCLEAN"), hung_back: matches!(name, "hungtower" | "magmasneak" | "nostrand" | "dearbreak" | "nostand" | "walkway" | "covertour" | "latest") && on("MCB_NO_HUNG"), tower_serve: matches!(name, "hungtower" | "magmasneak" | "nostrand" | "dearbreak" | "nostand" | "walkway" | "covertour" | "latest") && on("MCB_NO_HUNGTOWER"), magma_sneak: matches!(name, "magmasneak" | "nostrand" | "dearbreak" | "nostand" | "walkway" | "covertour" | "latest") && on("MCB_NO_MAGMASNEAK"), no_strand: matches!(name, "nostrand" | "dearbreak" | "nostand" | "walkway" | "covertour" | "latest") && on("MCB_NO_NOSTRAND"), dear_break: matches!(name, "dearbreak" | "nostand" | "walkway" | "covertour" | "latest") && on("MCB_NO_DEARBREAK"), no_stand: matches!(name, "nostand" | "walkway" | "covertour" | "latest") && on("MCB_NO_NOSTAND"), walk_way: matches!(name, "walkway" | "covertour" | "latest") && on("MCB_NO_WALKWAY"), cover_tour: matches!(name, "covertour" | "latest") && on("MCB_NO_COVERTOUR"),
            orphan: !(name == "2d9a193" || name == "a1" || name == "mend"), close: !(name == "2d9a193" || name == "a1" || name == "mend" || name == "orphan"), x_exit: on("MCB_NO_EXIT"), x_rel: on("MCB_NO_REL"), x_unstick: on("MCB_NO_UNSTICK"), x_loop: on("MCB_NO_LOOP"), x_keep: on("MCB_NO_KEEP"), x_next: on("MCB_NO_NEXT"),
            x_haz: on("MCB_NO_HAZ"), x_carpet: on("MCB_NO_CARPET"), x_fpillar: on("MCB_NO_FPILLAR"), monitor: on("MCB_NO_MONITOR"), careful: if matches!(name, "2d9a193" | "a1" | "mend" | "orphan" | "close" | "chain") { !on("MCB_CAREFUL") } else { on("MCB_NO_CAREFUL") }, helper: on("MCB_NO_HELPER"),
        },
        o => { eprintln!("unknown revision {o} (known: {})", NAMES.join(", ")); std::process::exit(2) }
    }
}

/// Chooses the revision (once, before anything asks for it).
pub fn set(name: &str) { if REV.set(make(name)).is_err() { panic!("revision already chosen"); } }

#[inline]
pub fn rev() -> &'static Rev {
    REV.get_or_init(|| make(&std::env::var("MCSIM_REV").unwrap_or_else(|_| "latest".to_string())))
}
