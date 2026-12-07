package mcb.ladder;

import java.nio.file.Files;
import java.nio.file.Path;
import java.util.HashMap;
import java.util.Map;
import mcb.env.Env;
import mcb.schem.Schem;

/** (int3) The survival env for the Ladder runner (compiled only for checkouts that have mcb.headless.SurvivalRun):
 *  one build per JVM (each build boots its own world); SurvivalRun's columns after the usual 33. */
public final class LadderSurv {
    private LadderSurv() { }
    public static Env boot(Path universe, long wseed) throws Exception { return Env.bootSurvival(universe, wseed); }
    public static String run(Env env, String h, Schem s, int seed, String rung, long wseed, Path out, long wallSec) throws Exception {
        mcb.headless.SurvivalRun.wallDeadline = System.currentTimeMillis() + wallSec * 1000L;
        mcb.headless.SurvivalRun.Outcome o = mcb.headless.SurvivalRun.run(env, s, h, wseed);
        if (!Files.exists(out) || Files.size(out) == 0) Files.writeString(out, Ladder.HEADER + "\t" + String.join("\t", o.cols.keySet()) + "\n");
        StringBuilder b = new StringBuilder(Ladder.row(h, seed, rung, "survival", o.judge.pass, o.status, o.targetBlocks, o.judge, o.ticks, o.ladder, o.placed, o.broken, o.scaffoldPlaced, o.scaffoldLeft, 0, 0, o.trips, o.wallMs, o.skips));
        for (String v : o.cols.values()) b.append('\t').append(String.valueOf(v).replace('\t', ' ').replace('\n', ' '));
        return b.toString();
    }
    public static Map<String, Object> takeMeta() {
        Map<String, Object> m = mcb.headless.TraceWriter.pendingMeta == null ? new HashMap<>() : new HashMap<>(mcb.headless.TraceWriter.pendingMeta);
        mcb.headless.TraceWriter.pendingMeta = null;
        return m;
    }
}
