package mcb.bot;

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
 * Upkeep of temporary blocks: taking in the "rope" of loose blocks, taking down scaffolding columns (from the
 * foot), rescuing columns that are about to be closed in, and the clean-up at the end.
 */
abstract class Scaffolds extends Stances {
    Scaffolds(Client c, Grid g, Site site, Oracle oracle, Rules rules) { super(c, g, site, oracle, rules); }

    /**
     * Before a block goes in: scaffolding columns near it that would be left in a closed-off pocket (the last
     * block of a roof over a room with a column still in it) are taken down first. True if the bot went to do that.
     */
    boolean rescueTowers(int x, int y, int z, int t) {
        if (StateInfo.walkThrough[t] || cleaning || rescuing || !g.inBox(x, y, z)) return false;
        int found = -1;
        int i = g.idx(x, y, z);
        char old = g.cur[i];
        g.cur[i] = (char) t;
        Site.Stock first = stock.get(0);
        int ax = standX(first), ay = standY(first), az = standZ(first);
        Nav.MineRule keep = nav.mine;
        nav.mine = null;
        towersOff = true;
        outer:
        for (int dz = -4; dz <= 4; dz++) for (int dx = -4; dx <= 4; dx++) {
            int qx = x + dx, qz = z + dz;
            if (!g.in(qx, y, qz) || scaffoldInColumn[col(qx, qz)] == 0) continue;
            for (int qy = Math.max(g.y0 + 1, y - 12); qy <= y + 2; qy++) {
                int q = g.idx(qx, qy, qz);
                if (!scaffold.contains(q) || !g.isTower(qx, qy, qz)) continue;
                if (scaffold.contains(g.idx(qx, qy - 1, qz)) && g.isTower(qx, qy - 1, qz)) continue;   // not the foot
                if (bodyIn(qx, qy, qz) || (cx() == qx && cz() == qz)) continue;                           // the bot's own column: see sealsIn
                if (rescueFailed.contains(q)) continue;
                towersOff = false;
                boolean usableWas = witnessUsable;
                witnessUsable = exitValid && !exitCells.contains(i);
                boolean open;
                try { open = wayOut(qx, qy, qz); } finally { witnessUsable = usableWas; }
                towersOff = true;
                if (!open) { found = q; break outer; }
            }
        }
        towersOff = false;
        nav.mine = keep;
        g.cur[i] = old;
        if (found < 0) return false;
        if (climbSweeping) return true;   // (CLIMB_SWEEP: not in the middle of a climb - the cell waits)
        rescuing = true;
        try {
            if (verbose) log("column at " + rel(g.xOf(found), g.yOf(found), g.zOf(found)) + " would be closed in by " + rel(x, y, z) + ": taking it down first");
            if (removeScaffold(found)) towersRescued++; else rescueFailed.add(found);
        } finally { rescuing = false; }
        return true;
    }

    boolean rescuing;
    final IntOpenHashSet rescueFailed = new IntOpenHashSet();

    static final boolean TAKE_BACK = Sw.env("MCB_NO_TAKEBACK") == null;

    /** STEP_OFF in progress (no nested step-off: see undoRopeImpl). */
    boolean steppingOff;

    void undoRope() {
        String old = enter("undo");
        towersOff = true;
        int had = rope.size();
        try { undoRopeImpl(); } finally { activity = old; towersOff = false; }
        // THRIFT: what fell from the pieces it broke from a distance lies close by
        if (had > 0 && pickupMode()) { if (collectFresh()) thriftCollects++; }
        else if (had > 0 && thrifty() && collectDrops()) thriftCollects++;
    }

