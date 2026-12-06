package mcb.bot;

import it.unimi.dsi.fastutil.ints.IntOpenHashSet;
import mcb.build.StateInfo;

/**
 * Route finding over the cells the player can stand in (A*). Moves: walk to a neighbouring column (stepping up to
 * 0.6), jump up one block, drop any distance, and three moves that involve temporary scaffolding: pillar (jump
 * and put a block under the feet), bridge (put a block beside the one stood on, then step onto it) and dig (break
 * the scaffold block stood on and sink one block - how pillars are taken down).
 */
public final class Nav {
    public static final byte WALK = 0, JUMP = 1, DROP = 2, PILLAR = 3, BRIDGE = 4, DIG = 5, CLEAR = 6, MINE = 7, CLIMB = 8, DESCEND = 9, TOWER = 10, GATE = 11, LADDER = 12;
    /** WALK_WAY (revision "walkway"): from the top of a scaffolding column, a piece of scaffolding put out sideways at the
     *  level of the column's top piece, and a step onto it. (Rust's HOW_BIT table, for dry.rs, has no Java counterpart.) */
    public static final byte WING = 13;
    /** STILT (MCB_STILT; scaffold experiment): a WING step whose start piece (the one underfoot, at the walkway's limit) first
     *  gets a loose block put under it - clicked on its bottom face - which makes it distance 0: the walkway goes on for
     *  another WING_LEN pieces. */
    public static final byte STILT = 14;
    /** SLIDE (MCB_SLIDE; descent experiment): off an edge onto the top of a scaffolding column further down than a
     *  harmless drop, sneak held in the air: the player passes into the column (no collision while descending), a climbable
     *  cell resets the fall distance and holds the speed at 0.15/tick - no fall damage from any height. Ends standing in
     *  the column's top cell; DESCEND moves go on from there. Only where a drop is capped (fall damage on). */
    public static final byte SLIDE = 15;
    static final boolean SLIDE_ON = Sw.env("MCB_SLIDE") != null;
    /** DROPCOST (MCB_DROPCOST; descent experiment): a step off an edge costs what it takes - the step and the fall's ticks
     *  (vanilla gravity), in walk units - instead of C_DROP + h/2, which priced a fall of 10 at half its ticks. */
    static final boolean DROPCOST = Sw.env("MCB_DROPCOST") != null;
    private static final int[] DROP_COST = new int[512];
    static {
        // ticks to fall h blocks from rest (v = (v - 0.08) * 0.98 per tick), plus about one step's walk; * 1.08 (C_WALK 5 = 4.6 ticks)
        double y = 0, v = 0; int t = 0;
        for (int h = 0; h < DROP_COST.length; h++) {
            while (y < h) { v = (v - 0.08) * 0.98; y -= v; t++; }
            DROP_COST[h] = (int) Math.round(1.08 * (4 + t));
        }
    }
    static int dropCost(int h) { return DROP_COST[Math.max(0, Math.min(h, DROP_COST.length - 1))]; }
    /** TBRIDGE (MCB_TBRIDGE; bridging experiment): a block of the build itself - its column's next cell, a plain full
     *  block - put beside the one stood on, one level down, and a step onto it: sneak-bridging along the build with
     *  target blocks, no temporary block. tbridgeRule says which cells may go in that way (null = off). */
    public static final byte TBRIDGE = 16;
    public CellRule tbridgeRule;
    public static final int C_TBRIDGE = Integer.parseInt(System.getenv().getOrDefault("MCB_TBRIDGE_COST", "12"));
    /** Number of TBRIDGE moves on the route found. */
    public int tbridgeMoves;
    /** STILT: whether stilt steps are offered (set per search by BuildState). */
    public java.util.function.BooleanSupplier stiltGate;
    /** GAP (gaps experiment, {@link Gap}): a jump straight across open columns onto ground at most one block up. */
    public static final byte GAP = 17;
    /** (survival) SWIM (MCB_SWIM, Grid.swimCell): a step through water at its surface, into it (from the bank, or a drop of any
     *  height: water breaks a fall) or out of it onto a bank level with the water. */
    public static final byte SWIM = 18;
    /** (FLOOD_SEAL) Water in the feet cell too deep to jump out of (a source, falling water, flowing levels 1-4: the
     *  game's jump threshold is a fluid height of 0.4; level 5-7 is lower). */
    private static boolean[] wadeDeep;
    static boolean wadeDeep(int s) {
        if (wadeDeep == null) {
            boolean[] d = new boolean[StateInfo.N];
            for (int k = 0; k < StateInfo.N; k++) {
                if (!StateInfo.water[k]) continue;
                String n = StateInfo.name(k);
                d[k] = !(n.contains("level=5") || n.contains("level=6") || n.contains("level=7"));
            }
            wadeDeep = d;
        }
        return wadeDeep[s];
    }
    public static final int C_SWIM = 14;
    static final boolean SWIM_UP = Sw.env("MCB_SWIMUP") != null;
    /** (survival) SNOW (MCB_SNOWDIG): powder snow in the way is dug out with the shovel: into the column beside, its powder
     *  snow at feet and head height broken (floor solid), or broken from the head down to the first solid floor and a drop
     *  in (a pit, at most a harmless drop deep). Over a powder-snow floor a BRIDGE step first breaks the powder snow in the
     *  floor cell, then puts its loose block there. Never a stand in or on powder snow (SNOWGUARD: it is a hazard). */
    public static final byte SNOW = 19;
    public static final boolean SNOW_DIG = Sw.env("MCB_SNOWDIG") != null;
    /** MCB_SNOWDIG=last: snow steps only in a second search, after one without them found no way (Moves.route). */
    public static final boolean SNOW_LAST = "last".equals(Sw.env("MCB_SNOWDIG"));
    /** Whether this search offers snow steps. */
    public boolean snowOn = SNOW_DIG && !SNOW_LAST;
    /** Per powder-snow cell broken (instant with the kit's shovel: aim + a tick); extra for going down into a pit. */
    public static final int C_SNOW = Integer.parseInt(System.getenv().getOrDefault("MCB_SNOWDIG_COST", "6")), C_SNOWPIT = Integer.parseInt(System.getenv().getOrDefault("MCB_SNOWDIG_PIT", "30"));
    /** Whether gap jumps are offered (Gap.ON; the builder may switch them off for a search). */
    public boolean gapOn = Gap.ON;
    /** Asked once per search: whether gap jumps are allowed just now (BuildState: not in the clean-up). */
    public java.util.function.BooleanSupplier gapGate;
    private boolean gapNow;
    /** WALK_WAY: a piece hangs on the column through at most this many others (Rust MCSIM_WALKLEN, 6). */
    static final int WING_LEN = 6;
    /** WALK_WAY: whether walkway moves are on for the next search - asked once per search, after the bounds test, only for
     *  a search with a scaffold rule (BuildState: towers on, not cleaning, main pass, behindPace() last). */
    public java.util.function.BooleanSupplier wingGate;
    /** Says how long a block takes to break by hand, or -1 if the bot must not break it (see Builder). */
    public interface MineRule { int ticks(int x, int y, int z); }
    /** When set, routes may break through blocks of the build itself (a last resort; they are put back later). */
    public MineRule mine;
    /** Multiplier on the search effort allowed per route (routes that must break through things need more). */
    public int effort = 1;
    public static final int C_MINE = 400;
    /** Cost per scaffold block broken to walk through where it stood. */
    public static final int C_CLEAR = 12;
    /** No limit on planned drops: the headless runs and the singleplayer mod, where fall damage is off. */
    public static final int NO_FALL_LIMIT = 1 << 20;
    /** The furthest planned drop in sixteenths of a block. With fall damage on (the client mod) a drop that does no
     *  harm: damage is floor(fall distance - 3), so the client keeps it a little under 4 blocks (56) for jitter. */
    public int maxFall16 = NO_FALL_LIMIT;
    /** HANGGUARD (MCB_HANGGUARD, microint): no DESCEND into a hanging piece of scaffolding (a walkway piece) with more air
     *  under it than a capped drop - sneaking, the player has no collision with scaffolding and falls through the piece. */
    private boolean hangDeep(int x, int y, int z) {
        if (!Scaffolds.HANG_GUARD || maxFall16 == NO_FALL_LIMIT || !Grid.hangPiece(g.get(x, y, z))) return false;
        int d = 0;
        while (g.in(x, y - 1 - d, z) && g.passable(x, y - 1 - d, z) && !g.isTower(x, y - 1 - d, z)) { d++; if (d * 16 > maxFall16) return true; }
        return false;
    }
    public static final int C_WALK = 5, C_JUMP = 9, C_DROP = 6, C_PILLAR = 12, C_BRIDGE = 22, C_DIG = 2;
    /** Scaffolding columns: rising inside one, sinking through one, and adding a block to one (then rising). They stay up. */
    public static final int C_CLIMB = 9, C_DESCEND = 7, C_TOWER = 13;
    /** Opening a door or gate, walking through and closing it again. */
    public static final int C_GATE = 14;
    /** Extra cost of walking or jumping off scaffolding that is then left standing (it has to be come back for). */
    public static final int C_ABANDON = 45;
    public static final int C_PIT = 150;

