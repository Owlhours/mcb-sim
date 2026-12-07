package mcb.bot;

import mcb.build.ItemInfo;
import mcb.game.Hit;
import mcb.game.Vec3;
import it.unimi.dsi.fastutil.ints.IntArrayList;
import it.unimi.dsi.fastutil.ints.IntOpenHashSet;
import java.util.ArrayList;
import java.util.BitSet;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.TreeMap;
import mcb.build.Site;
import mcb.build.StateInfo;
import mcb.game.Client;
import mcb.game.Oracle;

/**
 * Putting a block into a cell from where the bot stands: choosing the click, checking it against the game's own
 * rules, further clicks (second slab half, opening a trapdoor, filling a pot), helper blocks for cells with
 * nothing to click on.
 */
abstract class Placing extends Moves {
    Placing(Client c, Grid g, Site site, Oracle oracle, Rules rules) { super(c, g, site, oracle, rules); }

    /** Does clicking the given face of a neighbour ever give the wanted state? */
    boolean faceWorks(Spec sp, int face) { return faceWorks(sp, face, Integer.MIN_VALUE, 0, 0); }
    /** (GATE_PLACE: for the cell (x,y,z); x = MIN_VALUE: no cell) */
    boolean faceWorks(Spec sp, int face, int x, int y, int z) {
        if (sp.table == null) return true;
        int want = StateInfo.loose[sp.first];
        int from = Oracle.index(face, 0, 0, 0, false), to = Oracle.index(face, 3, Oracle.NYAW - 1, Oracle.NPITCH - 1, true);
        for (int k = from; k <= to; k++) { int e = sp.table[k]; if (e != 0 && StateInfo.loose[e] == want && gateOk(e, sp.first, x, y, z)) return true; }
        return false;
    }

    /**
     * Puts a scaffold block into an empty neighbouring cell of (x,y,z) whose face would let the wanted block be
     * placed. Returns that cell's index, or -1. Blocks that must rest on something real are not given a helper.
     */
    int placeHelper(int x, int y, int z, Spec sp) {
        if (!haveScaffold || count(scaffoldItem) == 0 || !oracle.floats(sp.first)) return -1;
        Spec ss = spec(scaffoldState);
        helperBase = -1;
        boolean direct = false;
        for (int d = 0; d < 6; d++) {
            if ((helperSkip & (1 << d)) != 0) continue;   // (that side has had its helper: see doCell)
            int nx = x + DX[d], ny = y + DY[d], nz = z + DZ[d];
            if (!g.in(nx, ny, nz) || ny < g.oy || g.get(nx, ny, nz) != 0 || !scaffoldOk(nx, ny, nz)) continue;
            if (!faceWorks(sp, OPP[d], x, y, z)) continue;
            // the helper itself needs something to be placed against
            boolean anchored = false;
            for (int e = 0; e < 6 && !anchored; e++) {
                int ax = nx + DX[e], ay = ny + DY[e], az = nz + DZ[e];
                if (ax == x && ay == y && az == z) continue;
                int w = g.get(ax, ay, az);
                anchored = w != 0 && !StateInfo.replaceable[w] && Ray.hasOutline(w);
            }
            if (!anchored) continue;
            direct = true;
            if (attempt(nx, ny, nz, scaffoldState, ss, false) == PLACED) {
                addScaffold(nx, ny, nz);
                helperDir = d;
                return g.idx(nx, ny, nz);
            }
        }
        // (Only once everything else stands: before that, most such cells get a neighbour in time, and trying this
        // for each of them changed the course of three builds in four.)
        helperDir = -1;
        if (direct || !(mainDone || helperChainNow) || count(scaffoldItem) < 2 || (!mainDone && hasPistons())) return -1;   // (in machines only once everything else stands: before that a block too many sets them off)
        // Nothing beside the cell that a helper could be put against (a log that must stand upright, out on a
        // branch with nothing under or over it): a second helper, one step further, to carry the first.
        int tries = 0;
        for (int d = 0; d < 6 && tries < 3; d++) {
            int nx = x + DX[d], ny = y + DY[d], nz = z + DZ[d];
            if (!g.in(nx, ny, nz) || ny < g.oy || g.get(nx, ny, nz) != 0 || !scaffoldOk(nx, ny, nz) || !faceWorks(sp, OPP[d], x, y, z)) continue;
            for (int e = 0; e < 6 && tries < 3; e++) {
                int bx = nx + DX[e], by = ny + DY[e], bz = nz + DZ[e];
                if ((bx == x && by == y && bz == z) || !g.in(bx, by, bz) || by < g.oy || g.get(bx, by, bz) != 0 || !scaffoldOk(bx, by, bz)) continue;
                boolean anchored = false;
                for (int f = 0; f < 6 && !anchored; f++) {
                    int ax = bx + DX[f], ay = by + DY[f], az = bz + DZ[f];
                    if ((ax == x && ay == y && az == z) || (ax == nx && ay == ny && az == nz)) continue;
                    int w = g.get(ax, ay, az);
                    anchored = w != 0 && !StateInfo.replaceable[w] && Ray.hasOutline(w);
                }
                if (!anchored) continue;
                tries++;
                if (attempt(bx, by, bz, scaffoldState, ss, false) != PLACED) continue;
                addScaffold(bx, by, bz);
                if (attempt(nx, ny, nz, scaffoldState, ss, false) == PLACED) {
                    addScaffold(nx, ny, nz);
                    helperBase = g.idx(bx, by, bz);
                    return g.idx(nx, ny, nz);
                }
                mustRemove = true;
                try { removeScaffold(g.idx(bx, by, bz)); } finally { mustRemove = false; }
            }
        }
        return -1;
    }

    /** Is this state one of the bot's own temporary pieces (a loose block, scaffolding)? */
    boolean isTempState(int want) {
        if (StateInfo.scaffolding[want]) return true;
        if (StateInfo.loose[want] == StateInfo.loose[scaffoldState]) return true;
        for (int ls : looseStates) if (StateInfo.loose[ls] == StateInfo.loose[want]) return true;
        return false;
    }

    private static final double[][] AIR_PTS = {{0.5, 0.5, 0.5}, {0.1, 0.5, 0.5}, {0.9, 0.5, 0.5}, {0.5, 0.1, 0.5}, {0.5, 0.9, 0.5}, {0.5, 0.5, 0.1}, {0.5, 0.5, 0.9}};
    private static final int[] AIR_FACES = {1, 0, 2, 3, 4, 5};

    /** (cheat ladder: air-scaf-only / air-target-only / air) The block goes into the empty cell with no face to click:
     *  the cell must be within reach (nearest point), able to take the state where it is (the game's own rules, asked
     *  with the click that would do it), not hold the bot's body, and - without the sight cheat - in view. */
    @Override protected boolean airClick(int x, int y, int z, int want, double ex, double ey, double ez, boolean sneak, Click out) {
        boolean temp = isTempState(want);
        if (temp ? !Cheat.AIR_SCAF : !Cheat.AIR_TARGET) return false;
        if (!g.in(x, y, z) || y < g.oy) return false;
        int w = g.get(x, y, z);
        if (w != 0 && !StateInfo.replaceable[w]) return false;
        int fx = (int) Math.floor(ex), fz = (int) Math.floor(ez), fy = (int) Math.floor(ey - 1.62 + 0.001);
        if (x == fx && z == fz && (y == fy || y == fy + 1)) return false;   // (the bot's own body is there)
        double qx = Math.max(x, Math.min(x + 1, ex)), qy = Math.max(y, Math.min(y + 1, ey)), qz = Math.max(z, Math.min(z + 1, ez));
        double dist = Math.sqrt((qx - ex) * (qx - ex) + (qy - ey) * (qy - ey) + (qz - ez) * (qz - ez));
        if (dist > reach - 0.05) return false;
        if (!Cheat.SIGHT) {
            boolean vis = false;
            for (double[] pt : AIR_PTS) {
                double px = x + pt[0], py = y + pt[1], pz = z + pt[2];
                double len = Math.sqrt((px - ex) * (px - ex) + (py - ey) * (py - ey) + (pz - ez) * (pz - ez));
                if (len < 1e-6 || len > reach) continue;
                if (!ray.cast(g, ex, ey, ez, px, py, pz, len - 0.01)) { vis = true; break; }
            }
            if (!vis) return false;
        }
        double dx = x + 0.5 - ex, dy = y + 0.5 - ey, dz = z + 0.5 - ez, hd = Math.sqrt(dx * dx + dz * dz);
        float yaw = hd < 1e-6 ? 0f : yawTo(dx, dz);
        float pitch = (float) -Math.toDegrees(Math.atan2(dy, hd));
        int it = StateInfo.item[want];
        int wantCanon = StateInfo.loose[want];
        for (int face : AIR_FACES) {
            if (!oracle.floats(want)) {   // (a block that needs something to stand on: not on the bot's own scaffolding, and the game says whether it can)
                int bx = x + DX[OPP[face]], by = y + DY[OPP[face]], bz = z + DZ[OPP[face]];
                if (g.in(bx, by, bz) && scaffold.contains(g.idx(bx, by, bz))) continue;
            }
            Hit h = new Hit(x + 0.5, y + 0.5, z + 0.5, face, x, y, z, false);
            int pred = oracle.predict(it, h, yaw, pitch, sneak);
            if (pred == 0 || StateInfo.loose[pred] != wantCanon || oracle.placedX != x || oracle.placedY != y || oracle.placedZ != z) continue;
            out.nx = x; out.ny = y; out.nz = z; out.face = face; out.ax = x + 0.5; out.ay = y + 0.5; out.az = z + 0.5; out.yaw = yaw; out.pitch = pitch;
            out.air = true; out.forced = false;
            return true;
        }
        return false;
    }

