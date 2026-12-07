package mcb.ladder;

import java.io.PrintWriter;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.Paths;
import java.nio.file.StandardOpenOption;
import java.util.*;
import mcb.bot.Cheat;
import mcb.corpus.BuildIndex;
import mcb.env.BotClient;
import mcb.env.Env;
import mcb.headless.BuildRun;
import mcb.headless.ClientRun;
import mcb.run.Work;
import mcb.schem.Schem;
import net.minecraft.world.entity.Entity;
import net.minecraft.world.entity.item.ItemEntity;

/**
 * One process = one rung (MCB_CHEAT) and one seed (MCB_SEED) over a list of builds; ONE ROW PER RUN, appended to the
 * output file (nothing else is kept).
 *   Ladder depot|client <list> <out.tsv> <rung-name> [wallSec=1800] [client: loose=256 scaffolding=64 via -D]
 * depot  = the singleplayer-mod site (plentiful supply chests, drops off): where the old ladder ran.
 * client = the client-mod site: registered chests with a fixed temporary-block supply (-Dloose=, -Dscaf=), fall damage,
 *          block drops ON (items despawn after 6000 ticks). scaf-infinite / scaf-nodespawn / scaf-return act here.
 */
public final class Ladder {
    public static final String HEADER = String.join("\t", "build", "seed", "rung", "env", "pass", "status", "blocks", "missing", "wrong", "leftover",
        "ticks_real", "ticks_billed", "ticks_per_block", "placed", "broken", "scaf_placed", "scaf_removed", "scaf_left", "loose_out",
        "freed_up", "freed_down", "air_scaf", "air_target", "sight", "drops_lost", "drops_taken", "trips", "wall_ms", "sections", "failed_sections", "bad_head", "skips", "scaf_peak");

