package mcb.bot;

import mcb.build.ItemInfo;
import mcb.game.Stack;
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
 * The builder. It works through the target layer by layer from the ground up. For every cell it finds a place to
 * stand (on the ground, on what it has built, leaning over an edge, or on a temporary pillar) from which a click
 * on a neighbouring block face yields exactly the wanted block state, goes there and clicks. Materials come from
 * the supply chests. Temporary blocks are tracked and taken away again: pillars are dug down when the bot leaves
 * them, anything in the way of the build is removed before it would be covered, and what is left goes at the end.
 */
public final class Builder extends Supplies {
    /** A builder for the headless runs' and the singleplayer mod's world ({@link Rules#headless()}). */
    public Builder(Client c, Grid g, Site site, Oracle oracle) { this(c, g, site, oracle, Rules.headless()); }

    /** A builder for a world described by {@code rules} (the client mod passes {@link Rules#client(int)}). */
    public Builder(Client c, Grid g, Site site, Oracle oracle, Rules rules) { super(c, g, site, oracle, rules); }

    /** (The client mod) Called when an item the build needs is gone from inventory and containers alike: true when the
     *  owner has been asked and says there is more now (the call returns after the owner resumes). */
    public java.util.function.IntPredicate shortage;
    /** The owner was asked for temporary blocks since they last ran low ({@link #shortage}). */
    boolean looseAsked, lowAsked;
    /** Few loose blocks left and none in the containers: the owner is asked now, while the bot can still get down
     *  (once per such stretch). */
    /** RECYCLE (MCB_RECYCLE=1; scaffold experiment): with a finite supply, the bot's scaffolding ends up standing as columns
     *  (columns from the ground are kept as lifts) and, with none left in hand or in the chests, every way up after that is a
     *  pillar of loose blocks, put up and ridden down again. Instead: the nearest columns of its own that it does not stand
     *  on are brought down by their foot - the whole column (and anything hanging on it) comes down in a tick per piece and
     *  its drops fall round the foot, where the pickup collects them - until some 16 pieces are in hand again. */
    static final boolean RECYCLE = Sw.env("MCB_RECYCLE") != null;
    /** (descent experiment) MCB_RECYCLE=<n>, n > 1: recycle already when fewer than n pieces are in hand and in the chests. */
    static final int RECYCLE_AT = RECYCLE ? Integer.parseInt(Sw.env("MCB_RECYCLE")) : 0;
    long lastRecycle = Long.MIN_VALUE / 2;
    public long recycledColumns, recycledPieces;

    void recycleColumns() {
        lastRecycle = ticks;
        int had = count(towerItem);
        for (int round = 0; round < 4 && count(towerItem) < Math.max(16, RECYCLE_AT); round++) {
            int best = -1; long bestD = Long.MAX_VALUE;
            int bx = cx(), by = cy(), bz = cz();
            for (int i : scaffold) {
                if (!StateInfo.scaffolding[g.cur[i]]) continue;
                int x = g.xOf(i), y = g.yOf(i), z = g.zOf(i);
                if (scaffold.contains(i - g.nx * g.nz) && StateInfo.scaffolding[g.cur[i - g.nx * g.nz]]) continue;   // the foot only
                if (x == bx && z == bz) continue;                                                                   // not the bot's own column
                if (Grid.scafDistance(g.cur[i]) != 0) continue;                                                     // (a hanging piece: goes with its column)
                long d = Math.abs(x - bx) + Math.abs(z - bz) + 2L * Math.abs(y - by);
                if (d > 40 || d >= bestD) continue;
                int top = y; while (g.isTower(x, top + 1, z)) top++;
                if (top - y < 1) continue;                                                                          // (worth a trip: two or more pieces)
                best = i; bestD = d;
            }
            if (best < 0) break;
            String old = enter("recycle");
            boolean ok;
            try { ok = removeScaffold(best); } finally { activity = old; }
            if (!ok) break;
            recycledColumns++;
            collectFresh();
        }
        recycledPieces += Math.max(0, count(towerItem) - had);
        checkScaffold();
    }

    /** (scaffold experiment) counters for the run's row. */
    long downAtBuilt = -1, upAtBuilt = -1;
    @Override String scafExtra() { return "egTicks:" + (downAtBuilt < 0 ? -1 : ticks - buildTicks) + ",egDown:" + (downAtBuilt < 0 ? -1 : downTicks - downAtBuilt) + ",egUp:" + (upAtBuilt < 0 ? -1 : upTicks - upAtBuilt) + ",builtScaf:" + builtScaffold + ",rides:" + rides + ",rideLv:" + rideLevels + ",rideFails:" + rideFails + ",pillarMoves:" + nPillarMoves + ",bridgeMoves:" + nBridgeMoves + ",ufPieces:" + ufPieces + ",ufTicks:" + ufTicks + ",fastUndos:" + fastUndos + ",slides:" + slides + ",slideLv:" + slideLevels + "," + "fastTower:" + fastTowerPieces + ",climbGaps:" + climbGaps + ",wings:" + nWings + ",stilts:" + nStilts + ",stiltFails:" + stiltFails + ",recycledColumns:" + recycledColumns + ",recycledPieces:" + recycledPieces + ",colReused:" + colReused + ",climbSweeps:" + climbSweeps + ",ropeSeals:" + ropeSeals + ",safeUndos:" + safeUndos + ",safeUndoFails:" + safeUndoFails + ",noStrandKept:" + noStrandKept + ",climbSwept:" + climbSwept + ",ropeStays:" + ropeStays + ",ropeStayLow:" + ropeStayLow + ",ropeStayNoBack:" + ropeStayNoBack + ",ropeStayNewCol:" + ropeStayNewCol + ",ropeOrphaned:" + ropeOrphaned + ",stSelf:" + nSelf + ",stNat:" + nNatural + ",stLean:" + nLean + ",stCol:" + nPillarStance + ",towerBlocks:" + nTowerBlocks + ",digMoves:" + nDigMoves + ",mv:" + mvStats() + ",restockGuards:" + restockGuards + ",hangGuards:" + hangGuards + ",tbridges:" + tbridges + ",tbridgeFails:" + tbridgeFails + ",colSt:" + colStances + ",colPc:" + colPieces + ",colAlt:" + colAlt[0] + "/" + colAlt[1] + "/" + colAlt[2] + "/" + colAlt[3] + ",routeUp:" + routeK[0] + "/" + routeKT[0] + "/" + routeKP[0] + ",routeValley:" + routeK[1] + "/" + routeKT[1] + "/" + routeKP[1] + ",routeDownUp:" + routeK[2] + "/" + routeKT[2] + "/" + routeKP[2] + ",colAltPc:" + colAltPieces[0] + "/" + colAltPieces[1] + "/" + colAltPieces[2] + "/" + colAltPieces[3] + ","; }

    void askLow() {
        if (shortage == null || lowAsked) return;
        lowAsked = true;
        if (shortage.test(scaffoldItem)) { survey(); checkScaffold(); }
    }
    /** Loose blocks to be had from the supplies: always so for a depot site (its stock is not counted down to the
     *  last block); for registered containers, some of the kind in use or of another kind it can change to - else a
     *  trip to them for loose blocks would be for nothing. */

    /**
     * (The client mod) Clears the build box of what is in the way before building: every block in a cell where the target
     * has nothing, or something else, top layer first and the nearest first. Only cells the predicate allows (the
     * caller leaves out what cannot be broken by hand in reasonable time). Returns the cells that could not be cleared.
     */
    /** (survival) MCB_CLEARSTOCK: a trip to the containers before clearing the box, so that the clearing (which digs into
     *  natural terrain) is done with temporary blocks at hand to climb back out. */
    static final boolean CLEAR_STOCK = Sw.env("MCB_CLEARSTOCK") != null;
    /** FLOOD_SEAL (Body.FLOOD_SEAL): seal blocks put into water cells; the ones in the box are temporary (scaffold). */
    public long floodSeals, floodSealFails, floodFills, floodFillFails;
    final it.unimi.dsi.fastutil.ints.IntOpenHashSet fillTried = new it.unimi.dsi.fastutil.ints.IntOpenHashSet();
    final it.unimi.dsi.fastutil.ints.IntOpenHashSet sealCells = new it.unimi.dsi.fastutil.ints.IntOpenHashSet();
    private boolean sealing;
    @Override protected void beforeBreak(int x, int y, int z, int before) {
        // (only blocks of the box hold water back from it: outside, the bot breaks nothing but its own pieces, most of
        // them put into water - taking them away gives the water back its cell)
        if (sealing || !g.inBox(x, y, z) || floodSeals > 600) return;
        boolean ownSeal = sealCells.contains(g.idx(x, y, z));
        sealing = true;
        try {
            for (int d = 0; d < 6; d++) {
                if (DY[d] < 0) continue;   // (water does not rise into the cell from below)
                int nx = x + DX[d], ny = y + DY[d], nz = z + DZ[d];
                if (!g.in(nx, ny, nz) || !StateInfo.water[g.get(nx, ny, nz)]) continue;
                boolean inBox = g.inBox(nx, ny, nz);
                // (taking one of its own seals in the box away: only the water outside the box is shut off again)
                if (ownSeal && inBox) continue;
                if (sealWater(nx, ny, nz, inBox)) floodSeals++; else floodSealFails++;
            }
        } finally { sealing = false; }
    }

    /** FLOOD_SEAL: a loose block into the water cell (x,y,z) from where the bot stands (ANYFACE: any neighbour face in
     *  reach, such as the block about to be broken). */
    boolean sealWater(int x, int y, int z, boolean inBox) {
        if (count(scaffoldItem) == 0 || bodyIn(x, y, z)) return false;
        Spec ss = spec(scaffoldState);
        if (!tryPlace(x, y, z, scaffoldState, ss)) return false;
        if (verbose) log("flood seal " + rel(x, y, z) + (inBox ? " (in the box)" : ""));
        if (inBox) { addScaffold(x, y, z); sealCells.add(g.idx(x, y, z)); } else outSeals.add(g.idx(x, y, z));
        return true;
    }
    /** FLOOD_SEAL: its seal blocks outside the box (they stay; only unstrand takes one away again). */
    final it.unimi.dsi.fastutil.ints.IntOpenHashSet outSeals = new it.unimi.dsi.fastutil.ints.IntOpenHashSet();
    private boolean unstranding;
    @Override protected boolean mayBreak(int x, int y, int z) {
        return super.mayBreak(x, y, z) || (unstranding && g.in(x, y, z) && outSeals.contains(g.idx(x, y, z)));
    }

    /** FLOOD_SEAL: the bot stands in water (it ran into a dip, or the bot walked in) and cannot get to where it must:
     *  a 26.2 player does not climb a block out of water. Every water cell in reach at the feet and the head level
     *  but its own gets a loose block; flowing water in its own cell then drains. A source there: a filled cell
     *  beside it is opened again, the bot steps into it and fills its old cell (the source is gone; what ran into
     *  the new cell drains). True if the feet are dry at the end. */
    public long unstrands, unstrandFails;
    long lastUnstrand = -1000;
    @Override boolean unstrand() {
        int x = cx(), y = cy(), z = cz();
        if (!StateInfo.water[g.get(x, y, z)] || count(scaffoldItem) == 0) return false;
        if (StateInfo.water[g.get(x, y - 1, z)] || !g.in(x, y, z)) return false;   // (deep water: swimming)
        if (verbose) log("unstrand: in water at " + rel(x, y, z));
        unstranding = true;
        try { return unstrand0(x, y, z); } finally { unstranding = false; }
    }
    private boolean unstrand0(int x, int y, int z) {
        for (int round = 0; round < 3; round++) {
            for (int dy = 1; dy >= 0; dy--) for (int dz = -3; dz <= 3; dz++) for (int dx = -3; dx <= 3; dx++) {
                int nx = x + dx, ny = y + dy, nz = z + dz;
                if ((dx == 0 && dz == 0) || !g.in(nx, ny, nz) || !StateInfo.water[g.get(nx, ny, nz)]) continue;
                if (sealWater(nx, ny, nz, g.inBox(nx, ny, nz))) floodSeals++;
            }
            for (int k = 0; k < 40 && StateInfo.water[g.get(x, y, z)]; k++) tick();
            if (!StateInfo.water[g.get(x, y, z)]) { unstrands++; stranded = false; settle(); return true; }
            // a source under the bot: step aside into a neighbour it opens, then fill the old cell
            boolean moved = false;
            for (int d = 0; d < 4 && !moved; d++) {
                int nx = x + DX[d], nz = z + DZ[d];
                if (DY[d] != 0) continue;
                int w = g.get(nx, y, nz), h = g.get(nx, y + 1, nz);
                if (!StateInfo.walkThrough[h] || g.stand16(nx, y, nz) != 0 && !(w != 0 && !StateInfo.walkThrough[w])) continue;
                if (w != 0 && !StateInfo.walkThrough[w]) {
                    // (only a loose block of its own, put there just now or before)
                    if (StateInfo.loose[w] != StateInfo.loose[scaffoldState]) continue;
                    var e = c.eye();
                    if (!findBreak(nx, y, nz, e.x, e.y, e.z, click)) continue;
                    if (!breakBlock(nx, y, nz, click.ax, click.ay, click.az, 80)) continue;
                    if (g.in(nx, y, nz)) { unmarkStray(g.idx(nx, y, nz)); sealCells.remove(g.idx(nx, y, nz)); outSeals.remove(g.idx(nx, y, nz)); }
                }
                if (g.stand16(nx, y, nz) < 0) continue;
                for (int k = 0; k < 30 && !(cx() == nx && cz() == nz && Math.abs(c.x() - nx - 0.5) < 0.3 && Math.abs(c.z() - nz - 0.5) < 0.3); k++) {
                    c.look(yawTo(nx + 0.5 - c.x(), nz + 0.5 - c.z()), 30f);
                    c.keys(true, false, false, false, false, false, false);
                    tick();
                }
                c.releaseKeys(); tick();
                moved = cx() == nx && cz() == nz;
            }
            if (!moved) break;
            int ox = x, oz = z;
            x = cx(); z = cz();
            if (StateInfo.water[g.get(ox, y, oz)] && sealWater(ox, y, oz, g.inBox(ox, y, oz))) floodSeals++;
        }
        unstrandFails++;
        if (verbose) log("unstrand failed at " + rel(cx(), cy(), cz()));
        return !StateInfo.water[g.get(cx(), cy(), cz())];
    }

    public java.util.List<int[]> clearBox(java.util.function.IntPredicate allowed) {
        java.util.List<int[]> left = new java.util.ArrayList<>();
        if (CLEAR_STOCK) {
            boolean any = false;
            for (int y = g.oy; y < g.oy + g.sy && !any; y++) for (int z = g.oz; z < g.oz + g.sz && !any; z++) for (int x = g.ox; x < g.ox + g.sx && !any; x++) {
                int i = g.idx(x, y, z);
                if (clearWanted(i) && allowed.test(i)) any = true;
            }
            if (any) { colNext = new int[g.nx * g.nz]; java.util.Arrays.fill(colNext, NONE); restock(g.oy); }
        }
        String old = enter("clear");
        try {
            for (int y = g.oy + g.sy - 1; y >= g.oy; y--) {
                it.unimi.dsi.fastutil.ints.IntArrayList layer = new it.unimi.dsi.fastutil.ints.IntArrayList();
                for (int z = g.oz; z < g.oz + g.sz; z++) for (int x = g.ox; x < g.ox + g.sx; x++) {
                    int i = g.idx(x, y, z);
                    if (clearWanted(i) && allowed.test(i)) layer.add(i);
                }
                int guard = 0;
                while (!layer.isEmpty() && guard++ < 100000) {
                    // the nearest first
                    int best = -1; double bd = Double.MAX_VALUE;
                    for (int k = 0; k < layer.size(); k++) {
                        int i = layer.getInt(k);
                        double dx = g.xOf(i) + 0.5 - c.x(), dy = g.yOf(i) - c.y(), dz = g.zOf(i) + 0.5 - c.z();
                        double d = dx * dx + dy * dy * 2 + dz * dz;
                        if (d < bd) { bd = d; best = k; }
                    }
                    int i = layer.removeInt(best);
                    if (!clearWanted(i)) continue;
                    if (!clearCell(i)) left.add(new int[] {g.xOf(i), g.yOf(i), g.zOf(i), g.cur[i]});
                }
            }
        } finally { enter(old); }
        undoRope();
        return left;
    }

    /** A block where the target has nothing or something of another kind. */
    public boolean clearWanted(int i) {
        int w = g.cur[i];
        if (w == 0 || scaffold.contains(i)) return false;
        int t = g.tgt[i];
        if (t != 0 && (matches(w, t) || StateInfo.loose[w] == StateInfo.loose[t])) return false;
        return true;
    }

    private boolean clearCell(int i) {
        int x = g.xOf(i), y = g.yOf(i), z = g.zOf(i);
        for (int attempt = 0; attempt < 3; attempt++) {
            if (!clearWanted(i)) return true;
            if (!c.onGround()) settle();
            var e = c.eye();
            if (findBreak(x, y, z, e.x, e.y, e.z, click)) {
                if (breakBlock(x, y, z, click.ax, click.ay, click.az, Math.max(80, breakTicks(g.get(x, y, z)) * 2))) { settle(); return true; }
            }
            Stance st = planStance(x, y, z, null, true);
            if (st == null) return false;
            if (!goTo(st)) { badStand.add(g.idx(st.x, st.y, st.z)); replans++; }
        }
        return !clearWanted(i);
    }