    @Override protected boolean exactClick(int x, int y, int z, int want, int nx, int ny, int nz, int face, double ax, double ay, double az, float yaw, float pitch, boolean sneak) {
        int it = StateInfo.item[want];
        if (it == ItemInfo.AIR) return true;
        // (a block that is only imagined there - a column still to be put up - cannot be asked about: the table has to do)
        int believed = g.get(nx, ny, nz);
        if (believed == 0 || c.blockAt(nx, ny, nz) != believed) return true;
        Hit hit = new Hit(ax, ay, az, face, nx, ny, nz, false);
        int pred = oracle.predict(it, hit, yaw, pitch, sneak);
        return pred != 0 && StateInfo.loose[pred] == StateInfo.loose[want] && gateOk(pred, want, x, y, z) && oracle.placedX == x && oracle.placedY == y && oracle.placedZ == z;
    }

    boolean placeFromHere(int x, int y, int z, int t, Spec sp) {
        if (sealsIn(x, y, z, sp.first)) { sealRefused = true; if (watched(x, y, z)) log("WATCH placeFromHere: would shut the bot in"); return false; }
        if (rescueTowers(x, y, z, sp.first)) { if (watched(x, y, z)) log("WATCH placeFromHere: columns rescued first"); return false; }
        if (watched(x, y, z)) log("WATCH placeFromHere from " + rel(cx(), cy(), cz()) + " sneaking=" + c.sneaking() + " leaning=" + leaning);
        if (!c.onGround() || (hspeed() > 0.003 && !(OM_NOSETTLE && !leaning && !holdSneak && !c.sneaking()))) settle();
        // get the item into the hand first: fetching it from the inventory screen lets go of all keys
        if (!hold(sp.item, !leaning && !c.sneaking())) return false;
        if (tryPlace(x, y, z, t, sp)) return true;
        if (leaning || c.sneaking()) return false;
        // against blocks that react to a click (chests, doors ...) one has to sneak; that also lowers the eyes
        boolean wanted = false;
        for (int d = 0; d < 6 && !wanted; d++) wanted = StateInfo.interactive[g.get(x + DX[d], y + DY[d], z + DZ[d])];
        if (!wanted || onTower()) return false;   // (sneaking on scaffolding means sinking through it)
        if (SNEAK_CHECK && !sneakClickable(x, y, z, sp)) { sneaksSaved++; return false; }
        boolean pre = SNEAK_AUDIT && sneakClickable(x, y, z, sp);
        c.keys(false, false, false, false, false, true, false);
        tick(); tick();
        boolean ok = tryPlace(x, y, z, t, sp);
        if (SNEAK_AUDIT) { if (ok && !pre) { sneakMissed++; var e2 = c.eye(); log("SNEAKAUDIT missed " + rel(x, y, z) + " eye " + String.format("%.3f,%.3f,%.3f", e2.x - g.ox, e2.y - g.oy, e2.z - g.oz)); } else if (ok) sneakHit++; else sneakFail++;
            long n = sneakMissed + sneakHit + sneakFail; if ((n & 255) == 0 || (ok && !pre)) System.out.println("SNEAKAUDIT n=" + n + " hit=" + sneakHit + " fail=" + sneakFail + " missed=" + sneakMissed + (ok && !pre ? " at " + rel(x, y, z) : "")); }
        c.releaseKeys();
        tick();
        return ok;
    }

    /** SNEAK_CHECK (MCB_SNEAKCHECK turns it on): before sneaking for a second try (3 ticks), the faces tryPlace would
     *  look at are looked at from the sneaking eyes (0.35 lower, the bot does not move): with none in reach and view,
     *  the sneaking try cannot place either. In a build full of hoppers and chests every cell of a sweep that failed
     *  standing cost those 3 ticks (3aa40858: about a third of its ticks). */
    static final boolean SNEAK_CHECK = System.getenv("MCB_SNEAKCHECK") != null;
    public long sneaksSaved;
    /** (measuring) MCB_SNEAK_AUDIT: sneaking tries as before, counted against what sneakClickable said beforehand. */
    static final boolean SNEAK_AUDIT = System.getenv("MCB_SNEAK_AUDIT") != null;
    public long sneakMissed, sneakHit, sneakFail;
    boolean sneakClickable(int x, int y, int z, Spec sp) {
        var e = c.eye();
        boolean needsSupport = !oracle.floats(sp.first);
        for (int d = 0; d < 6; d++) {
            if (needsSupport && g.in(x + DX[d], y + DY[d], z + DZ[d]) && scaffold.contains(g.idx(x + DX[d], y + DY[d], z + DZ[d]))) continue;
            if (findClick(x, y, z, sp.first, sp.table, e.x, e.y - 0.35, e.z, true, 1 << d, click)) return true;
        }
        return false;
    }

    boolean tryPlace(int x, int y, int z, int t, Spec sp) {
        var e = c.eye();
        boolean sneak = c.sneaking();
        boolean needsSupport = !oracle.floats(sp.first);
        for (int d = 0; d < 6; d++) {
            // something that has to sit on or hang from a block must not be put on scaffolding: it would fall off with it
            if (needsSupport && g.in(x + DX[d], y + DY[d], z + DZ[d]) && scaffold.contains(g.idx(x + DX[d], y + DY[d], z + DZ[d]))) continue;
            if (!findClick(x, y, z, sp.first, sp.table, e.x, e.y, e.z, sneak, 1 << d, click)) continue;
            if (!hold(sp.item, !leaning && !sneak)) return false;
            // what would really happen? (the bot's picture can be off for odd shapes; the rules decide)
            boolean force = click.air || click.forced;   // (cheat ladder: a click at the cell itself, or through a wall)
            Hit hit = force ? new Hit(click.ax, click.ay, click.az, click.face, click.nx, click.ny, click.nz, false) : oracle.pick(c, click.yaw, click.pitch);
            if (hit == null || hit.x != click.nx || hit.y != click.ny || hit.z != click.nz
                || hit.face != click.face) {
                if (verbose && (tryLogs++ < 40 || watched(x, y, z))) log("tryPlace " + rel(x, y, z) + ": aimed at " + rel(click.nx, click.ny, click.nz) + " face " + click.face + " but the crosshair is on " + (hit == null ? "nothing" : rel(hit.x, hit.y, hit.z) + " face " + hit.faceName()));
                continue;
            }
            int pred = oracle.predict(sp.item, hit, click.yaw, click.pitch, sneak);
            if (pred == 0 || (StateInfo.loose[pred] != StateInfo.loose[sp.first] && !shootFor(pred, sp.first)) || !gateOk(pred, sp.first, x, y, z) || oracle.placedX != x || oracle.placedY != y || oracle.placedZ != z) {
                if (verbose && (tryLogs++ < 40 || watched(x, y, z))) log("tryPlace " + rel(x, y, z) + ": click on " + rel(click.nx, click.ny, click.nz) + " face " + click.face + " would give " + StateInfo.name(pred) + " at " + rel(oracle.placedX, oracle.placedY, oracle.placedZ) + ", wanted " + StateInfo.name(sp.first) + " yaw=" + click.yaw + " pitch=" + click.pitch + " sneak=" + sneak);
                continue;
            }
            if (sp.chest && StateInfo.canon[pred] != StateInfo.canon[chestWant(x, y, z, t)]) continue;
            c.look(click.yaw, click.pitch);
            if (force && ANYFACE && !click.air) anyfaceClicks++;
            if (force) { c.forceHit(hit); if (ANYFACE && !click.air) { } else if (click.air) { if (isTempState(sp.first)) Cheat.airScaf++; else Cheat.airTarget++; } else Cheat.sightClicks++; }
            c.clickUse();
            if (sneak) c.sneak(true);
            tick();
            int now = g.get(x, y, z);
            if (now == 0) { failedClicks++; continue; }
            placed++;
            if (!sameKind(now, t) && StateInfo.loose[now] != StateInfo.loose[sp.first] && !shootFor(now, t)) {
                // not what was meant to go here (should not happen): take it out again
                misplaced++;
                log("MISPLACED " + StateInfo.name(now) + " in " + rel(x, y, z) + " wanted " + StateInfo.name(t) + " held=" + heldItem() + " predicted=" + StateInfo.name(pred));
                var e2 = c.eye();
                if (findBreak(x, y, z, e2.x, e2.y, e2.z, click)) breakBlock(x, y, z, click.ax, click.ay, click.az, 400);
                return false;
            }
            if (sp.multi && !matches(now, t)) topUp(x, y, z, t, sp);
            if (sp.content != ItemInfo.NONE) fillPot(x, y, z, t, sp);
            if (!matches(g.get(x, y, z), t) && StateInfo.loose[g.get(x, y, z)] == StateInfo.loose[t]) adjust(x, y, z, t);
            return true;   // (a block is there; if it is not finished yet, doCell comes back to it)
        }
        return false;
    }

