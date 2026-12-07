package mcb.bot;

import java.io.IOException;
import java.io.PrintWriter;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.Paths;
import java.util.LinkedHashMap;
import java.util.Map;

/**
 * (huge experiment) Checkpoints by deterministic replay, ported from mcsim's ckpt.rs (mcb-sim 8a91c24 / 8e1ff27).
 * No bot decision reads anything here, except through {@link #armed} / {@link #cand}.
 *
 * A checkpoint is not a memory image: the bot's "where am I in the plan" state is the Java call stack (run ->
 * mainLoop -> attempt -> route -> tick), which cannot be written to a file. The harness is deterministic per build
 * site (the depot always; the capped / client envs once drops are seeded: MCB_DETRAND, see mcb.ladder.Ladder), so a
 * checkpoint file holds what is needed to reach tick T again exactly - the build, the site, the switches, T, and a
 * 64-bit fingerprint of the state at T (bot counters, body, inventory, the bot's picture of every grid cell, the
 * world's own counters such as item entities on the ground). Resuming = replaying 0..T, checking the fingerprint,
 * and from T on {@link #armed} is true: experimental switches read through {@link #cand} / {@link #armed} act
 * only from T, so the run up to T is the base run and every candidate branches at T.
 *
 * Variables (all optional):
 *   MCB_TIMELINE=file   a TSV row every MCB_TL_EVERY (=2000) ticks: progress, supply, phase, fingerprint
 *   MCB_CKPT_AT=T       write the checkpoint record at tick T to MCB_CKPT_SAVE (=file); with MCB_CKPT_STOP the run
 *                       stops there ("ckpt stop")
 *   MCB_RESUME=file     read a record: arm from its tick, check the fingerprint there (CKPT OK / CKPT MISMATCH on
 *                       stderr and in {@link #verdict})
 *   MCB_FROM_TICK=T     arm from T without a file
 */
public final class Ckpt {
    private Ckpt() { }

    public static long fromTick = parse(System.getenv("MCB_FROM_TICK"), 0);
    static final long EVERY = parse(System.getenv("MCB_TL_EVERY"), 2000);
    static final String TIMELINE = System.getenv("MCB_TIMELINE");
    static long saveAt = parse(System.getenv("MCB_CKPT_AT"), -1);
    static final String SAVE = System.getenv("MCB_CKPT_SAVE");
    static final boolean STOP = System.getenv("MCB_CKPT_STOP") != null;
    static long checkAt = -1, wantFp;
    /** "" / "ok@T" / "MISMATCH@T" (resume), "saved@T". */
    public static String verdict = "";
    /** The bot's activity and cell, for the runner's on-demand lost-item log (MCB_LOSTLOG). */
    public static volatile String act = ""; public static volatile int botX, botY, botZ; public static volatile long botTick;
    /** Set by the runner: a fingerprint of world state the bot does not hold (item entities, level random ...). */
    public static java.util.function.LongSupplier worldFp = () -> 0L;
    /** Set by the runner: extra timeline columns (name=value;...), e.g. drops lying / lost so far. */
    public static java.util.function.Supplier<String> worldCols = () -> "";
    /** Set by the runner: called once at {@link #fromTick} (branch actions: supply, cheats ...). */
    public static Runnable onArm;
    /** Run metadata for the record (set by the runner). */
    public static final Map<String, String> meta = new LinkedHashMap<>();

    static {
        String r = System.getenv("MCB_RESUME");
        if (r != null) {
            try {
                for (String l : Files.readAllLines(Paths.get(r))) {
                    String[] kv = l.split("=", 2);
                    if (kv.length < 2) continue;
                    if (kv[0].equals("tick")) { checkAt = Long.parseLong(kv[1].trim()); fromTick = checkAt; }
                    if (kv[0].equals("fp")) wantFp = Long.parseUnsignedLong(kv[1].trim(), 16);
                }
            } catch (IOException e) { throw new IllegalStateException("MCB_RESUME " + r + ": " + e); }
        }
    }

    static long parse(String s, long d) { return s == null || s.isBlank() ? d : Long.parseLong(s.trim()); }

    /** For experimental switches: true from the checkpoint tick on (always, without a checkpoint). */
    public static boolean armed(long ticks) { return ticks >= fromTick; }
    /** A candidate switch: set (Sw.env, so baked-in defaults count) AND armed. */
    public static boolean cand(String name, long ticks) { return armed(ticks) && Sw.env(name) != null; }

    /** MCB_SCAFDUMP=file MCB_SCAFDUMP_EVERY=n: every n ticks, one line per standing temporary block (tick, x, y, z
     *  relative to the build origin, state, in the build box, target cell, in the current rope, column top). */
    static final String SCAFDUMP = System.getenv("MCB_SCAFDUMP");
    static final long SCAFDUMP_EVERY = parse(System.getenv("MCB_SCAFDUMP_EVERY"), 100000);
    private static PrintWriter sd;