    /**
     * Order of work. Every column is built bottom-up, and a column may only take its next block when none of its
     * eight neighbours still has something lower to do. So the build front never roofs over unfinished work, wide
     * masses rise as terraces the bot can walk on, and a lone pillar or tower is finished in one visit. Among the
     * cells that are allowed, the bot takes the one nearest to it.
     */
    public void run() {
        try {
            colNext = new int[g.nx * g.nz];
            java.util.Arrays.fill(colNext, NONE);
            tilesX = (g.sx + 7) >> 3; tilesZ = (g.sz + 7) >> 3;
            tilePending = new int[tilesX * tilesZ];
            for (int z = g.oz; z < g.oz + g.sz; z++) for (int x = g.ox; x < g.ox + g.sx; x++) setNext(x, z, scanColumn(x, g.oy, z));
            if (Trace.sink != null) Trace.sink.event(ticks, "phase", Trace.NO, 0, 0, "start");
            restock(g.oy);
            if (Trace.sink != null) Trace.sink.event(ticks, "phase", Trace.NO, 0, 0, "main");
            mainLoop();
            // WALK_WAY: if none of the walkway is left hanging, the clean-up is the one it was (Rust's `walkdown` line before
            // this one - undo_rope and wings_down when wing_recs is not empty - is left out: wing_recs stays empty without it)
            if (!wingsHang) setHangFloor(false);
            // what was put off: one more try each, now that everything else stands - first from places the bot can
            // leave again, then from anywhere (it breaks its way out afterwards and repairs that from outside)
            { int nd = 0; for (int cell : deferred) if (needs(cell)) nd++; noteMainDone(nd); if (Trace.sink != null) Trace.sink.event(ticks, "phase", Trace.NO, 0, 0, "deferred (" + nd + " put off)"); }
            mainDone = true; egScafAtMain = scaffoldPlaced; long[] egPre = egMark();
            lateToo = false;
            deferredPass(false);
            undoRope();
            reconcile();
            layerNow = Integer.MAX_VALUE;
            // then trapdoors and doors that only open by redstone
            if (Trace.sink != null) Trace.sink.event(ticks, "phase", Trace.NO, 0, 0, "late kinds");
            lateToo = true;
            deferredPass(false);
            undoRope();
            reconcile();
            egStageEnd("pre", egPre);
            status = "built";
            buildTicks = ticks; buildWallMs = System.currentTimeMillis() - wallStart;
            builtUse = new java.util.TreeMap<>(tickUse); builtScaffold = scaffold.size();
            downAtBuilt = downTicks; upAtBuilt = upTicks;
            if (Trace.sink != null) Trace.sink.event(ticks, "phase", Trace.NO, 0, 0, "end game");
            endGame();
            // (multibot round 2, -Dhelp=true) through with its own clean-up: take over part of a partner's standing
            // scaffolding (whole columns of it, away from where the partner is) and clean that up too, again and again
            if (helpClean != null) for (int h = 0; h < 40 && !timeShort() && helpClean.getAsBoolean(); h++) {
                long h0 = ticks; int had = scaffold.size();
                helps++; endGame(); helpTicks += ticks - h0;
                // (HELP_STOP) what was taken over mostly still stands: this bot is no use at it, stop helping
                if (HELP_STOP && scaffold.size() * 2 > had) break;
            }
            // (multibot round 2, -Dshare=true) through with its own: take over columns a partner still has cells left
            // in (put off, failed), with their stock, and build them as the rest of the programme was (MultiRun.steal2)
            if (shareTail != null) for (int h = 0; h < 40 && !timeShort() && shareTail.getAsBoolean(); h++) {
                long h0 = ticks; shares++;
                mainLoop();
                deferredPass(false);
                undoRope();
                reconcile();
                deferredPass(true);
                undoRope();
                reconcile();
                endGame();
                shareTicks += ticks - h0;
            }
            // (multibot) the repair pass is had once, by the last bot still at work, over the whole build: it takes
            // over every cell and whatever temporary blocks its partners left standing (soloRepair answers that)
            // (multibot round 2) tail=own: each bot first repairs its own columns; tail=split: the bots wait for one
            // another, then split what is still bad by column (MultiRun.splitTail) and repair their parts side by side
            if (REPAIR) {
                if (Trace.sink != null) Trace.sink.event(ticks, "phase", Trace.NO, 0, 0, "repair");
                if (ownRepair) { long r0 = ticks; repair(); repairTicks += ticks - r0; }
                if (tailSplit != null && tailSplit.getAsBoolean()) { long r0 = ticks; repair(); repairTicks += ticks - r0; splitRepairs++; }
                if (soloRepair == null || soloRepair.getAsBoolean()) { long r0 = ticks; repair(); repairTicks += ticks - r0; soloRepairTicks += ticks - r0; }
            }
            // OWN_DOWN: the last word on the scaffolding is had from the ground. The rounds above can end with the bot
            // up on the build, on what it put up to get there - and from up there it cannot take its own way down
            // away. It goes back to the chests, by whatever that takes, and takes down what can be had from there with
            // nothing new put up. (OD_FINAL: off, see Scaffolds.)
            if (Scaffolds.OWN_DOWN && Scaffolds.OD_FINAL && !scaffold.isEmpty() && !timeShort()) {
                comeDown();
                unreachable.clear();
                badStand.clear();
                noScaffoldNav = true;
                try { cleanup(); } finally { noScaffoldNav = false; }
                undoRope();
            }
            if (Trace.sink != null) Trace.sink.event(ticks, "phase", Trace.NO, 0, 0, "finish");
            for (int cell : deferred) if (needs(cell)) skip(cell, "no way to place");
            if (verbose && !scaffold.isEmpty()) {
                // what is the bot's situation, with scaffolding still standing?
                Site.Stock first = stock.get(0);
                boolean plain = search(standX(first), standY(first), standZ(first), 200000);
                int e1 = nav.expanded;
                nav.mine = this::mineTicks; nav.effort = 20;
                boolean mining = search(standX(first), standY(first), standZ(first), 200000);
                int e2 = nav.expanded;
                desperate = true;
                boolean anyhow = search(standX(first), standY(first), standZ(first), 200000);
                desperate = false;
                nav.mine = null; nav.effort = 1;
                StringBuilder sb = new StringBuilder("END with " + scaffold.size() + " scaffold blocks left; way to the chests: plain=" + plain + " (" + e1 + ") breaking=" + mining + " (" + e2 + ") stand=" + g.stand16(cx(), cy(), cz()) + " carried loose/scaffolding=" + count(scaffoldItem) + "/" + count(towerItem) + " in the chests=" + inDepot(scaffoldItem) + "/" + inDepot(towerItem) + " stranded=" + stranded + " around (y+2..y-1; rows z-1..z+1, cols x-1..x+1):");
                for (int dy = 2; dy >= -1; dy--) { sb.append(" | y").append(dy >= 0 ? "+" : "").append(dy).append(':'); for (int dz = -1; dz <= 1; dz++) for (int dx = -1; dx <= 1; dx++) sb.append(' ').append(StateInfo.name(g.get(cx() + dx, cy() + dy, cz() + dz))); }
                log(sb.toString());
            }
            if (Plan.TEMPLOG && verbose) for (int i : scaffold.toIntArray()) log("LEFT " + rel(g.xOf(i), g.yOf(i), g.zOf(i)) + " " + StateInfo.name(g.cur[i]) + " placed " + tempOrigin.get(i));
            status = "done";
        } catch (OutOfTime e) {
            status = died ? "died" : ticks - freed >= maxTicks ? "out of time" : "wall limit";
        }
        if (Trace.sink != null) Trace.sink.event(ticks, "run_end", Trace.NO, 0, 0, status);
        c.releaseKeys();
        c.holdAttack(false);
    }

    // ---- (multibot) work handed between bots (see mcb.headless.MultiRun)
    /** Asked when the bot has nothing of its own left in the main programme: true when it was given more. */
    public java.util.function.BooleanSupplier steal;
    /** Asked before the repair pass: false = skip it (a partner still at work will have it). */
    public java.util.function.BooleanSupplier soloRepair;
    /** (round 2) Asked after the own end game: true when part of a partner's scaffolding was handed over. */
    public java.util.function.BooleanSupplier helpClean, shareTail;
    public long shares, shareTicks;
    static final boolean HELP_STOP = Boolean.getBoolean("helpStop");
    /** (round 2) ticks by activity and scaffolding standing when "built" (what the tail after it is made of) */
    public java.util.TreeMap<String, Long> builtUse; public int builtScaffold;
    public long helps, helpTicks;
    /** (round 2) The pieces of temporary blocks standing (own). */
    public int tempCount() { return scaffold.size(); }
    /** (round 2) Repair the own columns first, before the solo/split pass. */
    public boolean ownRepair;
    /** (round 2) Waits for the partners, takes a share of what is still bad; true when that share has work. */
    public java.util.function.BooleanSupplier tailSplit;
    /** (round 2) ticks spent in repair passes / in the solo one / waiting at the tail barrier; split passes had */
    public long repairTicks, soloRepairTicks, waitTicks, splitRepairs;
    /** (round 2) taking stock from the chests just now (its ledger must not change under it) */
    public boolean isRestocking() { return restocking; }
    /** (round 2) A temporary block of mine is now a partner's to take down: forget it. */
    public void dropTemp(int i) { unmarkStray(i); }
    /** (round 2) Bad cells of a column by this bot's picture, whoever owns them (judge kinds 1-3). */
    public int badIn(int x, int z) {
        var m = mine; mine = null;
        try { int n = 0; for (int y = g.oy; y < g.oy + g.sy; y++) if (badKind(g.idx(x, y, z)) != 0) n++; return n; }
        finally { mine = m; }
    }
    /** (round 2) Adds what the missing/wrong cells of a column take (by item) into m, whoever owns them. */
    public void badItems(int x, int z, java.util.Map<Integer, Integer> m) {
        var mm = mine; mine = null;
        try {
            for (int y = g.oy; y < g.oy + g.sy; y++) {
                int i = g.idx(x, y, z), k = badKind(i);
                if (k != 1 && k != 2) continue;
                int t = g.tgt[i];
                if (StateInfo.itemCount[t] == 0) continue;
                m.merge(StateInfo.item[t], (int) StateInfo.itemCount[t], Integer::sum);
                int extra = StateInfo.contentItem[t];
                if (extra != mcb.build.ItemInfo.NONE) m.merge(extra, 1, Integer::sum);
            }
        } finally { mine = mm; }
    }
    /** Whatever stands in cell i is a temporary block to take down (a partner's, left behind). */
    public void adoptStray(int i) { if (g.cur[i] != 0 && markStray(i)) adopted++; }
    /** (multibot) partner temporary blocks seen and left alone; partner blocks taken over at the end. */
    public long partnerTemp, adopted;
    /** Cells of this bot's own temporary blocks. */
    public int[] tempCells() { return scaffold.toIntArray(); }
    /** Still in the main programme (cells may be taken from it). */
    public boolean inMain() { return colNext != null && !mainDone; }
    /** A column is no longer this bot's (ownership already changed): forget its next cell. */
    public void dropColumn(int x, int z) { setNext(x, z, NONE); }
    /** A column is now this bot's (ownership already changed): its next cell. */
    public void takeColumn(int x, int z) { setNext(x, z, scanColumn(x, g.oy, z)); }
    /** needs(i), for code outside the package. */
    public boolean wouldNeed(int i) { return needs(i); }
    /** Cells of a column still to do, by this bot's picture and ownership. */
    public int remainingIn(int x, int z) { int n = 0; for (int y = g.oy; y < g.oy + g.sy; y++) if (needs(g.idx(x, y, z))) n++; return n; }
    /** Target cells of a column still to do by this bot's picture, whoever owns them. */
    public int openIn(int x, int z) { int n = 0; for (int y = g.oy; y < g.oy + g.sy; y++) { int i = g.idx(x, y, z); int t = g.tgt[i]; if (t != 0 && !skipped.get(i) && !matches(g.cur[i], t) && !StateInfo.secondary[t]) n++; } return n; }

    /** True when the ticks left are about what taking down the standing scaffolding will need. */
    /** The main programme: the nearest allowed cell, again and again, until none is left or time is short. */
    void mainLoop() {
            int guard = 0;
            while (true) {
                // near the end of the time allowed: what stands must still be cleared of scaffolding, and a few
                // blocks short is better than scaffolding all over
                if (timeShort()) { if (Trace.sink != null) Trace.sink.event(ticks, "time_short", Trace.NO, 0, 0, (maxTicks + freed - ticks) + " ticks left, " + scaffold.size() + " temporary blocks standing"); if (verbose) log("time is running out: " + (maxTicks + freed - ticks) + " ticks left, " + scaffold.size() + " scaffold blocks standing - on to the clean-up"); break; }
                // COVER_TOUR: the spot nearby that serves the most cells first (coverTour)
                if (coverTour()) { guard = 0; continue; }
                int i = pickNext();
                if (i < 0) {
                    // (multibot) nothing of my own left that may go now: take over part of a partner's share
                    if (blocked.isEmpty() && steal != null && steal.getAsBoolean()) { guard = 0; continue; }
                    // everything that may go next has been tried and found no way: let those cells wait (they may
                    // hang from something built later) and move on above them
                    if (blocked.isEmpty()) break;
                    boolean any = false;
                    for (int cell : blocked.keySet().toIntArray()) {
                        blocked.remove(cell);
                        if (!needs(cell)) continue;
                        // Before the cell is put off until everything else stands: one more try, with the helper block
                        // that may rest on a second helper (placeHelper). By the time the passes after the main one
                        // get to it, an upright log that hangs in the air is walled in by its leaves, and every log
                        // of the trunk above it has waited in vain for the face of the one below. (Not in machines.)
                        if (!hasPistons()) {
                            int r;
                            helperChainNow = true;
                            try { r = doCell(cell); } finally { helperChainNow = false; }
                            reconcile();
                            if ((r != DEFER && !needs(cell)) || r == SKIP) {
                                if (r != SKIP) orphans++;
                                int x = g.xOf(cell), z = g.zOf(cell);
                                setNext(x, z, scanColumn(x, g.yOf(cell) + 1, z));
                                any = true;
                                continue;
                            }
                        }
                        deferred.add(cell);
                        deferReasons.merge("blocked when nothing else was left", 1, Integer::sum);
                        if (Trace.sink != null) Trace.sink.event(ticks, "defer", g.xOf(cell), g.yOf(cell), g.zOf(cell), "blocked when nothing else was left");
                        int x = g.xOf(cell), z = g.zOf(cell);
                        setNext(x, z, scanColumn(x, g.yOf(cell) + 1, z));
                        any = true;
                    }
                    if (!any && ++guard > 3) break;
                    continue;
                }
                guard = 0;
                work(i);
            }
    }

    // ------------------------------------------------------------------ COVER_TOUR (Rust cover.rs)
    // Stands chosen by the cells they serve, in the main pass of a build behind its pace. Measured in the simulator on
    // huge builds out of time: most stands are on the build's own finished blocks already, but each serves 3.7-5.6
    // cells, while the best spot within four blocks of a departure would serve 8-11 at once under the bot's own rules.
    // So: before the next cell is picked, a walk (nothing new put up) to the spot nearby that serves the most cells
    // now, and sweepHere there.

    /** COVER_TOUR (Rust `cover_on`): the main pass of a build behind its pace. The terms in the Rust order, behindPace()
     *  last (it latches); Rust's ckpt::armed has no Java counterpart. */
    boolean coverOn() {
        return COVER_TOUR && !mainDone && !cleaning && colNext != null && behindPace();
    }

    /** COVER_TOUR: scratch click for coverAt (Rust saves and restores `self.click` around its looks instead). */
    private final Click coverClick = new Click();

    /**
     * COVER_TOUR (Rust `cover_at`): the cells other than {@code skip} that a click from the eye of one standing at
     * (sx,sy,sz) would place now under the bot's own rules: the next cell of its column, the layer rule kept, a kind it
     * carries, not put off, a falling block only on something that holds it, not one the sweep passes over (loose
     * block below in a column with scaffolding), in reach and with a face to click. Stops counting at {@code cap}.
     */
    long coverAt(int sx, int sy, int sz, int skip, long cap) {
        int h = g.stand16(sx, sy, sz);
        if (h < 0) return 0;
        double ex = sx + 0.5, ey = sy + h / 16.0 + 1.62, ez = sz + 0.5;
        double r2 = (reach + 0.9) * (reach + 0.9);
        long n = 0;
        int lastItem = -1, lastCount = 0;
        all:
        for (int z = sz - 4; z <= sz + 4; z++) for (int x = sx - 4; x <= sx + 4; x++) {
            if (!g.inBox(x, g.oy, z)) continue;
            int y = colNext[col(x, z)];
            if (y == NONE || y > sy + 5 || y < sy - 4) continue;
            if (x == sx && z == sz && (y == sy || y == sy + 1)) continue;
            int i = g.idx(x, y, z);
            if (i == skip || g.cur[i] != 0 || deferred.contains(i)) continue;
            double cx = x + 0.5 - ex, cy = y + 0.5 - ey, cz = z + 0.5 - ez;
            if (cx * cx + cy * cy + cz * cz > r2) continue;
            int t = g.tgt[i];
            Spec sp = spec(t);
            // (the cheap column test first; the carried count for the last item asked is kept: nothing ticks in here)
            if (!sp.placeable || !eligible(x, z)) continue;
            if (sp.item != lastItem) { lastItem = sp.item; lastCount = count(sp.item); }
            if (lastCount == 0) continue;
            if (StateInfo.gravity[t]) { int b = g.get(x, y - 1, z); if (b == 0 || StateInfo.walkThrough[b] || StateInfo.replaceable[b]) continue; }
            if (blocked.containsKey(i) && blocked.get(i) == surroundings(i)) continue;
            if (scaffoldInColumn[col(x, z)] != 0 && looseBelow(x, y, z)) continue;
            if (findClick(x, y, z, sp.first, sp.table, ex, ey, ez, false, 63, coverClick)) { n++; if (n >= cap) break all; }
        }
        return n;
    }

