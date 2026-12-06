//! The survival env (MCB Builder branch `survival`, round 1 = 7255be7): hard-mode survival on natural terrain, the
//! client mod's planner. Java: adapter/headless/src/mcb/headless/SurvivalRun.java (+ SurvivalSite, TerrainCache),
//! adapter/server/src/mcb/env/Env.java (bootSurvival). Docs: kit SURVIVAL-ENV.md.
//!
//! Split in two halves (two ports were written side by side; this is the seam between them):
//! - [`SurvSite::load`] (the world half): the terrain snapshot (`MCB_SURV_TERRAIN` .mcbterr, Java state ids) loaded
//!   into a `World` with absolute coordinates and no virtual flat ground, the build's floor from the median ground
//!   height, the supply hut planned / built / filled exactly as SurvivalRun.Hut, the grid bounds, the registered
//!   containers with their access spots, the bed, the bot's start spot, the reset snapshot.
//! - [`run`] (the bot half): Sim + kit, Grid read from the world, survey of the containers, builder segments with
//!   Rules.client, deaths / revive / pick-up / reset, the judge (GameSurvival), the survival columns.
#![allow(dead_code)]
use crate::world::{Stack, World};

/// A registered container (ClientRun.Container): a double chest and where the bot stands / looks to open it.
#[derive(Clone, Debug, Default)]
pub struct Container {
    pub pos: (i32, i32, i32),
    pub other: Option<(i32, i32, i32)>,
    /// access stand cell (ClientRun.findAccess: ax, ay, az) and the point looked at (px, py, pz)
    pub ax: i32, pub ay: i32, pub az: i32,
    pub px: f64, pub py: f64, pub pz: f64,
    pub reachable: bool,
}

/// SurvivalRun.Hut, as far as the run needs it after the hut is built.
#[derive(Clone, Debug, Default)]
pub struct Hut {
    pub side: String,
    pub floor_y: i32,
    pub chests: i32,
    pub min_x: i32, pub min_z: i32, pub max_x: i32, pub max_z: i32,
    pub stand_x: i32, pub stand_z: i32,
    pub bed_head: (i32, i32, i32), pub bed_foot: (i32, i32, i32),
    /// {a, b} of each double chest, in fill order (the last one is the kit chest, not registered)
    pub chest_pos: Vec<((i32, i32, i32), (i32, i32, i32))>,
}
impl Hut {
    pub fn contains(&self, x: i32, y: i32, z: i32) -> bool { x >= self.min_x && x <= self.max_x && z >= self.min_z && z <= self.max_z && y >= self.floor_y - 1 && y <= self.floor_y + 3 }
}

/// Everything SurvivalRun has set up when the bot joins (before `client = env.join(...)`).
pub struct SurvSite {
    pub wseed: i64,
    /// build origin (floor_y = oy)
    pub ox: i32, pub oy: i32, pub oz: i32,
    /// the grid: x0..x0+nx-1, y0..y0+ny-1, z0..z0+nz-1 (gx0, gy0, gz0, nx, ny, nz in SurvivalRun)
    pub gx0: i32, pub gy0: i32, pub gz0: i32, pub nx: i32, pub ny: i32, pub nz: i32,
    pub hut: Hut,
    pub containers: Vec<Container>,
    /// the world with the hut built and filled (chest contents in `World::containers`)
    pub world: World,
    /// the reset snapshot (Snapshot.take after the hut is built, before it is filled): box, cells
    pub snap0: (i32, i32, i32, i32, i32, i32, Vec<u16>),
    /// row columns known at setup
    pub relief: i32, pub holes: i32, pub terrain_in_box: i32, pub tree_in_box: i32, pub water_in_box: i32,
    /// what the hut's chests got (item, count), the exact bill + loose + scaffolding, for reset refills
    pub stacks: Vec<Stack>,
}

impl SurvSite {
    /// (world half) Loads a terrain snapshot and sets the site up as SurvivalRun does for this target.
    pub fn load(_terrain: &std::path::Path, _target: &crate::build::Target, _wseed: i64) -> Result<SurvSite, String> {
        Err("SurvSite::load: not written yet".into())
    }
}

/// The survival row columns (SurvivalRun.Outcome.cols), in order, as strings.
#[derive(Default, Clone, Debug)]
pub struct SurvCols(pub Vec<(String, String)>);

/// (bot half) Runs one build in the survival env on a loaded site.
pub fn run(_site: SurvSite, _target: &crate::build::Target, _tick_limit: i64, _verbose: bool, oracle: crate::oracle::Oracle) -> (crate::build::Outcome, SurvCols, crate::oracle::Oracle) {
    (crate::build::Outcome::default(), SurvCols::default(), oracle)
}