    /** UNDO_PICK (MCB_UNDOPICK; hugefix): taking its way down, before the bot leaves a level by a pillar of its rope it
     *  walks (no new blocks) for its own drops lying on that level within UNDO_PICK_R - what fell there while it
     *  worked and took bridges in. Once the pillar is gone they lie out of reach (most despawned pieces lie on the
     *  build's upper floors). Then it walks back to the rope and goes on. */
    static final boolean UNDO_PICK = Sw.env("MCB_UNDOPICK") != null;
    static final int UNDO_PICK_R = Integer.parseInt(System.getenv().getOrDefault("MCB_UNDOPICK_R", "24"));
    public long undoPicks, undoPickGot;
    void undoRopeImpl() {
        endLean();
        int lastKind = -1;
        while (!rope.isEmpty()) {
            int[] e = rope.get(rope.size() - 1);
            int cell = e[7];
            if (!scaffold.contains(cell)) { rope.remove(rope.size() - 1); continue; }
            if (UNDO_PICK && e[0] == Nav.PILLAR && lastKind != Nav.PILLAR) undoPick();
            lastKind = e[0];
            int bx = g.xOf(cell), by = g.yOf(cell), bz = g.zOf(cell);
            // get to the far end of this piece (walking or dropping only)
            boolean there = cx() == e[4] && cy() == e[5] && cz() == e[6] && c.onGround();
            // ROPE_FAR: in a build that is behind its pace (Builder.behindPace), the bot does not walk back while it
            // builds for pieces of its own way (pillar, bridge) that lie 6 or more blocks behind it: they stand as
            // ordinary scaffolding and go with the clean-up, or when the bot next passes. (Walking back for them was up
            // to a third of all ticks of builds that ran out of time; applied to every build it cost as many as it won.)
            // ROPE_OUT (client sites; off with MCB_NO_ROPEOUT): a way with pieces outside the box is taken down now - left
            // standing, they fail the bench run, are of no use as a way up into the build, and from the ground later (the
            // clean-up) they are the dearest of all to climb for
            boolean out = ROPE_OUT && !depot && !cleaning && ropeOutside()
                    && Math.abs(cx() - e[4]) + Math.abs(cy() - e[5]) + Math.abs(cz() - e[6]) <= ROPE_OUT_D;
            // TAKE_BACK (with PICKUP; off with MCB_NO_TAKEBACK): with a finite supply the bot walks back for its way as
            // before ROPE_FAR - pieces left standing are pieces it no longer has, and taken in they drop where it picks them up
            // (KEEP_NEAR with KEEP_BACK: also - a kept rope left behind is a whole way for the clean-up to climb for)
            if (ROPE_FAR && !((TAKE_BACK || (KEEP_NEAR && KEEP_BACK)) && pickupMode()) && !(out && ROPE_OUT_FARTOO) && !there && !cleaning && !mainDone && behindPace() && Math.abs(cx() - e[4]) + Math.abs(cy() - e[5]) + Math.abs(cz() - e[6]) >= 6) {
                ropeOrphaned += rope.size();
                rope.clear();
                break;
            }
            if (!there) {
                nav.startH = c.onGround() ? Math.max(0, Math.min(15, (int) Math.round((c.y() - cy()) * 16))) : -1;
                there = nav.search(cx(), cy(), cz(), e[4], e[5], e[6], ROPE_STAY && ropeStays > 0 ? ROPE_STAY_BACK_N : 3000, null) && travel();
                // HUNG_BACK (revision "hungtower"): in the clean-up of a build behind its pace the walk back to the top of the
                // bot's own way failed - it dropped off it, or what it stood on went. Instead of giving the whole way up
                // (it would hang there for the clean-up to re-scaffold for), the bot climbs back to it.
                if (HUNG_BACK && !there && cleaning && !noScaffoldNav && c.onGround()
                        && hungWorth(rope.size(), Math.max(1, e[5] - g.oy)) && behindPace()) {
                    there = hungWayBack(e[4], e[5], e[6]);
                }
                // ROPE_OUT: the same climb back in the main pass, from where the bot is now (close by, mostly)
                if (out && ROPE_OUT_CLIMB && !there && !noScaffoldNav && c.onGround() && !g.inBox(bx, by, bz) && by - g.oy >= ROPE_OUT_H) {
                    ropeOutClimbs++;
                    there = hungWayBack(e[4], e[5], e[6]);
                    if (there) ropeOutBack++;
                }
            }
            boolean ok = false;
            if (there) {
                if (e[0] == Nav.PILLAR) {
                    ok = breakUnderfoot(e[4], e[5], e[6], bx, by, bz);
                } else {
                    one[0] = e[1]; one[1] = e[2]; one[2] = e[3];
                    if (g.stand16(e[1], e[2], e[3]) >= 0 && follow(one, 0, 1)) {
                        settle();
                        var eye = c.eye();
                        ok = findBreak(bx, by, bz, eye.x, eye.y, eye.z, click) && breakBlock(bx, by, bz, click.ax, click.ay, click.az, 80);
                    }
                    // SAFE_UNDO (climb experiment): the way back was built over and the piece hangs high over the ground, with
                    // more of the rope still to come: from another stand beside it (often the very cell just built), not by
                    // breaking it under the feet and falling to the ground with the older pillar left standing
                    if (!ok && SAFE_UNDO && scaffold.contains(cell) && cx() == bx && cy() == by + 1 && cz() == bz && c.onGround()
                            && rope.size() > 1 && airBelow(bx, by, bz) > 3) { ok = undoFromBeside(bx, by, bz); if (ok) safeUndos++; else safeUndoFails++; }
                    // the way back was built over: take the piece away from under the feet instead
                    if (!ok && scaffold.contains(cell) && cx() == bx && cy() == by + 1 && cz() == bz && c.onGround()) {
                        // NO_STRAND: not the bridge end under its own feet when that drops the bot where it has no way back; the
                        // rest of the way stays standing, as ordinary scaffolding for the clean-up
                        if (NO_STRAND && strandsWithout(cell)) { noStrandKept++; break; }
                        ok = breakUnderfoot(bx, by + 1, bz, bx, by, bz);
                    }
                }
            }
            if (!ok && scaffold.contains(cell) && c.onGround()) {
                if (NO_STRAND && cx() == bx && cy() == by + 1 && cz() == bz && strandsWithout(cell)) { noStrandKept++; break; }
                // out of the way but perhaps still within reach from here
                settle();
                var eye = c.eye();
                ok = findBreak(bx, by, bz, eye.x, eye.y, eye.z, click) && breakBlock(bx, by, bz, click.ax, click.ay, click.az, 80);
                if (ok) { for (int n = 0; n < 60 && !c.onGround(); n++) tick(); settle(); }
            }
            // STEP_OFF (MCB_STEPOFF; off with MCB_STEPOFF=off): the piece is the one the bot stands on, the stance its way
            // came from is gone (built over or broken out) and taking it from under the feet would be a fall the rules
            // forbid. Left so, it is orphaned where it is (a bridge piece hung inside a glass shaft that is then closed
            // again: no later clean-up gets back to it). Instead the bot steps off to any stance it can walk to without
            // putting anything new up and takes the piece from beside it, as the clean-up does.
            // (not from inside another step-off: removeScaffold -> tunnelTo -> undoRope came back here for the same piece
            // without end, a StackOverflowError that also broke the next builds of the process; int2, 081651c2 client)
            if (!ok && STEP_OFF && !steppingOff && scaffold.contains(cell) && c.onGround() && cx() == bx && cy() == by + 1 && cz() == bz && !rope.isEmpty()) {
                boolean nsn = noScaffoldNav, kr = keepRope;
                noScaffoldNav = true;
                keepRope = true;
                steppingOff = true;
                stepOffTries++;
                try { ok = removeScaffold(cell); } finally { noScaffoldNav = nsn; keepRope = kr; steppingOff = false; }
                // ... and where no stance is left to take it from (a one-piece island), one block more of fall than the
                // rules allow, at (nearly) full health in a peaceful world: about one point of damage, instead of a piece
                // left for good. NO_STRAND still holds: not where the bot would have no way back.
                if (!ok && scaffold.contains(cell) && c.onGround() && cx() == bx && cy() == by + 1 && cz() == bz && c.health() >= 18
                        && !(NO_STRAND && strandsWithout(cell))
                        // STEPSAFE (MCB_STEPSAFE; deaths experiment): the real client pauses on any damage and on any fall it
                        // predicts to hurt (mcbc Safety, > 3.9 blocks); the extra block is taken only where the catch covers it
                        && !stepSafeRefuses()) {
                    fallSlack16 = STEP_OFF_FALL16;
                    try { ok = breakUnderfoot(bx, by + 1, bz, bx, by, bz); } finally { fallSlack16 = 0; }
                    if (ok) stepOffFalls++;
                }
                if (ok) stepOffs++;
                if (verbose) log("rope: step off to take down " + rel(bx, by, bz) + ": " + ok + " now at " + rel(cx(), cy(), cz()));
            }
            if (!ok && scaffold.contains(cell)) { if (verbose) log("rope: could not take down " + rel(bx, by, bz) + " kind=" + e[0] + " pieces=" + rope.size() + " there=" + there + " end=" + rel(e[4], e[5], e[6]) + " navExpanded=" + nav.expanded + " exhausted=" + nav.exhausted + (CLIMB_LOG ? around(e[4], e[5], e[6]) : "")); break; }
            ropeUndone++;
            // the entry itself, not the last one: a nested take-down above (removeScaffold -> tunnelTo -> undoRope) can have
            // emptied or changed the rope already (rope.remove(size-1) on an empty rope: IndexOutOfBoundsException, int2 client)
            rope.remove(e);
        }
        if (!rope.isEmpty()) { ropeOrphaned += rope.size(); rope.clear(); }   // could not be undone now: the final clean-up gets them
    }

    String around(int x, int y, int z) {
        StringBuilder sb = new StringBuilder(" around(stand16 dy=-1..2; x-1..x+1, z-1..z+1):");
        for (int dy = -1; dy <= 2; dy++) { sb.append(" y").append(dy).append(':'); for (int dz = -1; dz <= 1; dz++) for (int dx = -1; dx <= 1; dx++) sb.append(g.stand16(x + dx, y + dy, z + dz)).append(g.passable(x + dx, y + dy, z + dz) ? "" : "#").append(','); }
        return sb.toString();
    }
    static final boolean SAFE_UNDO = Sw.env("MCB_SAFEUNDO") != null;
    public long safeUndos, safeUndoFails;
    int airBelow(int x, int y, int z) { int d = 0; for (int yy = y - 1; yy >= g.y0 && g.passable(x, yy, z) && d < 64; yy--) d++; return d; }
    /** SAFE_UNDO: walks (no temporary blocks) to a stand next to the piece at (bx,by,bz) and breaks it from there. */
    boolean undoFromBeside(int bx, int by, int bz) {
        int pieceIdx = g.idx(bx, by, bz);
        for (int dyy : new int[] {1, 2, 0}) for (int[] o : RING) {
            if (Math.abs(o[0]) > 1 || Math.abs(o[1]) > 1 || (o[0] == 0 && o[1] == 0)) continue;
            int nx = bx + o[0], ny = by + dyy, nz = bz + o[1];
            if (!g.in(nx, ny, nz) || g.stand16(nx, ny, nz) < 0) continue;
            if (g.in(nx, ny - 1, nz) && g.idx(nx, ny - 1, nz) == pieceIdx) continue;
            nav.startH = c.onGround() ? Math.max(0, Math.min(15, (int) Math.round((c.y() - cy()) * 16))) : -1;
            boolean on = nav.towersOn; nav.towersOn = false;
            boolean found;
            try { found = nav.search(cx(), cy(), cz(), nx, ny, nz, 400, null); } finally { nav.towersOn = on; }
            if (CLIMB_LOG) log("SAFEUNDO try " + rel(nx, ny, nz) + " found=" + found + " expanded=" + nav.expanded);
            if (!found) continue;
            // the way must not lead over the piece itself
            boolean over = false;
            for (int k = 1; k < nav.length && !over; k++) over = nav.path[3 * k] == bx && nav.path[3 * k + 2] == bz && nav.path[3 * k + 1] == by + 1;
            if (over || !travel()) continue;
            settle();
            var eye = c.eye();
            if (findBreak(bx, by, bz, eye.x, eye.y, eye.z, click) && breakBlock(bx, by, bz, click.ax, click.ay, click.az, 80)) return true;
            if (CLIMB_LOG) log("SAFEUNDO break failed from " + rel(cx(), cy(), cz()));
        }
        if (CLIMB_LOG) { StringBuilder sb = new StringBuilder("SAFEUNDO none for " + rel(bx, by, bz) + ":"); for (int dz = -1; dz <= 1; dz++) for (int dx = -1; dx <= 1; dx++) for (int dy = 0; dy <= 2; dy++) sb.append(' ').append(dx).append(',').append(dy).append(',').append(dz).append('=').append(g.stand16(bx + dx, by + dy, bz + dz)); log(sb.toString()); }
        return false;
    }