    /** COVER_TOUR: score weight of a cell in quarters of a block (Rust MCSIM_COVW), least cells a spot must serve
     *  (MCSIM_COVK), how far across (MCSIM_COVR) and up or down (MCSIM_COVDY) spots are looked for: the Rust defaults. */
    static final int COVER_W = 8, COVER_K = 3, COVER_R = 4, COVER_DY = 3;

    /**
     * COVER_TOUR (Rust `cover_tour`): one step of the tour - the spot within COVER_R blocks (COVER_DY up or down) that
     * serves the most cells now (COVER_W quarters of a block a cell), less its distance, if it serves COVER_K or more;
     * walked to with nothing new put up and swept. Of the three best spots, the first one a route is found to is gone
     * to. True when target cells were placed there.
     */
    boolean coverTour() {
        if (!coverOn()) return false;
        guardHealth();
        // what is allowed from here goes first (the step must not walk off from cells in reach)
        sweepHere();
        if (!c.onGround()) return false;
        int bx = cx(), by = cy(), bz = cz();
        long now = ticks;
        for (var it = coverDud.int2LongEntrySet().fastIterator(); it.hasNext(); ) if (it.next().getLongValue() <= now) it.remove();
        // the three best spots, best first; a spot goes after those with the same score found before it (Rust: push,
        // stable sort by score descending, truncate to 3; a spot no better than the third of three is not taken)
        int[][] cands = new int[3][];
        int nc = 0;
        for (int sy = by - COVER_DY; sy <= by + COVER_DY; sy++) for (int sz = bz - COVER_R; sz <= bz + COVER_R; sz++) for (int sx = bx - COVER_R; sx <= bx + COVER_R; sx++) {
            if ((sx == bx && sy == by && sz == bz) || !g.in(sx, sy, sz) || g.stand16(sx, sy, sz) < 0) continue;
            int k = g.idx(sx, sy, sz);
            if (badStand.contains(k) || coverDud.containsKey(k)) continue;
            // no stand on a piece of the bot's own: the tour goes over the build and the ground
            if (g.in(sx, sy - 1, sz) && scaffold.contains(g.idx(sx, sy - 1, sz))) continue;
            int e = Math.max(Math.abs(sx - bx), Math.abs(sz - bz)) + 2 * Math.max(0, sy - by) + Math.max(0, by - sy);
            long n = coverAt(sx, sy, sz, -1, 64);
            if (n < COVER_K) continue;
            int score = COVER_W * (int) n - 4 * e;
            if (nc >= 3 && score <= cands[2][3]) continue;
            int p = Math.min(nc, 2);
            while (p > 0 && cands[p - 1][3] < score) { if (p < 3) cands[p] = cands[p - 1]; p--; }
            cands[p] = new int[] {sx, sy, sz, score};
            if (nc < 3) nc++;
        }
        for (int j = 0; j < nc; j++) {
            int sx = cands[j][0], sy = cands[j][1], sz = cands[j][2];
            // (the way there, and the route goTo makes again, with nothing new put up: no column, pillar or bridge)
            boolean gone;
            noScaffoldNav = true;
            try {
                if (!route(sx, sy, sz, 4000)) continue;
                coverMoves++;
                Stance st = new Stance();
                st.x = sx; st.y = sy; st.z = sz; st.lean = -1; st.cost = nav.goalCost;
                gone = goTo(st);
            } finally { noScaffoldNav = false; }
            int dud = g.idx(sx, sy, sz);
            if (!gone) { coverFails++; coverDud.put(dud, now + 20000); return false; }
            // (counted: target cells the sweep placed, not blocks put down on the way)
            long s0 = coverSwept;
            sweepHere();
            long got = coverSwept - s0;
            coverPlaced += got;
            if (got == 0) { coverFails++; coverDud.put(dud, now + 20000); return false; }
            return true;
        }
        return false;
    }

    /** (experiment onmove) One field for the result row: ticks by activity, by phase (main pass / end game), travel
     *  by move kind, and the ONMOVE counters. */
    public long omStops;
    public String profStr() {
        StringBuilder b = new StringBuilder();
        tickUse.forEach((k, v) -> b.append(k.replace(' ', '_').replace(':', '_')).append('=').append(v).append(','));
        b.append("|built=").append(buildTicks).append(",total=").append(ticks);
        b.append("|walk=").append(stepTicks[0]).append('/').append(stepTicks[1]).append('/').append(stepTicks[2]).append('/').append(stepTicks[3]);
        b.append(",routes=").append(travels).append(",travelT=").append(travelTicks);
        b.append("|mv=");
        for (int k = 0; k < 16; k++) if (moveTicks[k] > 0) b.append("WJDPBdcMCSTGLH?R".charAt(k)).append(moveTicks[k]).append(';');
        b.append("|om=").append(omTicks).append('/').append(omOpp).append('/').append(omOppCells).append('/').append(omPlaced).append('/').append(omFail).append('/').append(omWrong).append('/').append(omSealed);
        b.append("|settle=").append(settleTicks).append(",fastEnds=").append(fastEnds).append(",omStops=").append(omStops);
        b.append("|sweeps=").append(sweeps).append(",cover=").append(coverMoves).append('/').append(coverPlaced);
        return b.toString();
    }

    /** Everything after the build proper: the clean-up rounds, the put-off cells in between, the rounds that may
     *  break through, and the mending of what they broke. */
    void endGame() {
            egBest = Long.MAX_VALUE;
            long[] m0 = egMark();
            cleanup();
            websToo = true;
            // cells that waited for scaffolding under them to go
            deferredPass(false);
            undoRope();
            reconcile();
            cleanup();
            // (only now from places the bot may not get out of again: whatever shuts it in for good then costs the
            // scaffolding of that last errand, not all that stood at the end of the building)
            noRoofing = false;
            deferredPass(false);
            deferredPass(true);
            undoRope();
            reconcile();
            cleanup();
            egStageEnd("eg0", m0);
            egInRounds = true;
            for (int round = 0; round < 3 && (!scaffold.isEmpty() || anyDeferred()) && !timeShort(); round++) {
                long[] mr = egMark();
                // what is left is walled in: go in through the build, then put back what was taken out
                forceMine = true;
                acceptTraps = true;
                unreachable.clear();   // (what could not be reached before may be reachable by breaking through)
                badStand.clear();
                cleanup();
                forceMine = false;
                acceptTraps = false;
                undoRope();
                deferredPass(false);
                if (round > 0) deferredPass(true);
                undoRope();
                reconcile();
                cleanup();
                long needR = egNeed();
                boolean bestR = egStageEnd("egR", mr);
                // EG_CAP=best (as first written): stop at the first round with no new best in (cells to do + pieces
                // standing). That stopped right after a round that broke a cell out to get at a piece (need 0 -> 1,
                // standing 3 -> 2: no new best), before the next round's pass with traps accepted put it back - the cell
                // stayed missing and the pieces standing (gate hut, client hut). EG_CAP=1: the same, except after a round
                // that left more cells to do and no more pieces standing - it broke them out on the way, and the next
                // round (its pass with traps accepted) mends them. (Going on after any round that merely changed
                // something was too much: a repair's end game went 3 -> 2 cells, 4 -> 11 pieces, then 11 -> 28 in the
                // round that "only best" would not have run, and the final turns could not take those down - 081651c2.)
                boolean brokeOut = needR > mr[1] && scaffold.size() <= mr[2];
                if (EG_CAP && !bestR && (EG_CAP_BEST || !brokeOut)) break;
            }
            egInRounds = false;
            long[] mt = egMark();
            if (!scaffold.isEmpty()) {
                // the last cells may have been placed from somewhere the bot cannot leave: out it comes (breaking
                // through if it must), the scaffolding goes, the hole is mended from outside
                forceMine = true;
                unreachable.clear();
                badStand.clear();
                cleanup();
                forceMine = false;
                undoRope();
                deferredPass(false);
                undoRope();
                reconcile();
                cleanup();
                // shut in again while mending, or columns that only come down in a certain order: keep taking turns
                // (with new columns allowed / breaking through instead) for as long as that still removes something
                for (int turn = 0; turn < 4 && !scaffold.isEmpty(); turn++) {
                    int before = scaffold.size();
                    it.unimi.dsi.fastutil.ints.IntOpenHashSet stood = new it.unimi.dsi.fastutil.ints.IntOpenHashSet(scaffold);
                    forceMine = true;
                    unreachable.clear();
                    badStand.clear();
                    cleanup();
                    forceMine = false;
                    undoRope();
                    if (scaffold.isEmpty()) break;
                    unreachable.clear();
                    // (this late nothing new is put up to get at what is left: it would only have to come down again -
                    // a tower down a shaft for two blocks at its bottom ended as 28 blocks left instead of 2)
                    noScaffoldNav = true;
                    try { cleanup(); } finally { noScaffoldNav = false; }
                    undoRope();
                    // A round that breaks through gives up after a number of tries without getting below where it
                    // began - and what it put up on those tries to get at the rest stands where it stopped (a tree
                    // top: 4 pieces at the start, 104 at the end, 56 of them out of reach without new scaffolding).
                    // Those the bot can get at, it has just been there: they come down the ordinary way, with
                    // whatever that takes. The old pieces are left alone in this.
                    int put = 0;
                    for (int i : scaffold) if (!stood.contains(i)) put++;
                    if (put > 0) {
                        forcedWorse++;
                        unreachable.clear();
                        leaveAlone = stood;
                        try { cleanup(); } finally { leaveAlone = null; }
                        undoRope();
                        int still = 0;
                        for (int i : scaffold) if (!stood.contains(i)) still++;
                        tidied += put - still;
                        if (verbose) log("end game: " + put + " pieces of the round's own were out of reach without scaffolding, " + still + " of them still standing, " + scaffold.size() + " in all");
                        unreachable.clear();
                        noScaffoldNav = true;
                        try { cleanup(); } finally { noScaffoldNav = false; }
                        undoRope();
                    }
                    if (scaffold.size() >= before) break;
                }
                // The turns above break through the build to get at what stands behind it, and nothing after them
                // puts back what they broke (four pieces fewer for thirteen blocks of a wall missing). So: one more
                // pass, over the cells the bot broke out itself and nothing else (what never went in has had its
                // passes), with nothing new put up for it (scaffolding for this would stand at the end: in three
                // builds one to five pieces left became 40 to 112) and without breaking out again to get anywhere
                // (that broke more than was mended; nothing follows this pass, so the bot need not get back).
                if (EG_HOPE_LAST && !scaffold.isEmpty() && !timeShort()) {
                    hopeLast++;
                    egHopeOff = true;
                    forceMine = true;
                    unreachable.clear();
                    badStand.clear();
                    try { cleanup(); } finally { forceMine = false; egHopeOff = false; }
                    undoRope();
                }
                if (brokenToMend() > 0 && !timeShort()) {
                    int missing = brokenToMend();
                    unreachable.clear();
                    badStand.clear();
                    mendOnly = true;
                    noScaffoldNav = true;
                    try { deferredPass(false); } finally { noScaffoldNav = false; mendOnly = false; }
                    undoRope();
                    reconcile();
                    mended += missing - brokenToMend();
                }
                egStageEnd("egT", mt);
            }
    }

    // ------------------------------------------------------------------------------------------------ the repair pass
    /** On unless MCB_NO_REPAIR is set (simulator revision "repair", bot/repair.rs): when the programme is over and sections still fail by the bot's own picture, it
     *  takes them up again with its own routines. Up to three rounds: if more than six sections fail and more than
     *  150,000 ticks are left the whole build goes back into the main programme (the bot had stopped early);
     *  otherwise the failing sections with the fewest bad cells, up to 24, sections with machine parts left alone.
     *  Their bad cells are forgotten as "given up" and built again by the main loop, then tried with the helper rules
     *  and with the trap rules; then the whole end game runs again. A round that does not lower the bad cells is the
     *  last. */
    static final boolean REPAIR = System.getenv("MCB_NO_REPAIR") == null;

    /** What the judge would say of a cell, by the bot's picture: 0 right or not judged, 1 missing, 2 wrong, 3 left over. */
    int badKind(int i) {
        if (mine != null && !mine.test(i)) return 0;
        int a = g.tgt[i], w = g.cur[i];
        if (StateInfo.air[w]) w = 0;
        if (a != 0 && (StateInfo.decorative(a) || StateInfo.gameMaster(a))) return 0;
        if (a == 0) return w != 0 && !StateInfo.fluid[w] && !StateInfo.technical[w] && !StateInfo.secondary[w] ? 3 : 0;
        if (w == 0) return 1;
        return mcb.build.Judge.cellOk(a, w) ? 0 : 2;
    }

    /** The failing sections as {bad, missing + wrong, machine parts (0/1), x0, y0, z0, x1, y1, z1}; total[0] gets the bad cells of the build. */
    java.util.ArrayList<int[]> failingSections(long[] total) {
        java.util.ArrayList<int[]> out = new java.util.ArrayList<>();
        int nx = (g.sx + 15) >> 4, ny = (g.sy + 15) >> 4, nz = (g.sz + 15) >> 4;
        for (int cy = 0; cy < ny; cy++) for (int cz = 0; cz < nz; cz++) for (int cx = 0; cx < nx; cx++) {
            int x0 = g.ox + (cx << 4), y0 = g.oy + (cy << 4), z0 = g.oz + (cz << 4);
            int x1 = g.ox + Math.min(g.sx, (cx + 1) << 4) - 1, y1 = g.oy + Math.min(g.sy, (cy + 1) << 4) - 1, z1 = g.oz + Math.min(g.sz, (cz + 1) << 4) - 1;
            int tgt = 0, bad = 0, mw = 0, machine = 0;
            for (int y = y0; y <= y1; y++) for (int z = z0; z <= z1; z++) for (int x = x0; x <= x1; x++) {
                int i = g.idx(x, y, z), a = g.tgt[i];
                if (a != 0 && !StateInfo.decorative(a) && !StateInfo.gameMaster(a)) tgt++;
                if (a != 0) {
                    if (StateInfo.machine[a]) machine = 1;
                }
                int k = badKind(i);
                if (k != 0) { bad++; if (k != 3) mw++; }
            }
            total[0] += bad;
            if (tgt == 0 ? bad > 0 : (double) bad / tgt > 0.03) out.add(new int[]{bad, mw, machine, x0, y0, z0, x1, y1, z1});
        }
        return out;
    }

    /** Puts the bad target cells of a box back into the ordinary programme: no longer given up, put off or blocked,
     *  and the columns' next cell set back to the lowest of them. */
    int requeue(int x0, int y0, int z0, int x1, int y1, int z1) {
        int n = 0;
        for (int y = y0; y <= y1; y++) for (int z = z0; z <= z1; z++) for (int x = x0; x <= x1; x++) {
            int i = g.idx(x, y, z), k = badKind(i);
            if (k != 1 && k != 2) continue;
            if (skipped.get(i)) { skipped.clear(i); skippedCells--; }
            if (!needs(i)) continue;
            deferred.remove(i);
            tries.remove(i);
            blocked.remove(i);
            n++;
        }
        for (int z = z0; z <= z1; z++) for (int x = x0; x <= x1; x++) {
            int y = scanColumn(x, y0, z);
            if (y != NONE && y <= y1 && y < colNext[col(x, z)]) setNext(x, z, y);
        }
        return n;
    }

    /** On unless MCB_NO_EXCAVATE is set: in the repair pass, cells still bad and shut in by standing blocks are reached
     *  by a short shaft (excavate). */
    static final boolean EXCAVATE = System.getenv("MCB_NO_EXCAVATE") == null;

    boolean inBuild(int x, int y, int z) { return x >= g.ox && x < g.ox + g.sx && y >= g.oy && y < g.oy + g.sy && z >= g.oz && z < g.oz + g.sz; }

    /** Whatever stands in the cell is from now on a block to take away (as the bot treats strays). */
    boolean markStray(int i) {
        if (g.cur[i] == 0 || scaffold.contains(i)) return g.cur[i] != 0;
        int x = g.xOf(i), y = g.yOf(i), z = g.zOf(i);
        if (y < g.oy || isSupplyChest(x, y, z) || StateInfo.technical[g.cur[i]] || StateInfo.secondary[g.cur[i]]) return false;
        scaffold.add(i);
        scaffoldInColumn[col(x, z)]++;
        return true;
    }
    void unmarkStray(int i) { if (scaffold.remove(i)) scaffoldInColumn[col(g.xOf(i), g.zOf(i))]--; }

