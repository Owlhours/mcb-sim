package mcb.bot;

import java.util.Map;

/**
 * Switch defaults recommended by the 2026-12-02 combined experiment (experiments/combined/REPORT.md), baked in.
 * An environment variable that is set always wins; {@code MCB_<X>=off} turns one of these off, and {@code MCB_STOCK=1}
 * restores the 7dc6b91 defaults for all of them (every new switch off, TAKE_BACK on). MCB_EG_HOPE stays off: it cost
 * passes on large builds. The scaffold experiment (2026-12-03) adds ANYFACE, ANYNEAR, FASTTOWER, WINGS and STILT;
 * ANYLAST and RECYCLE stay off.
 * The climb experiment (2026-12-03) adds ROPESTAY, SAFEUNDO, CLIMBSWEEP and MINEFIX; ROPESEAL and COLREUSE stay off.
 * int2 (2026-12-06) adds the deaths fixes (client only) and the hugefix supply upkeep (finite supply only).
 */
public final class Sw {
    private Sw() { }
    static final boolean STOCK = System.getenv("MCB_STOCK") != null;
    static final Map<String, String> DEFAULTS = Map.ofEntries(
        Map.entry("MCB_NO_TAKEBACK", "1"), Map.entry("MCB_KEEP2", "1"), Map.entry("MCB_KEEP2_BACK", "1"),
        Map.entry("MCB_EG_SF2", "5"), Map.entry("MCB_EG_CAP", "1"), Map.entry("MCB_EG_SWEEP", "1"),
        // leftovers 2026-12-03: rope piece underfoot can come down (EG_CAP=1 now uses the narrowed stop rule)
        Map.entry("MCB_STEPOFF", "1"),
        // scaffold experiment 2026-12-03 (/work/REPORT.md): no sight requirement + four scaffolding behaviours
        Map.entry("MCB_ANYFACE", "1"), Map.entry("MCB_ANYNEAR", "1"), Map.entry("MCB_FASTTOWER", "1"),
        Map.entry("MCB_WINGS", "1"), Map.entry("MCB_STILT", "1"),
        // climb experiment 2026-12-03 (/work/REPORT.md): keep the rope between nearby stands, safe hung-bridge undo,
        // place from pillar tops mid-climb, no mining down through air; ROPESTAY/CLIMBSWEEP act only on finite supply
        Map.entry("MCB_ROPESTAY", "1"), Map.entry("MCB_SAFEUNDO", "1"), Map.entry("MCB_CLIMBSWEEP", "1"),
        Map.entry("MCB_MINEFIX", "1"),
        // bridging experiment 2026-12-04 (/work/REPORT.md): build hanging cells outward from structure
        Map.entry("MCB_ATTACHFIRST", "1"), Map.entry("MCB_ATTACH_PEN", "1000"), Map.entry("MCB_ATTACH_MINH", "3"),
        // microint 2026-12-04 (/work/REPORT.md): client-only fall guard for hanging walkway pieces
        Map.entry("MCB_HANGGUARD", "1"),
        // owner 2026-12-04: gap jumps on by default (gaps worker: client env x0.958 ticks, fewer deaths; depot neutral)
        Map.entry("MCB_GAP", "1"),
        // deaths experiment 2026-12-05 (int2 /work/REPORT.md): client-only fall fixes, the worker's fl2 arm. They act only
        // where falls hurt (client sites). MCB_CATCH (a scaffolding block placed under a fall that would hurt) on by
        // measurement (int2 REPORT.md: client dev130 x3, real-client pauses 102 -> 53, passes 172 -> 175, ticks +3.6%)
        Map.entry("MCB_CATCH", "1"),
        Map.entry("MCB_SAFEPUSH", "1"), Map.entry("MCB_EDGEGUARD", "1"), Map.entry("MCB_NARROWGUARD", "1"),
        Map.entry("MCB_HANGBREAK", "1"), Map.entry("MCB_STEPSAFE", "1"), Map.entry("MCB_FOOTFIX", "1"),
        Map.entry("MCB_LEANFIX", "1"),
        // hugefix experiment 2026-12-05 (int2 /work/REPORT.md): supply upkeep. Each acts only with a finite supply
        // (Supplies.finiteSupply: client sites, the capped depot), so the singleplayer depot is unchanged. ROPEROOF,
        // FALLGUARD, FUTILE and STARVE stay off. The pillar worker's MCB_CLIMBH=12 is on, scoped by MCB_CLIMBH_SCOPE to a
        // finite supply without fall damage (the capped depot: helped there; lost builds on client sites)
        Map.entry("MCB_BOUND", "1"), Map.entry("MCB_BOUND_IDLE", "1"), Map.entry("MCB_DROPWATCH", "1"),
        Map.entry("MCB_QUARRY", "1"), Map.entry("MCB_UNDOPICK", "1"),
        Map.entry("MCB_CLIMBH", "12"), Map.entry("MCB_CLIMBH_SCOPE", "1"),
        // int2 2026-12-06 (client only): a clean-up break refused for fall damage marks that stand bad (TOPBAD_PLAIN: the way
        // to the next stance places nothing); the quarry walks
        // its planned way instead of heading straight for the cell (a fall to death)
        Map.entry("MCB_TOPBAD", "1"), Map.entry("MCB_TOPBAD_PLAIN", "1"),
        Map.entry("MCB_QUARRYWALK", "1"));

    /** (MCB_REPLAY) The names of the switches with a baked-in default. */
    public static java.util.Set<String> defaultNames() { return DEFAULTS.keySet(); }

    /** Like System.getenv, with the baked-in defaults; null = off. */
    public static String env(String name) {
        String v = System.getenv(name);
        if (v != null) return "off".equals(v) ? null : v;
        return STOCK ? null : DEFAULTS.get(name);
    }
}