    @SuppressWarnings("unchecked")
    public static void main(String[] a) throws Exception {
        String mode = a[0];
        Path list = Paths.get(a[1]), out = Paths.get(a[2]);
        String rung = a[3];
        long wallSec = a.length > 4 ? Long.parseLong(a[4]) : 1800;
        int seed = System.getenv("MCB_SEED") == null ? 0 : Integer.parseInt(System.getenv("MCB_SEED"));
        boolean client = mode.equals("client");
        Set<String> done = new HashSet<>();
        if (Files.exists(out)) for (String l : Files.readAllLines(out)) done.add(l.split("\t", 2)[0]);
        List<String> todo = new ArrayList<>();
        for (String l : Files.readAllLines(list)) { String h = l.trim().split("\\s+")[0]; if (!h.isEmpty() && !done.contains(h) && !h.startsWith("#")) todo.add(h); }
        if (todo.isEmpty()) { System.out.println("nothing to do"); System.exit(3); }
        boolean multi = mode.equals("multi");
        if (!Files.exists(out) && !mode.equals("survival")) Files.writeString(out, (multi ? MHEADER : mode.equals("client") ? HEADER + "\tdied\tacts" : HEADER) + "\n");
        if (multi) BuildRun.wallLimitMs = wallSec * 1000L;
        if (!client) BuildRun.wallLimitMs = wallSec * 1000L;  // (cap: as depot)
        final long[] start = {0};
        final String[] cur = {""};
        Thread guard = new Thread(() -> {
            while (true) {
                try { Thread.sleep(5000); } catch (InterruptedException e) { return; }
                long s0 = start[0];
                if (s0 != 0 && System.currentTimeMillis() - s0 > wallSec * 1000L + Math.max(180000, wallSec * 250L)) {
                    try { Files.writeString(out, cur[0] + "\t" + seed + "\t" + rung + "\t" + mode + "\tHUNG\twall guard\n", StandardOpenOption.APPEND); } catch (Exception e) { }
                    Runtime.getRuntime().halt(4);
                }
            }
        }, "guard");
        guard.setDaemon(true); guard.start();
        boolean surv = mode.equals("survival");
        // (int3) MCB_REPLAY: the trace is written after the row is known (finishPending), with the row in its header
        mcb.headless.TraceWriter.deferWrite = mcb.headless.TraceWriter.ON;
        long wseed = System.getenv("MCB_WSEED") != null ? Long.parseLong(System.getenv("MCB_WSEED")) : 1000L + seed;
        Env env = surv ? (Env) Class.forName("mcb.ladder.LadderSurv").getMethod("boot", Path.class, long.class).invoke(null, Work.tmp("universe-" + ProcessHandle.current().pid()), wseed)
            : Env.boot(Work.tmp("universe-" + ProcessHandle.current().pid()));
        Path corpus = Work.corpus();
        if (mode.equals("cap")) { env.setBlockDrops(true); BuildRun.wallLimitMs = wallSec * 1000L; }
        if (client) {
            ClientRun.looseSupply = Integer.getInteger("loose", 256);
            ClientRun.scaffoldingSupply = Integer.getInteger("scaf", 64);
            if (Cheat.ON.contains("scaf-infinite")) { ClientRun.looseSupply = 64 * 54 * 20; ClientRun.scaffoldingSupply = 64 * 54 * 20; }
            env.setBlockDrops(true);
        }
        int n = 0;
        long t0 = System.currentTimeMillis();
        for (String h : todo) {
            if (n >= Integer.getInteger("maxBuilds", 1000000)) break;
            n++;
            cur[0] = h; start[0] = System.currentTimeMillis();
            Cheat.airScaf = Cheat.airTarget = Cheat.sightClicks = 0;
            String row;
            try {
                Schem s = Schem.load(BuildIndex.cacheFile(corpus, h));
                if (surv) row = (String) Class.forName("mcb.ladder.LadderSurv").getMethod("run", Env.class, String.class, Schem.class, int.class, String.class, long.class, Path.class, long.class).invoke(null, env, h, s, seed, rung, wseed, out, wallSec);
                else row = multi ? runMulti(env, h, s, seed, rung) : client ? runClient(env, h, s, seed, rung, wallSec) : mode.equals("cap") ? runCap(env, h, s, seed, rung, wallSec) : runDepot(env, h, s, seed, rung);
            } catch (Throwable e) {
                row = h + "\t" + seed + "\t" + rung + "\t" + mode + "\tCRASH\t" + String.valueOf(e).replace('\t', ' ').replace('\n', ' ');
                if (e instanceof OutOfMemoryError) { Files.writeString(out, row + "\n", StandardOpenOption.APPEND); System.exit(2); }
            }
            start[0] = 0;
            if (!Files.exists(out)) Files.writeString(out, HEADER + "\n");   // (survival: a crash before the first row)
            Files.writeString(out, row + "\n", StandardOpenOption.APPEND);
            if (mcb.headless.TraceWriter.ON) {
                String hdr = Files.readAllLines(out).get(0);
                Map<String, Object> meta = new HashMap<>();
                if (surv) meta.putAll((Map<String, Object>) Class.forName("mcb.ladder.LadderSurv").getMethod("takeMeta").invoke(null));
                meta.put("runner", surv ? "SurvivalRun" : client ? "ClientRun" : "BuildRun");
                meta.put("env", mode); meta.put("loose", Integer.getInteger("loose", 256)); meta.put("scaf", Integer.getInteger("scaf", 64));
                meta.putIfAbsent("build", h); meta.putIfAbsent("seed", seed); meta.put("rung", rung); meta.put("list", list.getFileName().toString());
                mcb.headless.TraceWriter.finishPending(hdr, row, meta);
            }
        }
        System.exit(0);
    }

    static final String MHEADER = String.join("\t", "build", "seed", "rung", "bots", "split", "pass", "status", "blocks", "missing", "wrong", "leftover",
        "ticks", "bot_ticks", "bot_cells", "bot_placed", "placed", "broken", "scaf_placed", "trips", "skipped", "wall_ms", "sections", "failed_sections", "bad_head", "skips", "steals", "stolen", "solo_repairs", "main_ticks", "build_ticks", "opts", "strays", "partner_temp", "adopted", "bot_built", "repair_ticks", "solo_repair_ticks", "wait_ticks", "split_repairs", "stacks_moved", "split_cells", "helps", "helped", "help_ticks", "last_tail", "shares", "shared_cells", "share_ticks", "eg");

