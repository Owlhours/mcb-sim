package mcb.bot;

import mcb.game.Hit;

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
 * What the parts of the builder share: the picture of the site, what is carried and where the supplies are, which
 * temporary blocks stand where, what has been put off, plus the small helpers everything uses. The builder itself
 * is the chain {@link BuildState} - {@link Moves} - {@link Placing} - {@link Stances} - {@link Scaffolds} -
 * {@link Supplies} - {@link Builder}; each class holds one concern, and what a lower one needs from a higher one
 * is declared here.
 */
abstract class BuildState extends Body {
    final Oracle oracle;
    final List<Site.Stock> stock;
    /** The loose block in use (the client mod changes to another kind when this one runs out: {@link #switchLoose}). */
    int scaffoldItem;
    int scaffoldState;
    final int[] looseStates;
    /** The climbable kind of temporary block (real scaffolding): put up as columns that stay until they are in the way or the build is done. */
    final int towerItem = ItemInfo.SCAFFOLDING;
    final Nav nav;
    final IntOpenHashSet scaffold = new IntOpenHashSet();
    /** ONMOVE OM_PLAN: the cells the last restock loaded items for. */
    final IntOpenHashSet loadCells = new IntOpenHashSet();
    final int[] scaffoldInColumn;         // per (x,z) column: number of scaffold cells
    final short[] columnTop;              // per (x,z) column: highest target y (world), or Short.MIN_VALUE
    final BitSet skipped;
    final Click click = new Click();
    final IntOpenHashSet badStand = new IntOpenHashSet();
    public long skippedCells, trips, scaffoldPlaced, replans, plans, planFails;
    /** (cheat ladder) temporary pieces taken out again / times the bot found itself without any loose block */
    public long scaffoldRemoved, looseOut, scaffoldPeak;
    /** Wall-clock budget for one build in milliseconds (a safety net for the batch runner; 0 = none). */
    public long wallLimitMs;
    long wallStart = System.currentTimeMillis();
    public final TreeMap<String, Integer> skipReasons = new TreeMap<>();
    public String status = "";

    /** True when the supplies are the site's own depot of double chests (the headless runs, the singleplayer mod);
     *  false when they are containers someone registered (the client mod), read by {@code Supplies.survey}. */
    final boolean depot;

    BuildState(Client c, Grid g, Site site, Oracle oracle, Rules rules) {
        super(c, g, rules);
        this.oracle = oracle;
        this.depot = site.depot;
        this.stock = site.stock;
        this.scaffoldItem = site.scaffoldItem;
        this.scaffoldState = site.scaffoldState;
        this.looseStates = site.looseStates;
        this.nav = new Nav(g, scaffold);
        this.nav.maxFall16 = rules.maxFall16;
        // GAP: no gap jumps in the clean-up (MCB_GAP_CLEAN=1 allows them), nor after the main pass with MCB_GAP_MAIN=1
        this.nav.gapGate = () -> (Gap.CLEAN || !cleaning) && (!Gap.MAIN_ONLY || !mainDone);
        this.nav.towerRule = this::towerOk;
        // WALK_WAY (Rust `wing_on`, nav.rs): the search's scaffold rule is tested in Nav; the rest in the Rust order, with
        // behindPace() last (it latches). (Rust's `!probe`, `!no_wings` and ckpt::armed have no Java counterpart:
        // there are no probe searches, and no_wings is only ever set by the `walkdown` part, which is left out.)
        this.nav.wingGate = () -> haveTower && !noScaffoldNav && !towersOff && !cleaning && !mainDone && WALK_WAY && (WINGS || behindPace());
        this.nav.stiltGate = () -> STILT && count(scaffoldItem) > 0;
        this.nav.freeStilts = STILT;
        this.nav.tbridgeRule = TBRIDGE ? this::tbridgeOk : null;
        this.skipped = new BitSet(g.cur.length);
        this.scaffoldInColumn = new int[g.nx * g.nz];
        this.columnTop = new short[g.nx * g.nz];
        java.util.Arrays.fill(columnTop, Short.MIN_VALUE);
        for (int y = g.oy; y < g.oy + g.sy; y++) for (int z = g.oz; z < g.oz + g.sz; z++) for (int x = g.ox; x < g.ox + g.sx; x++) {
            if (g.tgt[g.idx(x, y, z)] != 0) columnTop[col(x, z)] = (short) y;
        }
        if (depot) {
            int chest = StateInfo.defaultState("chest");
            for (Site.Stock s : stock) {
                g.set(s.chestX, s.chestY, s.chestZ, chest);
                g.set(s.chestX + 1, s.chestY, s.chestZ, chest);
            }
        } else {
            // registered containers are real blocks the grid already holds; only remember where they are
            for (long p : site.containerBlocks) supplyBlocks.add(p);
        }
    }

    // Where the bot stands to open a supply container, and the point on it that it looks at. The depot's chests are
    // reached from the aisle in front of them, on the ground; registered containers carry their own (Site.Stock).
    int standX(Site.Stock s) { return depot ? s.chestX : s.ax; }
    int standY(Site.Stock s) { return depot ? g.oy : s.ay; }
    int standZ(Site.Stock s) { return depot ? s.chestZ + 1 : s.az; }
    double lookX(Site.Stock s) { return depot ? s.chestX + 0.5 : s.px; }
    double lookY(Site.Stock s) { return depot ? s.chestY + 0.45 : s.py; }
    double lookZ(Site.Stock s) { return depot ? s.chestZ + 0.7 : s.pz; }

    /**
     * HANGBREAK (deaths experiment, MCB_HANGBREAK; only where falls hurt): no break that would bring down the
     * scaffolding piece the bot stands on (or in) when that piece hangs over more air than a capped drop. Vanilla's
     * scaffolding distance (ScaffoldingBlock.getDistance: the piece below's distance, or 0 on a sturdy top; else the
     * least neighbour's + 1; 7 = it falls) is worked out again around the bot with the block gone. Covers every break
     * path at once (the clean-up sweep, rope and column take-downs, a walk's take-down of the way behind): ac5481c6 died
     * both ways, from the sweep (GAP off) and from a column take-down while on its walkway (GAP on).
     */
    static final boolean HANG_BREAK = Sw.env("MCB_HANGBREAK") != null;
    /** FOOTFIX (deaths experiment, MCB_FOOTFIX; only where falls hurt): two clean-up take-down falls of 4+ blocks
     *  (the real client's "paused: falling" after every cell is placed): see dangerousBreak and hangBreak. */
    static final boolean FOOT_FIX = Sw.env("MCB_FOOTFIX") != null;
    public long hangBreaks;
    boolean hangBreak(int bx, int by, int bz) {
        int fx = cx(), fy = cy(), fz = cz();
        int py;
        if (g.in(fx, fy, fz) && StateInfo.scaffolding[g.get(fx, fy, fz)]) py = fy;
        else if (g.in(fx, fy - 1, fz) && StateInfo.scaffolding[g.get(fx, fy - 1, fz)]) py = fy - 1;
        else return false;
        // the piece's own column down to what carries it; a column on a solid block is not at risk from a side break
        int ly = py;
        while (g.in(fx, ly - 1, fz) && StateInfo.scaffolding[g.get(fx, ly - 1, fz)]) ly--;
        int under = g.get(fx, ly - 1, fz);
        if (!(fx == bx && fz == bz && by < ly) && !StateInfo.walkThrough[under]) return false;   // (stands on a column on the ground)
        // the drop if it goes: down from the piece's level to the first thing that stops the fall
        int d = 0;
        while (g.in(fx, py - 1 - d, fz) && (g.passable(fx, py - 1 - d, fz) || (fx == bx && fz == bz && py - 1 - d == by)) && d * 16 <= nav.maxFall16 + 16) d++;
        // FOOTFIX: the fall starts at the feet; standing ON the piece (py = fy - 1) the bot also falls through the piece's
        // own cell, one block more than the cells below it (03e20e70: 3 cells below = 48/16 passed, the real drop was 4.0)
        if ((FOOT_FIX ? d + (fy - py) : d) * 16 <= nav.maxFall16) return false;
        if (Math.abs(bx - fx) > 8 || Math.abs(bz - fz) > 8 || by > py) return false;
        return scaffoldDistanceWithout(fx, py, fz, bx, by, bz) >= 7;
    }
    /** Vanilla scaffolding distance of the piece at (px,py,pz) with the block at (bx,by,bz) gone: worked level by level
     *  from the ground up over the 17x17 columns around it (below first, then the level's neighbours to a fixed point). */
    int scaffoldDistanceWithout(int px, int py, int pz, int bx, int by, int bz) {
        final int R = 8, W = 2 * R + 1;
        int y0 = py;
        for (int dx = -R; dx <= R; dx++) for (int dz = -R; dz <= R; dz++) {
            int yy = py;
            while (yy > g.y0 && g.in(px + dx, yy, pz + dz) && StateInfo.scaffolding[g.get(px + dx, yy, pz + dz)]) yy--;
            y0 = Math.min(y0, yy + 1);
        }
        int[] below = new int[W * W], cur = new int[W * W];
        java.util.Arrays.fill(below, -1);   // -1: no scaffolding below
        for (int y = y0; y <= py; y++) {
            for (int dx = -R; dx <= R; dx++) for (int dz = -R; dz <= R; dz++) {
                int x = px + dx, z = pz + dz, k = (dx + R) * W + (dz + R);
                boolean gone = x == bx && y == by && z == bz;
                int s = gone || !g.in(x, y, z) ? 0 : g.get(x, y, z);
                if (!StateInfo.scaffolding[s]) { cur[k] = -1; continue; }
                int b = below[k];
                boolean belowGone = x == bx && y - 1 == by && z == bz;
                int sb = belowGone ? 0 : g.get(x, y - 1, z);
                if (b >= 0) cur[k] = b;
                else if (StateInfo.scaffolding[sb]) cur[k] = 7;   // (a piece below that falls: no support)
                else cur[k] = !belowGone && StateInfo.sturdyTop[sb] ? 0 : 7;
            }
            for (boolean changed = true; changed; ) {
                changed = false;
                for (int k = 0; k < W * W; k++) {
                    if (cur[k] <= 0) continue;
                    int i = k / W, j = k % W, best = cur[k];
                    if (i > 0 && cur[k - W] >= 0) best = Math.min(best, cur[k - W] + 1);
                    if (i < W - 1 && cur[k + W] >= 0) best = Math.min(best, cur[k + W] + 1);
                    if (j > 0 && cur[k - 1] >= 0) best = Math.min(best, cur[k - 1] + 1);
                    if (j < W - 1 && cur[k + 1] >= 0) best = Math.min(best, cur[k + 1] + 1);
                    if (best < cur[k]) { cur[k] = best; changed = true; }
                }
            }
            for (int k = 0; k < W * W; k++) below[k] = cur[k] >= 7 ? -1 : cur[k];   // (a piece at 7 falls: nothing above stands on it)
            if (y == y0 - 1) break;
        }
        int v = cur[R * W + R];
        return v < 0 ? 7 : v;
    }