    /** Breaks whatever stands in a cell; true when the cell is empty afterwards. */
    boolean takeOut(int i) {
        if (g.cur[i] == 0) return true;
        boolean had = scaffold.contains(i);
        if (!markStray(i)) return false;
        boolean gone;
        mustRemove = true;
        try { gone = removeScaffold(i); } finally { mustRemove = false; }
        if (g.cur[i] != 0) { if (!had) unmarkStray(i); return false; }
        return gone;
    }

    /** One more try at a cell with the ordinary routine; true when it stands right afterwards (deferWhy says why not). */
    boolean tryCell(int i) {
        if (g.tgt[i] == 0) return false;
        if (skipped.get(i)) { skipped.clear(i); skippedCells--; }
        if (badKind(i) == 2 && !takeOut(i)) { deferWhy = "the wrong block there could not be taken out"; return false; }
        if (!needs(i)) return badKind(i) == 0;
        int r = doCell(i);
        reconcile();
        if (r == PLACED && !needs(i)) { deferred.remove(i); return true; }
        if (r != SKIP) deferred.add(i);
        return false;
    }

    /** Straight shafts to a cell from open space, fewest blocks first (up before sideways): the cells to break,
     *  outermost first. Open space is two free cells in a row beyond the last block, or the edge of the build. */
    java.util.ArrayList<int[]> shaftsFor(int i, int maxDepth) {
        int x = g.xOf(i), y = g.yOf(i), z = g.zOf(i);
        int[][] D = {{0, 1, 0}, {1, 0, 0}, {-1, 0, 0}, {0, 0, 1}, {0, 0, -1}};
        java.util.ArrayList<int[]> found = new java.util.ArrayList<>();
        java.util.ArrayList<Integer> cost = new java.util.ArrayList<>();
        for (int k = 0; k < D.length; k++) {
            it.unimi.dsi.fastutil.ints.IntArrayList solid = new it.unimi.dsi.fastutil.ints.IntArrayList();
            int air = 0;
            boolean open = false;
            for (int step = 1; step <= maxDepth + 8; step++) {
                int nx = x + D[k][0] * step, ny = y + D[k][1] * step, nz = z + D[k][2] * step;
                if (!g.in(nx, ny, nz)) { open = air >= 1 || solid.isEmpty(); break; }
                int n = g.idx(nx, ny, nz), w = g.cur[n], a = g.tgt[n];
                // another hole on the way: nothing to break, but not open space either
                if (w == 0 && inBuild(nx, ny, nz) && a != 0 && !StateInfo.decorative(a) && !StateInfo.gameMaster(a)) continue;
                if (w == 0 || StateInfo.walkThrough[w]) {
                    if (++air >= 2 || !inBuild(nx, ny, nz)) { open = true; break; }
                } else {
                    if (isSupplyChest(nx, ny, nz) || ny < g.oy || StateInfo.technical[w] || StateInfo.secondary[w]) break;
                    air = 0;
                    solid.add(n);
                    if (solid.size() > maxDepth) break;
                }
            }
            if (!open || solid.isEmpty() || solid.size() > maxDepth) continue;
            int[] shaft = new int[solid.size()];
            for (int q = 0; q < shaft.length; q++) shaft[q] = solid.getInt(shaft.length - 1 - q);
            int c = shaft.length * 2 + (k == 0 ? 0 : 1), at = 0;
            while (at < cost.size() && cost.get(at) <= c) at++;   // (stable: equal costs stay in the order up, east, west, south, north)
            found.add(at, shaft); cost.add(at, c);
        }
        return found;
    }

    /** For bad cells shut in by blocks that stand around them: a short straight shaft from the nearest open side, the
     *  cell put right through it, and the shaft closed again from the inside out - what a player does to mend a hole
     *  inside a wall. Only where every block taken out can be put back from the stock (what is broken drops nothing).
     *  Returns the cells put right. */
    int excavate(int[] cells) {
        undoRope();
        unreachable.clear();
        badStand.clear();
        boolean[] done = new boolean[cells.length];
        int fixed = 0;
        for (int n = 0; n < cells.length && n < 300; n++) {
            if (timeShort()) break;
            int bx = cx(), by = cy(), bz = cz(), k = -1;
            long best = Long.MAX_VALUE;
            for (int j = 0; j < cells.length; j++) {
                if (done[j]) continue;
                long d = Math.abs(g.xOf(cells[j]) - bx) + Math.abs(g.zOf(cells[j]) - bz) + 2L * Math.abs(g.yOf(cells[j]) - by);
                if (d < best) { best = d; k = j; }
            }
            if (k < 0) break;
            done[k] = true;
            int i = cells[k];
            if (badKind(i) == 0) continue;
            if (tryCell(i)) { fixed++; continue; }
            // a shaft only helps where the trouble is getting at the cell
            String why = String.valueOf(deferWhy);
            if (!(why.startsWith("no face") || why.startsWith("no way") || why.startsWith("could not get") || why.startsWith("click failed") || why.startsWith("would shut") || why.startsWith("the wrong block"))) continue;
            boolean ok = false;
            for (int[] shaft : shaftsFor(i, 4)) {
                // only what can be put back (one of the item for each block taken out, and one for the cell)
                java.util.HashMap<Integer, Integer> need = new java.util.HashMap<>();
                for (int v : shaft) if (g.cur[v] != 0 && g.tgt[v] != 0) need.merge(StateInfo.item[g.tgt[v]], 1, Integer::sum);
                if (g.cur[i] == 0) need.merge(StateInfo.item[g.tgt[i]], 1, Integer::sum);
                boolean enough = true;
                for (var e : need.entrySet()) if (count(e.getKey()) + inDepot(e.getKey()) < e.getValue() + 1) enough = false;
                if (!enough) continue;
                int opened = 0;
                for (int v : shaft) {
                    if (g.cur[v] == 0) { opened++; continue; }
                    boolean wasTarget = g.tgt[v] != 0 && matches(g.cur[v], g.tgt[v]);
                    if (!takeOut(v)) break;
                    if (wasTarget) { brokenOut.add(v); deferred.add(v); }
                    opened++;
                }
                if (opened == shaft.length) { unreachable.clear(); badStand.clear(); ok = tryCell(i); }
                // close the shaft, innermost first
                for (int q = opened - 1; q >= 0; q--) {
                    int v = shaft[q];
                    if (g.tgt[v] == 0 || !inBuild(g.xOf(v), g.yOf(v), g.zOf(v))) continue;
                    unreachable.clear(); badStand.clear();
                    tryCell(v);
                }
                undoRope();
                if (ok) break;
            }
            if (ok) fixed++;
        }
        undoRope();
        reconcile();
        return fixed;
    }

    void repair() {
        inRepair = true;
        for (int round = 0; round < 3; round++) {
            if (timeShort()) break;
            long[] mp = egMark();
            long[] before = new long[1];
            java.util.ArrayList<int[]> secs = failingSections(before);
            if (secs.isEmpty()) break;
            undoRope();
            unreachable.clear();
            badStand.clear();
            boolean whole = secs.size() > 6 && maxTicks + freed - ticks > 150000;
            int queued = 0;
            if (whole) queued = requeue(g.ox, g.oy, g.oz, g.ox + g.sx - 1, g.oy + g.sy - 1, g.oz + g.sz - 1);
            else {
                secs.sort((p, q) -> Integer.compare(p[0], q[0]));   // (a stable sort: sections of equal count stay in scan order)
                for (int n = 0; n < secs.size() && n < 24; n++) {
                    int[] s = secs.get(n);
                    if (s[2] != 0 || s[1] == 0) continue;
                    queued += requeue(s[3], s[4], s[5], s[6], s[7], s[8]);
                }
            }
            if (verbose) log("repair round " + round + ": " + secs.size() + " sections fail, " + before[0] + " bad cells in the build; " + queued + " cells taken up again" + (whole ? " (the whole build)" : ""));
            if (queued > 0) {
                boolean lateWas = lateToo; int layerWas = layerNow;
                mainLoop();
                lateToo = true;
                layerNow = Integer.MAX_VALUE;
                deferredPass(false);
                undoRope();
                reconcile();
                // the other ways of placing: a helper block that may rest on a second one, then with traps accepted
                helperChainNow = true;
                try { deferredPass(false); } finally { helperChainNow = false; }
                undoRope();
                deferredPass(true);
                undoRope();
                reconcile();
                // what is still bad in the sections taken up (the 24 with the fewest bad cells) and shut in by standing blocks
                if (EXCAVATE) {
                    if (whole) secs.sort((p, q) -> Integer.compare(p[0], q[0]));
                    it.unimi.dsi.fastutil.ints.IntArrayList cells = new it.unimi.dsi.fastutil.ints.IntArrayList();
                    for (int n = 0; n < secs.size() && n < 24; n++) {
                        int[] sc = secs.get(n);
                        if (sc[2] != 0 || sc[1] == 0) continue;
                        for (int y = sc[4]; y <= sc[7]; y++) for (int z = sc[5]; z <= sc[8]; z++) for (int x = sc[3]; x <= sc[6]; x++) { int i = g.idx(x, y, z), k = badKind(i); if (k == 1 || k == 2) cells.add(i); }
                    }
                    int fixed = excavate(cells.toIntArray());
                    if (verbose) log("repair round " + round + ": " + cells.size() + " cells still bad in those sections, " + fixed + " put right through a shaft");
                }
                lateToo = lateWas; layerNow = layerWas;
            }
            endGame();   // the clean-up again in full
            long[] after = new long[1];
            failingSections(after);
            egStageEnd("rep", mp);
            if (verbose) log("repair round " + round + ": bad cells " + before[0] + " -> " + after[0]);
            if (after[0] >= before[0]) break;
        }
    }

    /** OWN_DOWN: back to the chests, unless the bot can simply walk there from where it is. */
    void comeDown() {
        if (!c.onGround()) settle();
        int x = cx(), y = cy(), z = cz();
        if (g.in(x, y, z) && plainWayOut(x, y, z)) return;
        Stance st = new Stance();
        Site.Stock first = stock.get(0);
        st.x = standX(first); st.y = standY(first); st.z = standZ(first);
        goTo(st);
        undoRope();
    }

    boolean timeShort() { return maxTicks + freed - ticks < 45L * scaffold.size() + 40000; }

    /** Cells the bot broke out of the build itself that are still missing. */
    int brokenToMend() {
        int n = 0;
        for (int c : deferred) if (brokenOut.contains(c) && needs(c)) n++;
        return n;
    }

    static final boolean SAME_FAIL = System.getenv("MCB_NO_SAMEFAIL") == null;
    static final boolean SF_EARLY = Boolean.getBoolean("sfEarly");
    final java.util.HashMap<Integer, Long> failedAs = new java.util.HashMap<>();
    /** set when the repair pass begins (the build fails by the bot's own picture) */
    boolean inRepair;

    /** The rules in force, the blocks within two cells (scaffolding counted as nothing) and whether the block is in the inventory. */
    long failSig(int i, boolean traps) {
        long h = (traps ? 1 : 0) | (noRoofing ? 2 : 0) | (helperChainNow ? 4 : 0) | (forceMine ? 8 : 0) | (mendOnly ? 16 : 0) | (noScaffoldNav ? 32 : 0) | (lateToo ? 64 : 0);
        int x = g.xOf(i), y = g.yOf(i), z = g.zOf(i);
        for (int dy = -2; dy <= 2; dy++) for (int dz = -2; dz <= 2; dz++) for (int dx = -2; dx <= 2; dx++) {
            int v = 0;
            if (g.in(x + dx, y + dy, z + dz)) { int n = g.idx(x + dx, y + dy, z + dz); v = scaffold.contains(n) ? 0 : g.cur[n]; }
            h = h * 1000003L + v;
        }
        return h * 31 + (count(StateInfo.item[g.tgt[i]]) > 0 ? 1 : 0);
    }

    /** EG_SF2 (endgame experiment, MCB_EG_SF2; implies -DsfEarly): a cell that failed with "no face to click from
     *  anywhere" (no stance, pillar stances included, gives a click: geometry only) is not tried again under other rules
     *  (traps, breaking through ...) either, until something within two cells of it changes. */
    static final boolean EG_SF2 = Sw.env("MCB_EG_SF2") != null;
    /** EG_HOPE (endgame experiment, MCB_EG_HOPE): a piece of scaffolding that a clean-up allowed to break through left
     *  standing is not gone for again by the next such clean-up while nothing within two cells of it has changed (the
     *  end game's rounds ran that clean-up up to five times; on a few hopeless pieces each time ~4k ticks of breaking in,
     *  getting stuck and mending). Plain clean-ups still try them. */
    static final boolean EG_HOPE = System.getenv("MCB_EG_HOPE") != null;
    /** EG_HOPE_R (MCB_EG_HOPE=r): only in the end game's three rounds; the turns after them (the last word on what stands) try all */
    static final boolean EG_HOPE_R = "r".equals(System.getenv("MCB_EG_HOPE"));
    boolean egInRounds;
    /** EG_HOPE_LAST (MCB_EG_HOPE=last): as EG_HOPE, and when pieces still stand after the end game's last turns, one more
     *  clean-up that may break through goes for all of them (the pieces left standing fail the build) */
    static final boolean EG_HOPE_LAST = "last".equals(System.getenv("MCB_EG_HOPE"));
    boolean egHopeOff;
    public long hopeLast;
    final java.util.HashMap<Integer, Long> hopeAs = new java.util.HashMap<>();
    public long hopeSkipped;
    final java.util.HashMap<Integer, Long> noFaceAs = new java.util.HashMap<>();
    public long sf2Skips, egSwept;
    /** EG_SF2 radius (MCB_EG_SF2=<n>, n >= 3: the cells within n count; any other value: 2, as the samefail signature).
     *  Clicks are had from up to ~5 blocks away, so what makes a face reachable can stand further off than 2. */
    static final int EG_SF2_R = EG_SF2 && Sw.env("MCB_EG_SF2").matches("[0-9]+") && Integer.parseInt(Sw.env("MCB_EG_SF2")) >= 3 ? Integer.parseInt(Sw.env("MCB_EG_SF2")) : 2;
    long failSig0(int i) { return failSig0(i, 2); }
    long failSig0(int i, int r) {
        long h = 17;
        int x = g.xOf(i), y = g.yOf(i), z = g.zOf(i);
        for (int dy = -r; dy <= r; dy++) for (int dz = -r; dz <= r; dz++) for (int dx = -r; dx <= r; dx++) {
            int v = 0;
            if (g.in(x + dx, y + dy, z + dz)) { int n = g.idx(x + dx, y + dy, z + dz); v = scaffold.contains(n) ? 0 : g.cur[n]; }
            h = h * 1000003L + v;
        }
        return h * 31 + (count(StateInfo.item[g.tgt[i]]) > 0 ? 1 : 0);
    }
    /** EG_SWEEP (endgame experiment, MCB_EG_SWEEP): after a put-off cell's try, the other put-off cells within reach of
     *  where the bot stands go in from here, with nothing new put up (plain blocks only: no falling, multi, potted,
     *  scaffolding or door-order cells; the pass's own rules for late, cobweb and mend-only cells kept). */
    static final boolean EG_SWEEP = Sw.env("MCB_EG_SWEEP") != null;
    void egSweep(int[] cells, boolean[] done, boolean traps) {
        if (!c.onGround()) return;
        boolean again = true;
        for (int round = 0; again && round < 8; round++) {
            again = false;
            int bx = cx(), by = cy(), bz = cz();
            for (int j = 0; j < cells.length; j++) {
                if (done[j]) continue;
                int i = cells[j], x = g.xOf(i), y = g.yOf(i), z = g.zOf(i);
                if (Math.abs(x - bx) > 4 || Math.abs(z - bz) > 4 || y > by + 5 || y < by - 4) continue;
                if (!needs(i) || g.cur[i] != 0 || bodyIn(x, y, z)) continue;
                if (climbSweeping && sweepAvoid.contains(i)) continue;
                if (ROPE_SEAL && !rope.isEmpty() && onRopeTop(i)) continue;
                if (!lateToo && isLate(i)) continue;
                if (WEB_LATE && !websToo && isCobweb(g.tgt[i])) continue;
                if (mendOnly && !brokenOut.contains(i)) continue;
                if (waitsForDoor(i)) continue;
                int t = g.tgt[i];
                Spec sp = spec(t);
                if (!sp.placeable || sp.multi || sp.content != ItemInfo.NONE || StateInfo.gravity[t] || StateInfo.scaffolding[t] || StateInfo.tnt[t]) continue;
                if (count(sp.item) == 0) continue;
                if (noRoofing && g.in(x, y - 1, z) && scaffold.contains(g.idx(x, y - 1, z))) continue;
                if (placeFromHere(x, y, z, t, sp)) {
                    cellsPlaced++; egSwept++;
                    done[j] = true; deferred.remove(i); failedAs.remove(i); noFaceAs.remove(i);
                    egTry(i, PLACED, 0, 0, isLate(i));
                    again = true;
                }
            }
        }
    }

