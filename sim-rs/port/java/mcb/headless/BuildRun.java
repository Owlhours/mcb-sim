package mcb.headless;

import mcb.bot.Builder;
import mcb.bot.Grid;
import mcb.build.Judge;
import mcb.build.Site;
import mcb.build.StateInfo;
import mcb.build.Target;
import mcb.env.BotClient;
import mcb.env.Depot;
import mcb.env.Env;
import mcb.schem.Schem;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.Blocks;

/** One build from start to verdict, in a fresh patch of the world. */
public final class BuildRun {
    /** 48 hours of game time at 20 ticks per second. */
    public static final long TICK_LIMIT = 48L * 3600 * 20;

    /** (scaffold experiment) ticks per activity + counters of the last run. */
    public static String lastActs = "";
    public static final class Outcome {
        public Judge.Result judge;
        /** The judge's decoration count (report only: Judge.decoration); null where the build did not run. */
        public Judge.Decoration decoration;
        public String status = "";
        public long ticks, placed, broken, skipped, trips, scaffoldLeft, scaffoldPlaced, replans, wallMs;
        public long targetBlocks;
        public String skipReasons = "", navStats = "", metrics = "";
        /** (cheat ladder) removed, looseOut, freed, freedUp, freedDown */
        public long[] ladder = new long[6];
        @Override public String toString() {
            return String.format("%s | %s | blocks=%d ticks=%d (%.1f t/block) placed=%d broken=%d skipped=%d trips=%d scaffold=%d left=%d replans=%d wall=%.1fs | %s",
                judge != null && judge.pass ? "PASS" : "FAIL", status, targetBlocks, ticks, targetBlocks == 0 ? 0 : (double) ticks / targetBlocks, placed, broken, skipped, trips,
                scaffoldPlaced, scaffoldLeft, replans, wallMs / 1000.0, judge);
        }
    }

    private static int nextX = 0;
    private static String setupDetail = "";

    /** (experiment-sites) Build-site corner: -Dsite=X,Z or MCB_SITE=X,Z; default 64,64 (unchanged). The bot's view
     *  angles are rounded from absolute coordinates, so each site is a different (deterministic) draw. */
    public static int[] siteXZ() {
        String v = System.getProperty("site", System.getenv("MCB_SITE"));
        if (v == null || v.isBlank()) return new int[] {64, 64};
        String[] p = v.trim().split(",");
        return new int[] {Integer.parseInt(p[0].trim()), Integer.parseInt(p[1].trim())};
    }

    private static mcb.env.ServerOracle oracle;
    /** (experiment onmove) the last run's Builder.profStr() */
    public static String lastProf = "";
    public static long wallLimitMs = 0;
    /** (cheat ladder) Temporary blocks / scaffolding put in the chests instead of the usual plenty; -1: the usual. */
    public static int looseSupply = -1, scaffoldingSupply = -1;
    /** (cheat ladder) Called with the bot's client and the site once the bot has joined, before it starts. */
    public static java.util.function.BiConsumer<BotClient, Site> onStart;
    /** (climb experiment) the builder of the run in progress, for the runner's drop accounting */
    public static Builder current;

    /** The rules oracle every run in this process shares (its tables are filled as items come up). */
    public static mcb.env.ServerOracle oracle(Env env) {
        if (oracle == null) oracle = new mcb.env.ServerOracle(env);
        return oracle;
    }