    /** STEP_OFF: more fall allowed for one break (Scaffolds.undoRopeImpl) */
    int fallSlack16;
    /** ({@link Rules#fallDamage}) Would breaking (x,y,z) - with a scaffolding column, everything of it above too -
     *  take away all that carries the bot, over a drop that hurts? */
    @Override protected boolean dangerousBreak(int x, int y, int z) {
        if (!rules.fallDamage) return false;
        if (!c.onGround()) return false;
        if (HANG_BREAK && hangBreak(x, y, z)) { hangBreaks++; return true; }
        int fx = cx(), fy = cy(), fz = cz();
        boolean tower = StateInfo.scaffolding[g.get(x, y, z)];
        int top = y;
        if (tower) while (top < fy + 2 && g.isTower(x, top + 1, z)) top++;
        final int topF = top;
        java.util.function.IntPredicate goneAt = yy -> yy == y || (tower && yy > y && yy <= topF);
        double px = c.x(), pz = c.z();
        boolean touched = false, kept = false;
        for (int bx = (int) Math.floor(px - 0.3); bx <= (int) Math.floor(px + 0.3); bx++)
            for (int bz = (int) Math.floor(pz - 0.3); bz <= (int) Math.floor(pz + 0.3); bz++)
                for (int yy = fy - 1; yy <= fy; yy++) {
                    int s = g.get(bx, yy, bz);
                    if (s == 0 || (StateInfo.walkThrough[s] && !StateInfo.scaffolding[s])) continue;
                    if (yy == fy && StateInfo.colTop[s] <= 0) continue;
                    // FOOTFIX: a scaffolding piece the feet are inside holds nothing (its top is above the feet; from inside
                    // it is no floor): 5294622b stood on a moss block inside a piece and broke the moss
                    if (FOOT_FIX && yy == fy && StateInfo.scaffolding[s] && c.y() - fy < 0.05) continue;
                    // HANGBREAK: a narrow top (a lantern - maybe hanging from the very block -, chain, end rod) is no footing (32ce05ce)
                    if (HANG_BREAK && Nav.narrowTop(s) && !(bx == x && bz == z && goneAt.test(yy))) continue;
                    if (bx == x && bz == z && goneAt.test(yy)) touched = true; else kept = true;
                }
        if (!touched || kept) return false;
        int ty = fy - 1;
        while (ty > fy - 40) {
            int s = g.get(fx, ty, fz);
            boolean gone = fx == x && fz == z && goneAt.test(ty);
            if (!gone && s != 0 && StateInfo.rung[s] != 0) return false;   // (caught on the way by a ladder)
            // (scaffolding is no catch: a player falling onto it from above lands on its top and takes the damage)
            if (!gone && s != 0 && (!StateInfo.walkThrough[s] || StateInfo.scaffolding[s]) && !(HANG_BREAK && Nav.narrowTop(s))) break;
            ty--;
        }
        return (fy - (ty + 1)) * 16 > nav.maxFall16 + fallSlack16;
    }

    /** ({@link Rules#ownBlocksOnly}) Inside the build box (never a supply container), or one of the bot's own
     *  temporary blocks. */
    @Override protected boolean mayBreak(int x, int y, int z) {
        if (!rules.ownBlocksOnly) return true;
        if (isSupplyChest(x, y, z)) return false;
        if (g.inBox(x, y, z)) return true;
        if (quarryAllow >= 0 && g.in(x, y, z) && g.idx(x, y, z) == quarryAllow) return true;   // (hugefix: QUARRY)
        return g.in(x, y, z) && scaffold.contains(g.idx(x, y, z));
    }
    /** (hugefix: QUARRY) the one ground cell outside the box that may be broken now. */
    int quarryAllow = -1;

    int col(int x, int z) { return (z - g.z0) * g.nx + (x - g.x0); }

    boolean restocking;
    public long strayScreens;
    /** Ticks spent per kind of activity (the innermost one counts). */
    public final TreeMap<String, Long> tickUse = new TreeMap<>();
    /** (descent experiment) ticks that took the bot lower, per activity. */
    public final TreeMap<String, Long> downUse = new TreeMap<>();
    { Gap.tickUse = tickUse; Gap.extra = () -> ";sS=" + this.nSelf + ";sN=" + this.nNatural + ";sL=" + this.nLean + ";sP=" + this.nPillarStance + ";mP=" + this.nPillarMoves + ";mB=" + this.nBridgeMoves + ";tw=" + this.nTowerBlocks + ";rt=" + this.routesTravelled + ";rs=" + this.routeSteps + ";trap=" + this.trapsAvoided; }
    String activity = "place";
    String enter(String a) { String old = activity; activity = a; if ("travel".equals(a)) travelFor = old; return old; }
    private String travelFor = "";
    @Override protected String fallTag() { return (mainDone ? "eg_" : "") + activity + ("travel".equals(activity) ? "<" + travelFor : ""); }
    /** (scaffold experiment) counters of the scaffold behaviours, "name:n," each (for the run's row). */
    public String scafCounters() { StringBuilder d = new StringBuilder(); downUse.forEach((k, v) -> d.append("dn_").append(k.replace(' ', '_')).append(':').append(v).append(','));
        fallsBy.forEach((k, v) -> d.append("fall_").append(k.replace(' ', '_')).append(':').append(v).append(','));
        bouncesBy.forEach((k, v) -> d.append("bnc_").append(k.replace(' ', '_')).append(':').append(v).append(',')); return descentCounters() + d + "anyfaceClicks:" + anyfaceClicks + ",anyfaceBreaks:" + anyfaceBreaks + ",anyfaceUses:" + anyfaceUses + "," + scafExtra() + climbStats() + (CATCH ? catchCounters() : "") + deathCounters(); }
    String deathCounters() { return rules.fallDamage ? "safetyPauses:" + safetyPauses + "," : ""; }   // (deaths experiment: overridden in Moves)
    String scafExtra() { return ""; }   // (overridden in Builder)

    /** (MCB_REPLAY) the activity last reported to Trace.sink */
    private String tracedActivity;
    @Override public void tick() {
        super.tick();
        if (Trace.sink != null && !activity.equals(tracedActivity)) { tracedActivity = activity; Trace.sink.activity(ticks, activity); }
        tickUse.merge(activity, 1L, Long::sum);
        climbTick();
        if (wentDown) downUse.merge(activity, 1L, Long::sum);
        Ckpt.act = activity; Ckpt.botX = cx(); Ckpt.botY = cy(); Ckpt.botZ = cz(); Ckpt.botTick = ticks;
        if (Ckpt.active()) Ckpt.tick((Builder) this);   // (hugefix) timeline / checkpoint / resume
        if (restocking) tickUse.merge(activity.equals("travel") ? "travel_restock" : "in_restock", 1L, Long::sum);   // (hugefix: subsets, not extra ticks)
        if (Cheat.ANY && Cheat.freeActivity(activity)) { freed++; if (Cheat.FREE_UP && (activity.equals("pillar") || activity.equals("bridge") || activity.equals("tower"))) freedUp++; else freedDown++; }
        if (!restocking && c.screenOpen() && !inventoryOpenByMe) {
            // a click opened some block's screen (a chest, a hopper ...): close it again, or the bot stands frozen
            strayScreens++;
            if (verbose && strayScreens < 10) { log("UNEXPECTED SCREEN " + c.menuName() + " lastHit=" + (c.lastHit() == null ? "none" : StateInfo.name(g.get(c.lastHit().x, c.lastHit().y, c.lastHit().z)))); new Exception().printStackTrace(System.out); }
            c.closeScreen();
            super.tick();
        }
        if (wallLimitMs > 0 && (ticks & 63) == 0 && System.currentTimeMillis() - wallStart > wallLimitMs) throw new OutOfTime();
    }