    /** RETRY_SCAF (client sites; MCB_NO_RETRYSCAF turns it off): a cell skipped because the bot's own scaffolding stood
     *  in it and would not come away then is taken up again once the clean-up has had it away. (The walk-way pieces
     *  of a client build behind its pace can stand in cells of the build: the shortage check's glass tower ended one
     *  glass short with nothing left standing.) */
    static final boolean RETRY_SCAF = System.getenv("MCB_NO_RETRYSCAF") == null;
    final IntOpenHashSet skipScaffold = new IntOpenHashSet();
    public long scafRetried;

    void deferredPass(boolean traps) {
        if (timeShort()) return;
        if (!skipScaffold.isEmpty()) {
            for (int i : skipScaffold.toIntArray()) {
                if (scaffold.contains(i)) continue;
                skipScaffold.remove(i);
                if (!skipped.get(i)) continue;
                skipped.clear(i); skippedCells--;
                if (needs(i)) { deferred.add(i); scafRetried++; }
            }
        }
        phase("deferred cells" + (traps ? " (traps accepted)" : "") + ": " + deferred.size());
        acceptTraps = traps;
        try {
            // nearest first, from wherever the last one left the bot (height counts double: every level is a climb)
            int[] cells = deferred.toIntArray();
            boolean[] done = new boolean[cells.length];
            egCellsNow = cells; egDoneNow = done;
            // OFF_STOCK_B (candidate "offstock", part b): the cells whose block the bot holds come first, nearest first as ever; a
            // cell of a kind it does not hold (which means a trip) is taken only when no cell is left that the load in hand serves
            boolean offs = Supplies.OFF_STOCK_B && mainDone;
            int[] kind = null;
            java.util.List<Integer> kinds = new java.util.ArrayList<>();
            if (offs) {
                kind = new int[cells.length];
                for (int j = 0; j < cells.length; j++) {
                    int it = StateInfo.item[g.tgt[cells[j]]];
                    int p = kinds.indexOf(it);
                    if (p < 0) { kinds.add(it); p = kinds.size() - 1; }
                    kind[j] = p;
                }
            }
            for (int n = 0; n < cells.length; n++) {
                int bx = cx(), by = cy(), bz = cz(), k = -1, kh = -1;
                long best = Long.MAX_VALUE, bestH = Long.MAX_VALUE;
                boolean[] held = null;
                if (offs) { held = new boolean[kinds.size()]; for (int q = 0; q < held.length; q++) held[q] = kinds.get(q) == ItemInfo.AIR || count(kinds.get(q)) > 0; }
                for (int j = 0; j < cells.length; j++) {
                    if (done[j]) continue;
                    long d = Math.abs(g.xOf(cells[j]) - bx) + Math.abs(g.zOf(cells[j]) - bz) + 2L * Math.abs(g.yOf(cells[j]) - by);
                    if (d < best) { best = d; k = j; }
                    if (offs && d < bestH && held[kind[j]]) { bestH = d; kh = j; }
                }
                if (offs && kh >= 0) k = kh;
                if (k < 0) break;
                done[k] = true;
                int cell = cells[k];
                if (timeShort()) break;
                if (!needs(cell)) { deferred.remove(cell); continue; }
                if (!lateToo && isLate(cell)) continue;
                if (WEB_LATE && !websToo && isCobweb(g.tgt[cell])) continue;   // (revision "weblate")
                if (mendOnly && !brokenOut.contains(cell)) continue;
                // (revision "samefail") in the repair pass: a cell that failed under these rules with these surroundings is
                // not tried again until something within two cells of it has changed (scaffolding not counted)
                // (multibot round 2, -DsfEarly=true: from the end of the main programme on, not only in the repair pass)
                boolean sf = SAME_FAIL && mainDone && (inRepair || SF_EARLY || EG_SF2);
                if (sf) {
                    Long was = failedAs.get(cell);
                    if (was != null && was == failSig(cell, traps)) continue;
                    // (EG_SF2) found with no face to click from anywhere: under any rules, until something nearby changes
                    if (EG_SF2 && !helperChainNow) { Long nf = noFaceAs.get(cell); if (nf != null && nf == failSig0(cell, EG_SF2_R)) { sf2Skips++; continue; } }
                }
                long eT0 = ticks, eS0 = scaffoldPlaced; boolean eLate = isLate(cell);
                int r = doCell(cell);
                if (mainDone) egTry(cell, r, ticks - eT0, scaffoldPlaced - eS0, eLate);
                if (r == PLACED) egRoundPlaced++;
                egRoundTries++;
                if (sf) { if (r == PLACED) failedAs.remove(cell); else failedAs.put(cell, failSig(cell, traps)); }
                if (sf && EG_SF2) { if (r == DEFER && "no face to click from anywhere".equals(deferWhy) && !helperChainNow) noFaceAs.put(cell, failSig0(cell, EG_SF2_R)); else noFaceAs.remove(cell); }
                // (EG_SWEEP) from where the bot is now: the other put-off cells it can place without a step
                if (EG_SWEEP && mainDone) egSweep(cells, done, traps);
                if (r != DEFER) deferred.remove(cell);
            }
        } finally {
            egCellsNow = null; egDoneNow = null;
            acceptTraps = false;
            if (mainDone && egRoundTries > 0) { egRounds++; if (egRoundPlaced == 0) egRoundsEmpty++; }
            egRoundTries = 0; egRoundPlaced = 0;
        }
    }

    int[] egCellsNow; boolean[] egDoneNow;
    /** CLIMB_SWEEP: from a level of a climb - in the main pass what sweepHere places, after it the put-off cells of the pass */
    @Override void climbSweep() {
        if (!c.onGround()) settle();
        if (!mainDone) { sweepHere(); return; }
        if (egCellsNow != null && !cleaning) egSweep(egCellsNow, egDoneNow, acceptTraps);
    }

    // ---- (endgame experiment) counters of the passes over put-off cells after the main programme; read only
    long egRoundTries, egRoundPlaced;
    public long egRounds, egRoundsEmpty, egCleanCalls, egCleanTicks, egCleanScaf, egClean1T, egClean1S, egClean1St, egCleanRestSt, egCleanEmpty;
    /** per cell: tries, ticks, scaffold put up, placed (0/1), late (0/1) */
    final java.util.HashMap<Integer, long[]> egCell = new java.util.HashMap<>();
    final java.util.TreeMap<String, Integer> egWhy = new java.util.TreeMap<>();
    void egTry(int cell, int r, long dt, long ds, boolean late) {
        long[] a = egCell.computeIfAbsent(cell, k -> new long[5]);
        a[0]++; a[1] += dt; a[2] += ds; if (r == PLACED) a[3] = 1; if (late) a[4] = 1;
        if (r != PLACED) egWhy.merge(r == SKIP ? "skip" : String.valueOf(deferWhy), 1, Integer::sum);
    }
    /** One field for the result row: what the end game was spent on. */
    public String egStats() {
        long tries = 0, tTry = 0, sTry = 0, okCells = 0, never = 0, tNever = 0, sNever = 0, trNever = 0, multi = 0, tMultiOk = 0, late = 0, tLate = 0, sLate = 0, lateNever = 0, wasted = 0, tWasted = 0, sWasted = 0;
        for (long[] a : egCell.values()) {
            tries += a[0]; tTry += a[1]; sTry += a[2];
            if (a[3] == 1) okCells++; else { never++; tNever += a[1]; sNever += a[2]; trNever += a[0]; }
            if (a[0] >= 2) multi++;
            if (a[4] == 1) { late++; tLate += a[1]; sLate += a[2]; if (a[3] == 0) lateNever++; }
        }
        StringBuilder w = new StringBuilder();
        egWhy.entrySet().stream().sorted((x, y) -> y.getValue() - x.getValue()).limit(4).forEach(e -> w.append(e.getKey().replace(' ', '_').replace(';', ',')).append(':').append(e.getValue()).append(','));
        return "post=" + (ticks - mainTicksAt) + ";main=" + mainTicksAt + ";built=" + buildTicks + ";rounds=" + egRounds + ";empty=" + egRoundsEmpty
            + ";cells=" + egCell.size() + ";ok=" + okCells + ";never=" + never + ";multi=" + multi + ";tries=" + tries + ";tTry=" + tTry + ";sTry=" + sTry
            + ";trNever=" + trNever + ";tNever=" + tNever + ";sNever=" + sNever + ";late=" + late + ";lateNever=" + lateNever + ";tLate=" + tLate + ";sLate=" + sLate
            + ";cleans=" + egCleanCalls + ";tClean=" + egCleanTicks + ";sClean=" + egCleanScaf + ";tClean1=" + egClean1T + ";sClean1=" + egClean1S + ";stand1=" + egClean1St + ";standRest=" + egCleanRestSt + ";cleanEmpty=" + egCleanEmpty + ";scafMain=" + scaffoldAtMain + ";scafPost=" + (scaffoldPlaced - egScafAtMain) + ";repairT=" + repairTicks + ";why=" + w + ";sf2=" + sf2Skips + ";swept=" + egSwept + ";kept=" + ropeKept + ";hope=" + hopeSkipped + ";hopeLast=" + hopeLast + ";stepoff=" + stepOffs + "/" + stepOffTries + "/" + stepOffFalls + ";st=" + egStageStr();
    }
    long egScafAtMain;
    @Override long egScafAtMain0() { return egScafAtMain; }
    /** per stage: ticks, ticks of stages that placed no cell and left no fewer pieces standing, count, useless count */
    final java.util.TreeMap<String, long[]> egStage = new java.util.TreeMap<>();
    String egStageStr() { StringBuilder b = new StringBuilder(); egStage.forEach((k, a) -> b.append(k).append(':').append(a[0]).append('/').append(a[1]).append('/').append(a[2]).append('/').append(a[3]).append(',')); return b.toString(); }
    long[] egMark() { return new long[] {ticks, egNeed(), scaffold.size()}; }
    /** EG_CAP: the least of (cells to do + pieces standing) at the end of any end-game round so far */
    long egBest = Long.MAX_VALUE;
    /** target cells still to do (by the bot's picture) */
    long egNeed() { long n = 0; for (int i = 0; i < g.tgt.length; i++) if (g.tgt[i] != 0 && needs(i)) n++; return n; }
    /** true when the stage since m left fewer target cells to do or fewer pieces standing */
    boolean egStageEnd(String name, long[] m) {
        long need = egNeed();
        // useful: less to do or fewer pieces standing than at its start, and (rounds) a new best of the two together
        boolean useful = need < m[1] || scaffold.size() < m[2];
        if (!name.equals("pre")) { if (need + scaffold.size() >= egBest) useful = false; else egBest = need + scaffold.size(); }
        long[] a = egStage.computeIfAbsent((inRepair ? "r" : "") + name, k -> new long[4]);
        long dt = ticks - m[0];
        if (verbose) log("EGSTAGE " + name + " ticks=" + dt + " useful=" + useful + " need " + m[1] + " -> " + need + " standing " + m[2] + " -> " + scaffold.size());
        a[0] += dt; a[2]++;
        if (!useful) { a[1] += dt; a[3]++; }
        return useful;
    }
    /** EG_CAP (endgame experiment, MCB_EG_CAP): the end game's rounds stop at the first one that placed no cell and left
     *  no fewer pieces standing (they ran 3 times while anything was put off, whether or not anything came of them) */
    static final boolean EG_CAP = Sw.env("MCB_EG_CAP") != null;
    static final boolean EG_CAP_BEST = "best".equals(Sw.env("MCB_EG_CAP"));

    /** Marks the start of a stage of the run in the log (with the tick, so that what each stage costs can be read off). */
    void phase(String what) { if (verbose) log("PHASE " + what + " | scaffold blocks standing: " + scaffold.size()); }

    boolean anyDeferred() {
        for (int cell : deferred) if (needs(cell)) return true;
        return false;
    }

    int scanColumn(int x, int fromY, int z) {
        for (int y = Math.max(fromY, g.oy); y < g.oy + g.sy; y++) {
            int i = g.idx(x, y, z);
            if (g.tgt[i] == 0 || !needs(i) || deferred.contains(i)) continue;
            // doors and the like wait until everything else is built
            if (isLate(i) || waitsForDoor(i)) { if (deferred.add(i)) deferReasons.merge(isLate(i) ? "late kind" : "door order", 1, Integer::sum); continue; }
            return y;
        }
        return NONE;
    }

    boolean eligible(int x, int z) {
        int y = colNext[col(x, z)];
        if (y == NONE) return false;
        for (int dz = -1; dz <= 1; dz++) for (int dx = -1; dx <= 1; dx++) {
            if (dx == 0 && dz == 0) continue;
            int nx = x + dx, nz = z + dz;
            if (nx < g.ox || nz < g.oz || nx >= g.ox + g.sx || nz >= g.oz + g.sz) continue;
            if (colNext[col(nx, nz)] < y) return false;
        }
        return true;
    }

    // pending columns are counted per 8x8 tile so that the search below can skip finished areas
    int tilesX, tilesZ;
    int[] tilePending;

    void setNext(int x, int z, int y) {
        int c0 = col(x, z);
        int old = colNext[c0];
        colNext[c0] = y;
        if (Trace.sink != null && Trace.full && old != y) Trace.sink.colHead(ticks, x, z, y);
        if ((old == NONE) != (y == NONE)) tilePending[((z - g.oz) >> 3) * tilesX + ((x - g.ox) >> 3)] += y == NONE ? -1 : 1;
    }

    /** ATTACHFIRST (MCB_ATTACHFIRST, bridging experiment): see pickNext. */
    static final boolean ATTACH_FIRST = Sw.env("MCB_ATTACHFIRST") != null;
    static final int ATTACH_PEN = Integer.parseInt(java.util.Objects.requireNonNullElse(Sw.env("MCB_ATTACH_PEN"), "300"));
    /** ATTACHFIRST with MCB_ATTACH_PER=k > 0: the penalty is k per empty level under the cell (the column it would take). */
    /** ATTACHFIRST: only cells with at least this many empty levels under them (MCB_ATTACH_MINH, default 0 = all). */
    static final int ATTACH_MINH = Integer.parseInt(java.util.Objects.requireNonNullElse(Sw.env("MCB_ATTACH_MINH"), "0"));
    static final int ATTACH_PER = Integer.parseInt(java.util.Objects.requireNonNullElse(Sw.env("MCB_ATTACH_PER"), "0"));
    int airBelow(int x, int y, int z) {
        int n = 0;
        for (int yy = y - 1; yy >= g.y0 && g.isAir(x, yy, z); yy--) n++;
        return n;
    }
    boolean laterAttach(int x, int y, int z) {
        for (int d = 0; d < 6; d++) {
            if (DY[d] > 0) continue;
            int nx = x + DX[d], ny = y + DY[d], nz = z + DZ[d];
            if (!g.inBox(nx, ny, nz)) continue;
            int n = g.idx(nx, ny, nz);
            if (g.tgt[n] != 0 && needs(n) && !deferred.contains(n) && !StateInfo.noCollision[g.tgt[n]]) return true;
        }
        return false;
    }
    int pnAtt, pnUn, pnBlocked;
    /** The allowed cell nearest to the bot, or -1. */
    int pickNext() {
        pnAtt = pnUn = pnBlocked = 0;
        int bx = Math.max(g.ox, Math.min(g.ox + g.sx - 1, cx())), bz = Math.max(g.oz, Math.min(g.oz + g.sz - 1, cz())), by = cy();
        int btx = (bx - g.ox) >> 3, btz = (bz - g.oz) >> 3;
        int best = -1;
        double bestCost = Double.MAX_VALUE;
        int maxR = Math.max(tilesX, tilesZ);
        carried.clear();
        for (int k = 0; k < 36; k++) { Stack st = c.inventorySlot(k); if (!st.isEmpty()) carried.add(st.getItem()); }
        for (int r = 0; r <= maxR; r++) {
            // every column in tile ring r is at least (r - 1) * 8 + 1 away
            if (best >= 0 && (r - 1) * 8 + 1 > bestCost) break;
            for (int dtz = -r; dtz <= r; dtz++) {
                int tz = btz + dtz;
                if (tz < 0 || tz >= tilesZ) continue;
                int step = (dtz == -r || dtz == r) ? 1 : 2 * r;
                for (int dtx = -r; dtx <= r; dtx += Math.max(1, step)) {
                    int tx = btx + dtx;
                    if (tx < 0 || tx >= tilesX || tilePending[tz * tilesX + tx] == 0) continue;
                    int x0 = g.ox + (tx << 3), z0 = g.oz + (tz << 3);
                    int x1 = Math.min(x0 + 8, g.ox + g.sx), z1 = Math.min(z0 + 8, g.oz + g.sz);
                    for (int z = z0; z < z1; z++) for (int x = x0; x < x1; x++) {
                        int y = colNext[col(x, z)];
                        if (y == NONE || !eligible(x, z)) continue;
                        int i = g.idx(x, y, z);
                        if (blocked.containsKey(i) && blocked.get(i) == surroundings(i)) { if (TRACE && verbose) pnBlocked++; continue; }
                        double cost = Math.max(Math.abs(x - bx), Math.abs(z - bz)) + 0.4 * Math.abs(y - by);
                        // cells with nothing to attach to yet are left for later: usually a neighbour arrives first
                        boolean attached = false;
                        for (int d = 0; d < 6 && !attached; d++) attached = g.get(x + DX[d], y + DY[d], z + DZ[d]) != 0;
                        if (!attached) cost += 60 + 2 * Math.max(0, y - by);
                        // ATTACHFIRST: a cell with nothing to attach to but a cell of the build still to come beside or
                        // below it gets something to attach to once that one stands: it waits for it (only cells with no
                        // such neighbour start a new part of the build, on a temporary support)
                        if (!attached && ATTACH_FIRST && laterAttach(x, y, z)) cost += ATTACH_PER > 0 ? ATTACH_PER * airBelow(x, y, z) : airBelow(x, y, z) >= ATTACH_MINH ? ATTACH_PEN : 0;
                        if (!carried.contains(StateInfo.item[g.tgt[i]])) cost += 400;
                        if (TRACE && verbose) { if (attached) { pnAtt++; } else pnUn++; }
                        if (cost < bestCost) { bestCost = cost; best = i; }
                    }
                }
            }
        }
        return best;
    }
    int escapeBudget = 40;

