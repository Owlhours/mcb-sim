//! What the world the bot builds in is like, where that changes what the planner does (the Java version's `Rules`).
//! The defaults (`Rules::headless`) describe the depot world every existing revision was measured in: fall damage off,
//! nothing but the build and its supply chests in the site, a world that changes only when the bot is told so - with
//! them every path below is the one the simulator always took. `Rules::client` describes the client mod's world (the
//! survival env runs the bot with it): fall damage on, the owner's blocks around the build, the world re-read.
use super::nav::NO_FALL_LIMIT;

#[derive(Clone, Copy, Debug)]
pub struct Rules {
    /// Fall damage is on: planned drops are capped at `max_fall16`, and a block that carries the bot over a harmful
    /// drop is not broken (`Bot::dangerous_break`).
    pub fall_damage: bool,
    /// The furthest planned drop, in sixteenths of a block (`NO_FALL_LIMIT` when fall damage is off).
    pub max_fall16: i32,
    /// Nothing outside the build box is ever broken, except the bot's own temporary blocks; supply containers never
    /// (`Bot::may_break`).
    pub own_blocks_only: bool,
    /// The bot's picture of the site is refreshed from the client's world: the cells of every chunk that arrives, and
    /// every 128 ticks the cells around the bot (`Bot::refresh_from_world`).
    pub read_world: bool,
    /// The jump out of the top of a scaffolding column is timed (`Bot::climb`, `near_touch`). MCB_NO_CLIMBSIM turns it off.
    pub timed_climb: bool,
}

impl Default for Rules { fn default() -> Self { Rules::headless() } }

impl Rules {
    /// The headless runs' and the singleplayer mod's world.
    pub fn headless() -> Rules { Rules { fall_damage: false, max_fall16: NO_FALL_LIMIT, own_blocks_only: false, read_world: false, timed_climb: false } }

    /// The client mod's world, with planned drops capped at `max_fall16` sixteenths of a block.
    pub fn client(max_fall16: i32) -> Rules { Rules { fall_damage: true, max_fall16, own_blocks_only: true, read_world: true, timed_climb: true } }
}