    int failLogs, trapLogs, digLogs, tunnelLogs, clickDbgLogs, tryLogs;
    boolean fail(String why) { if (verbose && failLogs++ < 60) log("FAIL " + why); return false; }

    void log(String m) { if (verbose) System.out.println("[t" + ticks + " @" + (cx() - g.ox) + "," + (cy() - g.oy) + "," + (cz() - g.oz) + "] " + m); }
    String rel(int x, int y, int z) { return (x - g.ox) + "," + (y - g.oy) + "," + (z - g.oz); }

    @Override protected void onBlockChange(int x, int y, int z, int state) {
        super.onBlockChange(x, y, z, state);
        if (!g.in(x, y, z)) return;
        if (WATCH != null && x - g.ox == WATCH[0] && y - g.oy == WATCH[1] && z - g.oz == WATCH[2]) {
            log("WATCH " + rel(x, y, z) + " -> " + StateInfo.name(state) + " by " + StackWalker.getInstance().walk(st -> st.skip(3).limit(7).map(f -> f.getMethodName()).toList()) + " lastHit=" + (c.lastHit() == null ? "none" : rel(c.lastHit().x, c.lastHit().y, c.lastHit().z)));
        }
        int i = g.idx(x, y, z);
        if (StateInfo.technical[state] && pistonFaces(x, y, z)) { machineLive = true; if (g.tgt[i] != 0) pushedInto.set(i); }
        if (!StateInfo.air[state] && !mainDone && doorWaiters.containsKey(i)) doorEvents.add(i);
        // the remembered way out (see wayOut): gone when anything was taken away, or something now stands in it
        worldEdits++;   // (THOUGHT_WAY: a world-in-thought is the same only while nothing really changes)
        if (exitValid && (StateInfo.air[state] || exitCells.contains(i))) exitValid = false;
        if (StateInfo.air[state] && scaffold.contains(i)) lastTempGone = ticks;   // (PICKUP: its drop is about to land)
        if (StateInfo.air[state]) { if (scaffold.remove(i)) { if (Trace.sink != null) Trace.sink.temp(ticks, x, y, z, false); scaffoldInColumn[col(x, z)]--; scaffoldRemoved++; churnGone.put(i, ticks); } }
        else if (appeared.size() < 100000) appeared.add(i);
        // a finished cell that changed again (toggled by a stray click, lost its support ...) is looked at once more
        if (g.tgt[i] != 0 && colNext != null && g.inBox(x, y, z) && colNext[col(x, z)] > y && changedAgain.size() < 100000) changedAgain.add(i);
    }

    /** The last plain way found from the bot to the chests: the cells stood in, and every cell the body passes through. */
    final IntOpenHashSet exitNodes = new IntOpenHashSet(), exitCells = new IntOpenHashSet();
    long worldEdits;
    boolean exitValid;
    final it.unimi.dsi.fastutil.ints.IntArrayList doorEvents = new it.unimi.dsi.fastutil.ints.IntArrayList();
    final it.unimi.dsi.fastutil.ints.IntArrayList changedAgain = new it.unimi.dsi.fastutil.ints.IntArrayList();
    boolean watched(int x, int y, int z) { return WATCH != null && x - g.ox == WATCH[0] && y - g.oy == WATCH[1] && z - g.oz == WATCH[2]; }
    static final int[] WATCH = System.getenv("MCB_WATCH") == null ? null : java.util.Arrays.stream(System.getenv("MCB_WATCH").split(",")).mapToInt(Integer::parseInt).toArray();

    /** PLAN_TEMPLOG: where and when each temporary block was put up (verbose runs only), and the last gap landing. */
    final java.util.HashMap<Integer, String> tempOrigin = new java.util.HashMap<>();
    long lastGapLand = -1;

    @Override protected void catchPlaced(int x, int y, int z) { if (g.in(x, y, z)) addScaffold(x, y, z); }

    void addScaffold(int x, int y, int z) {
        if (Plan.TEMPLOG && verbose) tempOrigin.put(g.idx(x, y, z), "t" + ticks + " " + activity + " from " + rel(cx(), cy(), cz()) + " gapAgo=" + (lastGapLand < 0 ? -1 : ticks - lastGapLand) + " mainDone=" + mainDone + " cleaning=" + cleaning);
        if (scaffold.add(g.idx(x, y, z))) { if (Trace.sink != null) Trace.sink.temp(ticks, x, y, z, true); scaffoldInColumn[col(x, z)]++; scaffoldPlaced++; scafLog.add(g.idx(x, y, z)); if (scaffold.size() > scaffoldPeak) scaffoldPeak = scaffold.size(); churnNote(g.idx(x, y, z)); }
    }

    // (frugal experiment, diagnostics; read by the headless runner) where temporary pieces come from: purpose (the first
    // planner frame above the move that put the piece down) x activity; how often a cell is scaffolded again, and how soon
    // after it was taken down; and, each time goTo takes the rope down, how far the next stance is from the rope's end
    public final java.util.TreeMap<String, Long> churnBy = new java.util.TreeMap<>(), churnUd = new java.util.TreeMap<>();
    public final java.util.HashMap<String, Long> churnChain = new java.util.HashMap<>();
    final it.unimi.dsi.fastutil.ints.Int2IntOpenHashMap churnCount = new it.unimi.dsi.fastutil.ints.Int2IntOpenHashMap();
    final it.unimi.dsi.fastutil.ints.Int2LongOpenHashMap churnGone = new it.unimi.dsi.fastutil.ints.Int2LongOpenHashMap();
    public long churnRepeat, churnSoon, churnSoon2k, keepUsed;
    long ropeStartTarget = -1;
    int churnLogs;
    static final boolean CHURN_CHAIN = System.getenv("MCB_CHURN_CHAIN") != null;
    static final boolean CHURN_LOG = System.getenv("MCB_CHURN_LOG") != null;
    static final java.util.Set<String> PLUMBING = java.util.Set.of("addScaffold", "churnNote", "pillar", "pillarImpl", "bridge", "bridgeImpl", "tower", "towerImpl",
            "travel", "travelImpl", "follow", "wing", "placeHelper", "goTo", "route", "routePlan");
    void churnNote(int i) {
        java.util.List<String> fr = StackWalker.getInstance().walk(st -> st.filter(f -> f.getClassName().startsWith("mcb.bot")).limit(14).map(StackWalker.StackFrame::getMethodName).toList());
        String why = "?";
        for (String f : fr) if (!PLUMBING.contains(f)) { why = f; break; }
        churnBy.merge(why + "/" + activity, 1L, Long::sum);
        if (rope.isEmpty()) ropeStartTarget = placed - scaffoldPlaced;
        if (CHURN_CHAIN) churnChain.merge(activity + " " + String.join("<", fr.subList(1, fr.size())), 1L, Long::sum);
        if (churnCount.addTo(i, 1) > 0) churnRepeat++;
        if (churnGone.containsKey(i)) { long dt = ticks - churnGone.get(i); if (dt <= 600) churnSoon++; else if (dt <= 2400) churnSoon2k++; }
    }
    static String bin(int v, int[] edges) { int k = 0; while (k < edges.length && v > edges[k]) k++; return k == 0 ? "<=" + edges[0] : k == edges.length ? ">" + edges[k - 1] : "" + edges[k]; }
    /** goTo is about to take the rope down for stance st (weights: pieces on the rope) */
    void churnUndo(int[] top, Stance st) {
        int dh = Math.max(Math.abs(st.x - top[4]), Math.abs(st.z - top[6])), dy = st.y - top[5], n = rope.size();
        long cells = ropeStartTarget < 0 ? -1 : (placed - scaffoldPlaced) - ropeStartTarget;
        churnUd.merge("h" + bin(dh, new int[] {0, 1, 2, 4, 8}) + "y" + bin(dy, new int[] {-3, -1, 0, 2}), (long) n, Long::sum);
        churnUd.merge("n" + bin(n, new int[] {1, 3, 7, 15}), (long) n, Long::sum);
        churnUd.merge("c" + bin((int) cells, new int[] {0, 1, 3, 7}), (long) n, Long::sum);
        boolean on = cx() == top[4] && cy() == top[5] && cz() == top[6];
        churnUd.merge("k" + (st.cap ? "cap" : st.column > 0 ? "col" : st.lean >= 0 ? "lean" : "nat") + (on ? "On" : "Off") + (top[0] == Nav.PILLAR ? "P" : "B"), (long) n, Long::sum);
        if (CHURN_LOG && churnLogs++ < 400) System.out.println("[t" + ticks + "] CHURN undo n=" + n + " cells=" + cells + " bot=" + rel(cx(), cy(), cz()) + " top=" + rel(top[4], top[5], top[6]) + " kind=" + top[0] + " -> st=" + rel(st.x, st.y, st.z) + " col=" + st.column + " lean=" + st.lean + " cap=" + st.cap + " carried=" + count(scaffoldItem));
    }
    public String churnStats() {
        StringBuilder sb = new StringBuilder("keep=" + keepUsed + ";orph=" + ropeOrphaned + "/" + ropeUndone + ";rep=" + churnRepeat + ";soon600=" + churnSoon + ";soon2400=" + churnSoon2k + ";cells=" + churnCount.size() + ";cby=");
        churnBy.entrySet().stream().sorted((a, b) -> Long.compare(b.getValue(), a.getValue())).limit(14).forEach(e -> sb.append(e.getKey()).append(':').append(e.getValue()).append(','));
        sb.append(";ud=");
        churnUd.forEach((k, v) -> sb.append(k).append(':').append(v).append(','));
        return sb.toString();
    }