    /** Uses the plant on the empty pot just placed. */
    void fillPot(int x, int y, int z, int t, Spec sp) {
        if (verbose) log("fillPot " + rel(x, y, z) + " have " + count(sp.content) + " of " + sp.content + " now=" + StateInfo.name(g.get(x, y, z)));
        if (matches(g.get(x, y, z), t) || count(sp.content) == 0) return;
        boolean wasSneak = c.sneaking();
        if (!hold(sp.content)) return;
        if (c.sneaking()) { c.releaseKeys(); tick(); tick(); }
        for (int attempt = 0; attempt < 3 && !matches(g.get(x, y, z), t); attempt++) {
            if (!c.onGround()) settle();
            if (!aimAtBlock(x, y, z)) {
                // not in view from here: somewhere it is
                if (leaning) break;
                Stance st = planStance(x, y, z, null, true);
                if (st == null || !goTo(st)) break;
                if (!hold(sp.content) || !aimAtBlock(x, y, z)) { badStand.add(g.idx(st.x, st.y, st.z)); continue; }
            }
            c.clickUse();
            tick();
            if (verbose) log("fillPot clicked; now=" + StateInfo.name(g.get(x, y, z)) + " hit=" + (c.lastHit() == null ? null : c.lastHit().pos()));
        }
        if (wasSneak) { c.keys(false, false, false, false, false, true, false); tick(); tick(); }
    }

    /**
     * Turns the view to some point of block (x,y,z) that the crosshair really rests on from where the bot stands
     * (asked of the game itself: thin shapes are easily hidden behind their neighbours). False if there is none in reach.
     */
    boolean aimAtBlock(int x, int y, int z) {
        int s = g.get(x, y, z);
        if (s == 0) return false;
        float[] b = Ray.outline(s);
        var e = c.eye();
        // ANYFACE: a use-click (a door, a repeater, a pot ...) needs the block in reach, not in view: the point of its
        // first box nearest the eye, sent as a forced hit with the next click (not for gates that must face a way)
        if (ANYFACE && aimDirs == 0xF && b.length >= 6) {
            double px = Math.max(x + b[0] + 0.01, Math.min(x + b[3] - 0.01, e.x)), py = Math.max(y + b[1] + 0.01, Math.min(y + b[4] - 0.01, e.y)), pz = Math.max(z + b[2] + 0.01, Math.min(z + b[5] - 0.01, e.z));
            double dx = px - e.x, dy = py - e.y, dz = pz - e.z, dist = Math.sqrt(dx * dx + dy * dy + dz * dz), hd = Math.sqrt(dx * dx + dz * dz);
            if (dist <= 4.45) {
                float yaw = hd < 1e-6 ? c.yaw() : yawTo(dx, dz), pitch = dist < 1e-6 ? c.pitch() : (float) -Math.toDegrees(Math.atan2(dy, hd));
                c.look(yaw, pitch);
                Hit h = forcedBreakHit(x, y, z, px, py, pz);
                c.forceHit(h);
                anyfaceUses++;
                return true;
            }
        }
        for (int k = 0; k < b.length; k += 6) {
            double x0 = x + b[k], y0 = y + b[k + 1], z0 = z + b[k + 2], x1 = x + b[k + 3], y1 = y + b[k + 4], z1 = z + b[k + 5];
            double mx = (x0 + x1) / 2, my = (y0 + y1) / 2, mz = (z0 + z1) / 2;
            double[][] pts = {{mx, my, mz}, {mx, y1 - 0.01, mz}, {mx, y0 + 0.01, mz}, {x0 + 0.01, my, mz}, {x1 - 0.01, my, mz}, {mx, my, z0 + 0.01}, {mx, my, z1 - 0.01},
                {x0 + 0.1, my, z0 + 0.1}, {x1 - 0.1, my, z0 + 0.1}, {x0 + 0.1, my, z1 - 0.1}, {x1 - 0.1, my, z1 - 0.1}};
            for (double[] pt : pts) {
                double dx = pt[0] - e.x, dy = pt[1] - e.y, dz = pt[2] - e.z;
                double dist = Math.sqrt(dx * dx + dy * dy + dz * dz), hd = Math.sqrt(dx * dx + dz * dz);
                if (dist > 4.45 || dist < 1e-6) continue;
                float yaw = hd < 1e-6 ? c.yaw() : yawTo(dx, dz), pitch = (float) -Math.toDegrees(Math.atan2(dy, hd));
                if (aimDirs != 0xF && !yawOk(yaw)) continue;
                Hit hit = oracle.pick(c, yaw, pitch);
                if (hit != null && hit.x == x && hit.y == y && hit.z == z) { c.look(yaw, pitch); return true; }
            }
        }
        // GATE_FACE: points lined up with an allowed direction, at the eye's own x (or z) where the box allows it
        if (aimDirs != 0xF) for (int k = 0; k < b.length; k += 6) {
            double x0 = x + b[k], y0 = y + b[k + 1], z0 = z + b[k + 2], x1 = x + b[k + 3], y1 = y + b[k + 4], z1 = z + b[k + 5];
            for (int d = 0; d < 4; d++) {
                if ((aimDirs >> d & 1) == 0) continue;
                // (2D values: 0 south +z, 1 west -x, 2 north -z, 3 east +x)
                int sx = d == 3 ? 1 : d == 1 ? -1 : 0, sz = d == 0 ? 1 : d == 2 ? -1 : 0;
                double px, pz;
                if (sx != 0) {
                    pz = Math.max(z0 + 0.01, Math.min(z1 - 0.01, e.z));
                    px = sx > 0 ? (x0 > e.x ? x0 + 0.005 : x1 - 0.005) : (x1 < e.x ? x1 - 0.005 : x0 + 0.005);
                } else {
                    px = Math.max(x0 + 0.01, Math.min(x1 - 0.01, e.x));
                    pz = sz > 0 ? (z0 > e.z ? z0 + 0.005 : z1 - 0.005) : (z1 < e.z ? z1 - 0.005 : z0 + 0.005);
                }
                for (double py : new double[] {(y0 + y1) / 2, y1 - 0.01, y0 + 0.01}) {
                    double dx = px - e.x, dy = py - e.y, dz = pz - e.z;
                    double dist = Math.sqrt(dx * dx + dy * dy + dz * dz), hd = Math.sqrt(dx * dx + dz * dz);
                    if (dist > 4.45 || hd < 1e-6) continue;
                    float yaw = yawTo(dx, dz), pitch = (float) -Math.toDegrees(Math.atan2(dy, hd));
                    if (!yawOk(yaw)) continue;
                    Hit hit = oracle.pick(c, yaw, pitch);
                    if (hit != null && hit.x == x && hit.y == y && hit.z == z) { c.look(yaw, pitch); return true; }
                }
            }
        }
        // AIM_GRID (MCB_NO_AIMGRID turns it off): none of those points in view - a thin part (a closed trapdoor in the
        // top half of its cell, a fence gate) may still show a strip of a face: a 3 x 3 grid on every face of every box
        if (AIM_GRID) {
            // (first the way the bot looks now: right after a placement that is the ray of the placing click)
            Hit now = aimDirs != 0xF && !yawOk(c.yaw()) ? null : oracle.pick(c, c.yaw(), c.pitch());
            if (now != null && now.x == x && now.y == y && now.z == z) { aimGrid++; return true; }
        }
        if (AIM_GRID) for (int k = 0; k < b.length; k += 6) {
            double[] lo = {x + b[k], y + b[k + 1], z + b[k + 2]}, hi = {x + b[k + 3], y + b[k + 4], z + b[k + 5]};
            for (int axis = 0; axis < 3; axis++) for (int side = 0; side < 2; side++) for (int u = 0; u < 3; u++) for (int v = 0; v < 3; v++) {
                double[] pt = new double[3];
                int a1 = (axis + 1) % 3, a2 = (axis + 2) % 3;
                pt[axis] = side == 0 ? lo[axis] + 0.005 : hi[axis] - 0.005;
                pt[a1] = lo[a1] + (hi[a1] - lo[a1]) * (0.15 + 0.35 * u);
                pt[a2] = lo[a2] + (hi[a2] - lo[a2]) * (0.15 + 0.35 * v);
                double dx = pt[0] - e.x, dy = pt[1] - e.y, dz = pt[2] - e.z;
                double dist = Math.sqrt(dx * dx + dy * dy + dz * dz), hd = Math.sqrt(dx * dx + dz * dz);
                if (dist > 4.45 || dist < 1e-6) continue;
                float yaw = hd < 1e-6 ? c.yaw() : yawTo(dx, dz), pitch = (float) -Math.toDegrees(Math.atan2(dy, hd));
                if (aimDirs != 0xF && !yawOk(yaw)) continue;
                Hit hit = oracle.pick(c, yaw, pitch);
                if (hit != null && hit.x == x && hit.y == y && hit.z == z) { c.look(yaw, pitch); aimGrid++; return true; }
            }
        }
        return false;
    }
    static final boolean AIM_GRID = System.getenv("MCB_NO_AIMGRID") == null;
    public long aimGrid;