    /** MCB_CURDUMP=file MCB_CURDUMP_AT=T: the bot's picture of the grid (every non-air cell) and its body at tick T. */
    static final String CURDUMP = System.getenv("MCB_CURDUMP");
    static final long CURDUMP_AT = parse(System.getenv("MCB_CURDUMP_AT"), -1);
    static boolean curDumped;
    static void curDump(Builder b) {
        try (PrintWriter w = new PrintWriter(Files.newBufferedWriter(Paths.get(CURDUMP)))) {
            w.println("tick " + b.ticks + " pos " + b.c.x() + " " + b.c.y() + " " + b.c.z() + " yaw " + b.c.yaw() + " pitch " + b.c.pitch() + " ground " + b.c.onGround() + " slot " + b.c.selectedSlot());
            for (int i = 0; i < 36; i++) { var s = b.c.inventorySlot(i); if (!s.isEmpty()) w.println("inv " + i + " " + s.getItem() + " " + s.getCount()); }
            Grid g = b.g;
            for (int i = 0; i < g.cur.length; i++) if (g.cur[i] != 0) w.println((g.xOf(i) - g.ox) + " " + (g.yOf(i) - g.oy) + " " + (g.zOf(i) - g.oz) + " " + mcb.build.StateInfo.name(g.cur[i]));
        } catch (IOException e) { throw new IllegalStateException(e); }
    }

    /** MCB_VERBOSE_FROM=T1 MCB_VERBOSE_TO=T2: the planner's log only between those ticks. */
    static final long VERB_FROM = parse(System.getenv("MCB_VERBOSE_FROM"), -1), VERB_TO = parse(System.getenv("MCB_VERBOSE_TO"), Long.MAX_VALUE);

    static boolean active() { return TIMELINE != null || saveAt >= 0 || checkAt >= 0 || onArm != null || SCAFDUMP != null || CURDUMP != null || VERB_FROM >= 0; }

    static void scafDump(Builder b) {
        try {
            if (sd == null) { sd = new PrintWriter(Files.newBufferedWriter(Paths.get(SCAFDUMP))); sd.println("tick\tx\ty\tz\tstate\tinBox\ttarget\tinRope\tbx\tby\tbz"); }
            it.unimi.dsi.fastutil.ints.IntOpenHashSet ropeCells = new it.unimi.dsi.fastutil.ints.IntOpenHashSet();
            for (int[] r : b.rope) ropeCells.add(r[7]);
            Grid g = b.g;
            for (int i : b.scaffold) {
                int x = g.xOf(i), y = g.yOf(i), z = g.zOf(i);
                sd.println(b.ticks + "\t" + (x - g.ox) + "\t" + (y - g.oy) + "\t" + (z - g.oz) + "\t" + mcb.build.StateInfo.name(g.cur[i]) + "\t" + (g.inBox(x, y, z) ? 1 : 0)
                    + "\t" + (g.tgt[i] != 0 ? 1 : 0) + "\t" + (ropeCells.contains(i) ? 1 : 0) + "\t" + (b.cx() - g.ox) + "\t" + (b.cy() - g.oy) + "\t" + (b.cz() - g.oz));
            }
            sd.flush();
        } catch (IOException e) { throw new IllegalStateException(e); }
    }

    private static PrintWriter tl;
    private static boolean armedDone, saved, checked;
    static String lastRow = "";

    /** A new run starts (the static state of the previous one, in a multi-build process, is reset). */
    public static void reset() { if (tl != null) tl.close(); tl = null; if (sd != null) sd.close(); sd = null; armedDone = false; saved = false; checked = false; verdict = ""; }