    // (climb experiment, diagnostics only) where the climbing goes. Ascent per activity; climb episodes found with a
    // 1-block hysteresis (trough -> peak); per climb of 2+ blocks: target cells placed from trough to the next drop,
    // and whether a climb within 3 columns reached about the same height before (a re-climb); step-ups = landings on
    // ground exactly one block higher than the last landing, while not on a temporary column.
    public final java.util.TreeMap<String, Double> ascBy = new java.util.TreeMap<>();
    double clLastY = Double.NaN, clMin, clMax; boolean clUp = true; long clCells0; int clMaxX, clMaxZ; String clAct = "";
    int clLandY = Integer.MIN_VALUE; double clAscEg, clAsc, clRe, clReMax;
    public long clStepUps, clStepUpsTravel;
    String clLastAct = "";
    static final boolean CLIMB_LOG = System.getenv("MCB_CLIMBLOG") != null;
    final long[] clN = new long[5]; final double[] clM = new double[5]; final long[] clGainN = new long[4]; final double[] clGainM = new double[4];
    final it.unimi.dsi.fastutil.ints.IntArrayList clPeaks = new it.unimi.dsi.fastutil.ints.IntArrayList();
    final java.util.TreeMap<String, Double> clByAct = new java.util.TreeMap<>();
    long egScafAtMainC() { return mainDone ? egScafAtMain0() : scaffoldPlaced; }
    long egScafAtMain0() { return 0; }
    long tgtPlaced() { return placed - scaffoldPlaced; }
    void climbTick() {
        double y = c.y();
        if (Double.isNaN(clLastY)) { clLastY = y; clMin = clMax = y; clCells0 = tgtPlaced(); return; }
        if (CLIMB_LOG && !activity.equals(clLastAct)) { System.out.println("[t" + ticks + "] ACT " + clLastAct + " -> " + activity + " @" + rel(cx(), cy(), cz()) + " tgt=" + tgtPlaced() + " temp=" + scaffold.size() + " rope=" + rope.size()); clLastAct = activity; }
        if (CLIMB_LOG && ticks % 20000 == 0) {
            int inRope = 0, scafK = 0, looseK = 0, inBox = 0, high = 0;
            it.unimi.dsi.fastutil.ints.IntOpenHashSet rp = new it.unimi.dsi.fastutil.ints.IntOpenHashSet();
            for (int[] e : rope) rp.add(e[7]);
            for (var it = scaffold.iterator(); it.hasNext(); ) { int si = it.nextInt(); if (rp.contains(si)) inRope++; if (StateInfo.scaffolding[g.cur[si]]) scafK++; else looseK++; if (g.inBox(g.xOf(si), g.yOf(si), g.zOf(si))) inBox++; if (g.yOf(si) - g.oy > 8) high++; }
            System.out.println("[t" + ticks + "] TEMPS standing=" + scaffold.size() + " rope=" + inRope + " scaffolding=" + scafK + " loose=" + looseK + " inBox=" + inBox + " above8=" + high + " carriedLoose=" + count(scaffoldItem) + " tgt=" + tgtPlaced());
        }
        double dy = y - clLastY;
        if (dy > 1e-6) { clAsc += dy; ascBy.merge(activity, dy, Double::sum); if (mainDone) clAscEg += dy; }
        clLastY = y;
        if (c.onGround()) {
            int fy = cy();
            if (clLandY != Integer.MIN_VALUE && fy == clLandY + 1 && !g.isTower(cx(), fy - 1, cz()) && !(g.in(cx(), fy - 1, cz()) && scaffold.contains(g.idx(cx(), fy - 1, cz())))) { clStepUps++; if (activity.equals("travel")) clStepUpsTravel++; }
            clLandY = fy;
        }
        if (clUp) {
            if (y > clMax) { clMax = y; clMaxX = cx(); clMaxZ = cz(); clAct = activity; }
            if (y <= clMax - 1.0) {
                double gain = clMax - clMin;
                if (gain >= 1.5) {
                    long cells = tgtPlaced() - clCells0;
                    int b = cells == 0 ? 0 : cells <= 2 ? 1 : cells <= 8 ? 2 : cells <= 32 ? 3 : 4;
                    clN[b]++; clM[b] += gain;
                    int gb = gain < 4 ? 0 : gain < 8 ? 1 : gain < 16 ? 2 : 3;
                    clGainN[gb]++; clGainM[gb] += gain;
                    clByAct.merge(clAct, gain, Double::sum);
                    int py = (int) Math.floor(clMax + 1e-4), base = (int) Math.floor(clMin + 1e-4);
                    boolean re = false;
                    for (int k = clPeaks.size() - 3, n = 0; k >= 0 && n < 400 && !re; k -= 3, n++)
                        if (Math.abs(clPeaks.getInt(k) - clMaxX) <= 3 && Math.abs(clPeaks.getInt(k + 2) - clMaxZ) <= 3 && clPeaks.getInt(k + 1) >= py - 1) re = true;
                    if (re) clRe += gain;
                    clPeaks.add(clMaxX); clPeaks.add(py); clPeaks.add(clMaxZ);
                    if (CLIMB_LOG) System.out.println("[t" + ticks + "] CLIMB " + rel(clMaxX, base, clMaxZ) + " -> y" + (py - g.oy) + " gain=" + String.format("%.1f", gain) + " cells=" + cells + " act=" + clAct + (re ? " RE" : "") + " now=" + rel(cx(), cy(), cz()) + " activity=" + activity);
                }
                clUp = false; clMin = y;
            }
        } else {
            if (y < clMin) clMin = y;
            if (y >= clMin + 1.0) { clUp = true; clMax = y; clMaxX = cx(); clMaxZ = cz(); clAct = activity; clCells0 = tgtPlaced(); }
        }
    }
    public String climbStats() {
        StringBuilder sb = new StringBuilder();
        sb.append(String.format("ascent:%.0f,stepUps:%d,stepUpsTravel:%d,reclimbM:%.0f,", clAsc, clStepUps, clStepUpsTravel, clRe));
        String[] cb = {"c0", "c1_2", "c3_8", "c9_32", "c33p"};
        for (int k = 0; k < 5; k++) sb.append("climbs_").append(cb[k]).append(':').append(clN[k]).append('/').append(String.format("%.0f", clM[k])).append(',');
        String[] gb = {"g2_3", "g4_7", "g8_15", "g16p"};
        for (int k = 0; k < 4; k++) sb.append("climbs_").append(gb[k]).append(':').append(clGainN[k]).append('/').append(String.format("%.0f", clGainM[k])).append(',');
        sb.append(String.format("ascEg:%.0f,putOffMain:%d,mainTicks:%d,tempAtMain:%d,tempPlaced:%d,", clAscEg, putOffAtMain, mainTicksAt, egScafAtMainC(), scaffoldPlaced));
        deferReasons.entrySet().stream().sorted((a, b) -> b.getValue() - a.getValue()).limit(5).forEach(e -> sb.append("defer_").append(e.getKey().replaceAll("[^A-Za-z0-9]+", "_")).append(':').append(e.getValue()).append(','));
        ascBy.forEach((k, v) -> sb.append("asc_").append(k.replace(' ', '_')).append(':').append(String.format("%.0f", v)).append(','));
        clByAct.forEach((k, v) -> sb.append("peakAct_").append(k.replace(' ', '_')).append(':').append(String.format("%.0f", v)).append(','));
        return sb.toString();
    }

    /** Scaffolding is a quick-to-break block; a stray target block may take far longer to break by hand. */
    int breakTicks(int state) {
        float h = StateInfo.destroyTime[state];
        if (h < 0) return -1;
        return (int) Math.min(6000, 20 + h * (StateInfo.needsTool[state] ? 100 : 30) * 1.2f);
    }

    static final class Spec {
        boolean placeable;
        int item;
        int first;        // the state the first click must produce
        char[] table;     // placement table, or null if any click that places the item will do
        boolean multi;    // needs further clicks on itself after the first (double slab, several snow layers ...)
        int content = ItemInfo.NONE;   // potted plant: the plant to put into the pot after placing it (else NONE)
        boolean chest;    // halves of a double chest: which neighbour it joins is decided when the second half goes in
    }

    final Spec[] specs = new Spec[StateInfo.N];

    Spec spec(int state) {
        Spec s = specs[state];
        if (s != null) return s;
        s = new Spec();
        specs[state] = s;
        s.item = StateInfo.item[state];
        if (s.item == ItemInfo.AIR || StateInfo.itemCount[state] == 0) return s;
        int first = state;
        if (StateInfo.itemCount[state] > 1) {
            s.multi = true;
            first = StateInfo.firstState[state];
        }
        s.content = StateInfo.contentItem[state];
        if (s.content != ItemInfo.NONE) first = StateInfo.defaultState("flower_pot");
        s.first = first;
        s.chest = StateInfo.chest[state];
        char[] t = oracle.table(s.item);
        int want = StateInfo.loose[s.first];
        boolean any = false, all = true;
        for (char e : t) {
            if (e != 0 && StateInfo.loose[e] == want) any = true; else all = false;
        }
        s.placeable = any;
        s.table = all ? null : t;
        if (StateInfo.bamboo[state]) { s.placeable = true; s.table = null; }   // (see shootFor)
        return s;
    }