    public interface CellRule { boolean ok(int x, int y, int z); }

    private final Grid g;
    private final IntOpenHashSet scaffold;
    /** Steps that failed when tried (from-cell, to-cell): not offered again. */
    public final it.unimi.dsi.fastutil.longs.LongOpenHashSet blockedEdges = new it.unimi.dsi.fastutil.longs.LongOpenHashSet();
    public static long edge(int from, int to) { return ((long) from << 32) | (to & 0xffffffffL); }
    private int[] stamp, cost, parent;
    private byte[] how;

    /** The kept search of the stance planner (see Moves.routePlan, searchKept); MCB_NO_PLANKEEP switches it off. */
    static final boolean PLAN_KEEP = System.getenv("MCB_NO_PLANKEEP") == null;
    /** On unless MCB_NO_MINEFENCE is set (simulator revision "minefence"): see the neighbour loop of the search. */
    static final boolean MINE_FENCE = System.getenv("MCB_NO_MINEFENCE") == null;
    /** A continued question may expand this share of its budget beyond what the kept search has expanded already. */
    private static final int KEPT_SHARE = 8;
    private static final int KEPT_BUCKETS = 8192;
    /** How many of the cells a kept search has expanded rate how well for the present goal: counts by (cost + estimate) / 8. */
    private final int[] keptHist = new int[KEPT_BUCKETS];

    /** A search that is kept alive between questions: its own nodes and heap (swapped in while it runs). */
    static final class Kept {
        int[] stamp, cost, parent; byte[] how; NavQueue heap = new NavQueue(); int epoch;
        boolean live; long key; int expanded; int tx, ty, tz;
        /** the cells expanded so far, in order */
        int[] closed = new int[1024]; int nClosed;
    }
    /** The budget the last kept question had. */
    public int keptBudget;
    final Kept[] keptSearch = { new Kept(), new Kept() };
    private Kept kept;
    private boolean keptResume;
    /** Whether the last kept search was a continued one. */
    public boolean keptWasResumed;
    /** Cells expanded by the last call alone (a continued search counts in `expanded` from its beginning). */
    public int newExpanded;
    void dropKept() { for (Kept k : keptSearch) k.live = false; }
    private void swapKept(Kept k) {
        int[] a; byte[] b; NavQueue h; int n;
        a = stamp; stamp = k.stamp; k.stamp = a; a = cost; cost = k.cost; k.cost = a; a = parent; parent = k.parent; k.parent = a;
        b = how; how = k.how; k.how = b; h = heap; heap = k.heap; k.heap = h;
        n = epoch; epoch = k.epoch; k.epoch = n;
    }

    /**
     * search() as one of the kept searches. The first question under a new key (the plan, the start cell, the
     * rules; the caller sees to it that the world does not change under a key) starts the search and is answered
     * exactly as search() would. A later question continues that search: the heap's keys are made anew for the new
     * goal, and it goes on until the goal has been reached or a search from zero for that goal would, as far as can
     * be told, be out of budget (see the count in the loop) and a share of the budget has been spent.
     */
    public boolean searchKept(int slot, long key, int sx, int sy, int sz, int gx, int gy, int gz, int maxExpand, CellRule scaffoldOk) {
        Kept k = keptSearch[slot];
        if (k.stamp == null) { int n = g.cur.length; k.stamp = new int[n]; k.cost = new int[n]; k.parent = new int[n]; k.how = new byte[n]; }
        keptResume = k.live && k.key == key;
        k.key = key; k.live = false;
        kept = k;
        swapKept(k);
        try { return search(sx, sy, sz, gx, gy, gz, maxExpand, scaffoldOk); }
        finally { swapKept(k); kept = null; keptWasResumed = keptResume; keptResume = false; }
    }
    private int epoch;
    /** The open list (NavQueue: how it is kept does not change what is taken when). */
    private NavQueue heap = new NavQueue();
    public int scaffoldPenalty = 40;
    public int towerPenalty = 3;
    public int perchPenalty = 0;   // (tried 40: far more scaffolding and time for nothing)
    /** Where a scaffolding column may be put up or extended (null = nowhere). */
    public CellRule towerRule;
    /** Whether scaffolding columns can be put up at all just now (sets what a climb is expected to cost). */
    public boolean towersOn = true;
    /** Added to the search effort allowed for the next route (a tall column to be put up from far below, say). */
    public int extraEffort;
    public int expanded;
    /** After a search that found nothing: true if every place that can be reached was looked at (so there is no route). */
    public boolean exhausted;
    /** Cells that end a search as well as the goal does (places from which a way to the goal is already known), or null. */
    public IntOpenHashSet stopAt;
    /** The cell at which the last successful search ended (the goal, or one of stopAt). */
    public int reached = -1;
    public long totalExpanded, searches;
    public boolean virtualStand;
    /** Height of the feet in the start cell (1/16) when the bot is known to be standing there, else -1: the body's
     *  real position overrides what the grid says about the start cell. */
    public int startH = -1;
    /** PFHEUR (off with MCB_NO_PFHEUR): the searches of wayOut that are not settled after ASK_FIRST cells go on as the
     *  search that looks at every place once. PFTUN (off with MCB_NO_PFTUN): tunnelTo first asks once for a way to any
     *  of the places next to the cell. (Simulator revision `askonce`.) */
    public static final boolean PFHEUR = System.getenv("MCB_NO_PFHEUR") == null, PFTUN = System.getenv("MCB_NO_PFTUN") == null;
    public static final int ASK_FIRST = 1000;
    /** The search that looks at every place once: places are taken in the order of their distance to the goal alone,
     *  and a place once reached is never taken up again. For questions of "is there a way", not for routes. */
    private boolean once;
    /** When > 0: a search that has expanded this many cells goes on as the search that looks at every place once. */
    private int onceAfter;
    /** Of the last search: whether it went on that way, and the budget it had (after the cut by distance). */
    public boolean wentOnce;
    public int lastBudget;
    /** When not null (and not empty): the search ends at any of these cells instead of the goal cell, and heads for
     *  the nearest of them (tunnelHopeless: "next to the cell"). */
    public int[] goalAny;

    // result
    public int[] path = new int[96];
    public byte[] move = new byte[32];
    public int length;
    public int goalCost;
    /** Number of pillar/bridge moves on the route found. */
    public int scaffoldMoves;
    /** Number of scaffolding blocks the route adds to columns. */
    public int towerMoves;
    /** Number of gap jumps on the route found. */
    public int gapMoves;

    /** A route search over the grid; {@code scaffold} holds the cells (grid indices) of the bot's own temporary blocks. */
    public Nav(Grid g, IntOpenHashSet scaffold) {
        Ray.init();   // (the search tests outline shapes; Body does this too, it is done once)
        this.g = g;
        this.scaffold = scaffold;
        int n = g.cur.length;
        stamp = new int[n]; cost = new int[n]; parent = new int[n]; how = new byte[n];
        if (FOOT_MEMO) { foot = new int[n]; landVal = new int[n]; mineVal = new int[n]; }
    }

    private void push(long key, int node) { heap.push((key << 32) | (node & 0xffffffffL)); }

    private long pop() { return heap.pop(); }

    private int tx, ty, tz;

    /**
     * Estimated remaining cost, deliberately weighted (x2): the search heads for the goal and climbs when it has
     * to instead of flooding every cell it could walk to. Routes are good, not guaranteed shortest.
     */
    private int heuristic(int x, int y, int z) {
        if (goalAny != null) {
            int best = Integer.MAX_VALUE;
            for (int k : goalAny) best = Math.min(best, heuristicTo(x, y, z, g.xOf(k), g.yOf(k), g.zOf(k)));
            return best;
        }
        return heuristicTo(x, y, z, tx, ty, tz);
    }

    private int heuristicTo(int x, int y, int z, int tx, int ty, int tz) {
        int dy = ty - y;
        return (mine != null ? 5 : 1) * (2 * (Math.abs(tx - x) + Math.abs(tz - z)) * C_WALK + (dy > 0 ? dy * (towersOn ? C_TOWER + towerPenalty : C_PILLAR + scaffoldPenalty) : -dy * 2));
    }

    private void relax(int from, int x, int y, int z, int c, byte h) {
        if (!g.in(x, y, z)) return;
        int i = g.idx(x, y, z);
        if (stamp[i] == epoch && (cost[i] <= c || once)) return;
        if (!blockedEdges.isEmpty() && blockedEdges.contains(edge(from, i))) return;
        stamp[i] = epoch; cost[i] = c; parent[i] = from; how[i] = h;
        push((once ? 0 : c) + heuristic(x, y, z), i);
    }

    private boolean atGoalAny(int i) {
        for (int k : goalAny) if (k == i) return true;
        return false;
    }

