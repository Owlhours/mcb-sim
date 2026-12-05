package mcb.bot;

/**
 * PLAN (gapsplan experiment, 2026-12-03): an option of the planner (first customer: gap jumps, {@link Gap}) is taken
 * only when it is worth it once what it causes later is counted.
 *
 * <p>Where the option enters: the stance planner takes the nearest stance that has a route at all, whatever the
 * route costs. An option that adds route edges changes which stances have one - not only how the same stance is
 * reached. So: when the stance planned with the option is reached by a route that uses it, the stance is planned
 * again without the option, and the two plans are weighed.
 *
 * <p>Switches (through {@link Sw#env}):
 * <ul>
 * <li>{@code MCB_PLAN=1}: the weighing on (with {@code MCB_GAP=1});
 * <li>{@code MCB_PLAN_PICK=a|b|cost}: which plan is taken: a = always the option's (only measures; default), b =
 *     always the one without, cost = the cheaper by the estimate below;
 * <li>{@code MCB_PLAN_EXIT=all|go}: the way out (safety invariant) must exist without the option (see EXIT);
 * <li>{@code MCB_PLAN_TRACE=1}: one line per weighed plan on stdout (few builds only).
 * </ul>
 */
public final class Plan {
    private Plan() { }
    public static final boolean ON = Sw.env("MCB_PLAN") != null;
    static final String PICK = envOr("MCB_PLAN_PICK", "a");
    /** MCB_PLAN_EXIT=all: every way-out check (the safety invariant: a way back to the chests) is made without gap
     *  jumps; =go: only the check before a route that has a gap jump in it. */
    static final String EXIT = envOr("MCB_PLAN_EXIT", "");
    static final boolean EXIT_ALL = EXIT.equals("all"), EXIT_GO = EXIT.equals("go");
    static final boolean TEMPLOG = Sw.env("MCB_PLAN_TEMPLOG") != null;
    static final boolean TRACE = Sw.env("MCB_PLAN_TRACE") != null;
    private static String envOr(String k, String d) { String v = Sw.env(k); return v == null ? d : v; }

    static final class Rec {
        char aKind, bKind = '-';
        int aCost, bCost = -1, aGaps, aTower, aScaf, bTower, bScaf, aDist, bDist, aDy, bDy;
        boolean same, tookB;
    }
    static Rec last;

    static char kind(BuildState.Stance s) { return s.lean >= 0 ? 'L' : s.column > 0 || s.cap ? 'P' : 'N'; }

    // counters (one build)
    public static long exitChecks, exitRefused, weighed, same, bNone, tookB, ticksA, ticksB, nA, nB, failA, failB;

    static BuildState.Stance choose(Builder b, BuildState.Stance a, BuildState.Stance bb, Rec r) {
        weighed++;
        if (bb == null) bNone++;
        else if (r.same) same++;
        boolean takeB = bb != null && !r.same && switch (PICK) { case "b" -> true; case "cost" -> bb.cost <= a.cost; default -> false; };
        r.tookB = takeB;
        if (takeB) tookB++;
        return takeB ? bb : a;
    }

    static void went(Builder b, BuildState.Stance st, boolean ok, long ticks, int towers) {
        Rec r = last;
        last = null;
        if (r == null) return;
        if (r.tookB) { nB++; ticksB += ticks; if (!ok) failB++; } else { nA++; ticksA += ticks; if (!ok) failA++; }
        if (TRACE) System.out.println(String.format("PLAN a=%c c%d g%d tw%d sc%d d%d dy%d | b=%c c%d tw%d sc%d d%d dy%d same=%s took=%s | ok=%s ticks=%d towers=%d",
            r.aKind, r.aCost, r.aGaps, r.aTower, r.aScaf, r.aDist, r.aDy, r.bKind, r.bCost, r.bTower, r.bScaf, r.bDist, r.bDy, r.same, r.tookB ? "b" : "a", ok, ticks, towers));
    }

    public static void reset() { exitChecks = exitRefused = weighed = same = bNone = tookB = ticksA = ticksB = nA = nB = failA = failB = 0; last = null; }
    public static String stats() {
        return ";pxc=" + exitChecks + ";pxr=" + exitRefused + ";pw=" + weighed + ";psame=" + same + ";pbn=" + bNone + ";ptb=" + tookB + ";pnA=" + nA + ";ptA=" + ticksA + ";pfA=" + failA + ";pnB=" + nB + ";ptB=" + ticksB + ";pfB=" + failB;
    }
}
