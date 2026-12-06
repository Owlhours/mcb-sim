//! State facts the survival round's bot reads (StateInfo.lava / water / tool, set by BlockFacts at 7255be7), and the
//! two switches that change the planner's state tables (BlockFacts.LAVA_GUARD, SNOW_GUARD: `guard_walk`, `guard_hazard`).
use crate::tables::*;

fn table<T: Copy + Default>(f: impl Fn(u16) -> T) -> Vec<T> { (0..t().n).map(|s| f(s as u16)).collect() }

/// StateInfo.lava: lava, source or flowing.
pub fn lava(s: u16) -> bool {
    static V: std::sync::OnceLock<Vec<bool>> = std::sync::OnceLock::new();
    V.get_or_init(|| table(|s| crate::is_blk!(s, "lava")))[s as usize]
}

/// StateInfo.water: water one can swim in - fluid (water, bubble columns, kelp, seagrass), water's fluid state, no collision.
pub fn water(s: u16) -> bool {
    static V: std::sync::OnceLock<Vec<bool>> = std::sync::OnceLock::new();
    V.get_or_init(|| table(|s| { let tb = t(); tb.fluid[s as usize] && !crate::is_blk!(s, "lava") && tb.no_collision[s as usize] }))[s as usize]
}

/// StateInfo.tool: which kit tool breaks the state fastest - 0 none, 1 pickaxe, 2 axe, 3 shovel, 4 hoe, 5 shears.
pub fn tool(s: u16) -> u8 {
    static V: std::sync::OnceLock<Vec<u8>> = std::sync::OnceLock::new();
    V.get_or_init(|| {
        let tb = t();
        let tag = |n: &str, s: u16| tb.block_tags.get(n).map(|v| v[tb.block[s as usize] as usize]).unwrap_or(false);
        table(|s| if tag("mineable/pickaxe", s) { 1 } else if tag("mineable/axe", s) { 2 } else if tag("mineable/shovel", s) { 3 } else if tag("mineable/hoe", s) { 4 }
            else if tag("leaves", s) || tag("wool", s) || crate::is_blk!(s, "cobweb") || crate::is_blk!(s, "vine") { 5 } else { 0 })
    })[s as usize]
}

/// BlockFacts: (LAVAGUARD) lava is never walked through, fallen through or stood next to; (SNOWGUARD) powder snow is
/// never walked into. Both make the state not walk-through and a hazard (`wt`, `haz`).
pub fn guarded(s: u16) -> bool {
    let sw = crate::sw::sw();
    (sw.lava_guard && crate::is_blk!(s, "lava")) || (sw.snow_guard && crate::is_blk!(s, "powder_snow"))
}

/// StateInfo.walkThrough as the planner reads it: the table's, less what LAVAGUARD / SNOWGUARD take away (`guarded`).
/// (Built on first use, after the revision is chosen; the table itself is the game's and stays as it is.)
pub fn wt() -> &'static [bool] {
    static V: std::sync::OnceLock<Vec<bool>> = std::sync::OnceLock::new();
    V.get_or_init(|| table(|s| t().walk_through[s as usize] && !guarded(s)))
}

/// StateInfo.hazard as the planner reads it: the table's, and what LAVAGUARD / SNOWGUARD add (`guarded`).
pub fn haz(s: u16) -> bool {
    static V: std::sync::OnceLock<Vec<bool>> = std::sync::OnceLock::new();
    V.get_or_init(|| table(|s| hazard(s) || guarded(s)))[s as usize]
}

/// StateInfo.powder (8322467): powder snow (SNOWGUARD / SNOWDIG).
pub fn powder(s: u16) -> bool { crate::is_blk!(s, "powder_snow") }

/// StateInfo.ice: ice (the block), as BlockFacts sets it.
pub fn ice(s: u16) -> bool { crate::is_blk!(s, "ice") }

/// (FLOOD_SEAL) Nav.wadeDeep: water in the feet cell too deep to jump out of - every `water` state but flowing levels
/// 5-7 (Java tests the state's name for "level=5/6/7": a falling state is level 8-15, so it counts as deep).
pub fn wade_deep(s: u16) -> bool {
    static V: std::sync::OnceLock<Vec<bool>> = std::sync::OnceLock::new();
    V.get_or_init(|| table(|s| water(s) && !{ let n = t().name(s); n.contains("level=5") || n.contains("level=6") || n.contains("level=7") }))[s as usize]
}