    boolean matches(int world, int target) {
        if (world == 0) return false;
        if (StateInfo.canon[world] == StateInfo.canon[target]) return true;
        // bamboo goes in as a shoot; the shoot turns into bamboo when the next piece is put on top of it
        if (shootFor(world, target)) return true;
        // a chest half that waits for (or has found) its other half
        return StateInfo.loose[world] == StateInfo.loose[target] && StateInfo.chest[target];
    }

    /** For a chest cell: the exact state to produce now - joined with its partner if that is there, single otherwise. */
    int chestWant(int x, int y, int z, int t) {
        int type = StateInfo.chestType[t];
        if (type == 0) return t;   // (single)
        int dir = StateInfo.chestLink[t];
        int p = g.get(x + Hit.DX[dir], y, z + Hit.DZ[dir]);
        if (p != 0 && StateInfo.block[p] == StateInfo.block[t]
            && StateInfo.chestFacing[p] == StateInfo.chestFacing[t]
            && StateInfo.chestType[p] != type) return t;
        return StateInfo.chestSingle[t];
    }

    boolean needs(int i) {
        int t = g.tgt[i];
        return t != 0 && !skipped.get(i) && !matches(g.cur[i], t) && !StateInfo.secondary[t] && (mine == null || mine.test(i));
    }

    /** (multibot) The cells this bot is to build (by grid index; null: all). Others' cells count as done for it. */
    public java.util.function.IntPredicate mine;
    /** (multibot) A partner's temporary block stands in this cell (left alone unless it is in a target cell of mine). */
    public java.util.function.IntPredicate teamTemp;
    /** (multibot) Partners draw on the same chests: take only what the own share needs, and exactly that. */
    public boolean sharedSupply;
    /** (multibot) Chest slots a partner draws on too (after work was handed over): taken from exactly, like sharedSupply. */
    public final java.util.Set<mcb.build.Site.Stock> exactStacks = java.util.Collections.newSetFromMap(new java.util.IdentityHashMap<>());
    /** (multibot) Is a temporary block of this bot's own in cell i? */
    public boolean ownsTemp(int i) { return scaffold.contains(i); }

    /** (MCB_REPLAY) the reason given to the last skip() call */
    String lastSkipWhy = "";
    void skip(int i, String why) {
        lastSkipWhy = why;
        if (skipped.get(i)) return;
        if (Trace.sink != null) Trace.sink.event(ticks, "skip", g.xOf(i), g.yOf(i), g.zOf(i), why);
        skipped.set(i);
        skippedCells++;
        skipReasons.merge(why, 1, Integer::sum);
        if (verbose && skippedCells < 60) log("skip " + rel(g.xOf(i), g.yOf(i), g.zOf(i)) + " " + StateInfo.name(g.tgt[i]) + ": " + why);
    }

    static final int NONE = Integer.MAX_VALUE;
    int[] colNext;                 // per column: y of its lowest cell still to do, or NONE
    final it.unimi.dsi.fastutil.ints.Int2IntOpenHashMap blocked = new it.unimi.dsi.fastutil.ints.Int2IntOpenHashMap();
    final IntOpenHashSet deferred = new IntOpenHashSet();
    final it.unimi.dsi.fastutil.ints.Int2IntOpenHashMap tries = new it.unimi.dsi.fastutil.ints.Int2IntOpenHashMap();
    static final int PLACED = 0, DEFER = 1, SKIP = 2;

    boolean lateToo = true;
    /** Set once every column has been gone through: what is left are the cells that were put off. */
    boolean mainDone;

    final java.util.HashSet<Integer> carried = new java.util.HashSet<>();

    public long escapes;

    public long helped;
    public long fromInside;
    public long chained;
    public long fromClose;
    public long pits;
    /** Set by placeHelper: the helper that carries the helper (or -1). */
    int helperBase = -1;
    /** Set while a block lent for a click is being taken away again (that one always goes). */
    boolean mustRemove;

    /** False during the main part of the build: no stance that cannot be left again, no block that shuts the bot in. */
    boolean acceptTraps;
    public long trapsAvoided, trapChecks, trapSearches;

    public long towersRescued;

    public long misplaced;

    /** Cells where a block appeared since the last look (from the server's block updates). */
    final IntArrayList appeared = new IntArrayList();
    public long strays;

    /** Same block as far as judging goes (a filled cauldron counts as a cauldron ...). */
    static boolean sameKind(int a, int b) {
        return StateInfo.block[StateInfo.canon[a]] == StateInfo.block[StateInfo.canon[b]];
    }

    /** A block of a supply container: in the depot, a chest north of the build; otherwise any block of a registered
     *  container (both halves of a double chest). */
    boolean isSupplyChest(int x, int y, int z) {
        if (!depot) return supplyBlocks.contains(mcb.game.Pos.pack(x, y, z));
        return z < g.oz - 2 && StateInfo.chest[g.get(x, y, z)];
    }
    final it.unimi.dsi.fastutil.longs.LongOpenHashSet supplyBlocks = new it.unimi.dsi.fastutil.longs.LongOpenHashSet();

    /** Blocks that turn into one another by themselves and need not be told apart here. */
    /** Is the world block the bamboo shoot that stands in for a piece of bamboo in the target? */
    static boolean shootFor(int world, int target) {
        return StateInfo.bamboo[target] && StateInfo.bambooShoot[world];
    }

    static boolean sameFamily(int a, int b) {
        if (shootFor(a, b) || shootFor(b, a)) return true;
        String na = StateInfo.descriptionId[a], nb = StateInfo.descriptionId[b];
        return na.replace("wall_", "").equals(nb.replace("wall_", "")) || na.replace("_plant", "").equals(nb.replace("_plant", ""));
    }

    /** While planning where to stand for a further click on a block already there: the wanted final state (else 0). */
    int planTopUp;

    static final class Stance {
        int x, y, z;       // the cell to stand in
        int lean = -1;     // 0..3: sneak to the edge towards DXH/DZH[lean] before clicking
        boolean moss;      // to be reached with loose blocks only (no scaffolding column: it will be leant from)
        int column;        // height of the temporary column the stance stands on (0 = none)
        boolean cap;       // stands on one loose block put on top of a scaffolding column
        int cost;
    }

    static final int[] DXH = {1, -1, 0, 0}, DZH = {0, 0, 1, -1};
    // offsets around a cell, nearest first
    static final int[][] RING;
    static {
        List<int[]> l = new ArrayList<>();
        for (int dx = -4; dx <= 4; dx++) for (int dz = -4; dz <= 4; dz++) if (dx * dx + dz * dz <= 17) l.add(new int[] {dx, dz});
        l.sort((a, b) -> (a[0] * a[0] + a[1] * a[1]) - (b[0] * b[0] + b[1] * b[1]));
        RING = l.toArray(new int[0][]);
    }

    /**
     * Where to stand to place (or, with breaking=true, to break) cell (x,y,z). Tries places that exist first,
     * then leaning over the edge of a neighbouring block, then a temporary pillar next to the cell.
     */
    int dbgStand, dbgClick, dbgNav, dbgPillar, dbgPillarClick;

    int layerNow;
    /** Destinations that could not be reached from (about) where the bot is now; forgotten when it moves or builds. */
    final IntOpenHashSet unreachable = new IntOpenHashSet();

    public long unstuck;

    public long mined;
    /** During the last clean-up rounds: scaffolding that got walled in may be reached by breaking through the build. */
    boolean forceMine;
    /** Counts cells in a row for which places to stand existed but none could be reached: the bot is shut in. */
    int shutIn;

    /** TBRIDGE (MCB_TBRIDGE, bridging experiment): routes may put a cell of the build in on the way and step onto it. */
    static final boolean TBRIDGE = Sw.env("MCB_TBRIDGE") != null;
    /** TBRIDGE: the cell may be put in by a route: its column's next cell, its turn (eligible), a plain full block with a
     *  level top that any click gives, in hand, not waiting for anything. Not in the clean-up or after the main pass. */
    boolean tbridgeOk(int x, int y, int z) {
        if (cleaning || mainDone || colNext == null || !g.inBox(x, y, z)) return false;
        int i = g.idx(x, y, z), t = g.tgt[i];
        if (t == 0 || g.cur[i] != 0 || !needs(i)) return false;
        if (!StateInfo.fullCube[t] || StateInfo.gravity[t] || StateInfo.interactive[t] || StateInfo.hazard[t] || !Nav.flatTop(t)) return false;
        if (colNext[col(x, z)] != y || !eligible(x, z)) return false;
        if (deferred.contains(i) || blocked.containsKey(i) || pistonFaces(x, y, z)) return false;
        Spec sp = spec(t);
        if (!sp.placeable || sp.table != null || sp.multi || sp.chest || sp.content != ItemInfo.NONE) return false;
        return count(sp.item) > 0;
    }

    /** Temporary blocks may go where the target has nothing, or where its turn has not come yet (they are removed before it does). */
    boolean scaffoldOk(int x, int y, int z) {
        if (!g.in(x, y, z) || !haveScaffold || noScaffoldNav) return false;
        if (z < g.oz - 1 || pistonFaces(x, y, z)) return false;
        if (g.tgt[g.idx(x, y, z)] == 0 || (brokenOut.contains(g.idx(x, y, z)) && g.cur[g.idx(x, y, z)] == 0)) return true;
        if (!g.inBox(x, y, z) || colNext == null) return false;
        // (relaxNext: also in the column's next cell itself. Only for ways out and for routes that cannot be had
        // otherwise - the way off a spot may be a pillar there (f20cfe46); as a general rule it put loose blocks
        // next to observers and pistons and cost three small redstone builds their pass.)
        return layerNow == Integer.MAX_VALUE || y > colNext[col(x, z)] || (relaxNext && y == colNext[col(x, z)]);
    }

