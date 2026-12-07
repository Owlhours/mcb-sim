package mcb.bot;

/**
 * MCB_REPLAY (web viewer, phase 0): where the planner reports its decisions for a replay trace. The planner only
 * calls {@link #sink} when one is installed (the headless harness installs one with MCB_REPLAY=&lt;dir&gt;; the mods
 * could install their own); with none installed every hook is a single null test and nothing else happens.
 *
 * <p>Rule: a hook only hands over values the planner already has. It never asks the world, the client or the
 * navigator anything, draws no random number and changes no state of the planner, so a run with a sink installed
 * plays exactly the course of a run without one (checked: every TSV column but wall time identical).
 *
 * <p>Coordinates are world coordinates (the sink makes them origin-relative); {@code t} is {@link Body#ticks} at
 * the moment of the call (the number of game ticks the run has had so far).
 */
public final class Trace {
    private Trace() { }

    /** A coordinate value meaning "no cell". */
    public static final int NO = Integer.MIN_VALUE;

    public interface Sink {
        /** The innermost activity changed (place, travel, pillar, bridge, tower, restock, cleanup ...). */
        void activity(long t, String name);
        /** A discrete event; x == {@link #NO} when it has no cell. kind is a stable snake_case name. */
        void event(long t, String kind, int x, int y, int z, String detail);
        /** The bot takes up target cell (x,y,z) (Builder.doCell begins). */
        void target(long t, int x, int y, int z);
        /** Builder.doCell ended for (x,y,z): result 0 placed, 1 put off (deferred/blocked), 2 skipped; why = the
         *  planner's reason (deferWhy / skip reason; "" when placed). */
        void cellResult(long t, int x, int y, int z, int result, String why);
        /** The stance planner chose stand (sx,sy,sz) for cell (x,y,z): lean (-1 none, 0..3 = +x,-x,+z,-z),
         *  column = height of the temporary column under it, cap = one loose block on top of a scaffolding column. */
        void stand(long t, int x, int y, int z, int sx, int sy, int sz, int lean, int column, boolean cap, int cost);
        /** A route is about to be walked: n cells (x,y,z triplets in xyz), moves[k] = Nav move code into cell k
         *  (moves[0] meaningless). */
        void path(long t, int[] xyz, byte[] moves, int n);
        /** The route of the last {@link #path} call ended (ok = arrived). */
        void pathEnd(long t, boolean ok);
        /** The planner's set of its own temporary blocks gained (up) or lost cell (x,y,z). */
        void temp(long t, int x, int y, int z, boolean up);
        /** The lowest cell still to do in column (x,z) is now y (Integer.MAX_VALUE: none). Full detail only. */
        void colHead(long t, int x, int z, int y);
    }

    /** The installed sink, or null (off: the default). */
    public static Sink sink;
    /** Full detail (column heads, ...); false = basic. */
    public static boolean full = true;
}