    /**
     * A search whose caller wants only "is there a way" (and, if so, some way to remember). As search; with PFHEUR
     * a search that has not settled the question after ASK_FIRST cells goes on as the search that looks at every
     * place once, under the same budget: the usual search takes cells up again and again as it finds cheaper ways to
     * them, and runs out of its budget in places it could have looked through.
     */
    public boolean ask(boolean on, int sx, int sy, int sz, int gx, int gy, int gz, int maxExpand, CellRule scaffoldOk) {
        if (!on) return search(sx, sy, sz, gx, gy, gz, maxExpand, scaffoldOk);
        onceAfter = ASK_FIRST;
        try { return search(sx, sy, sz, gx, gy, gz, maxExpand, scaffoldOk); } finally { onceAfter = 0; once = false; }
    }

    /**
     * ask for the search whose failure is read as "shut in" (dry) or "unknown" (out of budget). The usual search runs
     * dry within its budget only in a region it can look through with all its taking-up-again; the search that looks
     * at every place once runs dry in any region smaller than the budget. So that "shut in" is said where it was said
     * before: dry after looking at more than a quarter of the budget's worth of places - the usual search decides.
     * (Out of budget with every place looked at once: the usual search cannot have run dry either.)
     */
    public boolean askLast(boolean on, int sx, int sy, int sz, int gx, int gy, int gz, int maxExpand, CellRule scaffoldOk) {
        boolean r = ask(on, sx, sy, sz, gx, gy, gz, maxExpand, scaffoldOk);
        if (on && !r && exhausted && wentOnce && expanded > lastBudget / 4) r = search(sx, sy, sz, gx, gy, gz, maxExpand, scaffoldOk);
        return r;
    }

    /** From here on every place once: what is waiting is put in the order of its distance to the goal (entries
     *  outdated by a cheaper way to the same cell are dropped), and no cell is taken up again. */
    private void goOnOnce() {
        once = true;
        wentOnce = true;
        long[] old = heap.drain();
        for (long v : old) {
            int n = (int) v;
            int h = heuristic(g.xOf(n), g.yOf(n), g.zOf(n));
            if ((int) (v >>> 32) == cost[n] + h) push(h, n);
        }
    }

    private static final int[] DX = {1, -1, 0, 0}, DZ = {0, 0, 1, -1};
    static final boolean X_FPILLAR = System.getenv("MCB_NO_FPILLAR") == null;

    /**
     * Cheapest route from the start cell to the goal cell. scaffoldOk says where temporary blocks may go (null = no
     * pillar/bridge moves). Gives up after maxExpand cells. The goal need not be standable yet if it can be reached
     * by a scaffolding move.
     */
    public boolean search(int sx, int sy, int sz, int gx, int gy, int gz, int maxExpand, CellRule scaffoldOk) {
        // the grid does not change while a search runs (a continued search may follow other changes: a new count)
        // (the search's stamp is 16 bits, kept in the top of each memo word: once in 65535 searches the words are cleared)
        if ((++footEpoch & 0xFFFF) == 0) { if (foot != null) java.util.Arrays.fill(foot, 0); footEpoch++; }
        footStamp = (footEpoch & 0xFFFF) << 16;
        footOn = FOOT_MEMO && !footMemoOff;
        try { return search0(sx, sy, sz, gx, gy, gz, maxExpand, scaffoldOk); } finally { footOn = false; }
    }

    // ------------------------------------------------------------------ footing, remembered for one search
    /** The route search asks the same cells' footing (Grid.stand16, Grid.hang) many times over: from every neighbour
     *  and in every drop scan. Within one search the grid stands still, so each answer is worked out once per cell of
     *  the grid and search. MCB_NO_FOOTMEMO turns it off; MCB_FOOTMEMO_CHECK compares every remembered answer. */
    static final boolean FOOT_MEMO = System.getenv("MCB_NO_FOOTMEMO") == null, FOOT_CHECK = System.getenv("MCB_FOOTMEMO_CHECK") != null;
    /** (tests) this Nav without the footing memo */
    boolean footMemoOff;
    private boolean footOn;
    private int footEpoch, footStamp;
    /** Per cell, valid while its top 16 bits are this search's stamp (footStamp): what is known (K_*) and the answers
     *  (bits 1-5: stand16 + 1; F_HANG; F_SCAF; F_DOOR), the landing level of the column (landVal) and the mining time
     *  (mineVal). */
    private int[] foot;
    private int[] landVal, mineVal;
    private static final int K_S16 = 1, K_HANG = 1 << 6, F_HANG = 1 << 7, K_SCAF = 1 << 8, F_SCAF = 1 << 9, K_LAND = 1 << 10, K_MINE = 1 << 11,
        K_DOOR = 1 << 12, F_DOOR = 1 << 13;

    /** The memo cell of (x,y,z) for this search, or -1 (not remembered) outside the grid. Answers for cells at the
     *  grid's edges also read what lies outside it (Grid.outside: the client's real world): the planner and the game
     *  take turns (the client mod's Job, the headless runs), so that does not change during a search either. */
    private int memoCell(int x, int y, int z) {
        if (!footOn || y < g.y0 || y >= g.y0 + g.ny || x < g.x0 || x >= g.x0 + g.nx || z < g.z0 || z >= g.z0 + g.nz) return -1;
        int i = g.idx(x, y, z);
        if ((foot[i] & 0xFFFF0000) != footStamp) foot[i] = footStamp;
        return i;
    }

    private int s16(int x, int y, int z) {
        int i = memoCell(x, y, z);
        if (i < 0) return g.stand16(x, y, z);
        int v = foot[i];
        if ((v & K_S16) == 0) { v |= K_S16 | (g.stand16(x, y, z) + 1) << 1; foot[i] = v; }
        int h = ((v >> 1) & 31) - 1;
        if (FOOT_CHECK && h != g.stand16(x, y, z)) throw new IllegalStateException("footing memo: stand16 " + x + "," + y + "," + z);
        return h;
    }

    private boolean hangs(int x, int y, int z) {
        int i = memoCell(x, y, z);
        if (i < 0) return g.hang(x, y, z);
        int v = foot[i];
        if ((v & K_HANG) == 0) { v |= K_HANG | (g.hang(x, y, z) ? F_HANG : 0); foot[i] = v; }
        boolean r = (v & F_HANG) != 0;
        if (FOOT_CHECK && r != g.hang(x, y, z)) throw new IllegalStateException("footing memo: hang " + x + "," + y + "," + z);
        return r;
    }

    /** One of the bot's own temporary blocks (not a scaffolding column) stands in (x,y,z). */
    private boolean isScaffold(int x, int y, int z) {
        int i = memoCell(x, y, z);
        if (i < 0) return isScaffold0(x, y, z);
        int v = foot[i];
        if ((v & K_SCAF) == 0) { v |= K_SCAF | (isScaffold0(x, y, z) ? F_SCAF : 0); foot[i] = v; }
        boolean r = (v & F_SCAF) != 0;
        if (FOOT_CHECK && r != isScaffold0(x, y, z)) throw new IllegalStateException("footing memo: scaffold " + x + "," + y + "," + z);
        return r;
    }
    private boolean isScaffold0(int x, int y, int z) { return g.in(x, y, z) && scaffold.contains(g.idx(x, y, z)) && !g.isTower(x, y, z); }

    /** Nothing at feet or head height of column (x,z) from level y (cells y, y+1) that doorway() would look at: no
     *  door edges, no closed gate. */
    private boolean doorFree(int x, int y, int z) {
        int i = memoCell(x, y, z);
        if (i < 0) return doorFree0(x, y, z);
        int v = foot[i];
        if ((v & K_DOOR) == 0) { v |= K_DOOR | (doorFree0(x, y, z) ? 0 : F_DOOR); foot[i] = v; }
        return (v & F_DOOR) == 0;
    }
    private boolean doorFree0(int x, int y, int z) {
        int a = g.get(x, y, z), b = g.get(x, y + 1, z);
        return StateInfo.doorEdges[a] == 0 && StateInfo.doorEdges[b] == 0 && !StateInfo.closedGate[a] && !StateInfo.closedGate[b];
    }

    /** The mine rule's time for (x,y,z): the rule is asked once per cell and search (it may not change in a search). */
    private int mineAt(int x, int y, int z) {
        int i = memoCell(x, y, z);
        if (i < 0) return mine.ticks(x, y, z);
        int v = foot[i];
        if ((v & K_MINE) == 0) { mineVal[i] = mine.ticks(x, y, z); foot[i] = v | K_MINE; }
        int t = mineVal[i];
        if (FOOT_CHECK && t != mine.ticks(x, y, z)) throw new IllegalStateException("footing memo: mine " + x + "," + y + "," + z);
        return t;
    }

    /** What the column (x, z) holds from level ty down: (level << 2) | kind, the first level with a floor to stand
     *  on (L_STAND), else a ladder to hang on (L_HANG), else something solid (L_SOLID); L_NONE (level y0 - 1) if
     *  none down to the bottom of the grid. Tested in that order at each level, as the scans in the search do. All
     *  levels above the one found have the same answer: remembered for the search. */
    static final int L_NONE = 0, L_STAND = 1, L_HANG = 2, L_SOLID = 3;