    /** HUNG_BACK (revision "hungtower", taken 2026-11-20 on the owner's direction; off with MCB_NO_HUNG): the way back to the
     *  top of the bot's own way (the rope) is lost - no plain walk leads back up. The bot climbs back to it, with a climbing
     *  column or loose blocks as the search finds best (6000 expansions), and takes the rope down from the top as usual.
     *  What it put up for the climb back is not part of the rope: a column is taken down behind it as it steps off (as in
     *  the clean-up's other walks); loose blocks stand on what the bot stood on. */
    boolean hungWayBack(int x, int y, int z) {
        int n0 = rope.size();
        boolean tw = towersOff, on = nav.towersOn;
        towersOff = false;
        nav.towersOn = haveTower;
        nav.startH = Math.max(0, Math.min(15, (int) Math.round((c.y() - cy()) * 16)));
        String old = enter("own pillar: climbing back to it");
        boolean found;
        try { found = nav.search(cx(), cy(), cz(), x, y, z, 6000, this::scaffoldOk); } finally { activity = old; }
        boolean ok = found && count(scaffoldItem) >= nav.scaffoldMoves && count(towerItem) >= nav.towerMoves && travel();
        towersOff = tw;
        nav.towersOn = on;
        if (rope.size() > n0) {
            // (what the climb put on the rope is not kept: it stands as ordinary scaffolding, for the clean-up)
            ropeOrphaned += rope.size() - n0;
            rope.subList(n0, rope.size()).clear();
        }
        return ok && cx() == x && cy() == y && cz() == z && c.onGround();
    }

    /** HUNG_BACK: is a lost rope of n pieces whose top stands h above the floor of the build worth the climb back? */
    static boolean hungWorth(long n, long h) { return n * h >= 64; }

    boolean breakUnderfoot(int sx, int sy, int sz, int bx, int by, int bz) {
        long t0 = ticks;
        boolean ok = centre(sx, sy, sz);
        long t1 = ticks;
        ok = ok && breakBlock(bx, by, bz, bx + 0.5, by + 1, bz + 0.5, 80);
        long t2 = ticks;
        // FASTUNDO: the next piece of the pillar lies right under the one just broken: attack stays held on it through
        // the fall, as a player digging down holds the button - the client's 5-tick pause after a break runs out in the air
        boolean chain = FASTUNDO && ok && g.in(bx, by - 1, bz) && scaffold.contains(g.idx(bx, by - 1, bz)) && !g.isTower(bx, by - 1, bz) && !dangerousBreak(bx, by - 1, bz);
        if (chain) { lookAt(bx + 0.5, by, bz + 0.5); c.holdAttack(true); fastUndos++; }
        for (int n = 0; n < 200 && !c.onGround(); n++) { if (chain) lookAt(bx + 0.5, by, bz + 0.5); tick(); }
        if (chain) c.holdAttack(false);
        long t3 = ticks;
        settle();
        ufPieces++; ufTicks += ticks - t0;
        if (UFLOG) System.out.println("UF centre=" + (t1 - t0) + " break=" + (t2 - t1) + " fall=" + (t3 - t2) + " settle=" + (ticks - t3) + " block=" + StateInfo.name(g.get(bx, by, bz)));
        return ok;
    }
    public long ufPieces, ufTicks;
    static final boolean UFLOG = System.getenv("MCB_UFLOG") != null;
    /** FASTUNDO (MCB_FASTUNDO; descent experiment): see breakUnderfoot. */
    static final boolean FASTUNDO = Sw.env("MCB_FASTUNDO") != null;
    public long fastUndos;

    /** Before a block goes in: take away scaffolding in the same column that it would roof over. */
    /** Returns false if scaffolding stays under the cell that could not be taken away now. */
    boolean clearBelow(int x, int y, int z) {
        if (scaffoldInColumn[col(x, z)] == 0) return true;
        for (int yy = y - 1; yy >= g.y0; yy--) {
            int i = g.idx(x, yy, z);
            if (scaffold.contains(i)) { if (g.isTower(x, yy, z)) return true; if (!removeScaffold(i)) return false; }
            else if (g.cur[i] != 0) return true;
        }
        return true;
    }

    /** Is there a loose scaffold block (not a column) in the open space under the cell? */
    boolean looseBelow(int x, int y, int z) {
        for (int yy = y - 1; yy >= g.y0; yy--) {
            int i = g.idx(x, yy, z);
            if (scaffold.contains(i)) return !g.isTower(x, yy, z);
            if (g.cur[i] != 0) return false;
        }
        return false;
    }

    boolean removeScaffold(int i) {
        String old = enter("unscaffold");
        boolean ok;
        try { ok = removeScaffoldImpl(i); } finally { activity = old; }
        // PICKUP: what the taking down dropped lies close by
        if (ok && pickupMode()) collectFresh();
        return ok;
    }

    static final boolean CAREFUL = System.getenv("MCB_NO_CAREFUL") == null;   // (on; the variable switches it off for a comparison)
    long keptForExit;

    /** NO_STRAND (revision "nostrand", taken 2026-11-20 on the owner's direction; off with MCB_NO_NOSTRAND): see strandsWithout. */
    static final boolean NO_STRAND = System.getenv("MCB_NO_NOSTRAND") == null;
    long noStrandKept;
    /** STEP_OFF: see undoRopeImpl */
    static final boolean STEP_OFF = Sw.env("MCB_STEPOFF") != null;
    public long stepOffTries, stepOffs, stepOffFalls;
    /** (deaths experiment) see the STEP_OFF one-block-more fall. */
    public static final boolean STEP_SAFE = Sw.env("MCB_STEPSAFE") != null;
    public long stepSafeRefused;
    private boolean stepSafeRefuses() {
        if (!STEP_SAFE || (CATCH && c.count(mcb.build.ItemInfo.SCAFFOLDING) > 0)) return false;
        stepSafeRefused++;
        return true;
    }
    static final int STEP_OFF_FALL16 = Integer.parseInt(System.getenv().getOrDefault("MCB_STEPOFF_FALL16", "16"));