    /** GATE_FACE (on; MCB_NO_GATEFACE turns it off): a closed fence gate opens away from the player, and vanilla turns it
     *  round first when the player looks at its back (FenceGateBlock: facing == the player's direction's opposite ->
     *  facing = the player's direction). A gate to be opened is clicked only with a look whose direction keeps (or
     *  makes) the target's facing; aimDirs holds the directions allowed (bit = Direction's 2D value: 0 south, 1 west,
     *  2 north, 3 east), and planStance looks for a spot on the right side. */
    static final boolean GATE_FACE = System.getenv("MCB_NO_GATEFACE") == null;
    int aimDirs = 0xF;
    private static int[] gateFacing;
    /** The facing of a fence gate state (2D value), -1 if none. */
    static int gateDir(int s) {
        if (gateFacing == null || gateFacing.length != StateInfo.name.length) { int[] f = new int[StateInfo.name.length]; java.util.Arrays.fill(f, -2); gateFacing = f; }
        int v = gateFacing[s];
        if (v == -2) {
            String n = StateInfo.name[s];
            v = !StateInfo.fenceGate[s] ? -1 : n.contains("facing=south") ? 0 : n.contains("facing=west") ? 1 : n.contains("facing=north") ? 2 : n.contains("facing=east") ? 3 : -1;
            gateFacing[s] = v;
        }
        return v;
    }
    /** The look directions a click on `now` may have on the way to `t` (0xF: any). */
    static int gateDirs(int now, int t) {
        if (!GATE_FACE || !StateInfo.fenceGate[now] || !StateInfo.fenceGate[t]) return 0xF;
        // (an open gate closes with its facing kept; a closed gate that is to stay closed is not clicked)
        if (!StateInfo.closedGate[now] || StateInfo.closedGate[t]) return 0xF;
        int ft = gateDir(t), fn = gateDir(now);
        if (ft < 0 || fn < 0) return 0xF;
        if (fn == ft) return 0xF & ~(1 << ((ft + 2) & 3));
        if (fn == ((ft + 2) & 3)) return 1 << ft;
        return 0xF;   // (turned sideways: no click turns it back)
    }
    /** aimAtBlock for a click that is to turn `x,y,z` into `t` (gateDirs). */
    boolean aimGate(int x, int y, int z, int t) {
        aimDirs = gateDirs(g.get(x, y, z), t);
        try { return aimAtBlock(x, y, z); } finally { aimDirs = 0xF; }
    }
    static int dirOfYaw(double yaw) { return (int) Math.floor(yaw / 90.0 + 0.5) & 3; }
    /** The look keeps clear of the boundary between two directions by a degree. */
    boolean yawOk(double yaw) { return (aimDirs >> dirOfYaw(yaw - 1) & 1) != 0 && (aimDirs >> dirOfYaw(yaw + 1) & 1) != 0; }
    /** For planStance: could a look from (ex, ez) at the middle of cell (x, z) be allowed? */
    boolean stanceDirOk(int x, int z, double ex, double ez) {
        if (aimDirs == 0xF) return true;
        double dx = x + 0.5 - ex, dz = z + 0.5 - ez;
        return Math.abs(dx) + Math.abs(dz) < 1e-6 || yawOk(yawTo(dx, dz));
    }

    /** Right-clicks a placed block until its click-settable properties match (repeater delay, open trapdoor ...). */
    void adjust(int x, int y, int z, int t) {
        if (StateInfo.chest[t]) return; // halves join by themselves
        if (bodyIn(x, y, z) && !StateInfo.walkThrough[t]) return;   // (not while standing in it: a gate would close around the bot)
        boolean wasSneak = c.sneaking();
        if (wasSneak) { c.releaseKeys(); tick(); tick(); }
        for (int n = 0; n < 26; n++) {
            int now = g.get(x, y, z);
            if (now == 0 || matches(now, t) || StateInfo.loose[now] != StateInfo.loose[t]) break;
            var e = c.eye();
            if (!aimGate(x, y, z, t)) { if (TRACE && verbose && failLogs++ < 300) log("adjust " + rel(x, y, z) + " " + StateInfo.name(now) + ": not in view from " + String.format("%.2f,%.2f,%.2f", e.x - g.ox, e.y - g.oy, e.z - g.oz)); break; }
            c.clickUse();
            tick();
            if (g.get(x, y, z) == now) { tick(); if (g.get(x, y, z) == now) {
                if (TRACE && verbose && failLogs++ < 300) log("adjust " + rel(x, y, z) + " " + StateInfo.name(now) + ": click did nothing; hit=" + (c.lastHit() == null ? "none" : rel(c.lastHit().x, c.lastHit().y, c.lastHit().z) + " " + c.lastHit().faceName()) + " held=" + heldItem() + " sneaking=" + c.sneaking() + " screen=" + c.screenOpen());
                break; } }
        }
    }

    /** Further clicks on a block already there until it has the wanted count (second slab half, more snow layers ...). */
    boolean topUp(int x, int y, int z, int t, Spec sp) {
        for (int n = 0; n < 8; n++) {
            int now = g.get(x, y, z);
            if (matches(now, t)) return true;
            if (now == 0 || count(sp.item) == 0 || !hold(sp.item)) return false;
            if (topUpClick(x, y, z, t, sp, now)) continue;
            // not from here: look for a place from which the top of the block can be seen
            planTopUp = t;
            Stance st;
            try { st = planStance(x, y, z, sp, true); } finally { planTopUp = 0; }
            if (st == null || !goTo(st)) { if (TRACE && verbose && failLogs++ < 300) log("topUp " + rel(x, y, z) + ": " + (st == null ? "no stance" : "stance " + rel(st.x, st.y, st.z) + " not reached")); return false; }
            if (!hold(sp.item) || !topUpClick(x, y, z, t, sp, now)) { if (TRACE && verbose && failLogs++ < 300) log("topUp " + rel(x, y, z) + ": no click from stance " + rel(st.x, st.y, st.z) + " eye=" + String.format("%.2f,%.2f,%.2f", c.eye().x - g.ox, c.eye().y - g.oy, c.eye().z - g.oz)); return false; }
        }
        return matches(g.get(x, y, z), t);
    }

    /** Could a click from the given eye position add to the block in (x,y,z) (second slab half, another snow layer ...)? */
    boolean topUpVisible(int x, int y, int z, int t, Spec sp, double ex, double ey, double ez) {
        int now = g.get(x, y, z);
        if (now == 0) return false;
        // 1. on the block itself, from above
        double ay = y + (StateInfo.anyTop[now] == 0 ? 0.1 : StateInfo.anyTop[now] / 16.0);
        if (ey > ay + 0.05 || ANYFACE) {
            for (int k = 0; k < 9; k++) {
                double ax = x + 0.5 + (k % 3 - 1) * 0.3, az = z + 0.5 + (k / 3 - 1) * 0.3;
                double dx = ax - ex, dy = ay - ey, dz = az - ez, hd = Math.sqrt(dx * dx + dz * dz);
                if (Math.sqrt(dx * dx + dy * dy + dz * dz) > reach - 0.1) continue;
                if (!ANYFACE && (!ray.cast(g, ex, ey, ez, ax + dx * 0.01, ay + dy * 0.01, az + dz * 0.01, reach) || ray.hx != x || ray.hy != y || ray.hz != z || ray.face != 1)) continue;
                float yaw = hd < 1e-6 ? 0f : yawTo(dx, dz), pitch = (float) -Math.toDegrees(Math.atan2(dy, hd));
                Hit hit = new Hit(ax, ay, az, Hit.UP, x, y, z, false);
                int pred = oracle.predict(sp.item, hit, yaw, pitch, false);
                if (pred != 0 && pred != now && StateInfo.block[pred] == StateInfo.block[t] && oracle.placedX == x && oracle.placedY == y && oracle.placedZ == z) return true;
            }
        }
        // 2. on a neighbour's face that looks into the cell
        for (int d = 0; d < 6; d++) {
            if (!findClick(x, y, z, t, null, ex, ey, ez, false, 1 << d, click)) continue;
            Hit hit = new Hit(click.ax, click.ay, click.az, click.face, click.nx, click.ny, click.nz, false);
            int pred = oracle.predict(sp.item, hit, click.yaw, click.pitch, false);
            if (pred != 0 && pred != now && StateInfo.block[pred] == StateInfo.block[t] && oracle.placedX == x && oracle.placedY == y && oracle.placedZ == z) return true;
        }
        return false;
    }

    boolean topUpClick(int x, int y, int z, int t, Spec sp, int now) {
        if (!c.onGround() || hspeed() > 0.003) settle();
        var e = c.eye();
        // 1. on the block itself
        for (int k = 0; k < 9; k++) {
            double ax = x + 0.5 + (k % 3 - 1) * 0.3, az = z + 0.5 + (k / 3 - 1) * 0.3, ay = y + StateInfo.anyTop[now] / 16.0;
            if (StateInfo.anyTop[now] == 0) ay = y + 0.1;
            double dx = ax - e.x, dy = ay - e.y, dz = az - e.z, hd = Math.sqrt(dx * dx + dz * dz);
            if (Math.sqrt(dx * dx + dy * dy + dz * dz) > reach - 0.1) continue;
            float yaw = hd < 1e-6 ? c.yaw() : yawTo(dx, dz), pitch = (float) -Math.toDegrees(Math.atan2(dy, hd));
            if (topUpTry(x, y, z, t, sp, now, yaw, pitch, ANYFACE ? new Hit(ax, ay, az, Hit.UP, x, y, z, false) : null)) return true;
        }
        // 2. on a neighbour's face that looks into the cell (how a second slab half goes in from the side)
        for (int d = 0; d < 6; d++) {
            if (!findClick(x, y, z, t, null, e.x, e.y, e.z, c.sneaking(), 1 << d, click)) continue;
            if (topUpTry(x, y, z, t, sp, now, click.yaw, click.pitch, ANYFACE ? new Hit(click.ax, click.ay, click.az, click.face, click.nx, click.ny, click.nz, false) : null)) return true;
        }
        return false;
    }