    private int landing(int x, int ty, int z) {
        final int top = ty;
        boolean memo = footOn;
        int res = ((g.y0 - 1) << 2) | L_NONE;
        for (; ty >= g.y0; ty--) {
            if (memo) {
                int i = memoCell(x, ty, z);
                if (i >= 0 && (foot[i] & K_LAND) != 0) { res = landVal[i]; break; }
            }
            if (s16(x, ty, z) >= 0) { res = (ty << 2) | L_STAND; break; }
            if (hangs(x, ty, z)) { res = (ty << 2) | L_HANG; break; }
            if (!g.passable(x, ty, z)) { res = (ty << 2) | L_SOLID; break; }
        }
        if (memo) for (int yy = top, end = Math.max(res >> 2, g.y0); yy >= end; yy--) {
            int i = memoCell(x, yy, z);
            if (i < 0) continue;
            if ((foot[i] & K_LAND) != 0) break;
            foot[i] |= K_LAND; landVal[i] = res;
        }
        if (FOOT_CHECK) {
            int r2 = ((g.y0 - 1) << 2) | L_NONE;
            for (int yy = top; yy >= g.y0; yy--) {
                if (g.stand16(x, yy, z) >= 0) { r2 = (yy << 2) | L_STAND; break; }
                if (g.hang(x, yy, z)) { r2 = (yy << 2) | L_HANG; break; }
                if (!g.passable(x, yy, z)) { r2 = (yy << 2) | L_SOLID; break; }
            }
            if (r2 != res) throw new IllegalStateException("landing memo " + x + "," + top + "," + z + ": " + res + " != " + r2);
        }
        return res;
    }