    /** (bridging experiment, instrument) per Nav move kind with any use: letter count/ticks. */
    String mvStats() {
        StringBuilder sb = new StringBuilder();
        String L = "WJDPBdcMCSTGLHKXRGwn";
        for (int m = 0; m < 18; m++) if (moveCount[m] > 0) sb.append(L.charAt(m)).append(moveCount[m]).append('/').append(moveTicks[m]).append(' ');
        return sb.toString().trim();
    }

    /** (debug) around (x,y,z): for each column within 2, levels y-4..y+4 as chars: '#' built target, '+' pending target,
     *  's' own temporary, 'x' other block, '.' air */
    String colDump(int x, int y, int z) {
        StringBuilder sb = new StringBuilder(" cols(y-4..y+4):");
        for (int dz = -2; dz <= 2; dz++) for (int dx = -2; dx <= 2; dx++) {
            sb.append(' ').append(dx).append(',').append(dz).append('=');
            for (int yy = y - 4; yy <= y + 4; yy++) {
                if (!g.in(x + dx, yy, z + dz)) { sb.append('?'); continue; }
                int i = g.idx(x + dx, yy, z + dz);
                char ch = g.cur[i] != 0 ? (scaffold.contains(i) ? 's' : g.tgt[i] != 0 ? '#' : 'x') : g.tgt[i] != 0 ? (deferred.contains(i) ? 'd' : '+') : '.';
                sb.append(ch);
            }
        }
        return sb.toString();
    }

    @Override void cellBuilt(int i) {
        int x = g.xOf(i), y = g.yOf(i), z = g.zOf(i);
        blocked.remove(i); tries.remove(i);
        if (colNext[col(x, z)] == y) setNext(x, z, scanColumn(x, y + 1, z));
        doorsReady();
    }

    long progressMark = -1, progressTick;

    void work(int i) {
        int x = g.xOf(i), y = g.yOf(i), z = g.zOf(i);
        layerNow = y;
        // watchdog: a long time without a single block placed or removed means the bot is going in circles
        if (placed + broken != progressMark) { progressMark = placed + broken; progressTick = ticks; }
        if (ticks - progressTick > 4000) { progressTick = ticks; if (Trace.sink != null) Trace.sink.event(ticks, "stuck", x, y, z, "no block placed or removed for 4000 ticks"); skip(i, "stuck"); setNext(x, z, scanColumn(x, y + 1, z)); badStand.clear(); return; }
        monitorExit();
        guardHealth();
        int r = doCell(i);
        reconcile();
        if (PARANOID && paranoidLogs < 3 && c.onGround() && g.stand16(cx(), cy(), cz()) >= 0 && !wayOut(cx(), cy(), cz())) {
            paranoidLogs++;
            StringBuilder sb = new StringBuilder("PARANOID: no way out after " + rel(x, y, z) + " " + StateInfo.name(g.tgt[i]) + " result=" + r + " stand=" + g.stand16(cx(), cy(), cz()) + "; around (y+3..y-1; rows z-1..z+1, cols x-1..x+1):");
            for (int dy = 3; dy >= -1; dy--) { sb.append(" | y").append(dy >= 0 ? "+" : "").append(dy).append(':'); for (int dz = -1; dz <= 1; dz++) for (int dx = -1; dx <= 1; dx++) sb.append(' ').append(StateInfo.name(g.get(cx() + dx, cy() + dy, cz() + dz)).replaceAll("\\[.*", "")); }
            log(sb.toString());
        }
        // placed but not yet in its final form (a slab still to be doubled, a pot still empty ...): keep it on the list
        if (r == PLACED && needs(i)) r = DEFER;
        if (r == DEFER) {
            // after a few vain tries the cell goes to the end of the queue so that the rest can go on
            if (tries.addTo(i, 1) >= 12) { deferred.add(i); deferReasons.merge(deferWhy, 1, Integer::sum); blocked.remove(i); setNext(x, z, scanColumn(x, y + 1, z)); if (Trace.sink != null) Trace.sink.event(ticks, "defer", x, y, z, deferWhy); }
            else { blocked.put(i, surroundings(i)); blockedWhy.merge(deferWhy, 1, Integer::sum); if (Trace.sink != null) Trace.sink.event(ticks, "block", x, y, z, deferWhy); }
            return;
        }
        blocked.remove(i);
        setNext(x, z, scanColumn(x, y + 1, z));
        doorsReady();
        if (r == PLACED && !deferred.isEmpty()) {
            // something that was waiting for this block?
            for (int d = 0; d < 6; d++) {
                int nx = x + DX[d], ny = y + DY[d], nz = z + DZ[d];
                if (!g.in(nx, ny, nz)) continue;
                int n = g.idx(nx, ny, nz);
                if (deferred.contains(n) && needs(n) && !isLate(n) && count(StateInfo.item[g.tgt[n]]) > 0 && doCell(n) != DEFER) deferred.remove(n);
            }
        }
    }

    /**
     * Doors that waited for the blocks beside them, and blocks that waited for a door (see waitsForDoor): once what
     * they waited for stands - however it got there - they go back into their column's queue, so that their material
     * is fetched and they are placed while the bot can still get at them.
     */
    void doorsReady() {
        while (!doorEvents.isEmpty()) {
            int p = doorEvents.removeInt(doorEvents.size() - 1);
            int[] waiters = doorWaiters.get(p);
            if (waiters == null || needs(p)) continue;
            for (int n : waiters) {
                if (!deferred.contains(n) || !needs(n) || isLate(n) || waitsForDoor(n)) continue;
                deferred.remove(n);
                int wx = g.xOf(n), wz = g.zOf(n), wy = g.yOf(n), cur = colNext[col(wx, wz)];
                if (cur == NONE || cur > wy) setNext(wx, wz, wy);
            }
        }
    }

    static final boolean MONITOR = System.getenv("MCB_NO_MONITOR") == null;
    private long lastMonitor = -100000;
    private boolean wasShut;

    /**
     * The safety invariant, sampled: from where the bot stands there is a way back to the chests (2 = with what
     * stands, 1 = with new scaffolding, 0 = none). Counts episodes of "none" and when the first began. Reads only:
     * the searches it makes leave no trace in what the bot remembers (checked: same ticks with and without).
     */
    void monitorExit() {
        if (!MONITOR || ticks - lastMonitor < 600 || !c.onGround() || !g.in(cx(), cy(), cz()) || g.stand16(cx(), cy(), cz()) < 0) return;
        lastMonitor = ticks;
        int tc = (int) trapChecks;
        int level = exitLevel(cx(), cy(), cz());
        trapChecks = tc;
        exitSamples[level]++;
        boolean shut = level == 0;
        if (shut && !wasShut) { shutEpisodes++; if (firstShut == 0) firstShut = ticks; }
        wasShut = shut;
    }

    long retreats;
    long retreatCount() { return retreats; }

    /**
     * Hurt (a magma floor, a brush with a campfire): get off whatever does it and wait until the damage has mended
     * (the world is peaceful: health comes back by itself).
     */
    // ------------------------------------------------------------------ (survival) eating, tools, the night
    /** MCB_EAT: eat when the food bar is down to 14 (or below 20 while hurt) and something to eat is carried. */
    static final boolean EAT = Sw.env("MCB_EAT") != null;
    /** MCB_SLEEP: at night go to the bed (Builder.bed), sleep; if the bed cannot be used, wait beside it until day. */
    static final boolean SLEEP = Sw.env("MCB_SLEEP") != null;
    /** MCB_HUTNIGHT (no beds, 9b9t): at nightfall into the supply hut, the doorway walled off from inside with two
     *  temporary blocks, the night waited out there; in the morning the blocks come down and work goes on. */
    static final boolean HUTNIGHT = Sw.env("MCB_HUTNIGHT") != null;
    public long hutNights, hutTicks;
    /** MCB_TORCHES: where the bot stands outside the box (not a target cell, on a full floor that is not its own) and the
     *  block light is under 8, it puts a torch at its feet (Builder.torchItem, from the kit): the paths and stands round
     *  the build get lit, and no monster spawns there. */
    static final boolean TORCHES = Sw.env("MCB_TORCHES") != null;
    /** (survival) the torch item id; -1 none. */
    public int torchItem = -1;
    public long torchesPlaced;
    /** MCB_FLEE (avoidance, not combat): hurt below 12 with a hostile mob within 6 blocks, the bot goes into the hut,
     *  walls the doorway and waits until healed (18) with no hostile within 16, then goes back to work. */
    static final boolean FLEE = Sw.env("MCB_FLEE") != null;
    public long flees, fleeTicks;
    /** (survival) Items that are food (set by the runner). */
    public final java.util.Set<Integer> foods = new java.util.HashSet<>();
    /** (survival) The bed: head cell x,y,z and the cell to stand in beside it; null = none. */
    public int[] bed;
    public long meals, sleeps, nightWaits, nightTicks;

    private boolean inCare, nightDone;
    /** (survival) What the runner calls after a respawn: eat / sleep if due. */
    public void careNow() { if (EAT || SLEEP) survivalCare(); }
    /** (MCB_RECOVER, the survival runner after a death) Walks to (x, y, z) without temporary blocks; true if there. */
    public boolean walkTo(int x, int y, int z, int maxExpand) {
        if (cx() == x && cy() == y && cz() == z) return true;
        boolean old = noScaffoldNav;
        noScaffoldNav = true;
        try { return search(x, y, z, maxExpand) && travel(); } finally { noScaffoldNav = old; }
    }
    /** (MCB_RECOVER) Stands still for n ticks (eats if due). */
    public void idle(int n) {
        c.releaseKeys();
        for (int i = 0; i < n && !c.dead(); i++) tick();
        if (EAT && !foods.isEmpty() && c.food() <= 14) eat();
    }
    /** (SLEEP) From every route search (BuildState.careHook): at nightfall, once a night, when standing on the ground
     *  and not on a rope of temporary blocks, the trip to the bed. */
    @Override void careHook() {
        if (FLEE && !inCare && bed != null && bed.length >= 12 && fleeDue()) { inCare = true; try { hideInHut(false); } finally { inCare = false; } return; }
        if (!(SLEEP || HUTNIGHT) || inCare || bed == null) return;
        if (!night()) { nightDone = false; return; }
        if (nightDone || !c.onGround() || !rope.isEmpty()) return;
        survivalCare();
    }

    void survivalCare() {
        if (c.dead() || inCare) return;
        inCare = true;
        try { survivalCare0(); } finally { inCare = false; }
    }

    void survivalCare0() {
        if (EAT && !foods.isEmpty() && (c.food() <= 14 || (c.food() < 20 && c.health() < 14))) eat();
        if (TORCHES && torchItem >= 0) torchHere();
        if (FLEE && bed != null && bed.length >= 12 && fleeDue()) hideInHut(false);
        if (SLEEP && bed != null && night() && !nightDone) { nightDone = true; sleepTrip(); }
        else if (HUTNIGHT && bed != null && bed.length >= 12 && night() && !nightDone) { nightDone = true; hutNight(); }
        if ((SLEEP || HUTNIGHT) && !night()) nightDone = false;
    }

    boolean night() { long t = c.dayTime(); return (t >= 12542 && t < 23460) || c.thunder(); }

    void eat() {
        int food = -1;
        for (int i = 0; i < 36 && food < 0; i++) { Stack s = c.inventorySlot(i); if (!s.isEmpty() && foods.contains(s.getItem())) food = s.getItem(); }
        if (food < 0 || !c.onGround() || !hold(food)) return;
        meals++;
        if (Trace.sink != null) Trace.sink.event(ticks, "eat", Trace.NO, 0, 0, "food " + c.food());
        int before = c.food();
        c.releaseKeys();
        c.allowItemUse(true);
        try {
            c.look(c.yaw(), -90f);
            c.holdUse(true);
            for (int t = 0; t < 45 && c.food() <= before && !c.dead(); t++) tick();
        } finally {
            c.holdUse(false);
            tick();
            c.allowItemUse(false);
        }
    }

    void sleepTrip() {
        if (!rope.isEmpty()) undoRope();
        int sx = bed[3], sy = bed[4], sz = bed[5];
        if (Trace.sink != null) Trace.sink.event(ticks, "night", sx, sy, sz, "to the bed at " + c.dayTime());
        long t0 = ticks;
        if (!(cx() == sx && cy() == sy && cz() == sz) && !(search(sx, sy, sz, 20000) && travel())) {
            if (verbose) log("night: no way to the bed");
            return;
        }
        for (int tries = 0; night() && !c.dead() && tries < 200; tries++) {
            if (!c.sleeping()) {
                lookAt(bed[0] + 0.5, bed[1] + 0.3, bed[2] + 0.5);
                tick();
                c.clickUse();
                tick();
            }
            if (c.sleeping()) { sleeps++; while (c.sleeping() && !c.dead()) tick(); }
            else { for (int w = 0; w < 100 && night(); w++) tick(); nightWaits++; }
            if (EAT && !foods.isEmpty() && c.food() <= 14) eat();
        }
        nightTicks += ticks - t0;
        if (Trace.sink != null) Trace.sink.event(ticks, "morning", Trace.NO, 0, 0, (ticks - t0) + " ticks");
    }

    /** HUTNIGHT: bed[6..8] = the hut's cell just inside the door, bed[9..11] = the cell behind it to stand in. */
    boolean fleeDue() { return c.health() < 12 && !c.dead() && c.hostilesNear(6) > 0; }

    void hutNight() { hideInHut(true); }

    /** Into the hut, doorway walled; night: until morning; flee: until healed and no hostile near (or 3000 ticks). */
    void hideInHut(boolean forNight) {
        if (!forNight) { flees++; }
        long f0 = ticks;
        if (!rope.isEmpty()) undoRope();
        int dx = bed[6], dy = bed[7], dz = bed[8], sx = bed[9], sy = bed[10], sz = bed[11];
        if (Trace.sink != null) Trace.sink.event(ticks, forNight ? "night" : "flee", sx, sy, sz, (forNight ? "into the hut at " : "hurt " + c.health() + ", hostiles near, into the hut at ") + c.dayTime());
        long t0 = ticks;
        if (!(cx() == sx && cy() == sy && cz() == sz) && !(search(sx, sy, sz, 20000) && travel())) { if (verbose) log("night: no way into the hut"); return; }
        if (forNight) hutNights++;
        boolean[] put = new boolean[2];
        if (count(scaffoldItem) >= 2) for (int k = 0; k < 2; k++) put[k] = putTemp(dx, dy + k, dz);
        long w0 = ticks;
        while (!c.dead() && (forNight ? night() : (ticks - w0 < 3000 && (c.health() < 18 || c.hostilesNear(16) > 0)))) {
            for (int w = 0; w < 100 && !c.dead() && (forNight ? night() : true); w++) tick();
            if (EAT && !foods.isEmpty() && (c.food() <= 14 || (c.food() < 20 && c.health() < 14))) eat();
            if (!forNight && HUTNIGHT && night()) forNight = true;   // (a flight that runs into the night: stay)
        }
        for (int k = 1; k >= 0; k--) if (put[k] && g.get(dx, dy + k, dz) != 0) {
            var e = c.eye();
            if (findBreak(dx, dy + k, dz, e.x, e.y, e.z, click)) breakBlock(dx, dy + k, dz, click.ax, click.ay, click.az, Math.max(40, breakTicks(g.get(dx, dy + k, dz)) * 2));
        }
        if (forNight) hutTicks += ticks - t0; else fleeTicks += ticks - f0;
        if (Trace.sink != null) Trace.sink.event(ticks, "morning", Trace.NO, 0, 0, (ticks - t0) + " ticks");
    }

    void torchHere() {
        if (!c.onGround() || count(torchItem) == 0) return;
        int x = cx(), y = cy(), z = cz();
        if (g.inBox(x, y, z) || !g.in(x, y - 1, z) || g.get(x, y, z) != 0 || c.blockLight(x, y, z) >= 8) return;
        int f = g.get(x, y - 1, z);
        if (!StateInfo.fullCube[f] || scaffold.contains(g.idx(x, y - 1, z)) || isSupplyChest(x, y - 1, z) || StateInfo.interactive[f]) return;
        if (!hold(torchItem)) return;
        c.look(c.yaw(), 90f);
        c.forceHit(new mcb.game.Hit(x + 0.5, y, z + 0.5, 1, x, y - 1, z, false));
        c.clickUse();
        tick();
        if (g.get(x, y, z) != 0) torchesPlaced++;
    }