    boolean topUpTry(int x, int y, int z, int t, Spec sp, int now, float yaw, float pitch) { return topUpTry(x, y, z, t, sp, now, yaw, pitch, null); }
    /** (ANYFACE: forced = the hit to make whatever the crosshair rests on) */
    boolean topUpTry(int x, int y, int z, int t, Spec sp, int now, float yaw, float pitch, Hit forced) {
        Hit hit = forced != null ? forced : oracle.pick(c, yaw, pitch);
        if (hit == null) return false;
        if (StateInfo.interactive[g.get(hit.x, hit.y, hit.z)] && !c.sneaking()) return false;
        int pred = oracle.predict(sp.item, hit, yaw, pitch, c.sneaking());
        if (pred == 0 || pred == now || oracle.placedX != x || oracle.placedY != y || oracle.placedZ != z) return false;
        if (StateInfo.block[pred] != StateInfo.block[t]) return false;
        c.look(yaw, pitch);
        if (forced != null) { c.forceHit(forced); anyfaceClicks++; }
        c.clickUse();
        if (c.sneaking()) c.sneak(true);
        tick();
        if (g.get(x, y, z) == now) return false;
        placed++;
        return true;
    }

    boolean selfPlaceable(int x, int y, int z, Spec sp) {
        // only for blocks one ends up standing on: anything thinner would leave the bot standing inside it
        if (!StateInfo.fullCube[sp.first] || sp.multi) return false;
        if (g.stand16(x, y, z) != 0 || !g.passable(x, y + 2, z)) return false;
        int below = g.get(x, y - 1, z);
        if (!Ray.fullOutline(below) || StateInfo.interactive[below] || StateInfo.replaceable[below]) return false;
        if (sp.table == null) return true;
        for (int yc = 0; yc < Oracle.NYAW; yc++) {
            boolean ok = true;
            for (int q = 0; q < 4 && ok; q++) {
                int st = sp.table[Oracle.index(1, q, yc, Oracle.pitchClass(90), false)];
                if (st == 0 || StateInfo.loose[st] != StateInfo.loose[sp.first]) ok = false;
            }
            if (ok) return true;
        }
        return false;
    }

    /** MINE_BUDGET (client sites): the bot that puts the block of cell (x,y,z) under its own feet stands on top of it -
     *  on a column of the build it has raised that way, perhaps with no way down but breaking the column (pillars: the
     *  column tops at the roof, the ropes taken down, the bot dug down through nine blocks of quartz with two to spare,
     *  three times). Only with a way back to the chests from up there, or one that breaks no more than is spare. */
    boolean selfWayDown(int x, int y, int z) {
        int ti = g.idx(x, y, z);
        char was = g.cur[ti];
        g.cur[ti] = g.tgt[ti];
        boolean usableWas = witnessUsable;
        witnessUsable = exitValid && !exitCells.contains(ti);
        boolean open;
        try { open = wayOut(x, y + 1, z) || (wayOut(x, y + 1, z, true) && !wayOutOver); }
        finally { witnessUsable = usableWas; g.cur[ti] = was; }
        if (!open) selfDeclined++;
        return open;
    }

    /** The bot stands in the cell: jump and place the block underfoot, if the block can be placed looking straight down. */
    boolean selfPlace(int x, int y, int z, int t, Spec sp) {
        if (!StateInfo.fullCube[sp.first] || sp.multi) return false;
        if (cy() != y || g.stand16(x, y, z) != 0 || !g.passable(x, y + 2, z)) return false;
        int below = g.get(x, y - 1, z);
        if (!Ray.fullOutline(below) || StateInfo.interactive[below] || StateInfo.replaceable[below]) return false;
        if (!depot && MINE_BUDGET && !selfWayDown(x, y, z)) return false;
        if (ROPE_ROOF && roofsRope(x, y, z, t, x, y + 1, z)) { ropeRoofs++; ropeRoofSelf++; sealRefused = true; return false; }
        // which way to face? (for blocks that take their direction from the player)
        float yaw = c.yaw();
        if (sp.table != null) {
            int found = -1;
            for (int yc = 0; yc < Oracle.NYAW && found < 0; yc++) {
                boolean ok = true;
                for (int q = 0; q < 4 && ok; q++) {
                    int st = sp.table[Oracle.index(1, q, yc, Oracle.pitchClass(90), false)];
                    if (st == 0 || StateInfo.loose[st] != StateInfo.loose[sp.first]) ok = false;
                }
                if (ok) found = yc;
            }
            if (found < 0) return false;
            yaw = Oracle.yawCentre(found);
        }
        if (!hold(sp.item) || !centre(x, y, z)) return false;
        settle();
        double y0 = c.y();
        c.look(yaw, 90);
        c.keys(false, false, false, false, true, false, false);
        boolean ok = false;
        for (int n = 0; n < 14; n++) {
            if (!ok && c.y() >= y0 + 1.0 && g.get(x, y, z) == 0) {
                Hit hit = oracle.pick(c, yaw, 90);
                if (hit != null && hit.x == x && hit.y == y - 1 && hit.z == z) {
                    int pred = oracle.predict(sp.item, hit, yaw, 90, false);
                    if (pred != 0 && StateInfo.loose[pred] == StateInfo.loose[sp.first]) c.clickUse();
                }
            }
            tick();
            if (n == 0) c.jump(false);
            if (g.get(x, y, z) != 0) ok = true;
            if (c.onGround() && n > 2) break;
        }
        c.releaseKeys();
        if (ok) {
            placed++;
            settle();
            if (sp.multi) topUp(x, y, z, t, sp);
            if (!matches(g.get(x, y, z), t) && StateInfo.loose[g.get(x, y, z)] == StateInfo.loose[t]) adjust(x, y, z, t);
        }
        return ok && g.get(x, y, z) != 0;
    }

    private static final double[] INSIDE = {0.5, 0.3, 0.7, 0.12, 0.88, 0.04, 0.96};

    /**
     * Could the bot stand in the middle of this cell while the block goes in around it? A thin thing at the edge of
     * its cell - a door flat against a wall, a ladder, an open trapdoor - or anything one can walk through.
     */
    boolean insidePlaceable(int x, int y, int z, Spec sp) {
        if (sp.multi || sp.chest || sp.content != ItemInfo.NONE || StateInfo.fullCube[sp.first]) return false;
        if (g.stand16(x, y, z) < 0) return false;
        if (StateInfo.walkThrough[sp.first]) return true;
        float[] b = Ray.outline(sp.first);
        for (int k = 0; k < b.length; k += 6)
            if (b[k] < 0.805 && b[k + 3] > 0.195 && b[k + 2] < 0.805 && b[k + 5] > 0.195) return false;   // (the body is 0.6 wide)
        return true;
    }

    /** Is there a click that gives the wanted state for a bot standing in the middle of the cell? (Asked before going there.) */
    private boolean insideClick(int x, int y, int z, Spec sp) {
        double ex = x + 0.5, ey = y + g.stand16(x, y, z) / 16.0 + 1.62, ez = z + 0.5;
        for (int d = 0; d < 6; d++) {
            int nx = x + DX[d], ny = y + DY[d], nz = z + DZ[d];
            int s = g.get(nx, ny, nz);
            if (s == 0 || StateInfo.replaceable[s] || StateInfo.interactive[s]) continue;
            for (double u : INSIDE) for (double v : INSIDE) {
                double ax = x + 0.5 + 0.5 * DX[d], ay = y + 0.5 + 0.5 * DY[d], az = z + 0.5 + 0.5 * DZ[d];
                if (DX[d] != 0) { ay = y + u; az = z + v; } else if (DY[d] != 0) { ax = x + u; az = z + v; } else { ax = x + u; ay = y + v; }
                double dx = ax - ex, dy = ay - ey, dz = az - ez, hd = Math.sqrt(dx * dx + dz * dz);
                if (hd < 1e-6 || Math.sqrt(dx * dx + dy * dy + dz * dz) > reach - 0.05) continue;
                if (!ANYLAST && (!ray.cast(g, ex, ey, ez, ax + dx * 0.01, ay + dy * 0.01, az + dz * 0.01, reach) || ray.hx != nx || ray.hy != ny || ray.hz != nz || ray.face != OPP[d])) continue;
                float yaw = yawTo(dx, dz), pitch = (float) -Math.toDegrees(Math.atan2(dy, hd));
                int it = sp.item;
                Hit hit = new Hit(ax, ay, az, OPP[d], nx, ny, nz, false);
                int pred = oracle.predict(it, hit, yaw, pitch, false);
                if (pred != 0 && StateInfo.loose[pred] == StateInfo.loose[sp.first] && gateOk(pred, sp.first, x, y, z) && oracle.placedX == x && oracle.placedY == y && oracle.placedZ == z) return true;
            }
        }
        return false;
    }