    private boolean search0(int sx, int sy, int sz, int gx, int gy, int gz, int maxExpand, CellRule scaffoldOk) {
        // (a kept search, see searchKept; `resume`: go on where the last question stopped)
        final boolean resume = kept != null && keptResume;
        if (!resume) { epoch++; heap.clear(); }
        once = false;
        expanded = resume ? kept.expanded : 0;
        final int expandedBefore = expanded;
        newExpanded = 0;
        length = 0;
        searches++;
        exhausted = false;
        reached = -1;
        tx = gx; ty = gy; tz = gz;
        if (!g.in(sx, sy, sz) || !g.in(gx, gy, gz)) return false;
        // WALK_WAY (Rust `wing_on`, nav.rs): in the main pass of a build behind its pace, from the top of a scaffolding
        // column the bot may put a piece out sideways and step onto it (BuildState.wingGate keeps the Rust order, with
        // behindPace() last: it latches)
        final boolean wingOn = scaffoldOk != null && wingGate != null && wingGate.getAsBoolean();
        final boolean stiltOn = wingOn && stiltGate != null && stiltGate.getAsBoolean();
        gapNow = gapOn && (gapGate == null || gapGate.getAsBoolean());
        if (resume && (kept.tx != gx || kept.ty != gy || kept.tz != gz)) {
            // aim the search at this question's goal: every open cell gets its key for the new goal (entries that
            // are out of date are dropped on the way), and the heap is put in order again
            long[] open = heap.drain();
            for (long v : open) {
                int node = (int) v, x = g.xOf(node), y = g.yOf(node), z = g.zOf(node), c = cost[node];
                tx = kept.tx; ty = kept.ty; tz = kept.tz;
                if ((int) (v >>> 32) != c + heuristic(x, y, z)) continue;
                tx = gx; ty = gy; tz = gz;
                heap.push(((long) (c + heuristic(x, y, z)) << 32) | (node & 0xffffffffL));
            }
            kept.tx = gx; kept.ty = gy; kept.tz = gz;
            tx = gx; ty = gy; tz = gz;
        } else if (resume) { tx = kept.tx; ty = kept.ty; tz = kept.tz; } else if (kept != null) { kept.tx = gx; kept.ty = gy; kept.tz = gz; }
        // effort in proportion to the distance: a hopeless search near by must not cost as much as a long trip
        maxExpand = Math.min(maxExpand, effort * (400 + 80 * (Math.abs(gx - sx) + Math.abs(gz - sz) + 3 * Math.abs(gy - sy))) + extraEffort);
        keptBudget = maxExpand;
        // a continued question: its budget counts from the search's beginning, but KEPT_SHARE of it is granted anew;
        // and it is not the budget that ends it but the count in the loop (eOld)
        final int shareLimit = resume ? Math.max(maxExpand, expanded + maxExpand / KEPT_SHARE) : maxExpand;
        if (resume) {
            maxExpand = Integer.MAX_VALUE / 2;
            java.util.Arrays.fill(keptHist, 0);
            for (int j = 0; j < kept.nClosed; j++) {
                int i = kept.closed[j];
                int f = cost[i] + heuristic(g.xOf(i), g.yOf(i), g.zOf(i));
                keptHist[Math.min(Math.max(f, 0) >> 3, KEPT_BUCKETS - 1)]++;
            }
        }
        int ePtr = 0, eOld = 0;
        boolean countSpent = false;
        scaffoldMoves = 0;
        towerMoves = 0;
        tbridgeMoves = 0;
        gapMoves = 0;
        wentOnce = false;
        lastBudget = maxExpand;
        int start = g.idx(sx, sy, sz), goal = g.idx(gx, gy, gz);
        if (kept != null && !resume) kept.nClosed = 0;
        if (!resume) {
            stamp[start] = epoch; cost[start] = 0; parent[start] = -1; how[start] = WALK;
            push(heuristic(sx, sy, sz), start);
        }
        boolean found = false;
        // (a continued search: the goal counts as found once it has been reached at all)
        boolean spent = false;
        while (!spent && heap.size() > 0) {
            if (resume && stamp[goal] == epoch) { build(goal); goalCost = cost[goal]; reached = goal; found = true; break; }
            long top = pop();
            int i = (int) top;
            int c = cost[i];
            if (!once && (int) (top >>> 32) != c + heuristic(g.xOf(i), g.yOf(i), g.zOf(i))) continue; // stale entry
            int x = g.xOf(i), y = g.yOf(i), z = g.zOf(i);
            if ((goalAny != null ? atGoalAny(i) : i == goal) || (stopAt != null && stopAt.contains(i))) {
                build(i); goalCost = c; reached = i;
                if (kept != null) { push((int) (top >>> 32), i); found = true; break; }
                totalExpanded += expanded; newExpanded = expanded; return true;
            }
            if (resume) {
                // would a search from zero for this goal be out of budget by now? It takes cells in the order of cost
                // so far plus estimate: counted are the cells expanded before this question that rate better than
                // the one now taken, and the cells expanded for this question. Both must say stop: that, and the share.
                int lb = Math.min(Math.max((int) (top >>> 32), 0) >> 3, KEPT_BUCKETS);
                while (ePtr < lb) eOld += keptHist[ePtr++];
                if (eOld + (expanded - expandedBefore) >= keptBudget && expanded >= shareLimit) { push((int) (top >>> 32), i); spent = true; countSpent = true; break; }
            }
            if (++expanded > maxExpand) { if (kept != null) { push((int) (top >>> 32), i); spent = true; } break; }
            if (kept != null) { if (kept.nClosed == kept.closed.length) kept.closed = java.util.Arrays.copyOf(kept.closed, kept.nClosed * 2); kept.closed[kept.nClosed++] = i; }
            if (expanded == onceAfter && !once) goOnOnce();
            boolean onTower = how[i] == TOWER || how[i] == WING || how[i] == STILT;
            virtualStand = how[i] == PILLAR || how[i] == BRIDGE || how[i] == TBRIDGE || onTower;
            // a cell entered by digging or clearing holds scaffold now, but will be empty with the bot standing in it
            boolean dug = how[i] == DIG || how[i] == CLEAR || how[i] == MINE || how[i] == SNOW;
            // (where the bot sinks to by digging or mining, it stands on whatever is below: on a post or wall that
            // is half a block up, and the head room is wanted for that - a drop planned from the top of a fence
            // under a ceiling as if from the floor left the bot there for good)
            int h = virtualStand ? 0 : dug ? Math.max(0, StateInfo.colTop[g.get(x, y - 1, z)] - 16) : s16(x, y, z);
            if (i == start && h < 0 && startH >= 0) h = startH;
            if (h < 0 && Grid.SWIM && !virtualStand && g.swimCell(x, y, z)) { swimMoves(i, x, y, z, c); continue; }
            if (h < 0 && hangs(x, y, z)) { ladderMoves(i, x, y, z, c); continue; }
            if (h < 0) {
                for (int ty = y - 1; ty >= g.y0; ty--) {
                    if ((y - ty) * 16 > maxFall16 + 16) break;
                    if (s16(x, ty, z) >= 0) { if ((y - ty) * 16 - s16(x, ty, z) <= maxFall16) relax(i, x, ty, z, c + C_DROP, DROP); break; }
                    if (!g.passable(x, ty, z)) break;
                }
                continue;
            }
            boolean headUp = g.passable(x, y + 2, z) || (dug && g.passable(x, y + 3, z) && false);
            if (dug) headUp = true;
            // (SNOW: only what is dug is open; powder snow above the head stays)
            if (how[i] == SNOW) headUp = g.passable(x, y + 2, z);
            // (FLOOD_SEAL) no jump up a block while the feet are in water deeper than a thin film (26.2: the jump in
            // water is a slow rise that ends short of the block's top - the bot waded into dips and stayed there)
            boolean noJump = Body.FLOOD_SEAL && !virtualStand && !dug && wadeDeep(g.get(x, y, z));
            boolean floorTower = onTower || g.isTower(x, y - 1, z);
            boolean onScaffold = !virtualStand && !floorTower && h == 0 && g.in(x, y - 1, z) && scaffold.contains(g.idx(x, y - 1, z));
            int leave = onScaffold ? C_ABANDON : 0;
            for (int d = 0; d < 4; d++) {
                int nx = x + DX[d], nz = z + DZ[d];
                // doors and gates: closed ones are opened to walk through on the level; nothing else goes through a door leaf
                int door = doorway(x, y, z, d, nx, nz);
                if (door != 0) {
                    if (door > 0 && h == 0 && !virtualStand) {
                        int nb = g.get(nx, y, nz);
                        int floor = g.get(nx, y - 1, nz);
                        boolean stand = StateInfo.closedGate[nb] ? Grid.colTopS(floor) == 16 && Grid.anyTopS(floor) == 16 && g.passable(nx, y + 1, nz) : s16(nx, y, nz) == 0;
                        if (stand) relax(i, nx, y, nz, c + C_WALK + C_GATE, GATE);
                    }
                    continue;
                }
                // ladders: onto one beside the bot ...
                if (h <= 8 && hangs(nx, y, nz)) { relax(i, nx, y, nz, c + C_WALK + (g.rung(nx, y, nz) == 3 ? C_GATE : 0), LADDER); continue; }
                int hu = headUp ? s16(nx, y + 1, nz) : -1;
                int hl = s16(nx, y, nz);
                // ... or down one through the closed trapdoor in the floor beside the bot
                if (h == 0 && hl == 0 && g.rung(nx, y - 1, nz) == 3) relax(i, nx, y - 1, nz, c + C_WALK + C_GATE + C_DESCEND, LADDER);
                if (hl >= 0) {
                    int rise = hl - h;
                    // stepping up needs the head room on this side too
                    if (rise <= 9) { if (rise <= 0 ? headClear(nx, y, nz, h) : (hl + 29 <= 32 || headUp)) relax(i, nx, y, nz, c + C_WALK, WALK); }
                    else if (rise <= 19 && headUp && !noJump) relax(i, nx, y, nz, c + C_JUMP, JUMP);
                } else if (hu >= 0) {
                    int rise = 16 + hu - h;
                    if (rise <= 9) relax(i, nx, y + 1, nz, c + C_WALK, WALK);
                    else if (rise <= 19 && !noJump) relax(i, nx, y + 1, nz, c + C_JUMP, JUMP);
                    // MINE_FENCE: what stands there can be stood on but is too high to get onto - a fence, a wall: a
                    // search that may break through may break through it. Before, such a block was never offered for
                    // breaking, and a bot fenced in stayed fenced in.
                    else if (MINE_FENCE && mine != null) mineThrough(i, nx, y, nz, c);
                } else if (h == 0 && clearable(nx, y, nz)) {
                    // own scaffolding in the way on level ground: take it down and walk on
                    int n = (isScaffold(nx, y, nz) ? 1 : 0) + (isScaffold(nx, y + 1, nz) ? 1 : 0);
                    relax(i, nx, y, nz, c + C_WALK + n * C_CLEAR, CLEAR);
                } else if (snowOn && h == 0 && snowMoves(i, x, y, z, nx, nz, c, floorTower, scaffoldOk)) {
                    // (relaxed inside)
                } else if (mine != null && mineThrough(i, nx, y, nz, c)) {
                    // (relaxed inside)
                } else if (g.passable(nx, y, nz) && g.passable(nx, y + 1, nz) && headClear(nx, y, nz, h)) {
                    boolean stepDown = false;
                    // (SWIM) into the water beside or below: the first cell down the column that is not air
                    if (Grid.SWIM && !virtualStand) {
                        for (int ty = y; ty >= g.y0 && y - ty <= 40; ty--) {
                            if (g.swimCell(nx, ty, nz)) { relax(i, nx, ty, nz, c + C_WALK + C_SWIM + (y - ty) / 2 + leave, SWIM); break; }
                            if (!g.isAir(nx, ty, nz)) break;
                        }
                    }
                    // down the column beside: the first level with a floor (stand16 >= 0), a ladder, or something solid
                    int land = landing(nx, y - 1, nz), ty = land >> 2;
                    if ((land & 3) == L_STAND) {
                        int hd = s16(nx, ty, nz);
                        int fall = (y - ty) * 16 + h - hd;
                        if (fall <= maxFall16) {
                            // going down onto a slab-like floor can be a one-way trip (no pillaring up from it)
                            relax(i, nx, ty, nz, c + (fall <= 9 ? C_WALK : (DROPCOST ? dropCost(y - ty) : C_DROP + (y - ty) / 2) + leave + (hd != 0 ? C_PIT : 0)), fall <= 9 ? WALK : DROP);
                            stepDown = fall <= 10;
                        } else if (SLIDE_ON && hd == 0 && h == 0 && !virtualStand && g.isTower(nx, ty - 1, nz) && s16(nx, ty - 1, nz) >= 0) {
                            // SLIDE: into the column's top cell, sneak held
                            relax(i, nx, ty - 1, nz, c + (DROPCOST ? dropCost(y - ty) : C_DROP + (y - ty) / 2) + C_DESCEND + leave, SLIDE);
                        }
                    } else if ((land & 3) == L_HANG) {
                        // (a ladder in the hole: caught by it)
                        relax(i, nx, ty, nz, c + C_WALK + C_DESCEND * (y - ty), LADDER);
                    }
                    // (a sneaking player is not held back at an edge that is only a step down, so no bridging there)
                    if (scaffoldOk != null && h == 0 && !stepDown && !floorTower
                        && (virtualStand || Ray.fullOutline(g.get(x, y - 1, z))) && (g.isAir(nx, y - 1, nz) || (Body.FLOOD_SEAL && StateInfo.water[g.get(nx, y - 1, nz)])) && scaffoldOk.ok(nx, y - 1, nz)) {
                        // (FLOOD_SEAL: over water too - the loose block goes into the water cell)
                        relax(i, nx, y, nz, c + C_BRIDGE + scaffoldPenalty, BRIDGE);
                    }
                    // TBRIDGE: the cell below the neighbour is the build's own next block there: put it in and step on
                    if (tbridgeRule != null && scaffoldOk != null && h == 0 && !stepDown && !dug
                        && (virtualStand || floorTower || Ray.fullOutline(g.get(x, y - 1, z))) && g.isAir(nx, y - 1, nz) && tbridgeRule.ok(nx, y - 1, nz)) {
                        relax(i, nx, y, nz, c + C_TBRIDGE, TBRIDGE);
                    }
                    // WALK_WAY: from the top of a scaffolding column, a piece put out sideways beside the one underfoot (the
                    // cell beside it and the one above that empty, a column may stand there), at most WING_LEN pieces from a
                    // column that stands on something
                    if (wingOn && h == 0 && !stepDown && floorTower && !dug && (onTower || !virtualStand) && !g.isTower(x, y, z) && !g.isTower(x, y + 1, z)) {
                        if (g.isAir(nx, y - 1, nz) && g.isAir(nx, y, nz) && towerRule != null && towerRule.ok(nx, y - 1, nz)) {
                            if (wingDist(i) < WING_LEN) relax(i, nx, y, nz, c + C_TOWER + towerPenalty, WING);
                            else if (stiltOn && g.isAir(x, y - 2, z) && scaffoldOk.ok(x, y - 2, z))
                                relax(i, nx, y, nz, c + C_TOWER + towerPenalty + C_PILLAR + scaffoldPenalty, STILT);
                        }
                    }
                }
            }
            // GAP: a jump straight across 1+ open columns onto a floor at most one up (Gap's measured table)
            // (GAP_OFFTEMP off by default: not from the top of a scaffolding column or the bot's own loose blocks - jumping
            // off leaves them standing to be come back for)
            if (gapNow && h == 0 && !dug && headUp && clear(x, y + 2, z) && clear(x, y + 3, z) && Gap.MAX > 0
                && (Gap.OFF_TEMP || !(floorTower || onScaffold || virtualStand))) gapMoves(i, x, y, z, c);
            // (a loose block may also go on top of a scaffolding column: from it one can bridge out, which scaffolding does not allow)
            if (scaffoldOk != null && h == 0 && headUp && g.isAir(x, y, z) && g.passable(x, y + 1, z) && scaffoldOk.ok(x, y, z)
                && (virtualStand || dug || flatTop(g.get(x, y - 1, z)))) {
                relax(i, x, y + 1, z, c + C_PILLAR + scaffoldPenalty, PILLAR);
            }
            // standing on a fence or wall (half a block up in an empty cell): a jump still clears the cell, the block
            // goes onto the post
            if (X_FPILLAR && scaffoldOk != null && h > 0 && h <= 8 && !virtualStand && !dug && headUp && g.isAir(x, y, z) && g.passable(x, y + 1, z) && scaffoldOk.ok(x, y, z)
                && StateInfo.colTop[g.get(x, y - 1, z)] == 16 + h && !StateInfo.interactive[g.get(x, y - 1, z)]) {
                relax(i, x, y + 1, z, c + C_PILLAR + scaffoldPenalty, PILLAR);
            }
            // last resort: break the block of the build underfoot and drop to whatever is below
            if (mine != null && !virtualStand && !floorTower && h == 0 && g.in(x, y - 1, z) && !scaffold.contains(g.idx(x, y - 1, z))) {
                int t = mineAt(x, y - 1, z);
                if (t > 0) {
                    for (int ty = y - 2; ty >= g.y0 - 1; ty--) {
                        int below = g.get(x, ty, z);
                        if (Grid.colTopS(below) >= 16) { if ((y - ty - 1) * 16 + h <= maxFall16) relax(i, x, ty + 1, z, c + C_DROP + t + C_MINE, MINE); break; }
                        if (Grid.colTopS(below) != 0) break;
                    }
                }
            }
            // the same when standing half a block up on a post or wall below (nothing in the own cell): break the post
            if (mine != null && !virtualStand && !dug && h > 0 && g.passable(x, y, z) && g.in(x, y - 1, z) && !scaffold.contains(g.idx(x, y - 1, z))) {
                int t = mineAt(x, y - 1, z);
                if (t > 0) {
                    for (int ty = y - 2; ty >= g.y0 - 1; ty--) {
                        int below = g.get(x, ty, z);
                        if (Grid.colTopS(below) >= 16) { if ((y - ty - 1) * 16 + h <= maxFall16) relax(i, x, ty + 1, z, c + C_DROP + t + C_MINE, MINE); break; }
                        if (Grid.colTopS(below) != 0) break;
                    }
                }
            }
            // the same when standing on something low inside the own cell (a slab ...): break that
            if (mine != null && !virtualStand && h > 0 && h < 16 && g.in(x, y, z)) {
                int t = mineAt(x, y, z);
                if (t > 0) {
                    for (int ty = y - 1; ty >= g.y0 - 1; ty--) {
                        int below = g.get(x, ty, z);
                        if (Grid.colTopS(below) >= 16) { if (ty + 1 < y && (y - ty - 1) * 16 + h <= maxFall16) relax(i, x, ty + 1, z, c + C_DROP + t + C_MINE, MINE); break; }
                        if (Grid.colTopS(below) != 0) break;
                    }
                }
            }
            // take down the scaffold block underfoot and sink
            if (!virtualStand && !floorTower && h == 0 && g.in(x, y - 1, z) && scaffold.contains(g.idx(x, y - 1, z))) {
                for (int ty = y - 1; ty >= g.y0; ty--) {
                    if (ty < y - 1 && !g.passable(x, ty, z)) break;
                    // (fall damage) no deeper than a drop may be: the bot would not break the block (dangerousBreak)
                    if ((y - ty) * 16 > maxFall16) break;
                    // the cell we sink into: standable once the block is gone if there is support below it
                    int below = g.get(x, ty - 1, z);
                    if (Grid.colTopS(below) >= 16) { relax(i, x, ty, z, c + C_DIG + (y - 1 - ty) / 2, DIG); break; }
                    if (Grid.colTopS(below) != 0) break;
                }
            }
            // scaffolding columns: rise inside one, sink through one, or put one up / make one taller
            if (h == 0) {
                boolean sHere = !virtualStand && g.isTower(x, y, z);
                boolean head2 = g.passable(x, y + 2, z);
                if (sHere && head2) relax(i, x, y + 1, z, c + C_CLIMB, CLIMB);
                if (!virtualStand && !dug && g.isTower(x, y - 1, z) && s16(x, y - 1, z) >= 0 && !hangDeep(x, y - 1, z)) relax(i, x, y - 1, z, c + C_DESCEND, DESCEND);
                if (towerRule != null && !sHere && !dug && head2 && g.isAir(x, y, z) && (onTower || towerBase(x, y, z)) && towerRule.ok(x, y, z)) {
                    // a new column that starts up on the build (not on the ground, not on another column) is harder to
                    // get back to when it has to come down
                    boolean perched = !onTower && y > g.oy && !StateInfo.scaffolding[g.get(x, y - 1, z)];
                    relax(i, x, y + 1, z, c + C_TOWER + towerPenalty + (perched ? perchPenalty : 0), TOWER);
                }
            }
        }
        // (nothing left to expand: there is no route. Stopped by the budget: there may be one - the caller must not
        // take that for "no")
        if (kept != null) {
            // (a goal reached by the very last expansion of a continued search)
            if (resume && !found && !spent && stamp[goal] == epoch) { build(goal); goalCost = cost[goal]; reached = goal; found = true; }
            exhausted = !found && heap.size() == 0;
            // (what was really expanded: the cell at which the budget ran out went back on the heap)
            int real = countSpent ? expanded : spent ? Math.max(expandedBefore, expanded - 1) : expanded;
            if (countSpent) expanded = keptBudget + 1;
            kept.expanded = real; kept.live = true;
            newExpanded = real - expandedBefore;
            totalExpanded += newExpanded;
            return found;
        }
        exhausted = heap.size() == 0 && expanded <= maxExpand;
        totalExpanded += expanded;
        newExpanded = expanded;
        return false;
    }