    /** A temporary (loose) block into cell (x,y,z) from where the bot stands; true if it went in. */
    boolean putTemp(int x, int y, int z) {
        if (g.get(x, y, z) != 0 || !hold(scaffoldItem)) return false;
        var e = c.eye();
        if (!findClick(x, y, z, scaffoldState, null, e.x, e.y, e.z, false, 63, click)) return false;
        c.look(click.yaw, click.pitch);
        if (click.forced) c.forceHit(new mcb.game.Hit(click.ax, click.ay, click.az, click.face, click.nx, click.ny, click.nz, false));
        c.clickUse();
        tick();
        if (g.get(x, y, z) == 0) { tick(); if (g.get(x, y, z) == 0) return false; }
        placed++;
        addScaffold(x, y, z);
        return true;
    }

    @Override void guardHealth() {
        if (EAT || SLEEP || HUTNIGHT || TORCHES) survivalCare();
        if (Nav.SNOW_DIG && !c.dead()) snowEscape();
        if (c.health() >= 10 || c.dead()) return;
        retreats++;
        if (verbose && retreats <= 5) log("hurt (health " + c.health() + "): stepping aside to recover");
        if (!rope.isEmpty()) undoRope();
        int bx = cx(), by = cy(), bz = cz();
        if (!safeSpot(bx, by, bz)) {
            int best = -1, bestD = Integer.MAX_VALUE;
            for (int dy = -3; dy <= 3; dy++) for (int dz = -8; dz <= 8; dz++) for (int dx = -8; dx <= 8; dx++) {
                int x = bx + dx, y = by + dy, z = bz + dz;
                if (!g.in(x, y, z) || !safeSpot(x, y, z)) continue;
                int d = Math.abs(dx) + Math.abs(dz) + 2 * Math.abs(dy);
                if (d < bestD && (d < 6 || tryCount++ < 40) && search(x, y, z, 800) && nav.scaffoldMoves == 0 && nav.towerMoves == 0) { bestD = d; best = g.idx(x, y, z); }
            }
            tryCount = 0;
            if (best >= 0 && search(g.xOf(best), g.yOf(best), g.zOf(best), 800)) travel();
        }
        // MAGMA_SNEAK (revision "magmasneak"): no safe spot was reached and the bot still stands on the hot floor - crouch while
        // it waits (a sneaking player takes no harm from magma) instead of standing on it until the wait kills it
        boolean crouch = MAGMA_SNEAK && !holdSneak && (StateInfo.hot[g.get(cx(), cy() - 1, cz())] || StateInfo.hot[g.get(cx(), cy(), cz())]);
        if (crouch) c.keys(false, false, false, false, false, true, false);
        for (int n = 0; n < 500 && c.health() < 18 && !c.dead(); n++) tick();
        if (crouch) c.releaseKeys();
    }

    private int tryCount;

    boolean safeSpot(int x, int y, int z) {
        if (g.stand16(x, y, z) < 0) return false;
        int below = g.get(x, y - 1, z);
        return !StateInfo.hot[below] && !StateInfo.hot[g.get(x, y, z)];
    }

    static final boolean PARANOID = System.getenv("MCB_PARANOID") != null;
    int paranoidLogs;

    int surroundings(int i) {
        int x = g.xOf(i), y = g.yOf(i), z = g.zOf(i), h = 17;
        // (temporary blocks do not count as a change worth another try)
        for (int dy = -1; dy <= 1; dy++) for (int dz = -1; dz <= 1; dz++) for (int dx = -1; dx <= 1; dx++) {
            int nx = x + dx, ny = y + dy, nz = z + dz;
            h = h * 31 + (g.in(nx, ny, nz) && scaffold.contains(g.idx(nx, ny, nz)) ? 0 : g.get(nx, ny, nz));
        }
        return h;
    }

    int doCell(int i) {
        if (Trace.sink != null) Trace.sink.target(ticks, g.xOf(i), g.yOf(i), g.zOf(i));
        int r = doCell0(i);
        if (r == PLACED) cellsPlaced++;
        if (Trace.sink != null) Trace.sink.cellResult(ticks, g.xOf(i), g.yOf(i), g.zOf(i), r, r == PLACED ? "" : r == SKIP ? lastSkipWhy : deferWhy);
        return r;
    }

    /**
     * (the client mod) No temporary blocks carried, and none in the containers or no way to them: without them every cell
     * that needs a pillar, a bridge or a stand is skipped, one after another, the clean-up cannot reach what stands high,
     * and the build ends short with nothing said. The owner is asked ({@link #shortage}), once each time they run out.
     * A run with no one to ask (shortage null) goes on as it always did; the check itself changes nothing.
     */
    void askForLoose(int y) {
        if (shortage == null) return;
        switchLoose();
        boolean out = count(scaffoldItem) == 0 && (stranded || inDepot(scaffoldItem) == 0);
        if (!out) { looseAsked = false; if (count(scaffoldItem) >= 12 || looseInStock()) lowAsked = false; return; }
        if (looseAsked) return;
        looseAsked = true;
        looseOut++;
        if (Trace.sink != null) Trace.sink.event(ticks, "out_of_temp", Trace.NO, 0, 0, "no loose blocks carried or in the containers");
        if (shortage.test(scaffoldItem)) { survey(); restock(y); checkScaffold(); }
    }

    /** The clean-up needs temporary blocks too (to climb to what stands high): asked for first when there are none. */
    @Override void cleanup() {
        if (!scaffold.isEmpty()) askForLoose(cy());
        long eT0 = ticks, eS0 = scaffoldPlaced; int eSt = scaffold.size();
        if (EG_HOPE && forceMine && mainDone && leaveAlone == null && (egInRounds || !EG_HOPE_R) && !egHopeOff) {
            // (EG_HOPE) pieces a clean-up that could break through has already given up on, with nothing around them changed since
            IntOpenHashSet skip = new IntOpenHashSet();
            for (int i : scaffold) { Long h = hopeAs.get(i); if (h != null && h == failSig0(i)) skip.add(i); }
            hopeSkipped += skip.size();
            leaveAlone = skip;
            try { super.cleanup(); } finally { leaveAlone = null; }
            for (int i : scaffold) if (!skip.contains(i)) hopeAs.put(i, failSig0(i));
        } else
        super.cleanup();
        if (mainDone) {
            egCleanCalls++; egCleanTicks += ticks - eT0; egCleanScaf += scaffoldPlaced - eS0;
            if (egCleanCalls == 1) { egClean1T = ticks - eT0; egClean1S = scaffoldPlaced - eS0; egClean1St = eSt; } else egCleanRestSt += eSt;
            if (eSt == 0) egCleanEmpty++;
        }
    }

    /** ROPE_FAR: target cells placed, the target cells of the build, and whether the build was found behind its pace. */
    long cellsPlaced, cellsTotal = -1;
    boolean behind;

    /** CLIENT_PACE (client sites; MCB_CLIENT_PACE=off restores the old way): a client site has no tick budget (maxTicks
     *  unbounded), so the pace-gated speed-ups (ROPE_FAR, WALK_WAY, COVER_TOUR, NEAR_CLEAN, TOWER_SERVE, HUNG_BACK) never
     *  came on there. A client build counts as behind its pace from the start. */
    static final boolean CLIENT_PACE = !"off".equals(System.getenv("MCB_CLIENT_PACE"));

    /** DEPOT_PACE (MCB_NO_DEPOT_PACE turns it off): a depot build of at least DEPOT_PACE_MIN target cells counts as
     *  behind its pace from the start, as client builds do (CLIENT_PACE), so the pace-gated speed-ups (cover tour, far
     *  rope, walk-way wings, near clean ...) are on throughout. Full tier: ticks -20%; on the builds under 1000 cells
     *  the few ticks won came with lost builds (6be96f44, 012c962d), hence the floor. */
    static final boolean DEPOT_PACE = System.getenv("MCB_NO_DEPOT_PACE") == null;
    static final long DEPOT_PACE_MIN = Long.parseLong(System.getenv().getOrDefault("MCB_DEPOT_PACE_MIN", "1000"));

    /** ROPE_LITTER (depot builds; MCB_ROPE_LITTER=<n>, default 64, -1 turns it off): far rope (Scaffolds, ROPE_FAR)
     *  leaves the bot's way standing when the build is behind its pace. With DEPOT_PACE that is every big depot build,
     *  and the pieces left standing pile up (02dc970d: 2,822 orphaned, ticks 0.88M -> 2.16M). So while the bot takes a
     *  rope in (undoRope, main pass), the build does not count as behind its pace once more than n of the bot's loose
     *  blocks (not columns, not the rope itself) already stand: the bot walks back for its rope as before. Done here,
     *  around undoRope, so that P's Scaffolds stays as it is; in undoRope's main-pass part behindPace() is asked only
     *  by ROPE_FAR. Full tier: 284 = 284, ticks -4.0%, 02dc970d 2.16M -> 1.01M. */
    static final int ROPE_LITTER = Integer.parseInt(System.getenv().getOrDefault("MCB_ROPE_LITTER", "64"));
    private boolean undoingRope;
    public long litterRefused;
    @Override void undoRope() {
        boolean was = undoingRope;
        undoingRope = true;
        try { super.undoRope(); } finally { undoingRope = was; }
    }
    private boolean ropeLitterHigh() {
        if (ROPE_LITTER < 0 || !depot || cleaning || mainDone) return false;
        int n = -rope.size();
        for (var it = scaffold.iterator(); it.hasNext(); ) { int i = it.nextInt(); if (!StateInfo.scaffolding[g.cur[i]]) n++; }
        if (n <= ROPE_LITTER) return false;
        litterRefused++;
        return true;
    }

    /** ROPE_FAR: is the build behind its pace - at the rate so far, would placing every target cell alone take more
     *  than 60 % of the ticks allowed? Asked once 2 % of the cells (300 at least) stand; a build found behind stays so. */
    boolean behindPace() {
        if (undoingRope && ropeLitterHigh()) return false;
        if (behind) return true;
        if (cellsTotal < 0) { long n = 0; for (int t : g.tgt) if (t != 0) n++; cellsTotal = n; }
        if (!depot && CLIENT_PACE) return behind = true;
        if (depot && DEPOT_PACE && cellsTotal >= DEPOT_PACE_MIN) return behind = true;
        if (cellsPlaced < Math.max(300, cellsTotal / 50)) return false;
        behind = (double) ticks * cellsTotal / cellsPlaced > maxTicks * 0.60;
        return behind;
    }

    /** GATE_PLACE (MCB_NO_GATEPLACE turns it off): an open fence gate is placed with the facing its target has (a
     *  closed gate takes the facing of the look that places it), not merely along the right axis. Opening a gate that
     *  faces the target's way takes a click from any side but its back; one placed the other way round needs a click
     *  looking the target's way, which against a wall no stand gives (decor-loss: gates-corridor, 4 of 8 gates shut and
     *  backwards, in `blocked` silently). Tried from the usual stances, then from the fine search of placeClose
     *  (spots off the middle of a block: on the stairs beside a gate against a wall, at the wall side, looking down past
     *  the gate's far edge); otherwise the cell waits for the end, and then goes in either way round as before. */
    public long gateStrictPlaced, gateClose, gateLooseFallback;

    /** (survival) MCB_CELLCLEAR: a target cell held by another block that can be broken by hand in reasonable time
     *  (natural terrain the box clearing left: powder snow it could not reach, terrain uncovered later) is cleared from a
     *  stance and then placed, instead of being skipped as "occupied by another block". */
    static final boolean CELL_CLEAR = Sw.env("MCB_CELLCLEAR") != null;
    public long cellCleared;
    boolean cellClearable(int w) {
        if (StateInfo.fluid[w] || StateInfo.technical[w] || StateInfo.secondary[w]) return false;
        float h = StateInfo.destroyTime[w];
        return h >= 0 && h <= 3.0f;
    }

