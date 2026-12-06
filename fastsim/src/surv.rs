//! (survival env) fastsim's cheap survival version: the depot run plus cost terms read from the site's terrain.
//!
//! The Java survival env (MCB Builder branch `survival`, SurvivalRun) builds on natural terrain from a terrain snapshot
//! (`MCB_SURV_TERRAIN` .mcbterr files). fastsim does not model terrain, the hut, hunger or the night: it runs the build
//! in its depot world and adds cost terms for what the survival env adds, each computed from the snapshot exactly as
//! SurvivalRun computes its row columns (floor = median ground + 1; terrain / tree / fluid cells in the box; holes),
//! with weights fitted to Java survival rows (mobs off, the stage-A switch set; see fastsim/README.md, survival).
//! What it does NOT model: anything mob-related, water or swimming routes, the hut walk as a route, the client rules'
//! fall limits, material churn ("out of stock" from grass turning to dirt, sand falling into dips), snowfall.
use std::collections::HashMap;

pub struct Terr { pub x0: i32, pub y0: i32, pub z0: i32, pub nx: i32, pub ny: i32, pub nz: i32, pub ids: Vec<u32> }

impl Terr {
    pub fn load(path: &str) -> Result<Terr, String> {
        let raw = std::fs::read(path).map_err(|e| format!("{path}: {e}"))?;
        if raw.len() < 18 || raw[0] != 0x1f || raw[1] != 0x8b { return Err(format!("{path}: not gzip")); }
        // gzip header: 10 bytes (no FEXTRA / FNAME from Java's GZIPOutputStream); inflate() skips a 2-byte zlib header
        let flg = raw[3];
        let mut off = 10usize;
        if flg & 4 != 0 { let xlen = raw[off] as usize | (raw[off + 1] as usize) << 8; off += 2 + xlen; }
        if flg & 8 != 0 { while raw[off] != 0 { off += 1; } off += 1; }
        if flg & 16 != 0 { while raw[off] != 0 { off += 1; } off += 1; }
        if flg & 2 != 0 { off += 2; }
        let d = crate::mcb::inflate(&raw[off - 2..]);
        if &d[0..8] != b"MCBTERR1" { return Err(format!("{path}: not a terrain file")); }
        let rd = |i: usize| i32::from_be_bytes([d[8 + 4 * i], d[9 + 4 * i], d[10 + 4 * i], d[11 + 4 * i]]);
        let (x0, y0, z0, nx, ny, nz) = (rd(0), rd(1), rd(2), rd(3), rd(4), rd(5));
        let n = (nx * ny * nz) as usize;
        if d.len() < 32 + 4 * n { return Err(format!("{path}: short")); }
        let ids = (0..n).map(|i| rd(6 + i) as u32).collect();
        Ok(Terr { x0, y0, z0, nx, ny, nz, ids })
    }
    pub fn get(&self, x: i32, y: i32, z: i32) -> u32 {
        if x < self.x0 || z < self.z0 || x >= self.x0 + self.nx || z >= self.z0 + self.nz { return 0; }
        if y < self.y0 { return 1; }
        if y >= self.y0 + self.ny { return 0; }
        self.ids[(((y - self.y0) * self.nz + (z - self.z0)) * self.nx + (x - self.x0)) as usize]
    }
}

/// What SurvivalRun needs to know of a state: from the reference state table (`$MCB_WORK/reference/mc/states.tsv`).
pub struct Facts { pub air: Vec<bool>, pub fluid: Vec<bool>, pub leaves: Vec<bool>, pub log: Vec<bool>, pub skip_ground: Vec<bool>, pub nocol: Vec<bool> }

impl Facts {
    pub fn load(path: &str) -> Facts {
        let text = std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{path}: {e}"));
        let mut lines = text.lines();
        let h: Vec<&str> = lines.next().unwrap().split('\t').collect();
        let col = |n: &str| h.iter().position(|c| *c == n).unwrap_or_else(|| panic!("states.tsv: no column {n}"));
        let (ci, cb, ca, cf, cl, cn) = (col("id"), col("block"), col("air"), col("fluid"), col("leaves"), col("noCollision"));
        let mut f = Facts { air: vec![], fluid: vec![], leaves: vec![], log: vec![], skip_ground: vec![], nocol: vec![] };
        for l in lines {
            let v: Vec<&str> = l.split('\t').collect();
            let id: usize = v[ci].parse().unwrap();
            for vv in [&mut f.air, &mut f.fluid, &mut f.leaves, &mut f.log, &mut f.skip_ground, &mut f.nocol] { if vv.len() <= id { vv.resize(id + 1, false); } }
            let b = v[cb];
            // BlockTags.LOGS: logs, woods, stems, hyphae (stripped too), bamboo blocks are not logs
            let log = b.ends_with("_log") || b.ends_with("_wood") || b.ends_with("_stem") && !b.contains("mushroom") || b.ends_with("_hyphae");
            let fluid = v[cf] == "1";
            let nocol = v[cn] == "1";
            f.air[id] = v[ca] == "1"; f.fluid[id] = fluid; f.leaves[id] = v[cl] == "1"; f.log[id] = log; f.nocol[id] = nocol;
            // SurvivalRun.groundTop's skip set: air, leaves, logs, bamboo, cactus, huge mushroom blocks, no-collision non-fluids
            f.skip_ground[id] = f.air[id] || f.leaves[id] || log || b == "bamboo" || b == "cactus" || b == "mushroom_stem" || b == "brown_mushroom_block" || b == "red_mushroom_block" || (!fluid && nocol);
        }
        f
    }
}