    /** NO_STRAND: with the temporary block in cell (the one the bot stands on) gone in thought: would the bot come down where it
     *  has no way back to the chests, while it has one now? (The test of X_KEEP in removeScaffoldImpl, for one block.) */
    boolean strandsWithout(int cell) {
        char was = g.cur[cell];
        g.cur[cell] = 0;
        boolean open;
        boolean usableWas = witnessUsable, learnWas = witnessLearn;
        witnessUsable = false;   // (a remembered way may have stood on it)
        witnessLearn = false;
        try {
            int ty = cy();
            while (ty > g.y0 && g.stand16(cx(), ty, cz()) < 0 && g.passable(cx(), ty, cz())) ty--;
            open = g.stand16(cx(), ty, cz()) >= 0 && wayOut(cx(), ty, cz());
        } finally { witnessUsable = usableWas; witnessLearn = learnWas; g.cur[cell] = was; }
        return !open && wayOut(cx(), cy(), cz());
    }

    /** FALL_GUARD (MCB_FALLGUARD): the bot does not break the temporary block it stands on (or that carries it) when it
     *  would then fall more than FALL_MAX blocks: from the top of its own rope such a fall leaves the rope standing with
     *  no way back up to take it down (and in the game it is fall damage). It breaks it from beside, or leaves it. */
    static final boolean FALL_GUARD = Sw.env("MCB_FALLGUARD") != null;
    static final int FALL_MAX = Integer.parseInt(System.getenv().getOrDefault("MCB_FALL_MAX", "3"));
    public long fallKept;
    int fallWithout(int cell) {
        char was = g.cur[cell];
        g.cur[cell] = 0;
        try {
            int ty = cy();
            while (ty > g.y0 && g.stand16(cx(), ty, cz()) < 0 && g.passable(cx(), ty, cz())) ty--;
            return cy() - ty;
        } finally { g.cur[cell] = was; }
    }

    /** TOP_BAD (MCB_TOPBAD, int2 2026-12-06; acts only where falls hurt): see removeScaffoldImpl. Found with the client
     *  shortage check: with BOUND the clean-up chose to stand on a lone loose block 15 up, its break was refused
     *  (fall damage), and the same stance was chosen again on every try: the block was left behind. */
    static final boolean TOP_BAD = Sw.env("MCB_TOPBAD") != null;
    public long topBad;
    /** TOP_BAD v3 (MCB_TOPBAD_PLAIN, on with TOP_BAD): the way to the other stance places nothing (see
     *  removeScaffoldImpl). (Tried and dropped: TOP_BAD in the clean-up only. Rope take-downs while building then fell
     *  more: client dev130 x3, runs hurt 91 -> 120, 31 hurts in undo against 3; no build won by it.) */
    static final boolean TOP_BAD_PLAIN = Sw.env("MCB_TOPBAD_PLAIN") != null;
    boolean topMarked;
    final it.unimi.dsi.fastutil.ints.IntOpenHashSet topRefused = new it.unimi.dsi.fastutil.ints.IntOpenHashSet();
    boolean removeScaffoldImpl(int i) {
        checkScaffold();
        // while building: a temporary block (or column) that is the bot's only way out of where it stands stays for
        // now - what wanted its place is put off
        if (X_KEEP && !cleaning && !mustRemove && !acceptTraps && !forceMine && !rescuing && c.onGround() && scaffold.contains(i) && g.stand16(cx(), cy(), cz()) >= 0) {
            int x0 = g.xOf(i), y0 = g.yOf(i), z0 = g.zOf(i);
            if (Math.abs(x0 - cx()) <= 6 && Math.abs(z0 - cz()) <= 6) {
                int top = y0;
                if (g.isTower(x0, y0, z0)) while (g.isTower(x0, top + 1, z0)) top++;
                int[] cells = columnCells(x0, y0, top, z0);
                char[] was = new char[cells.length];
                for (int k = 0; k < cells.length; k++) { was[k] = g.cur[cells[k]]; g.cur[cells[k]] = 0; }
                boolean open;
                boolean usableWas = witnessUsable, learnWas = witnessLearn;
                witnessUsable = false;   // (cells are gone in thought: a remembered way may have stood on them)
                witnessLearn = false;
                try {
                    int ty = cy();
                    while (ty > g.y0 && g.stand16(cx(), ty, cz()) < 0 && g.passable(cx(), ty, cz())) ty--;
                    open = g.stand16(cx(), ty, cz()) >= 0 && wayOut(cx(), ty, cz());
                } finally { witnessUsable = usableWas; witnessLearn = learnWas; for (int k = 0; k < cells.length; k++) g.cur[cells[k]] = was[k]; }
                if (!open && wayOut(cx(), cy(), cz())) { keptForExit++; trapsAvoided++; return false; }
            }
        }
        if (StateInfo.scaffolding[g.cur[i]]) return removeTower(i);
        int x = g.xOf(i), y = g.yOf(i), z = g.zOf(i);
        boolean careful = CAREFUL && cleaning && !forceMine && !acceptTraps && c.onGround() && plainWayOut(cx(), cy(), cz());
        if (careful) goingAway = new int[] {i};
        boolean topWas = topMarked;   // (a nested take-down has its own)
        topMarked = false;
        try {
        for (int attempt = 0; attempt < 3; attempt++) {
            if (!scaffold.contains(i)) return true;
            if (!c.onGround()) settle();
            var e = c.eye();
            boolean hereOk = goingAway == null || safeAfterRemoval(cx(), cy(), cz());
            // NO_STRAND: not from on top of the block when the bot would come down where it has no way back to the chests
            // (the X_KEEP test above is skipped for a bot that has just dropped onto the block and for a helper block lent
            // for a click, mustRemove): from beside it, or not at all
            if (hereOk && NO_STRAND && c.onGround() && cx() == x && cy() == y + 1 && cz() == z && strandsWithout(i)) { hereOk = false; noStrandKept++; }
            if (hereOk && FALL_GUARD && c.onGround() && fallWithout(i) > FALL_MAX) { hereOk = false; fallKept++; }
            if (!hereOk) { unsafeSpots++; badStand.add(g.idx(cx(), cy(), cz())); }
            if (hereOk && findBreak(x, y, z, e.x, e.y, e.z, click)) {
                if (breakBlock(x, y, z, click.ax, click.ay, click.az, Math.max(80, breakTicks(g.get(x, y, z))))) { settle(); return true; }
                // TOP_BAD: the break was refused because the bot stands on the block over a drop that hurts (client): this
                // stand is no good for it, so the next stance is another (beside it), not the same one three times
                // (only from the second refusal of the same block on: a first refusal mostly sorts itself out more cheaply,
                // spire in tools/client-check.sh took 9,750 -> 15,666 ticks when every first refusal moved the stance)
                if (TOP_BAD && c.onGround() && cx() == x && cy() == y + 1 && cz() == z && dangerousBreak(x, y, z) && !topRefused.add(i)) { badStand.add(g.idx(cx(), cy(), cz())); topBad++; topMarked = true; }
            }
            Stance st = planStance(x, y, z, null, true);
            if (st == null) {
                if (TRACE && verbose && cleaning && dbgNav == 0 && aroundLogs++ < 4) {
                    StringBuilder sb = new StringBuilder("nothing reached; around the bot (y+3 .. y-1; rows z-1..z+1, cols x-1..x+1):");
                    for (int dy = 3; dy >= -1; dy--) { sb.append(" | y").append(dy >= 0 ? "+" : "").append(dy).append(':'); for (int dz = -1; dz <= 1; dz++) for (int dx = -1; dx <= 1; dx++) { int q = g.get(cx() + dx, cy() + dy, cz() + dz); sb.append(' ').append(StateInfo.name(q).replaceAll("\\[.*", "")).append(g.in(cx() + dx, cy() + dy, cz() + dz) && scaffold.contains(g.idx(cx() + dx, cy() + dy, cz() + dz)) ? "*" : "").append(g.target(cx() + dx, cy() + dy, cz() + dz) != 0 && q == 0 ? "(t)" : ""); } }
                    sb.append(" exitLevel=").append(exitLevel(cx(), cy(), cz())).append(" expanded=").append(lastExitExpanded).append(" towersOff=").append(towersOff).append(" haveTower=").append(haveTower).append(" towerOk above=").append(towerOk(cx(), cy(), cz())).append(" scaffoldOk=").append(scaffoldOk(cx(), cy(), cz()));
                    log(sb.toString());
                }
                if (TRACE && verbose && cleaning) log("no stance to break " + rel(x, y, z) + ": standable=" + dbgStand + " seen=" + dbgClick + " reached=" + dbgNav + " unsafe=" + dbgUnsafe + " columns=" + dbgPillar + " seen=" + dbgPillarClick + " badStand=" + badStand.size() + " loose/scaffolding=" + count(scaffoldItem) + "/" + count(towerItem));
                if (!forceMine || !tunnelTo(x, y, z)) return false;
                continue;
            }
            // TOP_BAD v3: the way to the other stance places nothing. A bridge step there put a new loose block under the
            // bot over the same drop, refused in turn: d5b7fc0a (client) bridged 22 blocks out into the air that way and
            // was stranded (424 cells never placed); without a plain way the block stays for later, as without TOP_BAD
            boolean nsnWas = noScaffoldNav;
            if (topMarked && TOP_BAD_PLAIN) noScaffoldNav = true;
            boolean went;
            try { went = goTo(st); } finally { noScaffoldNav = nsnWas; }
            if (!went) { if (TRACE && verbose && cleaning) log("could not go to " + rel(st.x, st.y, st.z) + " to break " + rel(x, y, z)); badStand.add(g.idx(st.x, st.y, st.z)); replans++; }
        }
        return !scaffold.contains(i);
        } finally { if (careful) goingAway = null; topMarked = topWas; }
    }

