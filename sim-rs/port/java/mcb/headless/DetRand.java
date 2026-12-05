package mcb.headless;

import mcb.env.BotClient;
import mcb.env.Env;

/**
 * MCB_DETRAND=1 (harness only; no bot decision changes): runs with block drops on (the capped depot, the client env)
 * repeat exactly. Needs the JVM started with -javaagent:adapter/detrand/detrand.jar (adapter/detrand/build.sh), which
 * (1) takes System.nanoTime() out of RandomSupport.generateUniqueSeed(), (2) spawns drops (Block.popResource*,
 * ItemEntity's first motion) from one random of its own (DetRandHook) instead of the level's random, which async
 * chunk ticking draws from a varying number of times, and (3) gives every new entity a random seeded from a counter
 * only entity construction moves. At a run's start (after the bot joined) this resets those, the level's random and
 * the bot player's random (items it throws) to fixed seeds derived from {@code salt} (MCB_SEED).
 * Without the agent loaded, or without MCB_DETRAND, it does nothing.
 */
public final class DetRand {
    private DetRand() { }
    public static final boolean ON = System.getenv("MCB_DETRAND") != null;

    public static void reset(Env env, BotClient bc, long salt) {
        if (!ON) return;
        Class<?> hook;
        try { hook = Class.forName("DetRandHook"); }
        catch (ClassNotFoundException e) { throw new IllegalStateException("MCB_DETRAND set but the JVM has no -javaagent:detrand.jar"); }
        try {
            java.lang.reflect.Field f = Class.forName("net.minecraft.world.level.levelgen.RandomSupport").getDeclaredField("SEED_UNIQUIFIER");
            f.setAccessible(true);
            ((java.util.concurrent.atomic.AtomicLong) f.get(null)).set(8682522807148012L ^ salt);
            env.level.getRandom().setSeed(0x5DEECE66DL ^ salt);
            bc.player.getRandom().setSeed(0x2545F4914F6CDD1DL ^ salt);
            hook.getMethod("reset", long.class).invoke(null, 0x9E3779B97F4A7C15L ^ salt);
        } catch (ReflectiveOperationException e) { throw new IllegalStateException(e); }
    }
}