    int doCell0(int i) {
        if (WATCH != null && g.xOf(i) - g.ox == WATCH[0] && g.yOf(i) - g.oy == WATCH[1] && g.zOf(i) - g.oz == WATCH[2]) log("WATCH doCell: waitsForDoor=" + waitsForDoor(i) + " acceptTraps=" + acceptTraps + " deferred=" + deferred.contains(i));
        if (waitsForDoor(i)) { deferWhy = "door order"; return DEFER; }
        checkScaffold();
        if (RECYCLE && (RECYCLE_AT <= 1 ? !haveTower : count(towerItem) + (stranded ? 0 : inDepot(towerItem)) < RECYCLE_AT) && !cleaning && !mainDone && rope.isEmpty() && c.onGround() && pickupMode() && ticks - lastRecycle > 600) recycleColumns();
        int x = g.xOf(i), y = g.yOf(i), z = g.zOf(i);
        reclaimLoose(); collectDrops();
        askForLoose(y);
        int t = g.tgt[i];
        Spec sp = spec(t);
        if (!sp.placeable) { skip(i, "cannot be placed by hand: " + StateInfo.descriptionId[t].replace("block.minecraft.", "")); return SKIP; }
        // FLOOD_SEAL: water in the cell under a cell of the bottom layer (a dip below the floor the water ran into) is
        // filled with a loose block first: the bottom layer needs a face there, and the bot a floor (it stays: outside the box)
        if (FLOOD_SEAL && y == g.oy && g.in(x, y - 1, z) && StateInfo.water[g.get(x, y - 1, z)] && count(scaffoldItem) > 0 && fillTried.add(g.idx(x, y - 1, z))) {
            // (the ground changed: a way to the chests may be there now)
            if (attempt(x, y - 1, z, scaffoldState, spec(scaffoldState), false) == PLACED) { floodFills++; stranded = false; if (verbose) log("flood fill " + rel(x, y - 1, z)); }
            else floodFillFails++;
        }
        int w = g.cur[i];
        if (w != 0 && !(FLOOD_SEAL && StateInfo.water[w])) {
            if (scaffold.contains(i)) { long kept = keptForExit; if (!removeScaffold(i)) { if (keptForExit > kept) { deferWhy = "own way out stands in the cell"; return DEFER; } skip(i, "scaffold in the way"); if (!depot && RETRY_SCAF) skipScaffold.add(i); return SKIP; } }
            else if (sp.multi && StateInfo.block[w] == StateInfo.block[t]) { deferWhy = "top-up failed"; return topUp(x, y, z, t, sp) ? PLACED : DEFER; }
            else if (sp.content != ItemInfo.NONE && w == sp.first) { fillPot(x, y, z, t, sp); if (matches(g.get(x, y, z), t)) return PLACED; skip(i, "pot could not be filled"); return SKIP; }
            else if (StateInfo.loose[w] == StateInfo.loose[t]) {
                // there, but not set the way it should be (a door that should stand open, a repeater's delay ...)
                for (int attempt = 0; attempt < 4 && !matches(g.get(x, y, z), t); attempt++) {
                    if (!c.onGround()) settle();
                    if (!aimGate(x, y, z, t)) {
                        Stance st;
                        aimDirs = gateDirs(g.get(x, y, z), t);
                        try { st = planStance(x, y, z, null, true); } finally { aimDirs = 0xF; }
                        if (TRACE && verbose && failLogs++ < 300) log("adjust stance for " + rel(x, y, z) + " " + StateInfo.name(g.get(x, y, z)) + ": " + (st == null ? "none" : rel(st.x, st.y, st.z)) + " | standable=" + dbgStand + " clickOk=" + dbgClick + " navOk=" + dbgNav + " pillarCols=" + dbgPillar + " pillarClick=" + dbgPillarClick);
                        if (st == null || !goTo(st)) break;
                        if (!aimGate(x, y, z, t)) { badStand.add(g.idx(st.x, st.y, st.z)); continue; }
                    }
                    adjust(x, y, z, t);
                }
                if (matches(g.get(x, y, z), t)) return PLACED;
                skip(i, "could not be set right"); return SKIP;
            }
            else if (CELL_CLEAR && cellClearable(w) && clearCell(i) && g.cur[i] == 0) { cellCleared++; }   // (cleared: placed below)
            else { skip(i, "occupied by another block"); return SKIP; }
        }
        // ROPE_SEAL (with ROPE_STAY; on with MCB_ROPESEAL=1): the cell is where the top of the bot's own rope is
        // stood on (or the head room over it) - built, it seals the rope in under the build: the rope comes down first
        if (ROPE_SEAL && !rope.isEmpty() && onRopeTop(i)) { ropeSeals++; undoRope(); }
        int looseNow = LOOSE_ALL ? looseCarried() : count(scaffoldItem);
        if (looseNow < 12 && !stranded && !looseInStock()) askLow();
        if (count(sp.item) == 0 || (looseNow < 12 && !stranded && looseInStock())) {
            // cut off from the chests a moment ago: this cell waits; the way there is tried again later
            // (FLOOD_SEAL: stuck in water - drained, the way is tried again at once)
            if (FLOOD_SEAL && stranded && count(sp.item) == 0 && ticks - lastUnstrand > 200) { lastUnstrand = ticks; unstrand(); }
            if (stranded && count(sp.item) == 0 && ticks - strandedTick < 1200) { deferWhy = "stranded"; return DEFER; }
            mustFetch = sp.item;
            if (verbose) log("restock wanted: " + (count(sp.item) == 0 ? "no " + sp.item : "loose blocks low (" + count(scaffoldItem) + "/" + looseNow + ")") + " placed=" + placed + " for " + rel(x, y, z) + " free=" + freeSlots());
            restock(y);
            mustFetch = ItemInfo.NONE;
            // (the client mod) nothing of it in the containers any more: the owner is asked for more (the build waits), then
            // the containers are read again
            if (count(sp.item) == 0 && !stranded && inDepot(sp.item) == 0 && shortage != null && shortage.test(sp.item)) {
                survey();
                mustFetch = sp.item;
                restock(y);
                mustFetch = ItemInfo.NONE;
            }
            if (count(sp.item) == 0 && !stranded) { lastCollect = Math.min(lastCollect, ticks - 100); collectDrops(sp.item); }
            if (count(sp.item) == 0) {
                if (verbose) { int inStock = 0, entries = 0; for (Site.Stock st : stock) if (st.item == sp.item) { inStock += st.count; entries++; } log("OUT OF STOCK " + sp.item + ": depot has " + inStock + " in " + entries + " slots; free inventory slots " + freeSlots() + "; " + inventorySummary()); }
                skip(i, stranded ? "stranded without material" : "out of stock"); return SKIP;
            }
        }
        if (!clearBelow(x, y, z) && noRoofing) { deferWhy = "scaffold below"; return DEFER; }
        // scaffolding that is part of the build must not hang on the bot's own columns (it would come down with them)
        if (StateInfo.scaffolding[t]) {
            boolean held = false;
            int below = g.get(x, y - 1, z);
            boolean mineBelow = g.in(x, y - 1, z) && scaffold.contains(g.idx(x, y - 1, z));
            if (!mineBelow && (StateInfo.scaffolding[below] || StateInfo.sturdyTop[below])) held = true;
            for (int d = 0; d < 4 && !held; d++) {
                int nx = x + DXH[d], nz = z + DZH[d];
                held = g.isTower(nx, y, nz) && !scaffold.contains(g.idx(nx, y, nz));
            }
            if (!held) { deferWhy = "target scaffolding unsupported"; return DEFER; }
        }
        // TNT next to anything that carries power would go off the moment it is placed
        if (StateInfo.tnt[t] && c.neighborSignal(x, y, z)) {
            skip(i, "would be set off"); return SKIP;
        }
        // sand, gravel, anvils ...: only onto something that will stay there
        if (StateInfo.gravity[t]) {
            int below = g.get(x, y - 1, z);
            if (below == 0 || StateInfo.walkThrough[below] || StateInfo.replaceable[below] || (g.in(x, y - 1, z) && scaffold.contains(g.idx(x, y - 1, z)))) { deferWhy = "gravity block without support"; return DEFER; }
        }
        // GATE_PLACE: an open fence gate goes in already facing the target's way (see the switch)
        boolean gateCell = GATE_PLACE && StateInfo.fenceGate[t] && !StateInfo.closedGate[t] && gateDir(t) >= 0 && !gateLoose.contains(i);
        int r = attempt(x, y, z, t, sp, true);
        if (gateCell && r == DEFER) {
            // (from beside a gate against a wall only a spot off the middle of a block will do)
            if (placeClose(x, y, z, t, sp)) { fromClose++; gateClose++; r = PLACED; }
            else if (!mainDone) { deferWhy = "gate: no click that gives its facing yet"; return DEFER; }
        }
        // (the last resorts below wait until everything else stands: see placeHelper)
        boolean noFace = mainDone && r == DEFER && "no face to click from anywhere".equals(deferWhy);
        if (r == DEFER) {
            // no face to click that gives the wanted state: lend it one with a temporary block, then take that away
            // Once everything else stands (noFace): with the helper in place also the fine search of placeClose -
            // spots off the middle of a block, sneaking or not - and if this helper gives nothing, the next side of
            // the cell gets one. (An observer whose back is built up: only a helper on one particular side, seen
            // from one particular spot, gives the click that makes it look the right way.)
            helperSkip = 0;
            try {
                while (true) {
                    int helper = placeHelper(x, y, z, sp);
                    if (helper < 0) break;
                    int base = helperBase, dir = helperDir;
                    helperCell = helper;
                    try {
                        r = attempt(x, y, z, t, sp, false);
                        if (noFace && r == DEFER) {
                            forgetCloseFailed(g.idx(x, y, z));
                            if (placeClose(x, y, z, t, sp)) { fromClose++; helpedClose++; r = PLACED; }
                        }
                    } finally { helperCell = -1; }
                    mustRemove = true;
                    try { removeScaffold(helper); if (base >= 0) removeScaffold(base); } finally { mustRemove = false; }
                    if (r == PLACED) { helped++; if (base >= 0) chained++; }
                    if (!noFace || r != DEFER || dir < 0) break;
                    helperSkip |= 1 << dir;
                }
            } finally { helperSkip = 0; }
        }
        // still nowhere to click from: from inside the cell itself, if the thing is thin enough to stand beside
        if (r == DEFER && noFace && placeFromInside(x, y, z, t, sp)) { fromInside++; r = PLACED; }
        // ... or from right beside it, off the middle of the block and sneaking (things that want a steep view)
        if (r == DEFER && noFace && placeClose(x, y, z, t, sp)) { fromClose++; r = PLACED; }
        if (gateCell && r == PLACED) gateStrictPlaced++;
        if (gateCell && r != PLACED && mainDone) {
            // nowhere to give it its facing from: either way round, as before (opened later if some stand allows it)
            gateLoose.add(i);
            gateLooseFallback++;
            if (TRACE && verbose) log("gate " + rel(x, y, z) + " " + StateInfo.name(t) + ": no click with its facing; placed either way round");
            r = attempt(x, y, z, t, sp, true);
        }
        return r;
    }

    /** PLAN (gapsplan): planStance with the option (gap jumps) weighed against the plan without it; see {@link Plan}. */
    Stance planWeighed(int x, int y, int z, Spec sp) {
        Stance a = planStance(x, y, z, sp, false);
        if (a == null || !nav.gapOn || nav.gapMoves == 0) { Plan.last = null; return a; }
        Plan.Rec r = new Plan.Rec();
        r.aKind = Plan.kind(a); r.aCost = a.cost; r.aGaps = nav.gapMoves; r.aTower = nav.towerMoves; r.aScaf = nav.scaffoldMoves;
        r.aDist = Math.abs(a.x - cx()) + Math.abs(a.z - cz()); r.aDy = a.y - cy();
        // the same plan without the option (the caches that hold answers of searches are cleared around it: they
        // were found with the option on)
        unreachable.clear(); nav.dropKept();
        nav.gapOn = false;
        Stance b;
        int dS = dbgStand, dC = dbgClick, dN = dbgNav, dP = dbgPillar, dPC = dbgPillarClick, dU = dbgUnsafe;
        try { b = planStance(x, y, z, sp, false); } finally { nav.gapOn = true; unreachable.clear(); nav.dropKept(); }
        dbgStand = dS; dbgClick = dC; dbgNav = dN; dbgPillar = dP; dbgPillarClick = dPC; dbgUnsafe = dU;
        if (b != null) { r.bKind = Plan.kind(b); r.bCost = b.cost; r.bTower = nav.towerMoves; r.bScaf = nav.scaffoldMoves; r.same = b.x == a.x && b.y == a.y && b.z == a.z && b.lean == a.lean; r.bDist = Math.abs(b.x - cx()) + Math.abs(b.z - cz()); r.bDy = b.y - cy(); }
        Stance pick = Plan.choose(this, a, b, r);
        Plan.last = r;
        return pick;
    }

    /** Tries to place the cell from here or from a planned stance. */
    int attempt(int x, int y, int z, int t, Spec sp, boolean mayEscape) {
        wantHeld = sp.item;
        sealRefused = false;
        // (FLOOD_SEAL) the cell is where the bot wades in water it cannot jump out of: placing it from inside (a jump and a
        // block under the feet) fails there - the water is drained first
        if (FLOOD_SEAL && bodyIn(x, y, z) && Nav.wadeDeep(g.get(cx(), cy(), cz())) && ticks - lastUnstrand > 200) { lastUnstrand = ticks; unstrand(); }
        if (bodyIn(x, y, z)) {
            if (selfPlace(x, y, z, t, sp)) return PLACED;
        } else if (placeFromHere(x, y, z, t, sp)) return PLACED;
        // go somewhere better
        try {
        for (int attempt = 0; attempt < 3; attempt++) {
            avoidSeal = sealRefused && !acceptTraps ? sp.first : 0;
            Stance st = Plan.ON ? planWeighed(x, y, z, sp) : planStance(x, y, z, sp, false);
            if (mayEscape && st == null && dbgClick + dbgPillarClick > 0 && dbgNav == 0 && g.stand16(cx(), cy(), cz()) > 0 && escapeBudget-- > 0 && escapeFromHalfFloor()) {
                unreachable.clear();
                st = planStance(x, y, z, sp, false);
            }
            if (mayEscape && st == null && dbgClick + dbgPillarClick > 0 && dbgNav == 0) {
                if (++shutIn == 3) { unreachable.clear(); st = planStance(x, y, z, sp, false); }
            } else if (st != null) shutIn = 0;
            // (FLOOD_SEAL) in water with no way anywhere: drained, the stance is looked for again
            if (st == null && FLOOD_SEAL && ticks - lastUnstrand > 200 && StateInfo.water[g.get(cx(), cy(), cz())]) {
                lastUnstrand = ticks;
                if (unstrand()) st = Plan.ON ? planWeighed(x, y, z, sp) : planStance(x, y, z, sp, false);
            }
            if (st == null) {
                planFails++;
                if (verbose && (planFails <= 12 || (TRACE && planFails < 400))) {
                    StringBuilder sb = new StringBuilder("no stance for " + rel(x, y, z) + " " + StateInfo.name(t) + " table=" + (sp.table != null) + " neighbours:");
                    for (int d = 0; d < 6; d++) sb.append(' ').append(StateInfo.name(g.get(x + DX[d], y + DY[d], z + DZ[d])));
                    sb.append(" | dbg standable=" + dbgStand + " clickOk=" + dbgClick + " navOk=" + dbgNav + " pillarCols=" + dbgPillar + " pillarClick=" + dbgPillarClick);
                    log(sb.toString());
                    if (sp.table != null && dbgClick == 0 && clickDbgLogs++ < 1) {
                        for (int dz = -1; dz <= 1; dz += 2) {
                            int h = g.stand16(x, y, z + dz);
                            System.out.println("  stance " + rel(x, y, z + dz) + " stand=" + h);
                            if (h < 0) continue;
                            debugClick = true;
                            findClick(x, y, z, sp.first, sp.table, x + 0.5, y + h / 16.0 + 1.62, z + dz + 0.5, false, 0x3f, click);
                            debugClick = false;
                        }
                    }
                }
                deferWhy = sealRefused ? "would shut the bot in" : dbgClick + dbgPillarClick == 0 ? "no face to click from anywhere" : "no way to a spot";
                return DEFER;
            }
            if (TRACE && verbose && nav.towerMoves >= 8 && System.getenv("MCB_ALTROUTE") != null) {
                int tp = nav.towerPenalty, tm = nav.towerMoves, gc = nav.goalCost;
                nav.towerPenalty = 60;
                boolean ok2 = search(st.x, st.cap ? st.y - 1 : st.y, st.z, 40000);
                StringBuilder sb = new StringBuilder("ALTROUTE ok=" + ok2 + " towers " + tm + " -> " + nav.towerMoves + " loose=" + nav.scaffoldMoves + " cost " + gc + " -> " + nav.goalCost + ":");
                if (ok2) for (int k = 1; k < nav.length; k++) sb.append(' ').append("WJDPBdcMCSTGLHKXRGwn".charAt(nav.move[k]));
                log(sb.toString());
                nav.towerPenalty = tp;
                search(st.x, st.cap ? st.y - 1 : st.y, st.z, 40000);
            }
            if (TRACE && verbose && nav.towerMoves >= 8) log("BIGTOWER cell " + rel(x, y, z) + " stance " + rel(st.x, st.y, st.z) + " col=" + st.column + " lean=" + st.lean + " towers=" + nav.towerMoves + " | standable=" + dbgStand + " clickOk=" + dbgClick + " navOk=" + dbgNav + " pillarCols=" + dbgPillar + " pillarClick=" + dbgPillarClick + " bot=" + rel(cx(), cy(), cz()) + " pick att/un/blocked=" + pnAtt + "/" + pnUn + "/" + pnBlocked + colDump(x, y, z));
            long goT0 = ticks, goTw0 = nTowerBlocks;
            if (Trace.sink != null) Trace.sink.stand(ticks, x, y, z, st.x, st.y, st.z, st.lean, st.column, st.cap, st.cost);
            boolean gone;
            omGoal = g.idx(x, y, z); omStopped = false;
            try { gone = !goTo(st); } finally { omGoal = -1; }
            if (Plan.ON) Plan.went(this, st, !gone, ticks - goT0, (int) (nTowerBlocks - goTw0));
            if (omStopped) { omStopped = false; if (matches(g.get(x, y, z), t)) { badStand.clear(); omStops++; return PLACED; } }
            if (CLIMB_SWEEP && (finiteSupply() || CLIMB_SWEEP_DEPOT) && matches(g.get(x, y, z), t)) { badStand.clear(); endLean(); return PLACED; }   // (placed on the way up)
            if (gone) { replans++; badStand.add(g.idx(st.x, st.y, st.z)); deferWhy = "could not get to the spot"; if (Trace.sink != null) Trace.sink.event(ticks, "replan", x, y, z, deferWhy); continue; }
            if (bodyIn(x, y, z)) { if (selfPlace(x, y, z, t, sp)) { badStand.clear(); return PLACED; } }
            else if (placeFromHere(x, y, z, t, sp)) { badStand.clear(); endLean(); return PLACED; }
            endLean();
            badStand.add(g.idx(st.x, st.y, st.z) ^ (st.lean >= 0 ? (st.lean + 1) << 28 : 0));
            deferWhy = sealRefused ? "would shut the bot in" : "click failed at the spot";
            if (Trace.sink != null) Trace.sink.event(ticks, "replan", x, y, z, deferWhy);
        }
        return DEFER;
        } finally { avoidSeal = 0; }
    }

    /**
     * Anything that turned up where it does not belong - a block in a cell the target leaves empty, or of another
     * kind than the target wants - and is not known scaffolding is treated like scaffolding from now on: removed
     * before the right block goes in, or at the end. (Sand that slid, a click that landed on another face ...)
     */
    /** (survival) MCB_STRAYBOX: only blocks inside the build box can become strays (see reconcile). */
    static final boolean STRAY_BOX = Sw.env("MCB_STRAYBOX") != null;
    void reconcile() {
        if (!changedAgain.isEmpty()) {
            for (int k = 0; k < changedAgain.size(); k++) {
                int i = changedAgain.getInt(k);
                if (needs(i) && !skipped.get(i)) deferred.add(i);
            }
            changedAgain.clear();
        }
        if (appeared.isEmpty()) return;
        for (int k = 0; k < appeared.size(); k++) {
            int i = appeared.getInt(k);
            int w = g.cur[i];
            if (w == 0 || scaffold.contains(i)) continue;
            int x = g.xOf(i), y = g.yOf(i), z = g.zOf(i);
            if (y < g.oy) continue;
            // (survival) STRAY_BOX: outside the box a change the bot did not make is the world's own (leaves updating
            // their distance, vines growing, snow): not the bot's to take down
            if (STRAY_BOX && !g.inBox(x, y, z)) continue;
            int t = g.tgt[i];
            // (multibot) a partner's temporary block: theirs to take down, unless it stands in a cell I am to build
            if (teamTemp != null && teamTemp.test(i) && !(t != 0 && mine != null && mine.test(i))) { partnerTemp++; continue; }
            // (a piston's head is part of the piston: breaking it would take the piston with it)
            // (nor is the upper half of a door, the head of a bed ... that came with its other part, even where the
            // target leaves that cell empty: breaking it would take the whole thing)
            boolean wrong = !StateInfo.technical[w] && !StateInfo.secondary[w] && (t == 0 ? !isSupplyChest(x, y, z) : !sameKind(w, t) && !sameFamily(w, t) && w != spec(t).first);
            if (!wrong) continue;
            strays++;
            if (verbose && strays < 20) log("STRAY " + StateInfo.name(w) + " at " + rel(x, y, z) + " (target " + StateInfo.name(t) + ")");
            if (Trace.sink != null) { Trace.sink.event(ticks, "stray", x, y, z, "treated as temporary: " + StateInfo.name(w)); if (!scaffold.contains(i)) Trace.sink.temp(ticks, x, y, z, true); }
            scaffold.add(i);
            scaffoldInColumn[col(x, z)]++;
        }
        appeared.clear();
    }

    /** While true, a block is not put on top of scaffolding that is still there (it waits instead). */
    boolean noRoofing = true;
}