    /**
     * Takes down a scaffolding column: breaks its lowest block (everything above a broken block comes down by
     * itself), or failing that the given block.
     */
    boolean removeTower(int i) {
        int x = g.xOf(i), y = g.yOf(i), z = g.zOf(i);
        if (TRACE && verbose) log("removeTower " + rel(x, y, z) + (cleaning ? " (cleanup)" : " (build)") + " by " + StackWalker.getInstance().walk(st -> st.skip(2).limit(3).map(f -> f.getMethodName()).toList()));
        int low = y;
        while (g.in(x, low - 1, z) && scaffold.contains(g.idx(x, low - 1, z)) && g.isTower(x, low - 1, z)) low--;
        // (careful while the bot is free to walk away: it stays so. Where it could only get out with new scaffolding
        // anyway, it clears what is in there with it first.)
        boolean careful = CAREFUL && cleaning && !forceMine && !acceptTraps && c.onGround() && plainWayOut(cx(), cy(), cz());
        if (!careful) {
            if (breakTowerBlock(x, low, z) && !scaffold.contains(i)) return true;
            if (!scaffold.contains(i)) return true;
            if (low != y) breakTowerBlock(x, y, z);
            return !scaffold.contains(i);
        }
        // the clean-up proper: only from where the bot can get away again once the column is gone - a column that is
        // the only way out of the room it stands in is taken from outside, top down as far as can be reached (what
        // stays is left for the rounds that may break through walls)
        int top = y;
        while (g.isTower(x, top + 1, z)) top++;
        try {
            goingAway = columnCells(x, low, top, z);
            if (breakTowerBlock(x, low, z) && !scaffold.contains(i)) return true;
            if (!scaffold.contains(g.idx(x, low, z))) return !scaffold.contains(i);
            for (int yy = Math.max(low + 1, top - 4); yy <= top; yy += 2) {
                if (!scaffold.contains(g.idx(x, yy, z)) || !g.isTower(x, yy, z)) break;
                goingAway = columnCells(x, yy, top, z);
                if (breakTowerBlock(x, yy, z) && !scaffold.contains(g.idx(x, yy, z))) { stubs++; break; }
            }
        } finally { goingAway = null; }
        return !scaffold.contains(i);
    }

    /** HANGGUARD (MCB_HANGGUARD, microint): see breakTowerBlock. Client sites only (falls hurt there). */
    static final boolean HANG_GUARD = Sw.env("MCB_HANGGUARD") != null;
    public long hangGuards;

    /** Is the bot on a hanging scaffolding piece (nothing solid under its own column) within 7 of the column at x,z,
     *  above the broken block, with more than 3 levels of air below it? */
    boolean hangsNear(int x, int y, int z) {
        int fx = cx(), fy = cy() - 1, fz = cz();
        if (g.in(fx, fy + 1, fz) && Grid.hangPiece(g.get(fx, fy + 1, fz))) fy++;   // (inside a hanging piece, on its bottom)
        if (!g.in(fx, fy, fz) || !StateInfo.scaffolding[g.get(fx, fy, fz)]) return false;
        if (fx == x && fz == z) return false;   // (on the column itself: safeAfterRemoval's case)
        if (Math.max(Math.abs(fx - x), Math.abs(fz - z)) > 7 || fy < y) return false;
        int yy = fy;
        while (g.in(fx, yy - 1, fz) && StateInfo.scaffolding[g.get(fx, yy - 1, fz)]) yy--;
        if (!g.in(fx, yy - 1, fz) || g.get(fx, yy - 1, fz) != 0) return false;   // (own column stands on something)
        int air = 0;
        while (g.in(fx, yy - 1 - air, fz) && g.passable(fx, yy - 1 - air, fz) && air < 5) air++;
        return air > 3;
    }

    long stubs, unsafeSpots;
    int aroundLogs;
    long stubsLeft() { return stubs; }
    long unsafeCount() { return unsafeSpots; }

    int[] columnCells(int x, int from, int to, int z) {
        int[] cells = new int[to - from + 1];
        for (int yy = from; yy <= to; yy++) cells[yy - from] = g.idx(x, yy, z);
        return cells;
    }

    boolean breakTowerBlock(int x, int y, int z) {
        int i = g.idx(x, y, z);
        for (int attempt = 0; attempt < 3; attempt++) {
            if (!scaffold.contains(i)) return true;
            if (!c.onGround()) settle();
            var e = c.eye();
            boolean hereOk = goingAway == null || safeAfterRemoval(cx(), cy(), cz());
            // (no NO_STRAND test here: the sim's break_tower_block has none - D, f616ac36)
            // HANGGUARD (microint): not while standing on a scaffolding piece that hangs (no column of its own down to a
            // solid block) near this column, high enough for the fall to hurt - the column's fall takes the piece along
            if (hereOk && HANG_GUARD && !depot && c.onGround() && hangsNear(x, y, z)) { hereOk = false; hangGuards++; }
            if (!hereOk) { unsafeSpots++; badStand.add(g.idx(cx(), cy(), cz())); }
            if (hereOk && findBreak(x, y, z, e.x, e.y, e.z, click)) {
                int top = y;
                while (g.isTower(x, top + 1, z)) top++;
                if (breakBlock(x, y, z, click.ax, click.ay, click.az, 40)) {
                    // wait for the rest to come down (WALK_WAY: a top that hangs on a walkway stays up - the wait ends when
                    // nothing of the column has gone for 6 ticks)
                    int last = -1, still = 0;
                    for (int n = 0; n < 30 + 3 * (top - y) && g.isTower(x, top, z) && top > y; ) {
                        tick(); n++;
                        if (wingsHang) {
                            int k = 0;
                            for (int yy = y + 1; yy <= top; yy++) if (g.isTower(x, yy, z)) k++;
                            if (k == last) { still++; if (still >= 6) break; } else { still = 0; last = k; }
                        }
                    }
                    if (!c.onGround()) settle();
                    return true;
                }
            }
            Stance st = planStance(x, y, z, null, true);
            if (st == null) {
                boolean tunnelled = false;
                if (forceMine) { boolean towerWas = forTower; forTower = true; try { tunnelled = tunnelTo(x, y, z); } finally { forTower = towerWas; } }   // (DEAR_BREAK: for the foot of a tower)
                if (!tunnelled) return false;
                continue;
            }
            if (!goTo(st)) { badStand.add(g.idx(st.x, st.y, st.z)); replans++; }
        }
        return !scaffold.contains(i);
    }