    /**
     * The last way of placing something: from inside its own cell. Where a door stands flat against a wall, the
     * side one would normally place it from is that wall; the same click (looking at the wall, on the floor) can
     * only be made standing where the door goes. Every click is put to the rules first, as everywhere else.
     */
    boolean placeFromInside(int x, int y, int z, int t, Spec sp) {
        if (!insidePlaceable(x, y, z, sp) || !insideClick(x, y, z, sp)) return false;
        if (sealsIn(x, y, z, sp.first)) { sealRefused = true; return false; }
        if (!(cx() == x && cy() == y && cz() == z && c.onGround())) {
            endLean();
            if (!rope.isEmpty()) undoRope();
            if (!route(x, y, z, 20000) || !travel()) return false;
        }
        if (!(cx() == x && cy() == y && cz() == z) || !centre(x, y, z)) return false;
        settle();
        if (!hold(sp.item)) return false;
        boolean needsSupport = !oracle.floats(sp.first);
        var e = c.eye();
        for (int d = 0; d < 6; d++) {
            int nx = x + DX[d], ny = y + DY[d], nz = z + DZ[d];
            int s = g.get(nx, ny, nz);
            if (s == 0 || StateInfo.replaceable[s] || StateInfo.interactive[s]) continue;
            if (needsSupport && g.in(nx, ny, nz) && scaffold.contains(g.idx(nx, ny, nz))) continue;
            for (double u : INSIDE) for (double v : INSIDE) {
                // a point on the side of the neighbour that looks into the cell
                double ax = x + 0.5 + 0.5 * DX[d], ay = y + 0.5 + 0.5 * DY[d], az = z + 0.5 + 0.5 * DZ[d];
                if (DX[d] != 0) { ay = y + u; az = z + v; } else if (DY[d] != 0) { ax = x + u; az = z + v; } else { ax = x + u; ay = y + v; }
                double dx = ax - e.x, dy = ay - e.y, dz = az - e.z, hd = Math.sqrt(dx * dx + dz * dz);
                if (Math.sqrt(dx * dx + dy * dy + dz * dz) > reach - 0.05) continue;
                float yaw = hd < 1e-6 ? c.yaw() : yawTo(dx, dz), pitch = (float) -Math.toDegrees(Math.atan2(dy, hd));
                Hit hit = ANYLAST ? new Hit(ax, ay, az, OPP[d], nx, ny, nz, false) : oracle.pick(c, yaw, pitch);
                if (hit == null || hit.x != nx || hit.y != ny || hit.z != nz || hit.face != OPP[d]) continue;
                int pred = oracle.predict(sp.item, hit, yaw, pitch, false);
                if (pred == 0 || StateInfo.loose[pred] != StateInfo.loose[sp.first] || !gateOk(pred, sp.first, x, y, z) || oracle.placedX != x || oracle.placedY != y || oracle.placedZ != z) continue;
                c.look(yaw, pitch);
                if (ANYLAST) { c.forceHit(hit); anyfaceClicks++; }
                c.clickUse();
                tick();
                int now = g.get(x, y, z);
                if (now == 0) { failedClicks++; continue; }
                placed++;
                if (!sameKind(now, t) && StateInfo.loose[now] != StateInfo.loose[sp.first]) {
                    misplaced++;
                    log("MISPLACED " + StateInfo.name(now) + " in " + rel(x, y, z) + " wanted " + StateInfo.name(t) + " (from inside) predicted=" + StateInfo.name(pred));
                    return false;
                }
                if (!matches(g.get(x, y, z), t) && StateInfo.loose[g.get(x, y, z)] == StateInfo.loose[t]) adjust(x, y, z, t);
                return true;
            }
        }
        return false;
    }

    private static final double[] NEAR = {0, -0.19, 0.19};
    private final it.unimi.dsi.fastutil.ints.Int2IntOpenHashMap closeFailed = new it.unimi.dsi.fastutil.ints.Int2IntOpenHashMap();
    private double closeX, closeZ;
    private boolean closeSneak;
    private int closeSx, closeSy, closeSz;
    private boolean closePit;

    /**
     * Is there a spot right beside the cell - not just the middle of a block, and sneaking or not - from which some
     * click gives the wanted state? This is the fine-grained search for things that take their direction from the
     * view and want it steep (an observer looking up, a dropper or piston pointing down, when the cell is low and
     * the eyes are almost level with it). Result in closeSx.. / closeX, closeZ / closeSneak.
     */
    /** The fine search is made afresh for the cell (its surroundings have a helper block now). */
    void forgetCloseFailed(int cell) { closeFailed.remove(cell); }

    private boolean planClose(int x, int y, int z, Spec sp) {
        closePit = false;
        // (from two below the cell's level up to one above it, and from up to two blocks away: also the things that
        // take their direction from a level view - an observer or dropper whose back is built up)
        for (int sy = y + 1; sy >= y - 3; sy--) for (int ox = -2; ox <= 2; ox++) for (int oz = -2; oz <= 2; oz++) {
            if (ox == 0 && oz == 0) continue;
            int sx = x + ox, sz = z + oz;
            int h = g.stand16(sx, sy, sz);
            if (h < 0 || g.isTower(sx, sy - 1, sz) || badStand.contains(g.idx(sx, sy, sz))) continue;
            for (int sn = 0; sn < 2; sn++) for (double px : NEAR) for (double pz : NEAR) {
                double ex = sx + 0.5 + px, ey = sy + h / 16.0 + (sn == 1 ? 1.27 : 1.62), ez = sz + 0.5 + pz;
                if (closeAim(x, y, z, sp, ex, ey, ez, sn == 1, false)) {
                    closeSx = sx; closeSy = sy; closeSz = sz; closeX = sx + 0.5 + px; closeZ = sz + 0.5 + pz; closeSneak = sn == 1;
                    return true;
                }
            }
        }
        // A cell on the ground: the eyes are above it wherever the bot stands. What a player does then is dig a
        // hole beside it and look up from in there. (One block of the ground, where nothing is to be built.)
        if (y != g.oy) return false;
        for (int ox = -1; ox <= 1; ox++) for (int oz = -1; oz <= 1; oz++) {
            if (ox == 0 && oz == 0) continue;
            int sx = x + ox, sz = z + oz, sy = g.y0;
            if (!g.in(sx, sy, sz) || sz < g.oz - 1 || g.get(sx, sy, sz) != g.groundState || g.get(sx, sy + 1, sz) != 0 || g.get(sx, sy + 2, sz) != 0) continue;
            if (g.target(sx, sy + 1, sz) != 0 || g.stand16(sx, sy + 1, sz) != 0) continue;
            int pi = g.idx(sx, sy, sz);
            g.cur[pi] = 0;
            try {
                for (int sn = 0; sn < 2; sn++) for (double px : NEAR) for (double pz : NEAR) {
                    double ex = sx + 0.5 + px, ey = sy + (sn == 1 ? 1.27 : 1.62), ez = sz + 0.5 + pz;
                    if (closeAim(x, y, z, sp, ex, ey, ez, sn == 1, false)) {
                        closeSx = sx; closeSy = sy; closeSz = sz; closeX = sx + 0.5 + px; closeZ = sz + 0.5 + pz; closeSneak = sn == 1;
                        closePit = true;
                        return true;
                    }
                }
            } finally { g.cur[pi] = (char) g.groundState; }
        }
        return false;
    }

    /** One eye position against every face around the cell; with act, the click is made (through the game's own ray cast). */
    private boolean closeAim(int x, int y, int z, Spec sp, double ex, double ey, double ez, boolean sneak, boolean act) {
        for (int d = 0; d < 6; d++) {
            int nx = x + DX[d], ny = y + DY[d], nz = z + DZ[d];
            int s = g.get(nx, ny, nz);
            if (s == 0 || StateInfo.replaceable[s] || (StateInfo.interactive[s] && !sneak)) continue;
            if (g.in(nx, ny, nz) && scaffold.contains(g.idx(nx, ny, nz)) && !oracle.floats(sp.first)) continue;
            // the face looks into the cell: the eye has to be on that side of it
            double side = DX[d] != 0 ? (x + 0.5 + 0.5 * DX[d] - ex) * DX[d] : DY[d] != 0 ? (y + 0.5 + 0.5 * DY[d] - ey) * DY[d] : (z + 0.5 + 0.5 * DZ[d] - ez) * DZ[d];
            if (side < 0.02 && !ANYLAST) continue;
            for (double u : INSIDE) for (double v : INSIDE) {
                double ax = x + 0.5 + 0.5 * DX[d], ay = y + 0.5 + 0.5 * DY[d], az = z + 0.5 + 0.5 * DZ[d];
                if (DX[d] != 0) { ay = y + u; az = z + v; } else if (DY[d] != 0) { ax = x + u; az = z + v; } else { ax = x + u; ay = y + v; }
                double dx = ax - ex, dy = ay - ey, dz = az - ez, hd = Math.sqrt(dx * dx + dz * dz);
                if (hd < 1e-6 || Math.sqrt(dx * dx + dy * dy + dz * dz) > reach - 0.05) continue;
                float yaw = yawTo(dx, dz), pitch = (float) -Math.toDegrees(Math.atan2(dy, hd));
                Hit hit;
                if (ANYLAST) {
                    hit = new Hit(ax, ay, az, OPP[d], nx, ny, nz, false);
                } else if (act) {
                    hit = oracle.pick(c, yaw, pitch);
                    if (hit == null || hit.x != nx || hit.y != ny || hit.z != nz || hit.face != OPP[d]) continue;
                } else {
                    if (!ray.cast(g, ex, ey, ez, ax + dx * 0.01, ay + dy * 0.01, az + dz * 0.01, reach) || ray.hx != nx || ray.hy != ny || ray.hz != nz || ray.face != OPP[d]) continue;
                    hit = new Hit(ax, ay, az, OPP[d], nx, ny, nz, false);
                }
                int pred = oracle.predict(sp.item, hit, yaw, pitch, sneak);
                if (pred == 0 || StateInfo.loose[pred] != StateInfo.loose[sp.first] || !gateOk(pred, sp.first, x, y, z) || oracle.placedX != x || oracle.placedY != y || oracle.placedZ != z) continue;
                if (!act) return true;
                c.look(yaw, pitch);
                if (ANYLAST) { c.forceHit(hit); anyfaceClicks++; }
                c.clickUse();
                tick();
                if (g.get(x, y, z) != 0) return true;
                failedClicks++;
            }
        }
        return false;
    }