    /**
     * Is this the cell a piston (standing, or still to come) pushes into? A temporary block there gets shoved along
     * with whatever is behind it when the piston fires - or makes it fire. (From the earlier attempt's notes: keeping
     * its helper blocks out of these cells was one of the few things that helped with redstone machines.)
     */
    boolean pistonFaces(int x, int y, int z) {
        if (pushCells == null) {
            // (pistons only ever stand where the target has them: worked out once)
            pushCells = new BitSet(g.tgt.length);
            for (int i = 0; i < g.tgt.length; i++) {
                int st = g.tgt[i];
                if (st == 0 || !StateInfo.pistonBase[st]) continue;
                anyPiston = true;
                int f = StateInfo.facing[st];
                int px = g.xOf(i) + Hit.DX[f], py = g.yOf(i) + Hit.DY[f], pz = g.zOf(i) + Hit.DZ[f];
                if (g.in(px, py, pz)) pushCells.set(g.idx(px, py, pz));
            }
        }
        return pushCells.get(g.idx(x, y, z));
    }

    private BitSet pushCells;
    private boolean anyPiston;
    /** Does the build contain a piston anywhere? (Then it is a machine, and temporary blocks are used sparingly.) */
    boolean hasPistons() { pistonFaces(g.ox, g.oy, g.oz); return anyPiston; }

    /**
     * Which side a door's hinge goes on is forced by what stands beside it when it is placed (a full block on one
     * side only puts the hinge there; a door beside it puts the hinge on the far side). Where the target shows the
     * hinge on the other side, the door has to go in BEFORE whatever would force it: those cells wait for the door.
     * Map: waiting cell -> the door's lower cell.
     */
    private it.unimi.dsi.fastutil.ints.Int2IntOpenHashMap afterDoor;
    /** placed cell -> cells that were waiting for it (to be tried again at once). */
    final it.unimi.dsi.fastutil.ints.Int2ObjectOpenHashMap<int[]> doorWaiters = new it.unimi.dsi.fastutil.ints.Int2ObjectOpenHashMap<>();
    /** door (lower cell) -> the full blocks beside it that have to stand first. */
    private final it.unimi.dsi.fastutil.ints.Int2ObjectOpenHashMap<it.unimi.dsi.fastutil.ints.IntArrayList> doorNeeds = new it.unimi.dsi.fastutil.ints.Int2ObjectOpenHashMap<>();

    private static final boolean TRACE_DOORS = System.getenv("MCB_TRACE") != null;

    private void findDoorOrder() {
        afterDoor = new it.unimi.dsi.fastutil.ints.Int2IntOpenHashMap();
        afterDoor.defaultReturnValue(-1);
        for (int i = 0; i < g.tgt.length; i++) {
            int t = g.tgt[i];
            if (t == 0 || !StateInfo.door[t]) continue;
            if (!StateInfo.doorLower[t]) continue;
            int facing = StateInfo.doorFacing[t];
            boolean wantRight = StateInfo.doorHingeRight[t];
            int left = Hit.counterClockwise(facing), right = Hit.clockwise(facing);
            int x = g.xOf(i), y = g.yOf(i), z = g.zOf(i);
            int[] l = {cellOrMinus(x + Hit.DX[left], y, z + Hit.DZ[left]), cellOrMinus(x + Hit.DX[left], y + 1, z + Hit.DZ[left])};
            int[] r = {cellOrMinus(x + Hit.DX[right], y, z + Hit.DZ[right]), cellOrMinus(x + Hit.DX[right], y + 1, z + Hit.DZ[right])};
            int balance = 0;
            for (int c2 : l) if (c2 >= 0 && StateInfo.fullCube[g.tgt[c2]]) balance--;
            for (int c2 : r) if (c2 >= 0 && StateInfo.fullCube[g.tgt[c2]]) balance++;
            boolean leftDoor = l[0] >= 0 && lowerDoor(g.tgt[l[0]]), rightDoor = r[0] >= 0 && lowerDoor(g.tgt[r[0]]);
            boolean forcedRight = (leftDoor && !rightDoor) || balance > 0;
            boolean forcedLeft = !forcedRight && ((rightDoor && !leftDoor) || balance < 0);
            if (!(wantRight ? forcedLeft : forcedRight)) {
                // the finished surroundings give the right hinge (or leave the choice to the click): then the door
                // waits until they ARE finished - half of them could force the other side
                for (int c2 : new int[] {l[0], l[1], r[0], r[1]}) {
                    if (c2 < 0 || !StateInfo.fullCube[g.tgt[c2]]) continue;
                    doorNeeds.computeIfAbsent(i, k -> new it.unimi.dsi.fastutil.ints.IntArrayList()).add(c2);
                    int[] old = doorWaiters.get(c2);
                    int[] now = old == null ? new int[] {i} : java.util.Arrays.copyOf(old, old.length + 1);
                    if (old != null) now[old.length] = i;
                    doorWaiters.put(c2, now);
                }
                continue;
            }
            // the side that forces the wrong hinge waits: its full blocks, or the door on the other side
            it.unimi.dsi.fastutil.ints.IntArrayList wait = new it.unimi.dsi.fastutil.ints.IntArrayList();
            int[] side = wantRight ? l : r;
            for (int c2 : side) if (c2 >= 0 && StateInfo.fullCube[g.tgt[c2]]) wait.add(c2);
            int otherDoor = wantRight ? r[0] : l[0];
            if (otherDoor >= 0 && lowerDoor(g.tgt[otherDoor]) && !(wantRight ? leftDoor : rightDoor)) wait.add(otherDoor);
            for (int k = 0; k < wait.size(); k++) if (afterDoor.get(wait.getInt(k)) < 0 && afterDoor.get(i) != wait.getInt(k)) afterDoor.put(wait.getInt(k), i);
            if (TRACE_DOORS && verbose) log("door " + rel(x, y, z) + " " + StateInfo.name(t) + " balance=" + balance + " forced " + (forcedLeft ? "left" : "right") + ": " + wait.size() + " cells wait for it");
            doorWaiters.put(i, wait.toIntArray());
        }
    }

    private int cellOrMinus(int x, int y, int z) { return g.in(x, y, z) ? g.idx(x, y, z) : -1; }

    private static boolean lowerDoor(int t) {
        return t != 0 && StateInfo.door[t] && StateInfo.doorLower[t];
    }

    /** Must this cell still wait for a door beside it to go in first? (Not any more once traps are accepted: by then the door has had its chances.) */
    boolean waitsForDoor(int cell) {
        if (afterDoor == null) findDoorOrder();
        if ((afterDoor.isEmpty() && doorNeeds.isEmpty()) || acceptTraps) return false;
        int door = afterDoor.get(cell);
        if (door >= 0 && needs(door)) return true;
        it.unimi.dsi.fastutil.ints.IntArrayList pre = doorNeeds.get(cell);
        if (pre != null) for (int k = 0; k < pre.size(); k++) if (needs(pre.getInt(k))) return true;
        return false;
    }

    /** Cells in front of a piston's face into which that piston has been seen to push while the build was going on. */
    final BitSet pushedInto = new BitSet();
    /** Set once any piston of the build has fired: from then on nothing more is put in front of pistons until the end. */
    boolean machineLive;

    /**
     * Cells that go in after everything else: iron doors, TNT, and whatever stands in front of a piston that has
     * fired during the build (while the circuit around a piston is half built it may be powered when the finished
     * one is not, and shoves the block away again and again). In a build whose pistons keep still, their cells are
     * built in the normal order - later they may be walled in.
     */
    boolean isLate(int cell) {
        int t = g.tgt[cell];
        return t != 0 && (StateInfo.late[t] || pushedInto.get(cell) || (WEB_LATE && isCobweb(t)) || (machineLive && pistonFaces(g.xOf(cell), g.yOf(cell), g.zOf(cell))));
    }

    /** (revision "weblate") Cobwebs are late blocks and wait until the first clean-up is over: the bot cannot move in them. */
    static final boolean WEB_LATE = System.getenv("MCB_NO_WEBLATE") == null;
    /** set once the end game's first clean-up is over */
    boolean websToo;
    static boolean isCobweb(int state) { return StateInfo.cobweb[state]; }

    /** Cells of the build that the bot itself broke open (to get out of somewhere); they are put back at the end. */
    final IntOpenHashSet brokenOut = new IntOpenHashSet();

    /** False once the bot carries no scaffolding and cannot get more: it then plans without temporary blocks. */
    boolean haveScaffold = true;
    /** Set while looking for a route that must do without new scaffolding (the bot carries too little). */
    boolean noScaffoldNav;
    /** The pass over put-off cells looks only at cells the bot broke out itself (the mending pass at the very end). */
    boolean mendOnly;
    /** Cells put back by the mending pass after the last clean-up turns. */
    public long mended;
    /** Set for the one try a cell gets before the main pass puts it off: the helper on a second helper is allowed. */
    boolean helperChainNow;
    /** Cells that went in on that try. */
    public long orphans;
    /** Sides of the cell in hand that have had their helper block (bits by direction), and the side of the last one. */
    int helperSkip, helperDir = -1;
    /** Cells placed by the fine search with a helper block standing. */
    public long helpedClose;
    /** Ways found by an enclosed bot on its last try (Moves.enclosed). */
    public long pocketWays;
    /** Scaffold pieces the clean-up does not go for at the moment (it still breaks them where it comes by), or null. */
    it.unimi.dsi.fastutil.ints.IntOpenHashSet leaveAlone;
    /** Every scaffolding piece in the order it was put up (OWN_DOWN: what one clean-up attempt put up). */
    final it.unimi.dsi.fastutil.ints.IntArrayList scafLog = new it.unimi.dsi.fastutil.ints.IntArrayList();
    public long forcedWorse, tidied;