/// The site terms of one build (SurvivalRun's own row columns, recomputed from the snapshot).
#[derive(Default, Clone, Debug)]
pub struct Terms { pub floor_y: i32, pub relief: i32, pub holes: i32, pub hole_depth: i32, pub terrain_in_box: i32, pub tree_in_box: i32, pub water_in_box: i32, pub clear: i32 }

pub fn ground_top(t: &Terr, f: &Facts, x: i32, z: i32) -> i32 {
    let mut y = t.y0 + t.ny - 1;
    while y > t.y0 { let s = t.get(x, y, z) as usize; if !f.skip_ground.get(s).copied().unwrap_or(false) { return y; } y -= 1; }
    y
}

/// `target(x, y, z)` = the build's state at box coordinates (0 = air).
pub fn terms(t: &Terr, f: &Facts, ox: i32, oz: i32, sx: i32, sy: i32, sz: i32, target: &dyn Fn(i32, i32, i32) -> u32) -> Terms {
    let mut g = Vec::with_capacity((sx * sz) as usize);
    for z in 0..sz { for x in 0..sx { g.push(ground_top(t, f, ox + x, oz + z)); } }
    let mut s = g.clone(); s.sort();
    let oy = s[s.len() / 2] + 1;
    let mut r = Terms { floor_y: oy, relief: s[s.len() - 1] - s[0], ..Default::default() };
    for &h in &g { if h < oy - 1 { r.holes += 1; r.hole_depth += oy - 1 - h; } }
    for y in oy..oy + sy { for z in 0..sz { for x in 0..sx {
        let id = t.get(ox + x, y, oz + z) as usize;
        if f.air.get(id).copied().unwrap_or(true) { continue; }
        if f.fluid[id] { r.water_in_box += 1; }
        else if f.log[id] || f.leaves[id] { r.tree_in_box += 1; if target(x, y - oy, z) as usize != id { r.clear += 1; } }
        else if !f.nocol[id] { r.terrain_in_box += 1; if target(x, y - oy, z) as usize != id { r.clear += 1; } }
    } } }
    r
}

/// The fitted survival model: predicted survival ticks = base + k_depot * depot ticks + per-term weights.
/// Weights: fitted by least squares on Java survival rows (fastsim/README.md "Survival"); `--surv-cost name=v` overrides.
#[derive(Clone, Debug)]
pub struct Model { pub base: f64, pub k_depot: f64, pub w_clear: f64, pub w_tree: f64, pub w_holes: f64, pub w_hole_depth: f64, pub w_water: f64, pub w_relief: f64 }
impl Default for Model {
    fn default() -> Model { Model { base: 0.0, k_depot: 1.0, w_clear: 0.0, w_tree: 0.0, w_holes: 0.0, w_hole_depth: 0.0, w_water: 0.0, w_relief: 0.0 } }
}
impl Model {
    /// The weights fitted to the Java rows: j0a (43 smallest dev130 builds, wseed 1000, mobs off, stage-A switches),
    /// log-space least squares with non-negative weights (/work/tools/fitfs.py): geo 1.07, sd(log) 0.40, leave-one-out
    /// geo 1.09 sd 0.45. The depot run scaled alone does almost as well (sd 0.44): most of the survival cost is a
    /// factor ~3 on the whole build (the client rules, the hut walks, the survey), not the terrain terms.
    pub fn fitted() -> Model { Model { base: 0.0, k_depot: 2.989, w_clear: 7.658, w_tree: 0.0, w_holes: 0.0, w_hole_depth: 1.863, w_water: 0.0, w_relief: 0.0 } }
    /// Verdict terms: none yet (the depot verdict stands).
    pub fn passes(&self, _t: &Terms) -> bool { true }
    pub fn set(&mut self, k: &str, v: f64) {
        match k { "base" => self.base = v, "k_depot" => self.k_depot = v, "clear" => self.w_clear = v, "tree" => self.w_tree = v, "holes" => self.w_holes = v,
            "hole_depth" => self.w_hole_depth = v, "water" => self.w_water = v, "relief" => self.w_relief = v, _ => panic!("unknown survival cost {k}") }
    }
    pub fn ticks(&self, depot: f64, t: &Terms) -> f64 {
        self.base + self.k_depot * depot + self.w_clear * t.clear as f64 + self.w_tree * t.tree_in_box as f64 + self.w_holes * t.holes as f64
            + self.w_hole_depth * t.hole_depth as f64 + self.w_water * t.water_in_box as f64 + self.w_relief * t.relief as f64
    }
}

/// `index.tsv` (build, wseed, file, ...) -> terrain file per build, for one world seed.
pub fn index(path: &str, wseed: &str) -> HashMap<String, String> {
    let dir = std::path::Path::new(path).parent().map(|p| p.to_string_lossy().to_string()).unwrap_or_default();
    let mut m = HashMap::new();
    for l in std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{path}: {e}")).lines().skip(1) {
        let v: Vec<&str> = l.split('\t').collect();
        if v.len() >= 3 && v[1] == wseed { m.insert(v[0].to_string(), format!("{dir}/{}", v[2])); }
    }
    m
}