    int cleanupLogs;
    long lastCleanupRestock = -100000;

    void cleanup() {
        String old = enter("cleanup");
        try { cleanupImpl(); } finally { activity = old; }
    }

    void cleanupImpl() {
        if (!ownDown) phase("clean-up" + (forceMine ? " (breaking through allowed)" : ""));
        badStand.clear();
        comesBack.clear();   // (going round in circles is judged afresh in every clean-up)
        IntOpenHashSet hopeless = new IntOpenHashSet();
        int guard = 0;
        int least = scaffold.size(), sinceLeast = 0;
        boolean progress = false;
        int ownFrom = scafLog.size(), lastBest = -1;
        cleaning = true;
        nav.climbH = Nav.CLIMB_H_CLEAN ? climbHNow() : 0;
        try {
        while (scaffold.size() > hopeless.size() && guard++ < 100000) {
            // going round in circles (taking one block away at the price of leaving others) is not progress
            // (counted in pieces taken away, not in tries: what cannot be done now costs nothing and is set aside)
            if (scaffold.size() < least) { least = scaffold.size(); sinceLeast = 0; }
            else if (sinceLeast > 24 + least / 4) { if (verbose) log("cleanup: no progress for " + sinceLeast + " rounds with " + scaffold.size() + " left (force=" + forceMine + ")"); break; }
            // the clean-up uses scaffolding up too (what is broken drops nothing): fetch more when it runs low - also
            // after having been cut off from the chests for a while (that was then; the bot has moved since)
            if ((count(scaffoldItem) < 24 || count(towerItem) < 24) && (inDepot(scaffoldItem) > 0 || inDepot(towerItem) > 0) && ticks - lastCleanupRestock > 600 && rope.isEmpty() && c.onGround()) {
                lastCleanupRestock = ticks;
                stranded = false;
                restock(g.oy + g.sy);
                checkScaffold();
            }
            // CLEAN_CHECK (client sites; off with MCB_NO_CLEANCHECK): what is carried and in the containers is looked at
            // every round - with the chests empty the restock above never runs, and the clean-up went on planning
            // columns of scaffolding it no longer had (none left; the loose blocks it carried would have done)
            else if (CLEAN_CHECK && !depot) checkScaffold();
            // MAGMA_SNEAK (revision "magmasneak"): the clean-up walks the same floors as the main pass: hurt, it steps aside and
            // recovers as it does there before going on to the next piece
            if (MAGMA_SNEAK) guardHealth();
            // highest first: pillars come down from the top
            int best = -1, bestY = Integer.MIN_VALUE;
            long bestD = Long.MAX_VALUE;
            int bx = cx(), bz = cz();
            boolean bestTower = true;
            // NEAR_CLEAN (revision "nearclean"): in a build that is behind its pace, or past half its time, the next piece
            // is not the highest one wherever it stands but the cheapest in blocks to walk plus NEAR_CLEAN_W blocks for
            // every level it lies below the highest - still from the top down, but region by region.
            boolean nearFirst = NEAR_CLEAN && (ticks * 2 > maxTicks || behindPace());
            IntArrayList pool = nearFirst ? new IntArrayList() : null;
            for (int i : scaffold) {
                if (hopeless.contains(i) || (leaveAlone != null && leaveAlone.contains(i))) continue;
                // (OWN_DOWN: twice the bot put up scaffolding to get at this piece and failed all the same - it is
                // not climbed for again; a round that puts up nothing may still try it)
                if (OWN_DOWN && OD_FUTILE && !noScaffoldNav && futile.get(i) >= 2) continue;
                // taken away several times and there again each time: getting to it costs as much as it removes
                if (!forceMine && comesBack.get(i) >= 3) continue;
                boolean tw = StateInfo.scaffolding[g.cur[i]];
                if (tw && !bestTower) continue;
                // columns are taken by the foot - and the ones standing highest up first, while the lower ones are
                // still there to climb
                if (tw && scaffold.contains(i - g.nx * g.nz) && StateInfo.scaffolding[g.cur[i - g.nx * g.nz]]) continue;
                // WALK_WAY: a piece that hangs on a column through its neighbours comes down with that column: it is not
                // climbed for while a piece that stands on something is left to try
                if (tw && wingsHang && Grid.scafDistance(g.cur[i]) != 0) continue;
                int y = g.yOf(i);
                long d = Math.abs(g.xOf(i) - bx) + Math.abs(g.zOf(i) - bz);
                if (nearFirst) pool.add(i);
                if ((bestTower && !tw) || y > bestY || (y == bestY && d < bestD)) { best = i; bestY = y; bestD = d; bestTower = tw; }
            }
            if (best < 0 && wingsHang) {
                // WALK_WAY: nothing else - the hanging pieces themselves, highest first
                for (int i : scaffold) {
                    if (hopeless.contains(i) || (leaveAlone != null && leaveAlone.contains(i))) continue;
                    if (OWN_DOWN && OD_FUTILE && !noScaffoldNav && futile.get(i) >= 2) continue;
                    if (!forceMine && comesBack.get(i) >= 3) continue;
                    if (!StateInfo.scaffolding[g.cur[i]] || Grid.scafDistance(g.cur[i]) == 0) continue;
                    // (each of them once, and once more when the bot may break through: a try on one mostly fails - the
                    // bot is up there with it, and taking it away would cut its way down)
                    if (hangTried.contains(i | (forceMine ? 1 : 0) << 30)) continue;
                    int y = g.yOf(i);
                    long d = Math.abs(g.xOf(i) - bx) + Math.abs(g.zOf(i) - bz);
                    if (y > bestY || (y == bestY && d < bestD)) { best = i; bestY = y; bestD = d; bestTower = true; }
                }
            }
            if (nearFirst && best >= 0) {
                // (the highest of the kind that goes first is bestY; plain pieces still go before columns)
                long cost = bestD;
                for (int k = 0; k < pool.size(); k++) {
                    int i = pool.getInt(k);
                    if (StateInfo.scaffolding[g.cur[i]] != bestTower) continue;
                    long c = Math.abs(g.xOf(i) - bx) + Math.abs(g.zOf(i) - bz) + (long) NEAR_CLEAN_W * (bestY - g.yOf(i));
                    if (c < cost) { cost = c; best = i; }
                }
            }
            if (best < 0) {
                // everything else has had its turn: what could not be done before may be possible now that the rest is gone
                if (X_LOOP && progress && !hopeless.isEmpty()) { hopeless.clear(); progress = false; continue; }
                if (verbose) log("cleanup: nothing more to try with " + scaffold.size() + " left, " + hopeless.size() + " given up (force=" + forceMine + ")");
                break;
            }
            // OWN_DOWN: what the tries so far put up to get at their pieces comes down when the next piece lies
            // somewhere else - while the bot is still where it put it up. A column standing on a roof has its foot up
            // there, and from the ground there is no way back to it short of another column. As long as the next
            // piece is close by (within 8 across and 8 up or down), what stands is used again.
            if (OWN_DOWN && !ownDown && scafLog.size() > ownFrom && lastBest >= 0
                    && (Math.abs(g.xOf(best) - g.xOf(lastBest)) + Math.abs(g.zOf(best) - g.zOf(lastBest)) > 8 || Math.abs(g.yOf(best) - g.yOf(lastBest)) > 8)) {
                int had = scaffold.size();
                ownDownNow(ownFrom);
                ownFrom = scafLog.size();
                lastBest = -1;
                if (scaffold.size() != had) continue;
            }
            lastBest = best;
            int before = scaffold.size();
            long t0 = ticks, pm = nPillarMoves, dm = nDigMoves;
            int logTry = scafLog.size();
            if (wingsHang && StateInfo.scaffolding[g.cur[best]] && Grid.scafDistance(g.cur[best]) != 0) hangTried.add(best | (forceMine ? 1 : 0) << 30);
            boolean okRemove = removeScaffold(best);
            if (OWN_DOWN && !okRemove && scafLog.size() > logTry) futile.addTo(best, 1);
            if (okRemove) comesBack.addTo(best, 1);
            if (okRemove) sweepScaffold();
            // TOWER_SERVE (revision "hungtower"): a try that put up a column or a long way (6+ pieces): what it reaches goes
            // while the bot is still up there, before its own way comes down
            if (TOWER_SERVE && !ownDown && scafLog.size() - logTry >= 6 && behindPace()) towerServe(logTry, hopeless);
            undoRope();
            if (verbose && (cleanupLogs++ < 60 || TRACE)) log("cleanup " + rel(g.xOf(best), g.yOf(best), g.zOf(best)) + (okRemove ? " ok" : " FAILED") + " ticks=" + (ticks - t0) + " pillars=" + (nPillarMoves - pm) + " digs=" + (nDigMoves - dm) + " left=" + scaffold.size());
            if (!okRemove) { hopeless.add(best); badStand.clear(); }
            else if (scaffold.size() < before) { progress = true; if (!X_LOOP) hopeless.clear(); }
            else { hopeless.add(best); sinceLeast++; }
            if (okRemove && scaffold.size() >= least) sinceLeast++;
        }
        if (OWN_DOWN && !ownDown && scafLog.size() > ownFrom) ownDownNow(ownFrom);
        } finally {
            cleaning = false;
            nav.climbH = climbHNow();
        }
    }