    /** GAP probe: the cells (grid indices) a gap jump from (x,y,z) could land in, in gapTarget[0 .. returned). */
    public final int[] gapTarget = new int[64];
    private int nGap;
    private boolean collect;
    public int gapTargets(int x, int y, int z) {
        nGap = 0;
        if (!g.in(x, y, z) || s16(x, y, z) != 0 || !g.passable(x, y + 2, z) || !clear(x, y + 2, z) || !clear(x, y + 3, z)) return 0;
        collect = true;
        try { gapMoves(-1, x, y, z, 0); } finally { collect = false; }
        return nGap;
    }

    /** GAP_BACK: is the jump from standing at (x,y,z) in direction d onto the floor L away at level ty one that gapMoves
     *  would offer? (Checked directly, not incrementally.) */
    private boolean gapFeasible(int x, int y, int z, int d, int L, int ty) {
        int dy = ty - y;
        if (dy > 1 || L - 1 > Gap.maxGap(dy) || L < 2) return false;
        if (dy < 0 && (!Gap.DOWN || -dy > Gap.MAX_DOWN || (maxFall16 < NO_FALL_LIMIT && -dy * 16 + 20 > maxFall16))) return false;
        if (s16(x, y, z) != 0 || !clear(x, y + 2, z) || !clear(x, y + 3, z) || !g.passable(x, y + 1, z)) return false;
        int floor = g.get(x, y - 1, z);
        if (StateInfo.ice[floor] || StateInfo.machine[floor] || !(flatTop(floor) || StateInfo.scaffolding[floor])) return false;
        int lo = Math.min(y, ty);
        for (int j = 1; j < L; j++) {
            int jx = x + DX[d] * j, jz = z + DZ[d] * j;
            for (int yy = lo; yy <= y + 3; yy++) if (!clear(jx, yy, jz)) return false;
            for (int yy = lo; yy <= y + 1; yy++) if (s16(jx, yy, jz) >= 0) return false;
        }
        int lx = x + DX[d] * L, lz = z + DZ[d] * L;
        if (!g.in(lx, ty, lz) || s16(lx, ty, lz) != 0) return false;
        for (int yy = ty; yy <= Math.max(y + 3, ty + 1); yy++) if (!clear(lx, yy, lz)) return false;
        for (int yy = ty + 1; yy <= y + 1; yy++) if (s16(lx, yy, lz) >= 0) return false;
        int lf = g.get(lx, ty - 1, lz);
        return !(StateInfo.ice[lf] || StateInfo.machine[lf] || StateInfo.hazard[lf] || !(flatTop(lf) || StateInfo.scaffolding[lf]));
    }