    static String runMulti(Env env, String h, Schem s, int seed, String rung) throws Exception {
        int n = Integer.getInteger("bots", 2);
        String split = System.getProperty("split", "slab");
        int band = Integer.getInteger("band", 4);
        mcb.headless.MultiRun.Outcome o = mcb.headless.MultiRun.run(env, s, n, split, band, BuildRun.TICK_LIMIT);
        mcb.build.Judge.Result j = o.judge;
        java.util.function.Function<long[], String> jn = a -> a == null ? "" : Arrays.stream(a).mapToObj(Long::toString).reduce((x, y) -> x + "," + y).orElse("");
        return String.join("\t", h, "" + seed, rung, "" + n, split, j.pass ? "1" : "0", o.status, "" + o.targetBlocks, "" + j.missing, "" + j.wrong, "" + j.leftover,
            "" + o.ticks, jn.apply(o.botTicks), jn.apply(o.botCells), jn.apply(o.botPlaced), "" + o.placed, "" + o.broken, "" + o.scaffoldPlaced, "" + o.trips, "" + o.skipped,
            "" + o.wallMs, "" + j.sections, "" + j.failedSections, bad(j), o.skipReasons.replace('\t', ' ').replace('\n', ' '), "" + o.steals, "" + o.stolenCells, "" + o.soloRepairs, "" + o.mainTicks, "" + o.buildTicks, System.getProperty("opts", ""), "" + o.strays, "" + o.partnerTemp, "" + o.adopted, jn.apply(o.botBuilt), "" + o.repairTicks, "" + o.soloRepairTicks, "" + o.waitTicks, "" + o.splitRepairs, "" + o.stacksMoved, "" + o.splitCells, "" + o.helps, "" + o.helped, "" + o.helpTicks, o.lastTail.replace('\t', ' '), "" + o.shares, "" + o.sharedCells, "" + o.shareTicks, o.eg.replace('\t', ' '));
    }

    static String bad(mcb.build.Judge.Result j) {
        StringBuilder b = new StringBuilder();
        j.badByBlock.entrySet().stream().sorted((x, y) -> y.getValue() - x.getValue()).limit(3).forEach(e -> b.append(e.getKey()).append('=').append(e.getValue()).append(';'));
        return b.toString();
    }

    public static String row(String h, int seed, String rung, String env, boolean pass, String status, long blocks, mcb.build.Judge.Result j, long ticks, long[] l,
                      long placed, long broken, long scafPlaced, long scafLeft, long lost, long taken, long trips, long wall, String skips) {
        long billed = ticks - l[2];
        return String.join("\t", h, "" + seed, rung, env, pass ? "1" : "0", status, "" + blocks, "" + j.missing, "" + j.wrong, "" + j.leftover,
            "" + ticks, "" + billed, String.format("%.2f", blocks == 0 ? 0 : (double) billed / blocks), "" + placed, "" + broken, "" + scafPlaced, "" + l[0], "" + scafLeft, "" + l[1],
            "" + l[3], "" + l[4], "" + Cheat.airScaf, "" + Cheat.airTarget, "" + Cheat.sightClicks, "" + lost, "" + taken, "" + trips, "" + wall, "" + j.sections, "" + j.failedSections, bad(j), skips.replace('\t', ' ').replace('\n', ' '), "" + l[5]);
    }

    static String runDepot(Env env, String h, Schem s, int seed, String rung) {
        BuildRun.Outcome o = BuildRun.run(env, s, BuildRun.TICK_LIMIT, false);
        return row(h, seed, rung, "depot", o.judge.pass, o.status, o.targetBlocks, o.judge, o.ticks, o.ladder, o.placed, o.broken, o.scaffoldPlaced, o.scaffoldLeft, 0, 0, o.trips, o.wallMs, o.skipReasons);
    }

    // ---- client site: drops on, temporary-block drops tracked
    static long lost, taken;

    static void installDrops(Env env, BotClient bc, net.minecraft.world.item.Item looseItem, long t0, long wallSec, boolean noDespawn, boolean ret) {
        Map<Integer, Integer> lastAge = new HashMap<>();
        bc.afterTick = () -> {
            if (System.currentTimeMillis() - t0 > wallSec * 1000L) throw new IllegalStateException("wall limit");
            Set<Integer> seen = new HashSet<>();
            for (Entity e : env.level.getAllEntities()) {
                if (!(e instanceof ItemEntity ie)) continue;
                net.minecraft.world.item.Item it = ie.getItem().getItem();
                if (!(it == looseItem || it == net.minecraft.world.item.Items.SCAFFOLDING)) continue;
                if (ret) { bc.player.getInventory().add(ie.getItem().copy()); ie.discard(); taken++; continue; }
                if (noDespawn) ie.setUnlimitedLifetime();
                seen.add(ie.getId());
                lastAge.put(ie.getId(), ie.getAge());
            }
            if (lastAge.size() > seen.size()) {
                Iterator<Map.Entry<Integer, Integer>> it = lastAge.entrySet().iterator();
                while (it.hasNext()) { var en = it.next(); if (!seen.contains(en.getKey())) { if (en.getValue() >= 5900) lost++; it.remove(); } }
            }
        };
    }