    /** TOWER_SERVE (revision "hungtower", taken 2026-11-20 on the owner's direction; off with MCB_NO_HUNGTOWER): a clean-up
     *  try put up a column or a long way of its own (6+ pieces, since `from` in scafLog) to get at one piece. While the bot is
     *  still up there it takes every other piece within reach of a place the try's way let it stand (the top of every piece
     *  it put up, every level of its climbing columns, where it stands) or a 4-block walk beyond that: the nearest first,
     *  with nothing new put up and nothing of the build broken, and its own way (pillar, bridges) kept up meanwhile
     *  (keepRope) - it comes down after, the bot walking back to its top as usual; at most 48 tries. */
    int towerServe(int from, IntOpenHashSet hopeless) {
        IntOpenHashSet own = new IntOpenHashSet();
        for (int k = from; k < scafLog.size(); k++) own.add(scafLog.getInt(k));
        ArrayList<int[]> stands = new ArrayList<>();
        stands.add(new int[] {cx(), cy(), cz()});
        // (in the order the pieces were put up, each once, as the sim does: the nearest-first pick keeps the first on equal cost)
        IntOpenHashSet ownSeen = new IntOpenHashSet();
        for (int k = from; k < scafLog.size(); k++) {
            int ci = scafLog.getInt(k);
            if (!ownSeen.add(ci)) continue;
            if (!scaffold.contains(ci)) continue;
            int x = g.xOf(ci), y = g.yOf(ci), z = g.zOf(ci);
            if (StateInfo.scaffolding[g.cur[ci]]) stands.add(new int[] {x, y, z});
            if (!g.in(x, y + 1, z) || !own.contains(g.idx(x, y + 1, z))) stands.add(new int[] {x, y + 1, z});
        }
        final int w = 4, max = 48;
        // (the columns the bot's own way stands in, and the one it stands in, are not touched: they are its way down)
        java.util.HashSet<Long> wayCols = new java.util.HashSet<>();
        for (int[] r : rope) wayCols.add(((long) r[4] << 32) ^ (r[6] & 0xffffffffL));
        wayCols.add(((long) cx() << 32) ^ (cz() & 0xffffffffL));
        IntArrayList cand = new IntArrayList();
        IntOpenHashSet seen = new IntOpenHashSet();
        for (int[] s : stands) for (int dy = -4; dy <= 5; dy++) for (int dz = -(4 + w); dz <= 4 + w; dz++) for (int dx = -(4 + w); dx <= 4 + w; dx++) {
            int qx = s[0] + dx, qy = s[1] + dy, qz = s[2] + dz;
            if (!g.in(qx, qy, qz)) continue;
            int q = g.idx(qx, qy, qz);
            if (!scaffold.contains(q) || own.contains(q) || !seen.add(q)) continue;
            if (wayCols.contains(((long) qx << 32) ^ (qz & 0xffffffffL)) || hopeless.contains(q) || (leaveAlone != null && leaveAlone.contains(q))) continue;
            if (!forceMine && comesBack.get(q) >= 3) continue;
            cand.add(q);
        }
        if (cand.isEmpty()) return 0;
        boolean nsn = noScaffoldNav, force = forceMine, keep = keepRope;
        noScaffoldNav = true;
        forceMine = false;
        keepRope = true;
        int served = 0, tries = 0;
        int had = scaffold.size();
        try {
            while (tries < max && !timeShort()) {
                int bx = cx(), by = cy(), bz = cz();
                int best = -1;
                long bestC = Long.MAX_VALUE;
                for (int k = 0; k < cand.size(); k++) {
                    int q = cand.getInt(k);
                    if (!scaffold.contains(q)) continue;
                    long cc = Math.abs(g.xOf(q) - bx) + Math.abs(g.zOf(q) - bz) + 2L * Math.abs(g.yOf(q) - by);
                    if (cc < bestC) { bestC = cc; best = q; }
                }
                if (best < 0) break;
                tries++;
                cand.rem(best);
                if (removeScaffold(best)) {
                    comesBack.addTo(best, 1);
                    sweepScaffold();
                    served++;
                }
                if (!c.onGround()) settle();
            }
        } finally {
            noScaffoldNav = nsn;
            forceMine = force;
            keepRope = keep;
        }
        if (verbose) log("hungtower: " + (scafLog.size() - from) + " pieces put up for the try, " + tries + " tries from up there, " + served + " taken, " + (had - scaffold.size()) + " standing fewer");
        return served;
    }

    /** OWN_DOWN: takes down the pieces put up since `from` in scafLog that still stand. Nothing new is put up for
     *  this, and every other piece is left alone in it. (What is known as out of reach was learnt under other rules:
     *  it is forgotten before and after.) */
    void ownDownNow(int from) {
        if (timeShort()) return;
        IntOpenHashSet own = new IntOpenHashSet();
        for (int k = from; k < scafLog.size(); k++) if (scaffold.contains(scafLog.getInt(k))) own.add(scafLog.getInt(k));
        if (own.isEmpty()) return;
        IntOpenHashSet others = new IntOpenHashSet(scaffold);
        others.removeAll(own);
        IntOpenHashSet leaveWas = leaveAlone, badWas = new IntOpenHashSet(badStand);
        boolean nsnWas = noScaffoldNav;
        it.unimi.dsi.fastutil.ints.Int2IntOpenHashMap backWas = new it.unimi.dsi.fastutil.ints.Int2IntOpenHashMap(comesBack);
        // (and nothing of the build is broken for it: a round that may break through keeps that for its own pieces)
        boolean forceWas = forceMine, trapsWas = acceptTraps;
        forceMine = false; acceptTraps = false;
        leaveAlone = others; noScaffoldNav = true; ownDown = true;
        unreachable.clear();
        try { cleanupImpl(); }
        finally {
            unreachable.clear();
            ownDown = false; forceMine = forceWas; acceptTraps = trapsWas; cleaning = true; noScaffoldNav = nsnWas; leaveAlone = leaveWas;
            comesBack.clear(); comesBack.putAll(backWas); badStand.clear(); badStand.addAll(badWas);
        }
        undoRope();
    }

