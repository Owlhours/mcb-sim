package mcb.bot;

/**
 * GAP (gaps experiment, 2026-12-03): jumping across a gap of open columns onto ground at most one block higher, at
 * the same height or lower ("gap jumps", "sprint jumps", "jumping down"), as a route move ({@link Nav#GAP}).
 *
 * <p>Switches (through {@link Sw#env}; all off unless set):
 * <ul>
 * <li>{@code MCB_GAP=1}: gap jumps in the route search (straight along x or z, 1+ open columns between take-off and
 *     landing);
 * <li>{@code MCB_GAP_WALK=1}: walking jumps only (the shorter table; no sprinting);
 * <li>{@code MCB_GAP_NODOWN=1}: no landings lower than the take-off;
 * <li>{@code MCB_GAP_MAX=n}: at most n open columns (default 4);
 * <li>{@code MCB_GAP_COST=n}: the extra route cost of a jump (risk; default 8; a step costs 5).
 * </ul>
 *
 * <p>The reach table was measured in the 26.2 server's own physics (the harness's BotPlayer, JumpTest in the
 * experiment): a jump from a standing start in the middle of the take-off block, jump pressed on the last tick on
 * the ground (edge + 0.3), the largest gap (open columns) that is landed in every variant tried (jump timing +-0.1,
 * 0.2 off the centre line and 4 degrees off, landing on scaffolding), then cut by one where landing on a single block
 * from a take-off up to 0.12 off the middle failed (CtlTest: +1 3 -> 2, -1 4 -> 3, -2 4 -> 3, -4 5 -> 4, -6 6 -> 5). Head room of 3
 * blocks over the whole way.
 * <li>{@code MCB_GAP_RISKY=1}: with fall damage on, also jumps over gaps where a missed jump would hurt (by default the
 *     floor under every open column must be within a harmless fall).
 */
public final class Gap {
    private Gap() { }
    public static final boolean ON = Sw.env("MCB_GAP") != null;
    public static final boolean WALK_ONLY = Sw.env("MCB_GAP_WALK") != null;
    public static final boolean DOWN = Sw.env("MCB_GAP_NODOWN") == null;
    /** MCB_GAP_BACK=1: only jumps whose reverse jump is also possible (two-way gaps). */
    public static final boolean BACK = Sw.env("MCB_GAP_BACK") != null;
    /** MCB_GAP_OFFTEMP=1: also jump off scaffolding columns and the bot's own loose blocks (they are left standing). */
    public static final boolean OFF_TEMP = Sw.env("MCB_GAP_OFFTEMP") != null;
    /** MCB_GAP_RUN=1: a jump straight on from walking in line does not stop first (no standing start). */
    public static final boolean RUN = Sw.env("MCB_GAP_RUN") != null;
    /** MCB_GAP_CLEAN=1: gap jumps in the clean-up too (by default none: leftover scaffolding cost passes on lgfail57). */
    public static final boolean CLEAN = Sw.env("MCB_GAP_CLEAN") != null;
    /** MCB_GAP_MAIN=1: gap jumps only in the main pass. */
    public static final boolean MAIN_ONLY = Sw.env("MCB_GAP_MAIN") != null;
    public static final boolean RISKY = Sw.env("MCB_GAP_RISKY") != null;
    public static final int MAX = Integer.parseInt(envOr("MCB_GAP_MAX", "4"));
    public static final int COST = Integer.parseInt(envOr("MCB_GAP_COST", "8"));
    /** The furthest drop (blocks below the take-off) a gap jump plans. */
    public static final int MAX_DOWN = Integer.parseInt(envOr("MCB_GAP_DOWNMAX", "6"));
    private static String envOr(String k, String d) { String v = Sw.env(k); return v == null ? d : v; }

    /** Largest gap (open columns) by rise: index 0 = +1, 1 = 0, 2 = -1 ... 7 = -6 (and lower). */
    static final int[] SPRINT = {2, 3, 3, 3, 4, 4, 5, 5};
    static final int[] WALK = {1, 2, 2, 2, 3, 3, 3, 3};

    /** The largest gap a walking jump crosses for this rise (dy = landing - take-off level). */
    public static int walkMax(int dy) { return WALK[Math.min(7, 1 - Math.min(1, dy))]; }
    public static int sprintMax(int dy) { return SPRINT[Math.min(7, 1 - Math.min(1, dy))]; }
    /** The largest gap planned for this rise. */
    public static int maxGap(int dy) {
        if (dy > 1) return 0;
        return Math.min(MAX, WALK_ONLY ? walkMax(dy) : sprintMax(dy));
    }

    /** Route cost of a jump over gap open columns (landing gap + 1 away), dy blocks up or down. Measured: 11-12 ticks
     *  in the air, ~16-20 from standing to landed; a walked step is 5. */
    public static int cost(int gap, int dy) { return 10 + 3 * (gap + 1) + (dy < 0 ? -dy / 2 : 0) + COST; }