    /** SWIM: from a swim cell: on through the water at the surface, or out onto a bank level with it or one up. */
    private void swimMoves(int i, int x, int y, int z, int c) {
        for (int d = 0; d < 4; d++) {
            int nx = x + DX[d], nz = z + DZ[d];
            if (!g.in(nx, y, nz)) continue;
            if (g.swimCell(nx, y, nz)) { relax(i, nx, y, nz, c + C_SWIM, SWIM); continue; }
            if (s16(nx, y, nz) >= 0 && s16(nx, y, nz) <= 9) { relax(i, nx, y, nz, c + C_SWIM, SWIM); continue; }
            // (no exit onto a bank one block up: in 26.2 the jump-out-of-water boost ends 0.1-0.27 short of its top -
            // live check ans-1; only with MCB_SWIMUP, the old behaviour)
            if (SWIM_UP && g.passable(x, y + 2, z) && s16(nx, y + 1, nz) == 0) relax(i, nx, y + 1, nz, c + C_SWIM + C_JUMP, SWIM);
        }
    }

    /** GAP: nothing in the cell that would stop, catch, slow or hurt a player flying through it. */
    private boolean clear(int x, int y, int z) {
        if (!g.in(x, y, z) && y >= g.y0) return g.get(x, y, z) == 0;
        int s = g.get(x, y, z);
        return StateInfo.walkThrough[s] && !StateInfo.scaffolding[s] && !StateInfo.climbable[s] && !StateInfo.cobweb[s] && !StateInfo.fluid[s]
            && !StateInfo.hazard[s] && StateInfo.doorEdges[s] == 0 && !StateInfo.closedGate[s] && StateInfo.rung[s] == 0 && !(g.in(x, y, z) && isScaffold(x, y, z));
    }

    /** GAP: the jumps from (x,y,z) (standing on a full floor, head room for a jump). For each direction, the columns
     *  beyond are open from the level of the landing (or the take-off, if higher) to three above the take-off; the first
     *  floor in the landing column at most one up and at most MAX_DOWN (and the fall limit) down. */
    private void gapMoves(int i, int x, int y, int z, int c) {
        int floor = g.get(x, y - 1, z);
        if (StateInfo.ice[floor] || StateInfo.machine[floor]) return;   // (slippery or bouncy: another jump)
        if (!virtualStand && !flatTop(floor) && !StateInfo.scaffolding[floor]) return;   // (stairs: the low half drops the bot before the edge)
        int maxDown = Gap.DOWN ? Gap.MAX_DOWN : 0;
        if (maxFall16 < NO_FALL_LIMIT) maxDown = Math.min(maxDown, Math.max(0, (maxFall16 - 20) / 16));   // the jump adds 1.25 to the fall
        for (int d = 0; d < 4; d++) {
            int lowest = y - maxDown;   // the lowest level all the columns so far are open down to
            for (int L = 2; L <= Gap.MAX + 1; L++) {
                int jx = x + DX[d] * (L - 1), jz = z + DZ[d] * (L - 1);
                // column L-1 is a gap column: open from y+3 down, and not a floor anywhere from y+1 down to `lowest`
                if (!clear(jx, y + 3, jz) || !clear(jx, y + 2, jz) || !clear(jx, y + 1, jz) || s16(jx, y + 1, jz) >= 0) break;
                int b = y + 1;
                while (b - 1 >= lowest && clear(jx, b - 1, jz) && s16(jx, b - 1, jz) < 0) b--;
                if (b > y) break;     // a floor at the take-off level: not a gap (walking does it)
                // with fall damage on: a missed jump into this column must not hurt (its floor within a harmless fall)
                if (maxFall16 < NO_FALL_LIMIT && !Gap.RISKY) {
                    int land = landing(jx, b - 1, jz), fy = land >> 2;
                    if ((land & 3) == L_NONE || (y - fy) * 16 + 20 > maxFall16) break;
                }
                lowest = Math.max(lowest, b);
                // the landing column, L away
                int lx = x + DX[d] * L, lz = z + DZ[d] * L;
                if (!g.in(lx, y, lz) && !g.in(lx, y + 1, lz)) continue;
                if (!clear(lx, y + 3, lz) || !clear(lx, y + 2, lz)) continue;
                int ty = Integer.MIN_VALUE;
                for (int yy = y + 1; yy >= lowest; yy--) {
                    int sh = s16(lx, yy, lz);
                    if (sh == 0) { ty = yy; break; }
                    if (sh > 0 || !clear(lx, yy, lz)) break;
                }
                if (ty == Integer.MIN_VALUE || !g.in(lx, ty, lz) || !clear(lx, ty + 1, lz) || !clear(lx, ty, lz)) continue;
                int dy = ty - y;
                if (L - 1 > Gap.maxGap(dy)) continue;
                // with fall damage on: overshooting the landing block must not hurt either (the column beyond it)
                if (maxFall16 < NO_FALL_LIMIT && !Gap.RISKY) {
                    int ox = lx + DX[d], oz = lz + DZ[d];
                    int land = landing(ox, ty + 1, oz), fy = land >> 2;
                    if ((land & 3) == L_NONE || (y - fy) * 16 + 20 > maxFall16) continue;
                }
                int lf = g.get(lx, ty - 1, lz);
                if (StateInfo.ice[lf] || StateInfo.machine[lf] || StateInfo.hazard[lf] || !(flatTop(lf) || StateInfo.scaffolding[lf])) continue;
                // GAP_BACK: only jumps that can be jumped back (the bot is not left where only scaffolding gets it out)
                if (Gap.BACK && !gapFeasible(lx, ty, lz, d ^ 1, L, y)) continue;
                if (collect) { if (nGap < gapTarget.length) gapTarget[nGap++] = g.idx(lx, ty, lz); }
                else relax(i, lx, ty, lz, c + Gap.cost(L - 1, dy), GAP);
            }
        }
    }

    /**
     * Moves of a player on a ladder, feet at the bottom of ladder cell (x,y,z): up and down the ladder, off it onto a
     * floor beside it (at this level, or one up from the top rung), out of its lower end. A closed trapdoor over a
     * ladder counts as part of it (it is opened in passing and closed again).
     */
    private void ladderMoves(int i, int x, int y, int z, int c) {
        if (hangs(x, y + 1, z)) relax(i, x, y + 1, z, c + C_CLIMB + (g.rung(x, y + 1, z) == 3 ? C_GATE : 0), LADDER);
        boolean out = g.rung(x, y + 1, z) == 0 && g.passable(x, y + 1, z) && g.passable(x, y + 2, z);
        for (int d = 0; d < 4; d++) {
            int nx = x + DX[d], nz = z + DZ[d];
            if (doorway(x, y, z, d, nx, nz) == 0) {
                int hl = s16(nx, y, nz);
                if (hl >= 0 && hl <= 8) relax(i, nx, y, nz, c + C_WALK, LADDER);
            }
            if (out && s16(nx, y + 1, nz) == 0 && doorway(x, y + 1, z, d, nx, nz) == 0) relax(i, nx, y + 1, nz, c + C_CLIMB + C_WALK, LADDER);
        }
        if (g.rung(x, y - 1, z) != 3 && hangs(x, y - 1, z)) { relax(i, x, y - 1, z, c + C_DESCEND, LADDER); return; }
        for (int ty = y - 1; ty >= g.y0; ty--) {
            if (s16(x, ty, z) >= 0) { if ((y - ty) * 16 - s16(x, ty, z) <= maxFall16) relax(i, x, ty, z, c + C_DROP + (y - ty) / 2, LADDER); break; }
            if (g.rung(x, ty, z) != 3 && hangs(x, ty, z)) { relax(i, x, ty, z, c + C_DESCEND * (y - ty), LADDER); break; }
            if (!g.passable(x, ty, z)) break;
        }
    }

    /**
     * What stands between cell (x,y,z) and its neighbour in direction d for someone walking across on the level:
     * 0 nothing, 1 a door leaf or closed gate that can be opened by hand, -1 one that cannot.
     */
    private int doorway(int x, int y, int z, int d, int nx, int nz) {
        // (the usual case, remembered per cell and search: no door or gate in either column)
        if (footOn && doorFree(x, y, z) && doorFree(nx, y, nz)) {
            if (FOOT_CHECK && doorway0(x, y, z, d, nx, nz) != 0) throw new IllegalStateException("footing memo: doorway " + x + "," + y + "," + z);
            return 0;
        }
        return doorway0(x, y, z, d, nx, nz);
    }

    private int doorway0(int x, int y, int z, int d, int nx, int nz) {
        int r = 0;
        for (int k = 0; k < 4; k++) {
            int s = k < 2 ? g.get(x, y + k, z) : g.get(nx, y + k - 2, nz);
            int bit = k < 2 ? d : d ^ 1;
            boolean blocks = (StateInfo.doorEdges[s] >> bit & 1) != 0 || (k == 2 && StateInfo.closedGate[s]);
            if (!blocks) continue;
            if (!StateInfo.handDoor[s]) return -1;
            r = 1;
        }
        return r;
    }

    /** Room for the head in column (x,z) for a body whose feet are h/16 above the bottom of cell y (it is 1.8 high). */
    private boolean headClear(int x, int y, int z, int h) {
        if (h + 29 <= 32) return true;
        int s2 = g.get(x, y + 2, z);
        return StateInfo.walkThrough[s2] || 32 + StateInfo.anyBottom[s2] >= h + 29;
    }