    /** See planClose: goes to the spot found there and places the block. */
    boolean placeClose(int x, int y, int z, int t, Spec sp) {
        if (sp.multi || sp.chest || sp.content != ItemInfo.NONE) return false;
        int i = g.idx(x, y, z), sur = surroundings(i);
        if (closeFailed.containsKey(i) && closeFailed.get(i) == sur) return false;
        reach = 4.5;
        if (!planClose(x, y, z, sp)) { closeFailed.put(i, sur); return false; }
        if (sealsIn(x, y, z, sp.first)) { sealRefused = true; return false; }
        int sx = closeSx, sy = closeSy, sz = closeSz;
        if (closePit) {
            // onto the spot, then the block underfoot goes
            endLean();
            if (!rope.isEmpty()) undoRope();
            if (!(cx() == sx && cy() == sy + 1 && cz() == sz && c.onGround()) && (!route(sx, sy + 1, sz, 20000) || !travel())) return false;
            if (!(cx() == sx && cy() == sy + 1 && cz() == sz) || !centre(sx, sy + 1, sz)) return false;
            settle();
            if (!breakBlock(sx, sy, sz, sx + 0.5, sy + 1.0, sz + 0.5, 200)) return false;
            pits++;
            for (int n = 0; n < 20 && !(cy() == sy && c.onGround()); n++) tick();
        } else if (!(cx() == sx && cy() == sy && cz() == sz && c.onGround())) {
            endLean();
            if (!rope.isEmpty()) undoRope();
            if (!route(sx, sy, sz, 20000) || !travel()) return false;
        }
        if (!(cx() == sx && cy() == sy && cz() == sz) || !centre(sx, sy, sz) || !hold(sp.item)) return false;
        settle();
        // the last few tenths of a block, slowly
        for (int n = 0; n < 40; n++) {
            double dx = closeX - c.x(), dz = closeZ - c.z(), dist = Math.sqrt(dx * dx + dz * dz);
            if (dist < 0.05) break;
            c.look(yawTo(dx, dz), c.pitch());
            c.keys(hspeed() < dist, false, false, false, false, true, false);
            tick();
        }
        c.keys(false, false, false, false, false, closeSneak, false);
        for (int n = 0; n < 6 && (hspeed() > 0.003 || c.sneaking() != closeSneak); n++) tick();
        tick();
        var e = c.eye();
        boolean ok = cy() == sy && closeAim(x, y, z, sp, e.x, e.y, e.z, c.sneaking(), true);
        c.releaseKeys();
        tick();
        centre(sx, sy, sz);
        if (!ok) { badStand.add(g.idx(sx, sy, sz)); return false; }
        placed++;
        int now = g.get(x, y, z);
        if (!sameKind(now, t) && StateInfo.loose[now] != StateInfo.loose[sp.first]) {
            misplaced++;
            log("MISPLACED " + StateInfo.name(now) + " in " + rel(x, y, z) + " wanted " + StateInfo.name(t) + " (from close by)");
            return false;
        }
        if (!matches(now, t) && StateInfo.loose[now] == StateInfo.loose[t]) adjust(x, y, z, t);
        return true;
    }

    // ------------------------------------------------------------------ ONMOVE (experiment onmove, 2026-12-03)
    /** ONMOVE (MCB_ONMOVE=1; =count only counts): while the bot walks a route, a cell the main programme would place
     *  now (its column's next cell, the layer rule kept, a plain block carried in the hotbar) that a click from the
     *  eye where the bot is right now would place exactly, is placed on the way: the view turns to it for that one
     *  tick and the keys that keep the walk going (relative to the new view) are held. Never a cell the rest of the
     *  route passes through, never one that would shut the bot in (sealsIn), never on a jump or in the air. */
    static final String ONMOVE_V = Sw.env("MCB_ONMOVE");
    static final boolean ONMOVE = ONMOVE_V != null && !"count".equals(ONMOVE_V);
    static final boolean ONMOVE_COUNT = "count".equals(ONMOVE_V);
    /** OM_STOP (MCB_OM_STOP=1, with ONMOVE): the route ends where the cell it was going for got placed on the way. */
    static final boolean OM_STOP = ONMOVE && Sw.env("MCB_OM_STOP") != null;
    /** OM_NOSETTLE (MCB_OM_NOSETTLE=1): clicks from the ground are aimed from where the eyes are, moving or not (the
     *  game's ray is cast from there in the tick of the click); no waiting to stand still first; and a walk to a stand
     *  ends once the body coasts to rest inside the stop's tolerance (follow0). */
    static final boolean OM_NOSETTLE = Sw.env("MCB_OM_NOSETTLE") != null;
    /** OM_PLAN (MCB_OM_PLAN=1, with ONMOVE): only cells the last load from the chests was planned for (Supplies.loadCells)
     *  are placed on the way: an item carried for the cells that come next is not used up on others (more trips). */
    static final boolean OM_PLAN = Sw.env("MCB_OM_PLAN") != null;
    /** OM_FAR (MCB_OM_FAR=1, with ONMOVE): only cells out of reach from where the route ends are placed on the way; the
     *  others are left for the sweep there (and the cover tour), which places them in a burst anyway (oak barn: on the
     *  way 495 cells, the cover tour's 1,221 -> 781, 165 -> 188 routes, +4 % ticks). */
    static final boolean OM_FAR = Sw.env("MCB_OM_FAR") != null;
    boolean reachFromEnd(int x, int y, int z) {
        int k = walkRouteLen - 1;
        int ex = walkRoute[k * 3], ey = walkRoute[k * 3 + 1], ez = walkRoute[k * 3 + 2];
        double dx = x + 0.5 - (ex + 0.5), dy = y + 0.5 - (ey + 1.62), dz = z + 0.5 - (ez + 0.5);
        return dx * dx + dy * dy + dz * dz <= (reach + 0.5) * (reach + 0.5);
    }
    /** ONMOVE: how far across (in columns) cells are looked for around the bot. */
    static final int ONMOVE_R = 5;
    public long omTicks, omOpp, omPlaced, omFail, omWrong, omSealed, omOppCells;
    private final Click omClick = new Click();

    @Override protected boolean walkTick(int[] path, int i, int n, float walkYaw, boolean fwd, boolean jump, boolean sneak, boolean sprint) {
        if ((!ONMOVE && !ONMOVE_COUNT) || walkRoute == null || colNext == null || sweeping || jump || sneak || leaning || holdSneak
                || !c.onGround() || c.screenOpen() || c.sneaking()) return false;
        omTicks++;
        var e = c.eye();
        double ex = e.x, ey = e.y, ez = e.z;
        int bx = cx(), by = cy(), bz = cz();
        double r2 = (reach - 0.05) * (reach - 0.05);
        int found = 0;
        for (int dz = -ONMOVE_R; dz <= ONMOVE_R; dz++) for (int dx = -ONMOVE_R; dx <= ONMOVE_R; dx++) {
            int x = bx + dx, z = bz + dz;
            if (x < g.ox || z < g.oz || x >= g.ox + g.sx || z >= g.oz + g.sz) continue;
            int y = colNext[col(x, z)];
            if (y == NONE || y > by + 6 || y < by - 5) continue;
            double qx = x + 0.5 - ex, qy = y + 0.5 - ey, qz = z + 0.5 - ez;
            if (qx * qx + qy * qy + qz * qz > r2 + 1.0) continue;
            if (!eligible(x, z)) continue;
            int ci = g.idx(x, y, z);
            if (g.cur[ci] != 0 || deferred.contains(ci) || !needs(ci)) continue;
            if (blocked.containsKey(ci) && blocked.get(ci) == surroundings(ci)) continue;
            int t = g.tgt[ci];
            Spec sp = spec(t);
            if (!sp.placeable || sp.multi || sp.chest || sp.content != ItemInfo.NONE) continue;
            if (StateInfo.scaffolding[t] || StateInfo.tnt[t] || StateInfo.fenceGate[t] || StateInfo.interactive[t]) continue;
            if (scaffoldInColumn[col(x, z)] != 0) continue;
            if (StateInfo.gravity[t]) { int b = g.get(x, y - 1, z); if (b == 0 || StateInfo.walkThrough[b] || StateInfo.replaceable[b]) continue; }
            if (!inHotbar(sp.item)) continue;
            if (OM_PLAN && !loadCells.contains(ci)) continue;
            if (OM_FAR && reachFromEnd(x, y, z)) continue;
            if (omBody(x, y, z) || onRoute(x, y, z, i)) continue;
            if (towerNear(x, z)) continue;
            if (!omClickable(x, y, z, t, sp, ex, ey, ez)) continue;
            found++;
            if (ONMOVE_COUNT) continue;
            // the safety rules of placeFromHere: not shut in where it stands, and where the rest of the route ends
            if (sealsIn(x, y, z, sp.first) || (oneWayAhead(i) && sealsEnd(ci, sp.first))) { omSealed++; continue; }
            if (!hold(sp.item, false)) continue;
            keysLookingAway(omClick.yaw, omClick.pitch, walkYaw, fwd, jump, sneak, sprint);
            c.clickUse();
            tick();
            int now = g.get(x, y, z);
            if (now == 0) { omFail++; failedClicks++; return true; }
            placed++;
            if (!sameKind(now, t) && StateInfo.loose[now] != StateInfo.loose[sp.first]) { omWrong++; misplaced++; log("ONMOVE MISPLACED " + StateInfo.name(now) + " in " + rel(x, y, z) + " wanted " + StateInfo.name(t)); return true; }
            omPlaced++;
            if (OM_STOP && ci == omGoal) walkStop = true;
            blocked.remove(ci);
            setNext(x, z, scanColumn(x, y + 1, z));
            return true;
        }
        if (found > 0) { omOpp++; omOppCells += found; }
        return false;
    }

