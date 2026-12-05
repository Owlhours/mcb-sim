package mcb.run;

import java.io.*;
import mcb.env.Env;
import net.minecraft.core.BlockPos;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.world.item.ItemStack;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.storage.loot.LootParams;
import net.minecraft.world.level.storage.loot.parameters.LootContextParams;
import net.minecraft.world.phys.Vec3;

/**
 * DumpDrops <out.tsv>: what each block state drops when a player breaks it by hand (empty hand), for the simulator's
 * capped env (block drops on). Columns: state id, needs a tool (then nothing drops by hand), drops (item:count,...),
 * random (1 when three draws with different level seeds did not agree: the simulator counts those as unmodelled).
 */
public final class DumpDrops {
    public static void main(String[] a) throws Exception {
        Env env = Env.boot(Work.tmp("universe-drops-" + ProcessHandle.current().pid()));
        var level = env.level;
        BlockPos pos = new BlockPos(0, 100, 0);
        int n = Block.BLOCK_STATE_REGISTRY.size();
        try (PrintWriter w = new PrintWriter(new BufferedWriter(new FileWriter(a[0])))) {
            w.println("id\tneeds_tool\tdrops\trandom");
            for (int id = 0; id < n; id++) {
                BlockState s = Block.stateById(id);
                String[] r = new String[3];
                for (int k = 0; k < 3; k++) {
                    level.getRandom().setSeed(1000 + 7919L * k);
                    StringBuilder b = new StringBuilder();
                    try {
                        LootParams.Builder lp = new LootParams.Builder(level).withParameter(LootContextParams.ORIGIN, Vec3.atCenterOf(pos)).withParameter(LootContextParams.TOOL, ItemStack.EMPTY);
                        for (ItemStack st : s.getDrops(lp)) { if (st.isEmpty()) continue; if (b.length() > 0) b.append(','); b.append(BuiltInRegistries.ITEM.getKey(st.getItem()).getPath()).append(':').append(st.getCount()); }
                    } catch (RuntimeException e) { b.setLength(0); b.append("ERR"); }
                    r[k] = b.toString();
                }
                boolean rnd = !r[0].equals(r[1]) || !r[0].equals(r[2]);
                w.println(id + "\t" + (s.requiresCorrectToolForDrops() ? 1 : 0) + "\t" + r[0] + "\t" + (rnd ? 1 : 0));
            }
        }
        System.out.println("drops done: " + n);
        System.exit(0);
    }
}