    /** Can a scaffolding block be put into (x,y,z) by someone standing there: on a column, or on a solid, level floor. */
    private boolean towerBase(int x, int y, int z) {
        int below = g.get(x, y - 1, z);
        if (StateInfo.scaffolding[below]) return true;
        if (!StateInfo.sturdyTop[below]) return false;
        return !(g.in(x, y - 1, z) && scaffold.contains(g.idx(x, y - 1, z)));
    }

    /** A block one can put another block on top of and stand on: full, level top face. */
    public static boolean flatTop(int state) {
        if (StateInfo.fullCube[state]) return true;
        if (StateInfo.colTop[state] != 16 || StateInfo.anyTop[state] != 16 || StateInfo.interactive[state]) return false;
        float[] b = Ray.outline(state);
        for (int k = 0; k < b.length; k += 6) if (b[k + 4] == 1f && b[k] == 0f && b[k + 2] == 0f && b[k + 3] == 1f && b[k + 5] == 1f) return true;
        return false;
    }

    /** Break the one or two blocks in the way at feet and head height and walk on, if there is a floor to stand on. */
    private boolean mineThrough(int from, int x, int y, int z, int c) {
        if (!g.in(x, y, z)) return false;
        int below = g.get(x, y - 1, z);
        if (StateInfo.colTop[below] != 16 || StateInfo.anyTop[below] != 16) return false;
        int cost = 0;
        for (int yy = y; yy <= y + 1; yy++) {
            if (g.passable(x, yy, z)) continue;
            int t = mineAt(x, yy, z);
            if (t < 0) return false;
            cost += t + C_MINE;
        }
        if (cost == 0) return false;
        relax(from, x, y, z, c + C_WALK + cost, MINE);
        return true;
    }


    /** SNOW (MCB_SNOWDIG): steps into column (nx,nz) beside (x,y,z) that break powder snow (see SNOW). True if the column
     *  holds powder snow at feet or head height or in its floor (then nothing else is offered there). */
    private boolean snowMoves(int i, int x, int y, int z, int nx, int nz, int c, boolean floorTower, CellRule scaffoldOk) {
        if (!g.in(nx, y - 1, nz) || !g.in(nx, y + 1, nz)) return false;
        int a = g.get(nx, y, nz), b = g.get(nx, y + 1, nz), fl = g.get(nx, y - 1, nz);
        boolean pa = StateInfo.powder[a], pb = StateInfo.powder[b], pf = StateInfo.powder[fl];
        if (!pa && !pb && !pf) {
            // up one: a solid block in the feet cell beside, powder snow above it (and maybe over the own head) dug out first
            if (g.passable(nx, y, nz) || !g.in(nx, y + 2, nz)) return false;
            int c1 = g.get(nx, y + 2, nz), own = g.get(x, y + 2, z);
            boolean p1 = StateInfo.powder[c1], po = StateInfo.powder[own];
            if (!pb && !p1) return false;
            if (!(pb || (g.passable(nx, y + 1, nz) && !StateInfo.hazard[b])) || !(p1 || (g.passable(nx, y + 2, nz) && !StateInfo.hazard[c1]))) return false;
            if (!(po || g.passable(x, y + 2, z))) return false;
            if (Grid.colTopS(a) != 16 || Grid.anyTopS(a) != 16 || StateInfo.hazard[a] || StateInfo.interactive[a]) return false;
            if ((pb && underBox(nx, y + 1, nz)) || (p1 && underBox(nx, y + 2, nz)) || (po && underBox(x, y + 2, z))) return true;
            if (Grid.LAVA_MARGIN && g.lavaNear(nx, y + 1, nz)) return false;
            relax(i, nx, y + 1, nz, c + C_JUMP + ((pb ? 1 : 0) + (p1 ? 1 : 0) + (po ? 1 : 0)) * C_SNOW, SNOW);
            return true;
        }
        if (!(pa || (g.passable(nx, y, nz) && !StateInfo.hazard[a])) || !(pb || (g.passable(nx, y + 1, nz) && !StateInfo.hazard[b]))) return false;
        if (StateInfo.fluid[a] || StateInfo.fluid[b]) return false;
        // (powder snow under the build's footprint, below its floor, stays: it carries the bottom layer's blocks while
        // they are put on, and a tunnel there leaves holes under the build)
        if ((pa && underBox(nx, y, nz)) || (pb && underBox(nx, y + 1, nz))) return pf || pa || pb;
        int n = (pa ? 1 : 0) + (pb ? 1 : 0);
        if (!pf) {
            // walk in on the solid floor once feet and head are dug free
            if (Grid.colTopS(fl) != 16 || Grid.anyTopS(fl) != 16 || StateInfo.hazard[fl]) return false;
            if (Grid.LAVA_MARGIN && g.lavaNear(nx, y, nz)) return false;
            relax(i, nx, y, nz, c + C_WALK + n * C_SNOW, SNOW);
            return true;
        }
        // over it: the floor cell's powder snow broken and a loose block put there (a bridge step)
        if (underBox(nx, y - 1, nz)) return true;
        if (scaffoldOk != null && !floorTower && (virtualStand || Ray.fullOutline(g.get(x, y - 1, z))) && scaffoldOk.ok(nx, y - 1, nz))
            relax(i, nx, y, nz, c + C_BRIDGE + scaffoldPenalty + (n + 1) * C_SNOW, BRIDGE);
        // into it: dug out from the head down to the first solid floor, and a drop in
        if (!virtualStand) {
            for (int ty = y - 1; ty >= g.y0 && y - ty <= 8; ty--) {
                int s = g.get(nx, ty, nz);
                if (StateInfo.powder[s]) { if (underBox(nx, ty, nz)) break; n++; continue; }
                if (s == 0) continue;
                if (Grid.colTopS(s) != 16 || Grid.anyTopS(s) != 16 || StateInfo.hazard[s] || StateInfo.fluid[s]) break;
                if ((y - ty - 1) * 16 > maxFall16) break;
                if (Grid.LAVA_MARGIN && g.lavaNear(nx, ty + 1, nz)) break;
                relax(i, nx, ty + 1, nz, c + C_DROP + (y - ty) / 2 + n * C_SNOW + C_SNOWPIT, SNOW);
                break;
            }
        }
        return true;
    }

    /** SNOW: a cell under the build box's footprint, below its floor. */
    private boolean underBox(int x, int y, int z) {
        return y < g.oy && x >= g.ox && x < g.ox + g.sx && z >= g.oz && z < g.oz + g.sz;
    }

    /** The two cells of column (x,z) at feet and head height hold nothing but scaffolding (at least one block of it) and there is a floor. */
    private boolean clearable(int x, int y, int z) {
        boolean s0 = isScaffold(x, y, z), s1 = isScaffold(x, y + 1, z);
        if (!s0 && !s1) return false;
        if (!(s0 || g.passable(x, y, z)) || !(s1 || g.passable(x, y + 1, z))) return false;
        int below = g.get(x, y - 1, z);
        return Grid.colTopS(below) == 16 && Grid.anyTopS(below) == 16;
    }

    /** WALK_WAY (Rust `wing_dist`): through how many pieces put out sideways does the piece under search node i hang on a
     *  column that stands on something (the game's `distance` of that piece, real or still to be put)? */
    /** STILT / WINGS: a free stilt - the cell under a walkway piece holds a block with a sturdy top (a block of the build):
     *  that piece is distance 0 (ScaffoldingBlock.getDistance). Only with the stilt switch (else as before). */
    public boolean freeStilts;
    private int wingDist(int i) {
        int d = 0;
        while (true) {
            int par = parent[i], h = how[i];
            if (par >= 0 && (h == WING || h == STILT)) {
                if (freeStilts && StateInfo.sturdyTop[g.get(g.xOf(i), g.yOf(i) - 2, g.zOf(i))]) return d;
                d++;
                if (h == STILT) return d;
                i = par; continue;
            }
            if (par >= 0 && h == TOWER) { i = par; continue; }
            int b = g.get(g.xOf(i), g.yOf(i) - 1, g.zOf(i));
            if (StateInfo.scaffolding[b]) d += Grid.scafDistance(b);
            return d;
        }
    }

    private void build(int goal) {
        int n = 0;
        for (int i = goal; i >= 0; i = parent[i]) n++;
        if (path.length < n * 3) { path = new int[n * 3 + 48]; move = new byte[n + 16]; }
        length = n;
        int k = n - 1;
        for (int i = goal; i >= 0; i = parent[i], k--) {
            path[k * 3] = g.xOf(i); path[k * 3 + 1] = g.yOf(i); path[k * 3 + 2] = g.zOf(i);
            move[k] = how[i];
            if (how[i] == PILLAR || how[i] == BRIDGE) scaffoldMoves++;
            if (how[i] == TOWER || how[i] == WING || how[i] == STILT) towerMoves++;
            if (how[i] == STILT) scaffoldMoves++;
            if (how[i] == TBRIDGE) tbridgeMoves++;
            if (how[i] == GAP) gapMoves++;
        }
    }
}