    /** depot site, but the temporary-block supply is capped (-Dloose, -Dscaf) and block drops are ON. */
    static String runCap(Env env, String h, Schem s, int seed, String rung, long wallSec) {
        lost = 0; taken = 0;
        boolean noDespawn = Cheat.ON.contains("scaf-nodespawn"), ret = Cheat.ON.contains("scaf-return");
        long t0 = System.currentTimeMillis();
        boolean inf = Cheat.ON.contains("scaf-infinite");
        BuildRun.looseSupply = inf ? -1 : Integer.getInteger("loose", 256);
        BuildRun.scaffoldingSupply = inf ? -1 : Integer.getInteger("scaf", 64);
        BuildRun.onStart = (bc, site) -> installDrops(env, bc, mcb.mc.BlockFacts.item(site.scaffoldItem), t0, wallSec, noDespawn, ret);
        BuildRun.Outcome o;
        try { o = BuildRun.run(env, s, BuildRun.TICK_LIMIT, false); } finally { BuildRun.onStart = null; }
        return row(h, seed, rung, "cap", o.judge.pass, o.status, o.targetBlocks, o.judge, o.ticks, o.ladder, o.placed, o.broken, o.scaffoldPlaced, o.scaffoldLeft, lost, taken, o.trips, o.wallMs, o.skipReasons);
    }

    static String runClient(Env env, String h, Schem s, int seed, String rung, long wallSec) {
        lost = 0; taken = 0;
        boolean noDespawn = Cheat.ON.contains("scaf-nodespawn"), ret = Cheat.ON.contains("scaf-return");
        long t0 = System.currentTimeMillis();
        ClientRun.beforeSurvey = (bc, builder) -> {
            net.minecraft.world.item.Item looseItem = mcb.mc.BlockFacts.item(mcb.bot.ModView.looseItem(builder));
            Map<Integer, Integer> lastAge = new HashMap<>();
            bc.afterTick = () -> {
                if (System.currentTimeMillis() - t0 > wallSec * 1000L) throw new IllegalStateException("wall limit");
                Set<Integer> seen = new HashSet<>();
                for (Entity e : env.level.getAllEntities()) {
                    if (!(e instanceof ItemEntity ie)) continue;
                    net.minecraft.world.item.Item it = ie.getItem().getItem();
                    boolean temp = it == looseItem || it == net.minecraft.world.item.Items.SCAFFOLDING || it == net.minecraft.world.item.Items.DIRT || it == net.minecraft.world.item.Items.COBBLESTONE || it == net.minecraft.world.item.Items.MOSS_BLOCK;
                    if (!temp) continue;
                    if (ret) { bc.player.getInventory().add(ie.getItem().copy()); ie.discard(); taken++; continue; }
                    if (noDespawn) ie.setUnlimitedLifetime();
                    seen.add(ie.getId());
                    lastAge.put(ie.getId(), ie.getAge());
                }
                if (lastAge.size() > seen.size()) {
                    Iterator<Map.Entry<Integer, Integer>> it = lastAge.entrySet().iterator();
                    while (it.hasNext()) { var en = it.next(); if (!seen.contains(en.getKey())) { if (en.getValue() >= 5900) lost++; it.remove(); } }
                }
            };
        };
        ClientRun.Outcome o;
        try { o = ClientRun.run(env, s); } finally { ClientRun.beforeSurvey = null; }
        return row(h, seed, rung, "client", o.judge.pass && !o.died, o.status, o.targetBlocks, o.judge, o.ticks, o.ladder, o.placed, o.broken, o.scaffoldPlaced, o.scaffoldLeft, lost, taken, o.trips, System.currentTimeMillis() - t0, o.skips)
            + "\t" + (o.died ? 1 : 0) + "\t" + String.valueOf(BuildRun.lastActs).replace('\t', ' ').replace('\n', ' ');
    }
}