    // ------------------------------------------------------------------ counters (one build; read by the runner)
    public static long runs, planned, tried, landed, missed, fellShort, sprinted, jumpTicks;
    /** Ticks walked/jumped/dropped etc. in all routes, and routes that had a gap jump. */
    public static long routesWithGap;
    /** Body: falls of 2+ blocks (outside ladders and scaffolding), damage they would do (floor(fall - 3)), the longest. */
    public static long falls2, fallsHurt, fallDamage;
    public static double fallMax, hpLost;
    public static long deaths;
    /** Probe (MCB_GAP_PROBE=1, gap jumps off): routes travelled in which a gap jump would have cut a stretch short. */
    public static long probeRoutes, probeHits, probeStepsSaved, probeScafSaved, probeTowerSaved;

    public static void reset() {
        runs = planned = tried = landed = missed = fellShort = sprinted = jumpTicks = routesWithGap = 0;
        falls2 = fallsHurt = fallDamage = deaths = 0; fallMax = hpLost = 0;
        probeRoutes = probeHits = probeStepsSaved = probeScafSaved = probeTowerSaved = 0;
        Plan.reset();
    }

    /** The running builder's ticks by activity (gapsplan: reported in stats() for profiles). */
    public static java.util.Map<String, Long> tickUse;
    public static java.util.function.Supplier<String> extra;
    public static String stats() {
        StringBuilder tu = new StringBuilder();
        if (tickUse != null) for (var e : tickUse.entrySet()) tu.append(";t_").append(e.getKey().replaceAll("[^A-Za-z]", "")).append('=').append(e.getValue());
        return stats0() + Plan.stats() + (extra == null ? "" : extra.get()) + tu;
    }
    static String stats0() {
        return "gr=" + runs + ";gp=" + planned + ";gt=" + tried + ";gl=" + landed + ";gm=" + missed + ";gs=" + sprinted + ";gtk=" + jumpTicks
            + ";f2=" + falls2 + ";fh=" + fallsHurt + ";fd=" + fallDamage + ";fmax=" + String.format("%.1f", fallMax) + ";hp=" + String.format("%.0f", hpLost) + ";dead=" + deaths
            + ";pr=" + probeRoutes + ";ph=" + probeHits + ";pst=" + probeStepsSaved + ";psc=" + probeScafSaved + ";ptw=" + probeTowerSaved;
    }

    /** On the ground before the jump: press jump now? The next tick moves the body by v + the ground push (v is the
     *  speed after drag); if that carries its middle past 0.8 (edge + 0.3: off the block) there is no next chance. */
    public static boolean jumpNow(double u, double v, boolean sprint) {
        return u + v + (sprint ? 0.13 : 0.1) * 0.98 > 0.78;
    }

    // ------------------------------------------------------------------ flight
    static final double G = 0.08, DRAG_Y = 0.98, AIR = 0.91, GROUND = 0.546;

    /**
     * Where along the jump's axis the player comes down if it holds `input` (+1 forward, 0 nothing, -1 back) from now
     * on: u = position along the axis (0 = middle of the take-off block, landing block's middle at L), v = speed along
     * it (the velocity the game reports, i.e. after drag), y = feet above the landing level, vy = vertical velocity.
     * Returns {u where the feet come down onto the landing block or NaN (short, against its side, over it), u where
     * the feet first pass the landing level going down}.
     */
    static double[] fly(double u, double v, double y, double vy, int input, boolean sprint, int L) {
        double a = input > 0 ? (sprint ? 0.026 : 0.02) * 0.98 : input < 0 ? -0.02 * 0.98 : 0;
        double near = L - 0.8, far = L + 0.8;
        boolean side = false;
        for (int t = 0; t < 120; t++) {
            v += a;
            double nu = u + v, ny = y + vy;
            v *= AIR;
            vy = (vy - G) * DRAG_Y;
            if (u <= near && nu > near && ny < -1e-6) side = true;   // the body meets the landing block's side
            if (ny <= 0 && vy < 0) return new double[] {side || nu < near || nu > far ? Double.NaN : nu, nu};
            u = nu; y = ny;
        }
        return new double[] {Double.NaN, u};
    }

    /** The key to hold now in the air (+1 forward, 0, -1 back): the one that comes down nearest the landing block's
     *  middle; if none comes down on the block, the one whose way passes the landing level nearest the middle. */
    public static int steer(double u, double v, double y, double vy, boolean sprint, int L) {
        int pick = 1, pickF = 1; double best = Double.NaN, bestF = Double.NaN;
        for (int in = 1; in >= -1; in--) {
            double[] r = fly(u, v, y, vy, in, sprint && in > 0, L);
            if (!Double.isNaN(r[0]) && (Double.isNaN(best) || Math.abs(r[0] - L) < Math.abs(best - L) - 1e-9)) { best = r[0]; pick = in; }
            if (Double.isNaN(bestF) || Math.abs(r[1] - L) < Math.abs(bestF - L) - 1e-9) { bestF = r[1]; pickF = in; }
        }
        return Double.isNaN(best) ? pickF : pick;
    }
}