    public static Outcome run(Env env, Schem schem, long tickLimit, boolean verbose) {
        oracle(env);
        StateInfo.init();
        long t0 = System.currentTimeMillis();
        Outcome out = new Outcome();
        Target target = new Target(schem);
        out.targetBlocks = target.blocks;
        // every build uses the same site; it is wiped clean after each run
        int[] sxz = siteXZ(); int ox = sxz[0], oz = sxz[1];
        long ta = System.currentTimeMillis();
        // (hugefix: MCB_QUARRY) a capped depot (finite supply) digs ground for loose blocks: dirt first, wider ground margin
        int qm = mcb.bot.Sw.env("MCB_QUARRY") != null && looseSupply >= 0 ? Integer.parseInt(System.getenv().getOrDefault("MCB_QUARRY_MARGIN", "20")) : 0;
        Site.QUARRY_DIRT = qm > 0;
        Site site;
        try { site = new Site(target, ox, Depot.groundTop(env, ox, oz), oz); } finally { Site.QUARRY_DIRT = false; }
        long tb = System.currentTimeMillis();
        if (!Depot.fitsWorld(env, site)) { out.status = "too tall for the world"; out.judge = Judge.judge(target, new char[target.ids.length]); return out; }
        int scaffoldCount = (int) Math.min(64L * 54 * 20, 64 * 27 + target.blocks * 3 + 64L * target.sy * 2);
        int towerCount = (int) Math.min(64L * 54 * 20, 64 * 27 + target.blocks * 3 + 64L * target.sy * 8);
        if (looseSupply >= 0) scaffoldCount = looseSupply;
        if (scaffoldingSupply >= 0) towerCount = scaffoldingSupply;
        Depot.setUp(env, site, scaffoldCount, towerCount);
        int depotDepth0 = Site.ROW_GAP + site.depotRows * Site.ROW_PITCH + 2;
        int marginX0 = Math.max(Math.max(6, site.depotCols * 2 - target.sx + 4), qm);
        env.pinSite(ox - marginX0, oz - depotDepth0, ox + target.sx + marginX0, oz + target.sz + Math.max(6, qm), ox, oz - 2);
        long tc = System.currentTimeMillis();
        // MCB_SEED=k: the bot starts k blocks further along the front of the build. Nothing else changes, but the
        // whole run takes another course: the way to measure how much of a verdict is the build and how much is chance.
        int seed = System.getenv("MCB_SEED") == null ? 0 : Integer.parseInt(System.getenv("MCB_SEED"));
        BotClient client = env.join("Bot" + (ox / 64), ox + 0.5 + Math.floorMod(seed, Math.max(1, Math.min(target.sx, 12))), site.oy, oz - 2 + 0.5);
        long td = System.currentTimeMillis();
        setupDetail = "target=" + (ta - t0) + " site=" + (tb - ta) + " chests+pin=" + (tc - tb) + " join=" + (td - tc);
        DetRand.reset(env, client, seed);   // MCB_DETRAND: drops repeat (no-op otherwise)
        if (onStart != null) onStart.accept(client, site);
        client.collectPacketStats = verbose;
        for (int i = 0; i < 3; i++) client.tick();
        client.clearChanges();
        int depotDepth = Site.ROW_GAP + site.depotRows * Site.ROW_PITCH + 2;
        int marginX = Math.max(6, site.depotCols * 2 - target.sx + 4);
        // (hugefix: MCB_QUARRY) a wider margin of ground round the build to dig loose blocks from (qm above)
        marginX = Math.max(marginX, qm);
        int ground = Block.getId(Blocks.GRASS_BLOCK.defaultBlockState());
        int top = Math.min(8, env.level.getMaxY() - (site.oy + target.sy));
        Grid grid = new Grid(ox, site.oy, oz, target.sx, target.sy, target.sz, target.ids, marginX, depotDepth, Math.max(6, qm), top, ground);
        long tSetup = System.currentTimeMillis() - t0;
        // MCB_REPLAY: the trace writer watches the client and the planner from here on (nothing else changes)
        TraceWriter tw = null;
        if (TraceWriter.ON) { tw = new TraceWriter(env, client, site, target, grid); client.tap = tw; mcb.bot.Trace.sink = tw; mcb.bot.Trace.full = TraceWriter.FULL; }
        Builder b = new Builder(client, grid, site, oracle);
        current = b;
        b.maxTicks = tickLimit;
        b.wallLimitMs = wallLimitMs;
        b.verbose = verbose || System.getenv("MCB_VERBOSE") != null;
        try {
            b.run();
        } catch (RuntimeException e) {
            b.status = "crash: " + e;
            if (verbose) e.printStackTrace();
        }
        long tRun = System.currentTimeMillis() - t0 - tSetup;
        out.status = b.status;
        out.skipReasons = b.skipReasons.toString();
        out.navStats = b.navStats();
        lastProf = b.profStr();
        out.metrics = b.metrics();
        if (System.getenv("MCB_GAP_PROF") != null) System.out.println("PROF ticks=" + b.ticks + " use=" + b.tickUse + " moves=" + java.util.Arrays.toString(b.moveTicks) + " counts=" + java.util.Arrays.toString(b.moveCount) + " travel=" + b.travelTicks + "/" + b.travels);
        out.ticks = b.ticks; out.placed = b.placed; out.broken = b.broken; out.skipped = b.skippedCells; out.trips = b.trips;
        out.scaffoldLeft = b.scaffoldLeft(); out.scaffoldPlaced = b.scaffoldPlaced; out.replans = b.replans;
        if (System.getenv("MCB_MTRACE") != null) System.err.println("BRK " + b.BREAK_LOG + " placed=" + b.placed + " broken=" + b.broken + " misplaced=" + b.misplaced + " failedClicks=" + b.failedClicks);
        out.ladder = new long[] { b.scaffoldRemoved, b.looseOut, b.freed, b.freedUp, b.freedDown, b.scaffoldPeak };
        // (scaffold experiment) ticks per activity and the new behaviours' counters, for the row's last column
        { StringBuilder sb = new StringBuilder(); for (var e : b.tickUse.entrySet()) sb.append(e.getKey().replace(' ', '_').replace(':', '_')).append(':').append(e.getValue()).append(','); sb.append(b.scafCounters()); lastActs = sb.toString(); }
        out.navStats += " busy[" + env.busyReport() + "] ticks full/idle=" + env.fullTicks + "/" + env.idleTicks + " hopperSkip/scans=" + env.hopperSkipTicks + "/" + env.hopperScans + " loadedChunks=" + env.level.getChunkSource().getLoadedChunksCount() + " entities=" + com.google.common.collect.Iterables.size(env.level.getAllEntities());
        if (tw != null) try { tw.botDone(b, out); } catch (Throwable e) { tw = tw.drop("botDone", e); }
        for (int i = 0; i < 5; i++) { env.tickServer(); if (tw != null) try { tw.settleTick(); } catch (Throwable e) { tw = tw.drop("settleTick", e); } }
        char[] snap = site.snapshot(mcb.mc.Convert.view(env.level));
        mcb.mc.GameSurvival surv = new mcb.mc.GameSurvival(env.level);
        out.judge = Judge.judge(target, snap, surv);
        if (tw != null) try { tw.judged(out.judge, snap, surv); } catch (Throwable e) { tw = tw.drop("judged", e); }
        if (tw != null) {
            if (TraceWriter.deferWrite) TraceWriter.pending = tw;
            else try { tw.write(null, null, new java.util.HashMap<>(java.util.Map.of("runner", "BuildRun"))); } catch (Throwable e) { TraceWriter.failed("trace not written", e); }
        }
        out.decoration = Judge.decoration(target, snap, surv);
        if (verbose) System.out.println("PACKETS " + client.packetStats + " tracked=" + env.level.getChunkSource().chunkMap.isChunkTracked(client.player, (ox + 4) >> 4, 0));
        if (verbose) {
            // where the bot's picture of the world and the world disagree
            int diff = 0;
            net.minecraft.core.BlockPos.MutableBlockPos p = new net.minecraft.core.BlockPos.MutableBlockPos();
            for (int i = 0; i < grid.cur.length && diff < 12; i++) {
                int x = grid.xOf(i), y = grid.yOf(i), z = grid.zOf(i);
                if (y < grid.oy) continue;
                int w = Block.getId(env.level.getBlockState(p.set(x, y, z)));
                if (StateInfo.air[w]) w = 0;
                if (w != grid.cur[i] && !(StateInfo.block[w] == StateInfo.block[StateInfo.defaultState("chest")])) { diff++; System.out.println("MIRROR MISMATCH at " + (x - ox) + "," + (y - site.oy) + "," + (z - oz) + " world=" + StateInfo.name(w) + " bot=" + StateInfo.name(grid.cur[i])); }
            }
        }
        env.server.getPlayerList().remove(client.player);
        long wiped = env.wipe(grid.x0, site.oy, grid.z0, grid.x0 + grid.nx - 1, site.oy + grid.ny, grid.z0 + grid.nz - 1);
        for (int i = 0; i < 3; i++) env.tickServer();
        env.unpinSite();
        out.navStats += " wiped=" + wiped;
        out.wallMs = System.currentTimeMillis() - t0;
        out.navStats += " [" + setupDetail + "] setupMs=" + tSetup + " runMs=" + tRun + " totalMs=" + out.wallMs;
        return out;
    }
}
