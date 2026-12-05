package mcb.bot;

import java.util.HashSet;
import java.util.Set;

/**
 * Measurement-only switches for the cheat ladder (MCB_CHEAT=a,b,c). All off by default; with none set the planner
 * plays exactly the course it played before this class existed.
 *
 * scaf-free-up    ticks spent putting up and climbing own temporary pieces (pillar, bridge, tower) are not billed
 * scaf-free-down  ticks spent taking them down (undo, unscaffold, cleanup) are not billed
 * air-scaf-only   a temporary piece (loose block, scaffolding) may be put into a cell with no face to click
 * air-target-only a target block may be put into a cell with no face to click
 * air             both of the above
 * sight           no line of sight needed to click a face in reach
 * reach           8 blocks instead of 4.5
 * scaf-infinite / scaf-nodespawn / scaf-return: handled by the runner (supply, drops), see mcb.run.Ladder
 */
public final class Cheat {
    private Cheat() { }
    public static final Set<String> ON = new HashSet<>();
    static {
        String s = System.getenv("MCB_CHEAT");
        if (s != null) for (String t : s.split(",")) if (!t.isBlank()) ON.add(t.trim());
    }
    public static final boolean FREE_UP = ON.contains("scaf-free-up");
    public static final boolean FREE_DOWN = ON.contains("scaf-free-down");
    public static final boolean AIR_SCAF = ON.contains("air-scaf-only") || ON.contains("air");
    public static final boolean AIR_TARGET = ON.contains("air-target-only") || ON.contains("air");
    public static final boolean AIR = AIR_SCAF || AIR_TARGET;
    public static final boolean SIGHT = ON.contains("sight");
    public static final boolean REACH = ON.contains("reach");
    public static final boolean ANY = !ON.isEmpty();

    /** Ticks not billed (the server still ran them), per kind. */
    public static long freedUp, freedDown;
    /** Clicks made with no face (air) / through walls (sight), temporary pieces and target cells. */
    public static long airScaf, airTarget, sightClicks;

    public static boolean freeActivity(String a) {
        if (FREE_UP && (a.equals("pillar") || a.equals("bridge") || a.equals("tower"))) return true;
        return FREE_DOWN && (a.equals("undo") || a.equals("unscaffold") || a.equals("cleanup"));
    }
}