    int inDepot(int it) { int n = 0; for (Site.Stock st : stock) if (st.item == it && st.count > 0) n += st.count; return n; }

    /** (Client mod sites, several loose kinds) Out of the loose block in use - none carried, and none in the containers
     *  or no way to them: go on with another kind the target does not use, one carried first, else one in the
     *  containers. True if it changed. */
    boolean switchLoose() {
        if (looseStates.length < 2 || count(scaffoldItem) > 0 || (!stranded && inDepot(scaffoldItem) > 0)) return false;
        int best = -1;
        for (int pass = 0; pass < 2 && best < 0; pass++)
            for (int st : looseStates) {
                int it = StateInfo.item[st];
                if (it == scaffoldItem) continue;
                if (pass == 0 ? count(it) > 0 : (!stranded && inDepot(it) > 0)) { best = st; break; }
            }
        if (best < 0) return false;
        log("loose blocks: " + StateInfo.name(scaffoldState) + " ran out, going on with " + StateInfo.name(best));
        scaffoldState = best;
        scaffoldItem = StateInfo.item[best];
        looseSwitches++;
        unreachable.clear();
        return true;
    }
    public long looseSwitches;

    void checkScaffold() {
        switchLoose();
        boolean have = count(scaffoldItem) > 0;
        if (!have && !stranded) for (Site.Stock st : stock) if (st.item == scaffoldItem && st.count > 0) { have = true; break; }
        if (have != haveScaffold) { haveScaffold = have; unreachable.clear(); log(have ? "scaffolding available again" : "out of scaffolding"); }
        boolean tw = count(towerItem) > 0;
        if (!tw && !stranded) for (Site.Stock st : stock) if (st.item == towerItem && st.count > 0) { tw = true; break; }
        if (tw != haveTower) { haveTower = tw; unreachable.clear(); }
    }

    boolean haveTower = true;
    /** Set while only walking and climbing are wanted (taking the rope in). */
    boolean towersOff;

    /** Where a scaffolding column may stand: wherever the target has nothing. (It may be built over: it comes down from its foot.) */
    boolean towerOk(int x, int y, int z) {
        if (!g.in(x, y, z) || !haveTower || noScaffoldNav || towersOff) return false;
        if (z < g.oz - 1) return false;   // (not among the supply chests: a column there gets in the way of opening them)
        if (pistonFaces(x, y, z)) return false;
        int i = g.idx(x, y, z);
        return g.tgt[i] == 0 || (brokenOut.contains(i) && g.cur[i] == 0);   // (a cell the bot broke its way out through may be borrowed until it is mended)
    }

    boolean shortOfScaffold() {
        return (nav.scaffoldMoves > 0 && count(scaffoldItem) < nav.scaffoldMoves) || nav.towerMoves > count(towerItem);
    }

    boolean leaning;

    /**
     * The scaffolding the bot is "hanging on": the pillar and bridge blocks it placed to get where it is, in order.
     * Each entry: {move, from x,y,z, to x,y,z, scaffold cell}. Before the bot goes anywhere else it takes them
     * away again in reverse order, so temporary blocks never pile up behind it.
     */
    final ArrayList<int[]> rope = new ArrayList<>();
    /** TOWER_SERVE (revision "hungtower"): the bot's own way stays up while it walks off from its top (Scaffolds.towerServe). */
    boolean keepRope;
    public long ropeUndone, ropeOrphaned;

    /** The item the next placement needs (so it can be taken in hand before the bot leans out over an edge). */
    int wantHeld = ItemInfo.NONE;

    public long gatesPassed;

    final int[] one = new int[3];
    static final boolean TRACE = System.getenv("MCB_TRACE") != null;

    public long nTowerBlocks, roped;

    /** WALK_WAY (revision "walkway", Rust `rev().walk_way`; off with MCB_NO_WALKWAY): in the main pass of a build behind its
     *  pace, from the top of a scaffolding column the bot puts a piece out sideways and walks on it (Nav.WING, Moves.wing).
     *  Up to Nav.WING_LEN pieces in a row hang on one column, the bottom of a hanging piece counts as a thin floor
     *  (Grid.hangFloor), and the clean-up leaves hanging pieces to the last, tries each once and does not wait out a column
     *  whose top stays up (Scaffolds). Only the first round: Rust `walkdown` (wing_recs, wings_down) is left out. */
    static final boolean WALK_WAY = System.getenv("MCB_NO_WALKWAY") == null;
    /** WINGS (MCB_WINGS=1; scaffold experiment): walkway moves in every build's main pass, not only one behind its pace. */
    static final boolean WINGS = Sw.env("MCB_WINGS") != null;
    /** STILT (MCB_STILT=1; scaffold experiment): see Nav.STILT; also a block of the build under a walkway piece resets the count. */
    static final boolean STILT = Sw.env("MCB_STILT") != null;
    public long nStilts, stiltFails;
    /** WALK_WAY: pieces put out sideways from a column's top (Rust n_wings; not in the result file, as in Rust). */
    public long nWings;
    /** WALK_WAY: a piece of a walkway was left hanging for the clean-up (Rust wings_hang). */
    boolean wingsHang;
    /** WALK_WAY: hanging pieces the clean-up has tried (cell, with bit 30 for a round that may break through; Rust hang_tried). */
    final IntOpenHashSet hangTried = new IntOpenHashSet();

    /** COVER_TOUR (revision "covertour", Rust `rev().cover_tour`, cover.rs; off with MCB_NO_COVERTOUR): in the main pass of a
     *  build behind its pace, before the next cell is picked the bot walks (nothing new put up) to the spot within four
     *  blocks that serves the most cells now under its own rules, and places them there (Builder.coverTour). */
    static final boolean COVER_TOUR = System.getenv("MCB_NO_COVERTOUR") == null;
    /** COVER_TOUR: spots a tour step went to and placed nothing from (or could not get to), until the tick given (Rust cover_dud). */
    final it.unimi.dsi.fastutil.ints.Int2LongOpenHashMap coverDud = new it.unimi.dsi.fastutil.ints.Int2LongOpenHashMap();
    /** COVER_TOUR: tour steps set out on, target cells their sweeps placed, steps that placed nothing (Rust cover_moves,
     *  cover_placed, cover_fails; in the result file once a step was made, as in Rust). */
    public long coverMoves, coverPlaced, coverFails;
    /** COVER_TOUR: target cells placed by sweepHere so far (Rust cover_swept; counted always, read by a tour step). */
    long coverSwept;

    /** WALK_WAY (Rust `Bot::set_hang_floor`): switches Grid.hangFloor; what the searches remember of the world as it was is
     *  dropped (the kept searches, unreachable). */
    void setHangFloor(boolean on) {
        if (g.hangFloor == on) return;
        g.hangFloor = on;
        nav.dropKept();
        unreachable.clear();
    }

    /** True during the final clean-up: every trip up is taken down again before the next one. */
    boolean cleaning;

    public int scaffoldLeft() { return scaffold.size(); }

    int mustFetch = ItemInfo.NONE;
    /** Set when the bot could not get to the chests; it then works with what it has. */
    boolean stranded;
    long strandedTick;

    public String inventorySummary() {
        StringBuilder sb = new StringBuilder();
        for (int i = 0; i < 36; i++) { Stack st = c.inventorySlot(i); if (!st.isEmpty()) sb.append(i).append(':').append(st.getItem()).append('x').append(st.getCount()).append(' '); }
        return sb.toString();
    }

    public long nSelf, nNatural, nLean, nPillarStance, nPillarMoves, nBridgeMoves, nDigMoves, buildTicks, buildWallMs;

    /** Why the cell in hand was last put off (for the statistics). */
    String deferWhy = "?";
    final java.util.TreeMap<String, Integer> deferReasons = new java.util.TreeMap<>();
    final java.util.TreeMap<String, Integer> blockedWhy = new java.util.TreeMap<>();
    /** State of the run when the main building was over: ticks, how they were spent, cells put off (by reason). */
    String mainStats = "";
    void noteMainDone(int deferredCells) {
        mainTicksAt = ticks; putOffAtMain = deferredCells; scaffoldAtMain = scaffold.size();
        mainStats = " MAIN ticks=" + ticks + " by=" + tickUse + " putOff=" + deferredCells + " why=" + deferReasons + " triedInVain=" + blockedWhy + " scaffoldStanding=" + scaffold.size() + " placed=" + placed + " plans=" + plans + " routes=" + routesTravelled + " routeSteps=" + routeSteps;
    }
    long routesTravelled, routeSteps;
    abstract long stubsLeft();
    abstract long exitUnknownCount();
    abstract long exitJoinedCount();
    abstract long relaxedCount();
    abstract long retreatCount();
    abstract long shutCount();
    abstract long unsafeCount();