    /** Called from BuildState.tick() after the tick counter moved. */
    static void tick(Builder b) {
        long t = b.ticks;
        if (!armedDone && t >= fromTick && fromTick > 0) { armedDone = true; if (onArm != null) onArm.run(); }
        if (VERB_FROM >= 0) { boolean v = t >= VERB_FROM && t < VERB_TO; if (b.verbose != v) b.verbose = v; }
        if (SCAFDUMP != null && t % SCAFDUMP_EVERY == 0) scafDump(b);
        if (CURDUMP_AT >= 0 && t >= CURDUMP_AT && !curDumped) { curDumped = true; curDump(b); }
        boolean tlNow = TIMELINE != null && t % EVERY == 0;
        boolean save = saveAt >= 0 && t >= saveAt && !saved, check = checkAt >= 0 && t >= checkAt && !checked;
        if (save) saved = true;
        if (check) checked = true;
        if (!tlNow && !save && !check) return;
        long[] done = new long[3];
        long fp = fingerprint(b, done);
        if (tlNow) {
            try {
                if (tl == null) {
                    tl = new PrintWriter(Files.newBufferedWriter(Paths.get(TIMELINE)));
                    tl.println("# " + meta + " target=" + done[1]);
                    tl.println("tick\tphase\tact\tplaced\tdone\tskipped\tputOff\tputOffNeed\tscaffold\tscafPlaced\tscafRemoved\ttrips\tlooseC\ttowerC\tlooseD\ttowerD\tropeUndone\tbroken\tx\ty\tz\tworld\tfp\tuse");
                }
                tl.println(t + "\t" + (b.mainDone ? 'D' : 'M') + "\t" + b.activity + "\t" + b.placed + "\t" + done[0] + "\t" + b.skippedCells + "\t" + b.deferred.size() + "\t" + done[2]
                    + "\t" + b.scaffold.size() + "\t" + b.scaffoldPlaced + "\t" + b.scaffoldRemoved + "\t" + b.trips + "\t" + b.looseCarried() + "\t" + b.count(b.towerItem)
                    + "\t" + b.inDepot(b.scaffoldItem) + "\t" + b.inDepot(b.towerItem) + "\t" + b.ropeUndone + "\t" + b.broken
                    + "\t" + (b.cx() - b.g.ox) + "\t" + (b.cy() - b.g.oy) + "\t" + (b.cz() - b.g.oz) + "\t" + worldCols.get() + "\t" + Long.toHexString(fp) + "\t" + use(b));
                if (t % (EVERY * 50) == 0) tl.flush();
            } catch (IOException e) { throw new IllegalStateException(e); }
        }
        if (save) {
            StringBuilder s = new StringBuilder();
            for (var e : meta.entrySet()) s.append(e.getKey()).append('=').append(e.getValue()).append('\n');
            s.append("tick=").append(t).append('\n').append("fp=").append(Long.toHexString(fp)).append('\n')
             .append("placed=").append(b.placed).append('\n').append("done=").append(done[0]).append('\n')
             .append("scaffold=").append(b.scaffold.size()).append('\n').append("pos=").append(b.c.x()).append(',').append(b.c.y()).append(',').append(b.c.z()).append('\n')
             .append("world=").append(worldCols.get()).append('\n');
            try { Files.writeString(Paths.get(SAVE == null ? "ckpt.txt" : SAVE), s.toString()); } catch (IOException e) { throw new IllegalStateException(e); }
            verdict = "saved@" + t;
            System.err.println("CKPT saved tick=" + t + " fp=" + Long.toHexString(fp));
            if (STOP) throw new Body.OutOfTime();
        }
        if (check) {
            boolean ok = fp == wantFp;
            verdict = (ok ? "ok@" : "MISMATCH@") + t;
            System.err.println("CKPT " + (ok ? "OK" : "MISMATCH") + " tick=" + t + " fp=" + Long.toHexString(fp) + " want=" + Long.toHexString(wantFp));
        }
    }

    static String use(Builder b) {
        StringBuilder u = new StringBuilder();
        for (String k : new String[] {"travel", "travel_restock", "in_restock", "tower", "pillar", "place", "undo", "unscaffold", "cleanup", "quarry", "bound"}) u.append(k).append('=').append(b.tickUse.getOrDefault(k, 0L)).append(';');
        return u.toString();
    }

    public static void close() { if (tl != null) { tl.flush(); tl.close(); tl = null; } }

    static long mix(long h, long v) { return Long.rotateLeft((h ^ v) * 0x100000001b3L, 29) ^ (v >>> 7); }

    /** done[0] = target cells that stand as wanted (bot's picture), done[1] = target cells, done[2] = put-off cells
     *  that still need a block. */
    static long fingerprint(Builder b, long[] done) {
        long h = 0xcbf29ce484222325L;
        Grid g = b.g;
        long d = 0, n = 0;
        for (int i = 0; i < g.cur.length; i++) {
            h = mix(h, g.cur[i]);
            int t = g.tgt[i];
            if (t != 0 && !mcb.build.StateInfo.secondary[t]) { n++; if (b.matches(g.cur[i], t)) d++; }
        }
        long pn = 0;
        for (int c : b.deferred) if (b.needs(c)) pn++;
        done[0] = d; done[1] = n; done[2] = pn;
        long[] vs = { b.ticks, b.placed, b.broken, b.skippedCells, b.trips, b.scaffold.size(), b.deferred.size(), b.scaffoldPlaced,
            Double.doubleToLongBits(b.c.x()), Double.doubleToLongBits(b.c.y()), Double.doubleToLongBits(b.c.z()),
            Float.floatToIntBits(b.c.yaw()), Float.floatToIntBits(b.c.pitch()), Float.floatToIntBits(b.c.health()), b.c.onGround() ? 1 : 0,
            b.c.selectedSlot(), worldFp.getAsLong() };
        for (long v : vs) h = mix(h, v);
        for (int i = 0; i < 36; i++) { var s = b.c.inventorySlot(i); h = mix(h, s.isEmpty() ? 0 : ((long) s.getItem() << 8) | s.getCount()); }
        for (mcb.build.Site.Stock st : b.stock) h = mix(h, st.count);
        return h;
    }
}