    /** ONMOVE: the item is in the hotbar (no inventory screen on the way). */
    boolean inHotbar(int item) {
        for (int k = 0; k < 9; k++) { var st = c.inventorySlot(k); if (!st.isEmpty() && st.getItem() == item) return true; }
        return false;
    }

    /** ONMOVE: the body, a little wider than it is (it moves this tick, and steers off the middle of a step), is in the cell. */
    boolean omBody(int x, int y, int z) {
        double px = c.x(), py = c.y(), pz = c.z(), w = 0.3 + 0.45;
        return px + w > x && px - w < x + 1 && pz + w > z && pz - w < z + 1 && py + 1.8 + 0.6 > y && py - 0.6 < y + 1;
    }

    /** ONMOVE: does what is left of the route (from step i - 1 on) pass through the cell: the feet and head cells of
     *  each step, the cell over the head where the way goes up, both corner cells of a diagonal step? */
    boolean onRoute(int x, int y, int z, int i) {
        int[] p = walkRoute;
        for (int k = Math.max(0, i - 1); k < walkRouteLen; k++) {
            int px = p[k * 3], py = p[k * 3 + 1], pz = p[k * 3 + 2];
            int top = py + 1;
            if (k + 1 < walkRouteLen && p[k * 3 + 4] > py) top = py + 2;
            if (k > 0 && p[k * 3 - 2] < py) top = Math.max(top, py + 1);
            if (x == px && z == pz && y >= py - 0 && y <= top) return true;
            if (k > 0) {
                int qx = p[k * 3 - 3], qy = p[k * 3 - 2], qz = p[k * 3 - 1];
                int lo = Math.min(py, qy), hi = Math.max(top, qy + 1) + (py != qy ? 1 : 0);
                if (y >= lo && y <= hi && ((x == px && z == qz) || (x == qx && z == pz)) && (qx != px && qz != pz)) return true;
                if (x == qx && z == qz && y >= lo && y <= hi) return true;
            }
        }
        return false;
    }

    /** ONMOVE: scaffolding columns of the bot's own within 4 columns (rescueTowers would want a look: not on the move). */
    boolean towerNear(int x, int z) {
        for (int dz = -4; dz <= 4; dz++) for (int dx = -4; dx <= 4; dx++) {
            int qx = x + dx, qz = z + dz;
            if (g.in(qx, g.oy, qz) && scaffoldInColumn[col(qx, qz)] != 0) return true;
        }
        return false;
    }

    /** ONMOVE: a click from this eye position puts exactly the target state into the cell (game's own ray and rules). */
    boolean omClickable(int x, int y, int z, int t, Spec sp, double ex, double ey, double ez) {
        boolean needsSupport = !oracle.floats(sp.first);
        for (int d = 0; d < 6; d++) {
            if (needsSupport && g.in(x + DX[d], y + DY[d], z + DZ[d]) && scaffold.contains(g.idx(x + DX[d], y + DY[d], z + DZ[d]))) continue;
            if (!findClick(x, y, z, sp.first, sp.table, ex, ey, ez, false, 1 << d, omClick)) continue;
            if (omClick.air || omClick.forced) continue;
            Hit hit = oracle.pick(c, omClick.yaw, omClick.pitch);
            if (hit == null || hit.x != omClick.nx || hit.y != omClick.ny || hit.z != omClick.nz || hit.face != omClick.face) continue;
            int pred = oracle.predict(sp.item, hit, omClick.yaw, omClick.pitch, false);
            if (pred == 0 || oracle.placedX != x || oracle.placedY != y || oracle.placedZ != z || !matches(pred, t) || !gateOk(pred, sp.first, x, y, z)) continue;
            return true;
        }
        return false;
    }

    /** ONMOVE: the rest of the route has a step that cannot be walked back (a drop, a step down). */
    boolean oneWayAhead(int i) {
        int[] p = walkRoute;
        for (int k = Math.max(1, i); k < walkRouteLen; k++) if (p[k * 3 + 1] < p[k * 3 - 2]) return true;
        return false;
    }

    /** ONMOVE: with the block in the cell, no way out from where the route ends. */
    boolean sealsEnd(int ci, int st) {
        int k = walkRouteLen - 1;
        int x = walkRoute[k * 3], y = walkRoute[k * 3 + 1], z = walkRoute[k * 3 + 2];
        if (!g.in(x, y, z)) return false;
        char was = g.cur[ci];
        g.cur[ci] = (char) st;
        boolean usableWas = witnessUsable, learnWas = witnessLearn;
        witnessUsable = false; witnessLearn = false;
        try { return !wayOut(x, y, z, acceptTraps); } finally { g.cur[ci] = was; witnessUsable = usableWas; witnessLearn = learnWas; }
    }

    /** Before leaving a spot: place whatever else is allowed and within reach from here. */
    void sweepHere() {
        if (colNext == null || sweeping) return;
        sweeping = true;
        // (profile: a sweep from the same cell with no tick and no change to the world since the last one, which put
        // nothing in place: it asks the same questions again)
        boolean repeat = ticks == sweepTicks && worldEdits == sweepEdits && g.idx(cx(), cy(), cz()) == sweepCell && sweepNone;
        // SWEEP_ONCE (MCB_NO_SWEEPONCE turns it off): such a sweep is left out. A bot shut in where it stands tries one
        // stance after another; each try swept first (two failing searches for every cell in reach) and then found
        // no route, without a tick in between - for hours on he4afb455.
        if (repeat && SWEEP_ONCE) { sweeping = false; sweepRepeats++; return; }
        long e0 = nav.totalExpanded;
        long placedWas = placed;
        try {
            boolean again = true;
            int rounds = 0;
            while (again && rounds++ < 40) {
                again = false;
                int bx = cx(), by = cy(), bz = cz();
                for (int dz = -4; dz <= 4; dz++) for (int dx = -4; dx <= 4; dx++) {
                    int x = bx + dx, z = bz + dz;
                    if (x < g.ox || z < g.oz || x >= g.ox + g.sx || z >= g.oz + g.sz) continue;
                    int y = colNext[col(x, z)];
                    if (y == NONE || y > by + 5 || y < by - 5 || !eligible(x, z)) continue;
                    int i = g.idx(x, y, z);
                    int t = g.tgt[i];
                    Spec sp = spec(t);
                    if (!sp.placeable || g.cur[i] != 0 || count(sp.item) == 0 || bodyIn(x, y, z)) continue;
                    if (climbSweeping && sweepAvoid.contains(i)) continue;
                    if (ROPE_SEAL && !rope.isEmpty() && onRopeTop(i)) continue;
                    if (scaffoldInColumn[col(x, z)] != 0 && looseBelow(x, y, z)) continue;
                    if (placeFromHere(x, y, z, t, sp)) {
                        coverSwept++;   // (COVER_TOUR: what a tour step's sweep placed)
                        blocked.remove(i);
                        setNext(x, z, scanColumn(x, y + 1, z));
                        again = true;
                    }
                }
            }
        } finally {
            sweeping = false;
            if (repeat) { sweepRepeats++; sweepRepeatExpanded += nav.totalExpanded - e0; }
            sweeps++;
            sweepTicks = ticks; sweepEdits = worldEdits; sweepCell = g.idx(cx(), cy(), cz()); sweepNone = placed == placedWas;
        }
    }
    boolean sweeping;
    static final boolean SWEEP_ONCE = System.getenv("MCB_NO_SWEEPONCE") == null;
    long sweepTicks = -1, sweepEdits = -1; int sweepCell = -1; boolean sweepNone;
    public long sweeps, sweepRepeats, sweepRepeatExpanded;
    String sweepStats() { return sweeps + "/" + sweepRepeats + "/" + sweepRepeatExpanded; }
}