    /** Counters for the result file (one column, key=value;...): what happened to the bot, apart from the verdict. */
    public String metrics() {
        return "died=" + (died ? 1 : 0) + ";hurt=" + hurts + ";retreats=" + retreatCount() + ";shutEpisodes=" + shutEpisodes + ";firstShut=" + firstShut
            + ";exitSamples=" + exitSamples[2] + "/" + exitSamples[1] + "/" + exitSamples[0] + ";stubs=" + stubsLeft() + ";alreadyShut=" + shutCount() + ";exitUnknown=" + exitUnknownCount() + ";exitJoined=" + exitJoinedCount()
            + ";mainTicks=" + mainTicksAt + ";putOff=" + putOffAtMain + ";scaffoldAtMain=" + scaffoldAtMain + ";relaxedRoutes=" + relaxedCount() + ";unstuck=" + unstuck + ";mined=" + mined + ";trapsAvoided=" + trapsAvoided
            + ";fromInside=" + fromInside + ";chained=" + chained + ";fromClose=" + fromClose + ";pits=" + pits + ";forcedWorse=" + forcedWorse + ";tidied=" + tidied + ";mended=" + mended + ";orphans=" + orphans + ";helpedClose=" + helpedClose + ";pocketWays=" + pocketWays
            + (coverMoves > 0 ? ";coverMoves=" + coverMoves + ";coverPlaced=" + coverPlaced + ";coverFails=" + coverFails : "");
    }
    /** The invariant monitor (see Builder.monitorExit): times the bot was found with no way back to the chests, and when first. */
    long shutEpisodes, firstShut;
    final long[] exitSamples = new long[3];
    public long mainTicksAt, putOffAtMain, scaffoldAtMain;

    public String navStats() { return "ticksBy=" + tickUse + mainStats + " alreadyShut=" + shutCount() + " hurt=" + hurts + " retreats=" + retreatCount() + (hurtAt == null ? "" : " first at " + hurtAt) + " END stubs=" + stubsLeft() + " unsafeSpots=" + unsafeCount() + " routes=" + routesTravelled + " routeSteps=" + routeSteps + " helped=" + helped + " fromInside=" + fromInside + " chained=" + chained + " fromClose=" + fromClose + " pits=" + pits + " escapes=" + escapes + " mined=" + mined + " strays=" + strays + " misplaced=" + misplaced + " traps avoided/checks/searches=" + trapsAvoided + "/" + trapChecks + "/" + trapSearches + " towerBlocks=" + nTowerBlocks + " roped=" + roped + " rescued=" + towersRescued + " gates=" + gatesPassed + " rope undone/orphaned=" + ropeUndone + "/" + ropeOrphaned + " stances self/natural/lean/pillar=" + nSelf + "/" + nNatural + "/" + nLean + "/" + nPillarStance + " moves pillar/bridge/dig=" + nPillarMoves + "/" + nBridgeMoves + "/" + nDigMoves
        + " buildTicks=" + buildTicks + " buildWall=" + buildWallMs + "ms " + "searches=" + nav.searches + " expanded=" + nav.totalExpanded + " sweeps/repeats/repeatExpanded=" + sweepStats() + " plans=" + plans + " planFails=" + planFails + " predictions=" + oracle.predictions; }

    // ------------------------------------------------------------------ provided by the classes built on this one
    // Moves
    abstract boolean escapeFromHalfFloor();
    abstract int exits(int x, int y, int z);
    abstract boolean wayOut(int x, int y, int z);
    abstract boolean wayOut(int x, int y, int z, boolean breaking);
    abstract boolean sealsIn(int x, int y, int z, int t);
    abstract String sweepStats();
    /** During the clean-up: the cells about to be taken away (a column from one block up, or one loose block), or null. */
    int[] goingAway;
    abstract boolean safeAfterRemoval(int sx, int sy, int sz);
    abstract int exitLevel(int x, int y, int z);
    // switches for comparing the parts of a batch (to go once decided)
    static final boolean X_EXIT = System.getenv("MCB_NO_EXIT") == null, X_REL = System.getenv("MCB_NO_REL") == null, X_UNSTICK = System.getenv("MCB_NO_UNSTICK") == null,
        X_LOOP = System.getenv("MCB_NO_LOOP") == null, X_KEEP = System.getenv("MCB_NO_KEEP") == null, X_NEXT = System.getenv("MCB_NO_NEXT") == null;
    /** Set while a search may put temporary blocks into a column's next cell (see scaffoldOk). */
    boolean relaxNext;
    /** The temporary block that lends a face to the placement in hand (see placeHelper), or -1. */
    int helperCell = -1;
    /** Set when a block was not placed because it would have shut the bot in where it stood. */
    boolean sealRefused;
    /** While planning where to stand for a block of this state: no spot that the block would shut in (0 = any spot). */
    int avoidSeal;
    abstract boolean search(int x, int y, int z, int maxExpand);
    abstract int spare(int it);
    abstract void spent(int state);
    abstract boolean unstick();
    abstract void guardHealth();
    abstract int mineTicks(int x, int y, int z);
    abstract boolean route(int x, int y, int z, int maxExpand);
    abstract boolean goTo(Stance st);
    abstract boolean restockWorthwhile();
    abstract boolean quarryCheck(int need);
    abstract void boundCheck();
    abstract void dropWatch();
    abstract boolean lean(int x, int y, int z, int dir);
    abstract boolean leanImpl(int x, int y, int z, int dir);
    abstract void endLean();
    abstract boolean travel();
    abstract boolean travelImpl();
    abstract boolean passGate(int ax, int ay, int az, int bx, int by, int bz);
    abstract boolean toggle(int x, int y, int z);
    abstract void takeDownBehind(int x, int z);
    abstract boolean centre(int x, int y, int z);
    abstract boolean tower(int x, int y, int z, int toY);
    abstract boolean towerImpl(int x, int y, int z, int toY);
    abstract boolean pillar(int x, int y, int z);
    abstract boolean pillarImpl(int x, int y, int z);
    abstract boolean bridge(int px, int py, int pz, int x, int z);
    abstract boolean bridgeImpl(int px, int py, int pz, int x, int z);
    abstract boolean digDown(int x, int y, int z, int targetY);
    abstract boolean digDownImpl(int x, int y, int z, int targetY);
    abstract boolean tunnelTo(int x, int y, int z);
    // Placing
    abstract boolean faceWorks(Spec sp, int face);
    abstract int placeHelper(int x, int y, int z, Spec sp);
    abstract boolean placeFromInside(int x, int y, int z, int t, Spec sp);
    abstract boolean placeClose(int x, int y, int z, int t, Spec sp);
    abstract int surroundings(int i);
    abstract boolean placeFromHere(int x, int y, int z, int t, Spec sp);
    abstract boolean tryPlace(int x, int y, int z, int t, Spec sp);
    abstract void fillPot(int x, int y, int z, int t, Spec sp);
    abstract boolean aimAtBlock(int x, int y, int z);
    abstract void adjust(int x, int y, int z, int t);
    abstract boolean topUp(int x, int y, int z, int t, Spec sp);
    abstract boolean topUpVisible(int x, int y, int z, int t, Spec sp, double ex, double ey, double ez);
    abstract boolean topUpClick(int x, int y, int z, int t, Spec sp, int now);
    abstract boolean topUpTry(int x, int y, int z, int t, Spec sp, int now, float yaw, float pitch);
    abstract boolean selfPlaceable(int x, int y, int z, Spec sp);
    abstract boolean selfPlace(int x, int y, int z, int t, Spec sp);
    abstract void sweepHere();
    // Stances
    abstract Stance planStance(int x, int y, int z, Spec sp, boolean breaking);
    // Scaffolds
    abstract boolean rescueTowers(int x, int y, int z, int t);
    abstract void undoRope();
    abstract boolean thrifty();
    abstract boolean pickupMode();
    abstract boolean finiteSupply();
    abstract int looseCarried();
    /** PICKUP: when a temporary piece of the bot's last went (broken, by it or anything else). */
    long lastTempGone = Long.MIN_VALUE / 2;
    public long thriftCollects;
    abstract boolean collectDrops();
    abstract boolean collectFresh();
    abstract void undoRopeImpl();
    abstract void undoPick();
    abstract boolean breakUnderfoot(int sx, int sy, int sz, int bx, int by, int bz);
    abstract boolean clearBelow(int x, int y, int z);
    abstract boolean looseBelow(int x, int y, int z);
    abstract boolean removeScaffold(int i);
    abstract boolean removeScaffoldImpl(int i);
    abstract boolean removeTower(int i);
    abstract boolean breakTowerBlock(int x, int y, int z);
    abstract void cleanup();
    abstract void cleanupImpl();
    abstract void sweepScaffold();
    // Supplies
    abstract int missingNow(Map<Integer, Integer> need, int it);
    abstract void restock(int fromLayer);
    abstract void restock0(int fromLayer);
    abstract void restock0Impl(int fromLayer);
    // Builder
    public abstract void run();
    abstract void deferredPass(boolean traps);
    abstract boolean anyDeferred();
    abstract boolean timeShort();
    abstract boolean behindPace();
    abstract void phase(String what);
    abstract int scanColumn(int x, int fromY, int z);
    abstract boolean eligible(int x, int z);
    abstract void setNext(int x, int z, int y);
    /** TBRIDGE: a cell of the build was put in on the way (not through doCell): book it as doCell's caller would. */
    abstract void cellBuilt(int i);
    abstract int pickNext();
    abstract void work(int i);
    abstract int doCell(int i);
    abstract int attempt(int x, int y, int z, int t, Spec sp, boolean mayEscape);
    abstract void reconcile();
}