    final it.unimi.dsi.fastutil.ints.Int2IntOpenHashMap comesBack = new it.unimi.dsi.fastutil.ints.Int2IntOpenHashMap();
    /** NEAR_CLEAN (revision "nearclean", taken 2026-11-19 on the owner's direction; off with MCB_NO_NEARCLEAN): see cleanupImpl. */
    static final boolean NEAR_CLEAN = System.getenv("MCB_NO_NEARCLEAN") == null;
    static final int NEAR_CLEAN_W = System.getenv("MCB_NEARCLEAN_W") != null ? Integer.parseInt(System.getenv("MCB_NEARCLEAN_W")) : 4;
    /** HUNG_BACK / TOWER_SERVE (revision "hungtower", taken 2026-11-20 on the owner's direction; off with MCB_NO_HUNG /
     *  MCB_NO_HUNGTOWER): see undoRopeImpl and towerServe. */
    static final boolean HUNG_BACK = System.getenv("MCB_NO_HUNG") == null;
    static final boolean TOWER_SERVE = System.getenv("MCB_NO_HUNGTOWER") == null;
    /** MAGMA_SNEAK (revision "magmasneak", taken 2026-11-20; off with MCB_NO_MAGMASNEAK): see Builder.guardHealth and cleanupImpl. */
    static final boolean MAGMA_SNEAK = System.getenv("MCB_NO_MAGMASNEAK") == null;
    /** MCB_OWNDOWN, a measurement that is off (not taken on 2026-11-18: within noise over the seeds): see cleanupImpl. */
    static final boolean OWN_DOWN = System.getenv("MCB_OWNDOWN") != null;
    boolean ownDown;
    /** CLEAN_CHECK, ROPE_OUT: see cleanup and undoRopeImpl. ROPE_OUT applies once ROPE_OUT_N (MCB_ROPEOUT_N, default 1)
     *  pieces of the rope stand outside the box; ROPE_OUT_FARTOO (off with MCB_NO_ROPEOUTFARTOO): such a way is taken
     *  down even when ROPE_FAR would leave it, however far back it is. */
    static final boolean CLEAN_CHECK = System.getenv("MCB_NO_CLEANCHECK") == null;
    static final boolean ROPE_OUT = System.getenv("MCB_NO_ROPEOUT") == null;
    public long ropeOutClimbs, ropeOutBack;

    /** ROPE_OUT: does a piece of the bot's own way (the rope) stand outside the box, ROPE_OUT_H (MCB_ROPEOUT_H, default
     *  8) or more above its floor? (Lower ones the clean-up takes from the ground, cheaply.) */
    static final int ROPE_OUT_D = Integer.parseInt(System.getenv().getOrDefault("MCB_ROPEOUT_D", "1000"));
    static final boolean ROPE_OUT_FARTOO = System.getenv("MCB_NO_ROPEOUTFARTOO") == null;
    static final boolean ROPE_OUT_CLIMB = System.getenv("MCB_NO_ROPEOUTCLIMB") == null;
    static final int ROPE_OUT_H = Integer.parseInt(System.getenv().getOrDefault("MCB_ROPEOUT_H", "8"));
    static final int ROPE_OUT_N = Integer.parseInt(System.getenv().getOrDefault("MCB_ROPEOUT_N", "1"));
    boolean ropeOutside() {
        int n = 0;
        for (int[] r : rope) if (scaffold.contains(r[7]) && g.yOf(r[7]) - g.oy >= ROPE_OUT_H && !g.inBox(g.xOf(r[7]), g.yOf(r[7]), g.zOf(r[7]))) n++;
        return n >= ROPE_OUT_N;
    }

    /** On unless MCB_NO_ROPEFAR is set (simulator revision "ropefar"): see undoRopeImpl. */
    static final boolean ROPE_FAR = System.getenv("MCB_NO_ROPEFAR") == null;
    /** Measurement switches of OWN_DOWN, both off (simulator: the same variables): a piece climbed for in vain twice is
     *  not climbed for again / at the very end the bot goes back to the chests for one more round with nothing new
     *  put up. On the lead's 80 large builds under six seeds the two together cost 4.5 passes a seed. */
    static final boolean OD_FUTILE = System.getenv("MCB_OD_FUTILE") != null, OD_FINAL = System.getenv("MCB_OD_FINAL") != null;
    /** OWN_DOWN: pieces the clean-up failed on after putting up scaffolding to get at them, and how often. */
    final it.unimi.dsi.fastutil.ints.Int2IntOpenHashMap futile = new it.unimi.dsi.fastutil.ints.Int2IntOpenHashMap();

    /** SWEEPGUARD (deaths experiment, MCB_SWEEPGUARD; client only like HANGGUARD): sweepScaffold skips a scaffolding
     *  piece when the bot stands on a hanging piece (no column of its own down to a solid block, over more than 3 of
     *  air) within 7 of it and not below it: the piece underfoot may hang from it (ac5481c6: the bot broke the column
     *  piece its walkway piece hung from, 34 up, and fell with it). */
    static final boolean SWEEP_GUARD = Sw.env("MCB_SWEEPGUARD") != null;
    public long sweepGuards;
    @Override String deathCounters() { return super.deathCounters() + (SWEEP_GUARD ? "sweepGuards:" + sweepGuards + "," : "") + (STEP_SAFE ? "stepSafeRefused:" + stepSafeRefused + "," : "") + "stepOffFalls:" + stepOffFalls + ","; }
    /** Breaks every scaffold block within reach of where the bot stands, except the one it stands on. */
    void sweepScaffold() {
        boolean again = true;
        while (again) {
            again = false;
            if (!c.onGround()) settle();
            int x = cx(), y = cy(), z = cz();
            var e = c.eye();
            for (int dy = 5; dy >= -4 && !again; dy--) for (int dz = -4; dz <= 4 && !again; dz++) for (int dx = -4; dx <= 4 && !again; dx++) {
                int tx = x + dx, ty = y + dy, tz = z + dz;
                if (!g.in(tx, ty, tz) || (dx == 0 && dz == 0 && dy == -1)) continue;
                int si = g.idx(tx, ty, tz);
                if (!scaffold.contains(si)) continue;
                boolean mine = false;
                for (int[] r : rope) if (r[7] == si) { mine = true; break; }
                if (mine) continue;
                // SWEEPGUARD (deaths experiment): not a piece the bot's own hanging floor piece may hang from
                if (SWEEP_GUARD && !depot && c.onGround() && StateInfo.scaffolding[g.get(tx, ty, tz)] && hangsNear(tx, ty, tz)) { sweepGuards++; continue; }
                if (findBreak(tx, ty, tz, e.x, e.y, e.z, click) && breakBlock(tx, ty, tz, click.ax, click.ay, click.az, Math.max(80, breakTicks(g.get(tx, ty, tz))))) again = true;
            }
        }
    }
}
