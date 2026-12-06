package mcb.env;

import com.mojang.authlib.GameProfile;
import java.lang.invoke.MethodHandle;
import java.lang.invoke.MethodHandles;
import java.lang.invoke.MethodType;
import java.lang.reflect.Method;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.Comparator;
import java.util.Optional;
import java.util.UUID;
import java.util.function.BooleanSupplier;
import net.minecraft.SharedConstants;
import net.minecraft.gametest.framework.GameTestServer;
import net.minecraft.server.Bootstrap;
import net.minecraft.server.MinecraftServer;
import net.minecraft.server.level.ServerLevel;
import net.minecraft.server.network.CommonListenerCookie;
import net.minecraft.server.packs.repository.PackRepository;
import net.minecraft.server.packs.repository.ServerPacksSource;
import net.minecraft.world.Difficulty;
import net.minecraft.world.level.GameType;
import net.minecraft.world.level.gamerules.GameRules;
import net.minecraft.world.level.storage.LevelStorageSource;

/**
 * The game: an unmodified Minecraft 26.2 server (the headless "game test" flavour: flat world, no network)
 * created and ticked on the calling thread. This class is the administrator's side (world setup, ticking);
 * the bot never touches it directly and only talks to {@link BotClient}.
 */
public final class Env {
    public final net.minecraft.server.MinecraftServer server;
    public final ServerLevel level;
    private final MethodHandle tickServer;
    private final Method waitUntilNextTick;
    private static final BooleanSupplier NO_TIME = () -> false;
    public long serverTicks;
    /** Ticks in which the whole server was run / in which only the player needed running (see {@link #tick}). */
    public long fullTicks, idleTicks;
    /** Set to false to run the complete server tick every time. */
    public boolean skipIdleWorld = true;
    private final java.util.Collection<?> blockEvents, blockEntityTickers, pendingBlockEntityTickers, holdersToBroadcast;
    private final java.lang.reflect.Field activeEntities;
    private final Object entityTickList;
    private int forceFull = 40;
    private long lastSection = Long.MIN_VALUE;

    /**
     * (the Fabric mod, `mod/`) Live mode: the game of a running server - a singleplayer world's integrated server -
     * which the bot shares with real players. Then {@link #tick} and {@link #tickServer} run one complete tick of that
     * server in its own way ({@code live}: the server loop's body, with its real-time pacing), the world is never
     * left out of a tick, and the players' view distance is left alone. Null in the headless runs.
     */
    public final Runnable live;

    /** Live mode (see {@link #live}). Call on the server thread. */
    public Env(net.minecraft.server.MinecraftServer server, ServerLevel level, Runnable live) {
        this.server = server; this.level = level; this.live = live; this.tickServer = null; this.waitUntilNextTick = null;
        this.blockEvents = null; this.blockEntityTickers = null; this.pendingBlockEntityTickers = null; this.holdersToBroadcast = null;
        this.activeEntities = null; this.entityTickList = null;
        this.skipIdleWorld = false;
    }

    private Env(GameTestServer server, MethodHandle tickServer) throws Exception {
        this.live = null;
        this.waitUntilNextTick = GameTestServer.class.getDeclaredMethod("waitUntilNextTick");
        this.waitUntilNextTick.setAccessible(true);
        this.server = server;
        this.level = server.overworld();
        this.tickServer = tickServer;
        this.blockEvents = (java.util.Collection<?>) field(ServerLevel.class, "blockEvents").get(level);
        this.blockEntityTickers = (java.util.Collection<?>) field(net.minecraft.world.level.Level.class, "blockEntityTickers").get(level);
        this.pendingBlockEntityTickers = (java.util.Collection<?>) field(net.minecraft.world.level.Level.class, "pendingBlockEntityTickers").get(level);
        this.holdersToBroadcast = (java.util.Collection<?>) field(net.minecraft.server.level.ServerChunkCache.class, "chunkHoldersToBroadcast").get(level.getChunkSource());
        this.entityTickList = field(ServerLevel.class, "entityTickList").get(level);
        this.activeEntities = field(net.minecraft.world.level.entity.EntityTickList.class, "active");
    }

    private static java.lang.reflect.Field field(Class<?> c, String name) throws NoSuchFieldException {
        java.lang.reflect.Field f = c.getDeclaredField(name);
        f.setAccessible(true);
        return f;
    }

    /**
     * One game tick after the player's own tick. When nothing in the world is pending - no scheduled block or
     * fluid ticks, no block events, no entity other than the player, no block change
     * waiting to be sent, the player still in the same chunk section - a server tick would change nothing but
     * its clocks, so only the player's server-side tick and the block entities' ticks (furnaces, hoppers ...) are
     * run, as the level's own loops would run them.
     * In every other case, and at least every 20th tick, the complete, unmodified server tick runs.
     */
    public void tick(net.minecraft.server.level.ServerPlayer player) {
        if (live != null) { live.run(); serverTicks++; fullTicks++; return; }
        if (!pinned) {
            long section = net.minecraft.core.SectionPos.asLong(player.blockPosition());
            if (section != lastSection) { lastSection = section; forceFull = Math.max(forceFull, 6); }
        }
        boolean idle = skipIdleWorld && forceFull <= 0 && worldIdle();
        if (HOPPER_KEEP) prepareHopperGate(player.blockPosition());
        idleTick = false;
        if (!idle) {
            if (!HOPPER_KEEP) hoppersKnown = false;
            if (forceFull > 0) forceFull--;
            sinceFull = 0;
            fullTicks++;
            tickServer();
            // stay with full ticks until everything that was set in motion has run its course
            if (forceFull == 0 && scheduledWork()) forceFull = 1;
            return;
        }
        if (++sinceFull >= 20) { sinceFull = 0; fullTicks++; if (!HOPPER_KEEP) hoppersKnown = false; tickServer(); if (scheduledWork()) forceFull = 1; return; }
        idleTicks++;
        level.tickNonPassenger(player);
        if (!blockEntityTickers.isEmpty()) {
            // furnaces, hoppers and the like get their tick as usual (inert hoppers left out, see the hopper gate); if
            // one of them sets something going, full ticks resume
            if (HOPPER_KEEP) { idleTick = true; try { level.tickBlockEntities(); } finally { idleTick = false; } }
            else tickBlockEntitiesIdle();
            if (scheduledWork()) forceFull = 1;
        }
        serverTicks++;
    }
    private int sinceFull;
    private boolean pinned;

    /** (multibot) {@link #tick} for several players at once: one server tick after all their own ticks. */
    public void tickTeam(java.util.List<net.minecraft.server.level.ServerPlayer> ps) {
        if (ps.size() == 1) { tick(ps.get(0)); return; }
        if (live != null) { live.run(); serverTicks++; fullTicks++; return; }
        if (!pinned) forceFull = Math.max(forceFull, 1);
        boolean idle = skipIdleWorld && forceFull <= 0 && worldIdle();
        if (HOPPER_KEEP) prepareHopperGate(ps.get(0).blockPosition());
        idleTick = false;
        if (!idle) {
            if (!HOPPER_KEEP) hoppersKnown = false;
            if (forceFull > 0) forceFull--;
            sinceFull = 0;
            fullTicks++;
            tickServer();
            if (forceFull == 0 && scheduledWork()) forceFull = 1;
            return;
        }
        if (++sinceFull >= 20) { sinceFull = 0; fullTicks++; if (!HOPPER_KEEP) hoppersKnown = false; tickServer(); if (scheduledWork()) forceFull = 1; return; }
        idleTicks++;
        for (net.minecraft.server.level.ServerPlayer p : ps) level.tickNonPassenger(p);
        if (!blockEntityTickers.isEmpty()) {
            if (HOPPER_KEEP) { idleTick = true; try { level.tickBlockEntities(); } finally { idleTick = false; } }
            else tickBlockEntitiesIdle();
            if (scheduledWork()) forceFull = 1;
        }
        serverTicks++;
    }

    /*
     * Inert hoppers. A build with many hoppers (one corpus build ends with ~10,000 block entity tickers) spends most
     * of its wall time in their ticks: each tick every hopper looks at the container above it, slot by slot, and for
     * item entities and container minecarts above it. A hopper whose own five slots are empty, whose cooldown is 0,
     * whose source above holds nothing (no container, or an empty one - both halves of a chest - and no lit campfire)
     * and with no entity in the world but the players, does nothing in its tick except count its cooldown down and back
     * to 0 and note the game time; the noted time is only ever compared when an item moves into it from another
     * hopper, which cannot happen in a tick in which every hopper is like that (only hoppers move items in the block
     * entity phase). So in a tick in which ALL hoppers are inert when the block entity phase begins, the hoppers are
     * left out and every other block entity ticks exactly as Level.tickBlockEntities ticks it.
     * How: every hopper ticker in the level's list is wrapped (GateHopper: ticks unless skipHoppers), also those
     * waiting to be added, before each tick; a gate ticker first in the list decides at the start of the block entity
     * phase - after that tick's block, fluid and entity ticks - by looking at every hopper. Anything unexpected (no
     * access to the fields, a hopper block entity missing, a loot table, a hopper ticker added in mid-tick) means the
     * hoppers tick. In idle ticks (see tick) the finding of the previous idle tick is kept until anything can have
     * changed it. Headless only (not in live mode). Only with HOPPER_KEEP: else idle ticks only (tickBlockEntitiesIdle).
     *
     * HOPPER_KEEP (on; MCB_NO_HOPPER_KEEP turns the gate off; idle crafters are left out too, see GateCrafter): the finding is also kept across full ticks, so the hoppers are not
     * looked at again every tick - only after something that can have changed it. What it rests on, besides the
     * above: no dispenser, dropper or crafter next to a hopper or its source holds anything (empty ones fire nothing),
     * every other ticker is of a kind that moves no items out of itself (ITEM_SAFE, campfires empty, spawners that spawn
     * nothing) - so with all
     * hoppers inert nothing in a tick can put an item into a hopper or its source; nothing but the players is in the
     * world (looked at every tick: an item entity, a minecart, a copper golem, a mob - no skip, look again); the
     * level's ticker list is what it was (a new ticker - a moving piston, a block entity placed - means look again); the
     * bot did nothing (noteAction), no administrative change (busy, pinSite).
     */
    static final boolean HOPPER_KEEP = System.getenv("MCB_NO_HOPPER_KEEP") == null;
    /** Tickers that move no items out of themselves and take none in by themselves (campfires: only when empty). */
    private static final java.util.Set<String> ITEM_SAFE = java.util.Set.of("minecraft:crafter", "minecraft:furnace", "minecraft:blast_furnace",
        "minecraft:smoker", "minecraft:brewing_stand", "minecraft:campfire", "minecraft:soul_campfire", "minecraft:beacon", "minecraft:conduit", "minecraft:bell",
        "minecraft:sign", "minecraft:hanging_sign", "minecraft:daylight_detector", "minecraft:enchanting_table", "minecraft:sculk_sensor",
        "minecraft:calibrated_sculk_sensor", "minecraft:sculk_catalyst", "minecraft:sculk_shrieker", "minecraft:creaking_heart",
        "minecraft:shulker_box", "minecraft:jukebox", "minecraft:beehive", "minecraft:bee_nest", "minecraft:end_gateway");
    private boolean hoppersKnown, hoppersInert, idleTick, skipHoppers, gateIn;
    private int expectedTickers = -1;
    private final GateTicker gate = new GateTicker();
    /** Last in the level's list after each preparation: what comes after it was added since (ticks nothing). */
    private final TailMark tail = new TailMark();
    private static final class TailMark implements net.minecraft.world.level.block.entity.TickingBlockEntity {
        net.minecraft.core.BlockPos pos = net.minecraft.core.BlockPos.ZERO;
        @Override public void tick() { }
        @Override public boolean isRemoved() { return false; }
        @Override public net.minecraft.core.BlockPos getPos() { return pos; }
        @Override public String getType() { return "mcb:tail_mark"; }
    }
    /** Ticks in which inert hoppers were left out; looks at all hoppers. */
    public long hopperSkipTicks, hopperScans;
    private static final java.lang.invoke.VarHandle HOPPER_COOLDOWN = varHandle(net.minecraft.world.level.block.entity.HopperBlockEntity.class, "cooldownTime", int.class);
    private final java.util.ArrayList<net.minecraft.world.level.block.entity.TickingBlockEntity> otherTickers = new java.util.ArrayList<>();
    private static final java.lang.invoke.VarHandle TICKING_BLOCK_ENTITIES = varHandle(net.minecraft.world.level.Level.class, "tickingBlockEntities", boolean.class);
    private static java.lang.invoke.VarHandle varHandle(Class<?> c, String name, Class<?> type) {
        try { return MethodHandles.privateLookupIn(c, MethodHandles.lookup()).findVarHandle(c, name, type); }
        catch (ReflectiveOperationException | RuntimeException e) { return null; }
    }

    /** First in the level's ticker list: decides whether this tick's block entity phase leaves the hoppers out. */
    private final class GateTicker implements net.minecraft.world.level.block.entity.TickingBlockEntity {
        net.minecraft.core.BlockPos pos = net.minecraft.core.BlockPos.ZERO;
        @Override public void tick() {
            // (prepared for this very tick, nothing added to the list since: else the hoppers tick)
            java.util.List<?> list = (java.util.List<?>) blockEntityTickers;
            boolean fresh = list.size() == expectedTickers && list.get(0) == gate;
            expectedTickers = -1;
            if (!fresh || !onlyPlayers()) { skipHoppers = false; hoppersKnown = false; }
            else if (hoppersKnown) skipHoppers = hoppersInert;
            else { skipHoppers = allHoppersInert(); hoppersInert = skipHoppers; hoppersKnown = true; }
            if (skipHoppers) hopperSkipTicks++;
        }
        @Override public boolean isRemoved() { return false; }
        @Override public net.minecraft.core.BlockPos getPos() { return pos; }
        @Override public String getType() { return "mcb:hopper_gate"; }
    }

    /** A hopper's ticker, left out while skipHoppers. */
    private final class GateHopper implements net.minecraft.world.level.block.entity.TickingBlockEntity {
        final net.minecraft.world.level.block.entity.TickingBlockEntity inner;
        GateHopper(net.minecraft.world.level.block.entity.TickingBlockEntity inner) { this.inner = inner; }
        @Override public void tick() { if (!skipHoppers) inner.tick(); }
        @Override public boolean isRemoved() { return inner.isRemoved(); }
        @Override public net.minecraft.core.BlockPos getPos() { return inner.getPos(); }
        @Override public String getType() { return inner.getType(); }
    }

    /** A crafter's ticker (with HOPPER_KEEP): its tick does nothing while craftingTicksRemaining <= 0 (CrafterBlockEntity
     *  .serverTick returns at once; the wrapper around it only reads the block state), so then it is left out. */
    private static final class GateCrafter implements net.minecraft.world.level.block.entity.TickingBlockEntity {
        final net.minecraft.world.level.block.entity.TickingBlockEntity inner;
        final net.minecraft.world.level.block.entity.CrafterBlockEntity be;
        GateCrafter(net.minecraft.world.level.block.entity.TickingBlockEntity inner, net.minecraft.world.level.block.entity.CrafterBlockEntity be) { this.inner = inner; this.be = be; }
        @Override public void tick() { if (be.isRemoved() || (int) CRAFTING_TICKS.get(be) > 0) inner.tick(); }
        @Override public boolean isRemoved() { return inner.isRemoved(); }
        @Override public net.minecraft.core.BlockPos getPos() { return inner.getPos(); }
        @Override public String getType() { return inner.getType(); }
    }
    private static final java.lang.invoke.VarHandle CRAFTING_TICKS = varHandle(net.minecraft.world.level.block.entity.CrafterBlockEntity.class, "craftingTicksRemaining", int.class);

    /** Before a tick: the gate first in the level's list (at the player, whose chunk ticks), hopper tickers wrapped -
     *  those in the list once, those waiting to be added before every tick. */
    @SuppressWarnings("unchecked")
    private void prepareHopperGate(net.minecraft.core.BlockPos at) {
        skipHoppers = false;
        if (!HOPPER_KEEP || HOPPER_COOLDOWN == null || live != null || blockEntityTickers == null) return;
        java.util.List<net.minecraft.world.level.block.entity.TickingBlockEntity> list = (java.util.List<net.minecraft.world.level.block.entity.TickingBlockEntity>) blockEntityTickers;
        java.util.List<net.minecraft.world.level.block.entity.TickingBlockEntity> pending = (java.util.List<net.minecraft.world.level.block.entity.TickingBlockEntity>) pendingBlockEntityTickers;
        gate.pos = at; tail.pos = at;
        if (!gateIn) { wrapHoppers(list, 0); list.add(0, gate); list.add(tail); gateIn = true; }
        else if (list.get(list.size() - 1) != tail) {
            // tickers added outside a block entity phase go straight to the end of the list, after the tail mark
            int i = list.size() - 1;
            while (i >= 0 && list.get(i) != tail) i--;
            wrapHoppers(list, i + 1);
            if (i >= 0) list.remove(i);
            list.add(tail);
            hoppersKnown = false;
        }
        if (!pending.isEmpty()) { wrapHoppers(pending, 0); hoppersKnown = false; }
        expectedTickers = list.size() + pending.size();
    }
    private void wrapHoppers(java.util.List<net.minecraft.world.level.block.entity.TickingBlockEntity> l, int from) {
        for (int i = from, n = l.size(); i < n; i++) {
            net.minecraft.world.level.block.entity.TickingBlockEntity t = l.get(i);
            if (t instanceof GateHopper || t instanceof GateCrafter || t == gate || t == tail) continue;
            if ("minecraft:hopper".equals(t.getType())) l.set(i, new GateHopper(t));
            else if (CRAFTING_TICKS != null && "minecraft:crafter".equals(t.getType()) && existing(t.getPos()) instanceof net.minecraft.world.level.block.entity.CrafterBlockEntity c) l.set(i, new GateCrafter(t, c));
        }
    }

    /** At the start of the block entity phase: are there hoppers, and is every one inert (see above)? */
    private boolean allHoppersInert() { return allHoppersInert0(); }
    /** MCB_HOPPER_DEBUG: why the first 40 looks at the hoppers (then every 500th) found them not inert. */
    static final boolean HOPPER_DEBUG = System.getenv("MCB_HOPPER_DEBUG") != null;
    private int hdbg;
    private boolean no(String why) { if (HOPPER_DEBUG && (hdbg++ < 40 || hdbg % 500 == 0)) System.out.println("HOPPERDBG #" + hdbg + " t" + level.getGameTime() + " " + why); return false; }
    private boolean allHoppersInert0() {
        hopperScans++;
        java.util.List<?> list = (java.util.List<?>) blockEntityTickers;
        try { if (((java.util.Map<?, ?>) activeEntities.get(entityTickList)).size() > server.getPlayerList().getPlayerCount()) return false; }
        catch (IllegalAccessException e) { return false; }
        int hoppers = 0;
        for (int i = 1, n = list.size(); i < n; i++) {
            if (!(list.get(i) instanceof GateHopper t) || t.isRemoved()) {
                // (the tail mark and the rest: only kinds that move no items)
                if (list.get(i) != tail && list.get(i) instanceof net.minecraft.world.level.block.entity.TickingBlockEntity o && !o.isRemoved() && !itemSafe(o)) return no("ticker " + o.getType() + " at " + o.getPos());
                continue;
            }
            net.minecraft.core.BlockPos pos = t.getPos();
            if (!(existing(pos) instanceof net.minecraft.world.level.block.entity.HopperBlockEntity h)) return no("no hopper be " + pos);
            // (a cooldown of -1 is a hopper's first, before its first tick: it plays as 0 - not on cooldown, set to 0 on its next tick)
            if (h.getLootTable() != null || !h.isEmpty() || (int) HOPPER_COOLDOWN.get(h) > 0) return no("hopper busy " + pos + " empty=" + h.isEmpty() + " cd=" + HOPPER_COOLDOWN.get(h));
            if (!holdsNothing(pos.above(), true)) return no("source " + pos.above() + " " + level.getBlockState(pos.above()));
            if ((!noFeeder(pos) || !noFeeder(pos.above()))) return no("feeder near " + pos);
            for (net.minecraft.core.Direction d : net.minecraft.core.Direction.Plane.HORIZONTAL) {
                // (the other half of a chest above)
                net.minecraft.core.BlockPos q = pos.above().relative(d);
                if (level.getBlockState(q).hasBlockEntity() && !noFeeder(q)) return no("feeder near half " + q);
            }
            hoppers++;
        }
        return hoppers > 0;
    }

    private boolean onlyPlayers() {
        try { return ((java.util.Map<?, ?>) activeEntities.get(entityTickList)).size() <= server.getPlayerList().getPlayerCount(); }
        catch (IllegalAccessException e) { return false; }
    }

    private boolean itemSafe(net.minecraft.world.level.block.entity.TickingBlockEntity t) {
        if ("minecraft:mob_spawner".equals(t.getType())) return emptySpawner(t.getPos());
        if (!ITEM_SAFE.contains(t.getType())) return false;
        if (t.getType().endsWith("campfire")) {
            if (!(existing(t.getPos()) instanceof net.minecraft.world.level.block.entity.CampfireBlockEntity c)) return false;
            for (net.minecraft.world.item.ItemStack st : c.getItems()) if (!st.isEmpty()) return false;
        }
        if ("minecraft:crafter".equals(t.getType()) && !(existing(t.getPos()) instanceof net.minecraft.world.level.block.entity.CrafterBlockEntity c && c.isEmpty())) return false;
        return true;
    }

    private static final java.lang.invoke.VarHandle SPAWN_POTENTIALS = varHandle(net.minecraft.world.level.BaseSpawner.class, "spawnPotentials", net.minecraft.util.random.WeightedList.class),
        NEXT_SPAWN = varHandle(net.minecraft.world.level.BaseSpawner.class, "nextSpawnData", net.minecraft.world.level.SpawnData.class);
    /** A spawner that spawns nothing: no entity to spawn next and none to choose from (BaseSpawner.serverTick finds no
     *  entity type and only delays) - a spawner placed by hand is like that. */
    private boolean emptySpawner(net.minecraft.core.BlockPos pos) {
        if (SPAWN_POTENTIALS == null || NEXT_SPAWN == null || !(existing(pos) instanceof net.minecraft.world.level.block.entity.SpawnerBlockEntity s)) return false;
        net.minecraft.world.level.BaseSpawner b = s.getSpawner();
        var pot = (net.minecraft.util.random.WeightedList<?>) SPAWN_POTENTIALS.get(b);
        var next = (net.minecraft.world.level.SpawnData) NEXT_SPAWN.get(b);
        return (pot == null || pot.isEmpty()) && (next == null || !next.getEntityToSpawn().contains("id"));
    }

    /** Nothing next to pos that fires items out of itself holds any: no dispenser or dropper (or crafter) with items. */
    private boolean noFeeder(net.minecraft.core.BlockPos pos) {
        for (net.minecraft.core.Direction d : net.minecraft.core.Direction.values()) {
            net.minecraft.core.BlockPos q = pos.relative(d);
            if (!level.getBlockState(q).hasBlockEntity()) continue;
            net.minecraft.world.level.block.entity.BlockEntity be = existing(q);
            if ((be instanceof net.minecraft.world.level.block.entity.DispenserBlockEntity || be instanceof net.minecraft.world.level.block.entity.CrafterBlockEntity)
                && !((net.minecraft.world.Container) be).isEmpty()) return false;
        }
        return true;
    }

    private void tickBlockEntitiesIdle() {
        if (!hoppersKnown) { hoppersInert = scanHoppers(); hoppersKnown = true; }
        if (!hoppersInert || !level.tickRateManager().runsNormally()) { level.tickBlockEntities(); return; }
        hopperSkipTicks++;
        TICKING_BLOCK_ENTITIES.set((net.minecraft.world.level.Level) level, true);
        try {
            // Level.tickBlockEntities without the hoppers (nothing is pending in an idle tick; tickers that were
            // removed meanwhile are skipped here and taken out of the level's list by its next full tick)
            for (int i = 0, n = otherTickers.size(); i < n; i++) {
                net.minecraft.world.level.block.entity.TickingBlockEntity t = otherTickers.get(i);
                if (!t.isRemoved() && level.shouldTickBlocksAt(t.getPos())) t.tick();
            }
        } finally {
            TICKING_BLOCK_ENTITIES.set((net.minecraft.world.level.Level) level, false);
        }
    }

    /** True if there are hoppers and every one is inert (see above); fills {@link #otherTickers} in list order. */
    private boolean scanHoppers() {
        hopperScans++;
        otherTickers.clear();
        if (HOPPER_COOLDOWN == null || TICKING_BLOCK_ENTITIES == null || !pendingBlockEntityTickers.isEmpty()) return false;
        int hoppers = 0;
        for (Object o : blockEntityTickers) {
            net.minecraft.world.level.block.entity.TickingBlockEntity t = (net.minecraft.world.level.block.entity.TickingBlockEntity) o;
            if (t.isRemoved()) continue;
            if (!"minecraft:hopper".equals(t.getType())) { otherTickers.add(t); continue; }
            net.minecraft.core.BlockPos pos = t.getPos();
            if (!(existing(pos) instanceof net.minecraft.world.level.block.entity.HopperBlockEntity h)) return false;
            if (h.getLootTable() != null || !h.isEmpty() || (int) HOPPER_COOLDOWN.get(h) != 0) return false;
            if (!holdsNothing(pos.above(), true)) return false;
            hoppers++;
        }
        return hoppers > 0;
    }

    /** The block entity at pos if it exists (never creates one). */
    private net.minecraft.world.level.block.entity.BlockEntity existing(net.minecraft.core.BlockPos pos) {
        return level.getChunkAt(pos).getBlockEntity(pos, net.minecraft.world.level.chunk.LevelChunk.EntityCreationType.CHECK);
    }

    /** No items a hopper below could take from pos: no container there, or an empty one (both halves of a chest). */
    private boolean holdsNothing(net.minecraft.core.BlockPos pos, boolean neighbours) {
        net.minecraft.world.level.block.state.BlockState st = level.getBlockState(pos);
        if (st.getBlock() instanceof net.minecraft.world.WorldlyContainerHolder) return false;
        if (!st.hasBlockEntity()) return true;
        net.minecraft.world.level.block.entity.BlockEntity be = existing(pos);
        if (be == null) return false;
        if (be instanceof net.minecraft.world.level.block.entity.CampfireBlockEntity) return false;   // (cooked items drop out of it)
        if (!(be instanceof net.minecraft.world.Container c)) return true;
        if (be instanceof net.minecraft.world.level.block.entity.RandomizableContainerBlockEntity r && r.getLootTable() != null) return false;
        if (!c.isEmpty()) return false;
        if (neighbours) for (net.minecraft.core.Direction d : net.minecraft.core.Direction.Plane.HORIZONTAL)
            if (!holdsNothing(pos.relative(d), false)) return false;
        return true;
    }

    /** Cheap per-tick test; scheduled ticks are looked at only after full ticks (nothing can schedule one in between). */
    private boolean worldIdle() {
        try {
            if (!blockEvents.isEmpty() || !pendingBlockEntityTickers.isEmpty() || !holdersToBroadcast.isEmpty()) return false;
            return ((java.util.Map<?, ?>) activeEntities.get(entityTickList)).size() <= server.getPlayerList().getPlayerCount();
        } catch (IllegalAccessException e) {
            return false;
        }
    }

    /** Why the world is not idle right now (for diagnostics). */
    public String busyReport() {
        try {
            StringBuilder sb = new StringBuilder();
            sb.append("blockEvents=").append(((java.util.Collection<?>) blockEvents).size());
            sb.append(" tickers=").append(((java.util.Collection<?>) blockEntityTickers).size());
            sb.append(" pendingTickers=").append(((java.util.Collection<?>) pendingBlockEntityTickers).size());
            sb.append(" toBroadcast=").append(((java.util.Collection<?>) holdersToBroadcast).size());
            sb.append(" entities=").append(((java.util.Map<?, ?>) activeEntities.get(entityTickList)).size());
            sb.append(" blockTicks=").append(level.getBlockTicks().count()).append(" fluidTicks=").append(level.getFluidTicks().count());
            sb.append(" forceFull=").append(forceFull);
            return sb.toString();
        } catch (Exception e) { return "?" + e; }
    }

    private boolean scheduledWork() { return level.getBlockTicks().count() != 0 || level.getFluidTicks().count() != 0; }

    /** The client did something that can change the world (a click, a container action): run full ticks for a while. */
    public void noteAction() { forceFull = Math.max(forceFull, 2); hoppersKnown = false; }

    private final java.util.ArrayList<long[]> pins = new java.util.ArrayList<>();

    /**
     * Keeps the chunks of a build site loaded for the duration of a build and sets the view distance so that the
     * player sees all of it from where it joins (like playing with a large render distance). Then nothing in the
     * chunk system changes as the player walks about. Returns false (and does nothing) if the site is too big
     * for that; the player then gets ordinary moving chunk tracking.
     */
    public boolean pinSite(int minBlockX, int minBlockZ, int maxBlockX, int maxBlockZ, int viewBlockX, int viewBlockZ) {
        int cx0 = (minBlockX >> 4) - 1, cz0 = (minBlockZ >> 4) - 1, cx1 = (maxBlockX >> 4) + 1, cz1 = (maxBlockZ >> 4) + 1;
        int vx = viewBlockX >> 4, vz = viewBlockZ >> 4;
        int radius = Math.max(Math.max(vx - cx0, cx1 - vx), Math.max(vz - cz0, cz1 - vz)) + 1;
        long count = (long) (cx1 - cx0 + 1) * (cz1 - cz0 + 1);
        if (radius > 32 || count > 2500) { unpinSite(); if (live == null) server.getPlayerList().setViewDistance(3); viewDistance = 3; return false; }
        for (int x = cx0; x <= cx1; x++) for (int z = cz0; z <= cz1; z++) { level.setChunkForced(x, z, true); pins.add(new long[] {x, z}); }
        viewDistance = Math.max(3, radius);
        if (live == null) server.getPlayerList().setViewDistance(viewDistance);
        pinned = true;
        forceFull = Math.max(forceFull, 40); hoppersKnown = false;
        return true;
    }

    public void unpinSite() {
        for (long[] p : pins) level.setChunkForced((int) p[0], (int) p[1], false);
        pins.clear();
        pinned = false;
        forceFull = Math.max(forceFull, 20); hoppersKnown = false;
    }

    public boolean pinned() { return pinned; }

    /**
     * Administrator action between builds: empties a box of the world (everything above the ground becomes air
     * again) so that the same site can be used for the next build. Returns the number of blocks removed.
     */
    public long wipe(int x0, int y0, int z0, int x1, int y1, int z1) {
        long n = 0;
        net.minecraft.core.BlockPos.MutableBlockPos p = new net.minecraft.core.BlockPos.MutableBlockPos();
        net.minecraft.world.level.block.state.BlockState air = net.minecraft.world.level.block.Blocks.AIR.defaultBlockState();
        y1 = Math.min(y1, level.getMaxY());
        for (int cx = x0 >> 4; cx <= x1 >> 4; cx++) for (int cz = z0 >> 4; cz <= z1 >> 4; cz++) {
            net.minecraft.world.level.chunk.LevelChunk chunk = level.getChunk(cx, cz);
            for (int sy = y0 >> 4; sy <= y1 >> 4; sy++) {
                int si = chunk.getSectionIndexFromSectionY(sy);
                if (si < 0 || si >= chunk.getSectionsCount() || chunk.getSection(si).hasOnlyAir()) continue;
                for (int y = Math.max(y0, sy << 4); y <= Math.min(y1, (sy << 4) + 15); y++)
                    for (int z = Math.max(z0, cz << 4); z <= Math.min(z1, (cz << 4) + 15); z++)
                        for (int x = Math.max(x0, cx << 4); x <= Math.min(x1, (cx << 4) + 15); x++) {
                            if (!level.getBlockState(p.set(x, y, z)).isAir()) { level.setBlock(p, air, 2 | 16); n++; }
                        }
            }
        }
        // the ground under the site, should anything have happened to it
        if (y0 - 1 >= level.getMinY()) {
            net.minecraft.world.level.block.state.BlockState ground = null;
            for (int dx = -40; dx <= 40 && ground == null; dx += 8) { var st = level.getBlockState(p.set(x0 - 100 + dx, y0 - 1, z0 - 100)); if (!st.isAir()) ground = st; }
            if (ground != null) {
                for (int z = z0; z <= z1; z++) for (int x = x0; x <= x1; x++) {
                    if (level.getBlockState(p.set(x, y0 - 1, z)) != ground) { level.setBlock(p, ground, 2 | 16); n++; }
                }
            }
        }
        // anything left lying or scheduled there
        for (net.minecraft.world.entity.Entity e : com.google.common.collect.Lists.newArrayList(level.getAllEntities())) {
            if (!(e instanceof net.minecraft.server.level.ServerPlayer)) e.discard();
        }
        busy(10);
        return n;
    }
    int viewDistance = 3;

    /** Asks for complete server ticks for the next n ticks (after administrative changes to the world). */
    public void busy(int n) { forceFull = Math.max(forceFull, n); hoppersKnown = false; }

    /** Fall damage on or off (off for the measured runs; the client mod's rules have it on). */
    /** (cheat ladder, client sites) Broken blocks leave item entities, which despawn after 6000 ticks as in the real game. */
    public void setBlockDrops(boolean on) { level.getGameRules().set(GameRules.BLOCK_DROPS, on, server); }
    public void setFallDamage(boolean on) { level.getGameRules().set(GameRules.FALL_DAMAGE, on, server); }

    public static Env boot(Path universe) throws Exception {
        SharedConstants.tryDetectVersion();
        Bootstrap.bootStrap();
        mcb.mc.BlockFacts.install();
        if (Files.exists(universe)) {
            try (var s = Files.walk(universe)) { s.sorted(Comparator.reverseOrder()).forEach(p -> p.toFile().delete()); }
        }
        Files.createDirectories(universe);
        LevelStorageSource.LevelStorageAccess access = LevelStorageSource.createDefault(universe).createAccess("world");
        PackRepository packs = ServerPacksSource.createPackRepository(access);
        // The server normally runs its own thread (MinecraftServer.spin). We make the calling thread the server
        // thread and drive initServer()/tickServer() ourselves so that ticks run back to back, in lockstep with the bot.
        GameTestServer server = GameTestServer.create(Thread.currentThread(), access, packs, Optional.empty(), false, 1);
        Method init = GameTestServer.class.getDeclaredMethod("initServer");
        init.setAccessible(true);
        if (!(boolean) init.invoke(server)) throw new IllegalStateException("initServer failed");
        // MinecraftServer.tickServer, bypassing GameTestServer's override (which only adds the test runner and
        // halts the server once "all tests" are done).
        MethodHandle tick = MethodHandles.privateLookupIn(GameTestServer.class, MethodHandles.lookup())
            .findSpecial(MinecraftServer.class, "tickServer", MethodType.methodType(void.class, BooleanSupplier.class), GameTestServer.class);
        Env env = new Env(server, tick);
        env.applyWorldRules();
        return env;
    }

    /**
     * (survival env, MCB_SURVIVAL) The same headless server, but with the real overworld generator (the NORMAL world
     * preset, vanilla feature flags) from {@code worldSeed}, structures on, and survival world rules: hard difficulty,
     * mobs, day/night, weather, hunger, natural regeneration, block drops, fall damage, random ticks (all vanilla
     * defaults). GameTestServer.create with the FLAT preset swapped for NORMAL (its constructor is private).
     */
    public static Env bootSurvival(Path universe, long worldSeed) throws Exception {
        SharedConstants.tryDetectVersion();
        Bootstrap.bootStrap();
        mcb.mc.BlockFacts.install();
        if (Files.exists(universe)) {
            try (var s = Files.walk(universe)) { s.sorted(Comparator.reverseOrder()).forEach(p -> p.toFile().delete()); }
        }
        Files.createDirectories(universe);
        LevelStorageSource.LevelStorageAccess access = LevelStorageSource.createDefault(universe).createAccess("world");
        PackRepository packs = ServerPacksSource.createPackRepository(access);
        packs.reload();
        java.util.List<String> ids = new java.util.ArrayList<>(packs.getAvailableIds());
        ids.remove("vanilla"); ids.addFirst("vanilla");
        net.minecraft.world.level.WorldDataConfiguration wdc = new net.minecraft.world.level.WorldDataConfiguration(
            new net.minecraft.world.level.DataPackConfig(java.util.List.of("vanilla"), java.util.List.of()), net.minecraft.world.flag.FeatureFlags.DEFAULT_FLAGS);
        net.minecraft.world.level.LevelSettings settings = new net.minecraft.world.level.LevelSettings("Survival Level", GameType.SURVIVAL,
            new net.minecraft.world.level.LevelSettings.DifficultySettings(Difficulty.HARD, false, false), false, wdc);
        net.minecraft.server.WorldLoader.PackConfig pc = new net.minecraft.server.WorldLoader.PackConfig(packs, wdc, false, true);
        net.minecraft.server.WorldLoader.InitConfig ic = new net.minecraft.server.WorldLoader.InitConfig(pc,
            net.minecraft.commands.Commands.CommandSelection.DEDICATED, net.minecraft.server.permissions.LevelBasedPermissionSet.OWNER);
        net.minecraft.world.level.levelgen.WorldOptions opts = new net.minecraft.world.level.levelgen.WorldOptions(worldSeed, true, false);
        net.minecraft.server.WorldStem stem = net.minecraft.util.Util.blockUntilDone(ex -> net.minecraft.server.WorldLoader.load(ic, ctx -> {
            net.minecraft.core.Registry<net.minecraft.world.level.dimension.LevelStem> none =
                new net.minecraft.core.MappedRegistry<>(net.minecraft.core.registries.Registries.LEVEL_STEM, com.mojang.serialization.Lifecycle.stable()).freeze();
            net.minecraft.world.level.levelgen.WorldDimensions dims = ctx.datapackWorldgen().lookupOrThrow(net.minecraft.core.registries.Registries.WORLD_PRESET)
                .getOrThrow(net.minecraft.world.level.levelgen.presets.WorldPresets.NORMAL).value().createWorldDimensions();
            net.minecraft.world.level.levelgen.WorldDimensions.Complete c = dims.bake(none);
            net.minecraft.world.level.storage.PrimaryLevelData ld = new net.minecraft.world.level.storage.PrimaryLevelData(settings, c.specialWorldProperty(), c.lifecycle());
            return new net.minecraft.server.WorldLoader.DataLoadOutput<>(new net.minecraft.world.level.storage.LevelDataAndDimensions.WorldDataAndGenSettings(ld,
                new net.minecraft.world.level.levelgen.WorldGenSettings(opts, dims)), c.dimensionsRegistryAccess());
        }, net.minecraft.server.WorldStem::new, net.minecraft.util.Util.backgroundExecutor(), ex)).get();
        java.lang.reflect.Constructor<GameTestServer> k = GameTestServer.class.getDeclaredConstructor(Thread.class, LevelStorageSource.LevelStorageAccess.class,
            PackRepository.class, net.minecraft.server.WorldStem.class, Optional.class, boolean.class, int.class);
        k.setAccessible(true);
        GameTestServer server = k.newInstance(Thread.currentThread(), access, packs, stem, Optional.empty(), false, 1);
        Method init = GameTestServer.class.getDeclaredMethod("initServer");
        init.setAccessible(true);
        if (!(boolean) init.invoke(server)) throw new IllegalStateException("initServer failed");
        MethodHandle tick = MethodHandles.privateLookupIn(GameTestServer.class, MethodHandles.lookup())
            .findSpecial(MinecraftServer.class, "tickServer", MethodType.methodType(void.class, BooleanSupplier.class), GameTestServer.class);
        Env env = new Env(server, tick);
        env.survival = true;
        env.skipIdleWorld = false;
        env.applySurvivalRules();
        return env;
    }
    /** (survival env) The overworld clock (day time = total ticks mod 24000). */
    public net.minecraft.core.Holder<net.minecraft.world.clock.WorldClock> overworldClock() {
        return level.registryAccess().get(net.minecraft.world.clock.WorldClocks.OVERWORLD).orElseThrow();
    }
    public long clockTicks() { return level.getOverworldClockTime(); }
    public void setClockTicks(long t) { level.clockManager().setTotalTicks(overworldClock(), t); }
    /** (survival env) Booted by {@link #bootSurvival}. */
    public boolean survival;

    /** (survival env) Vanilla survival rules (every game rule at its default), hard difficulty. */
    public void applySurvivalRules() {
        GameRules r = level.getGameRules();
        r.set(GameRules.BLOCK_DROPS, true, server);
        r.set(GameRules.FALL_DAMAGE, true, server);
        r.set(GameRules.RANDOM_TICK_SPEED, 3, server);
        r.set(GameRules.ADVANCE_TIME, true, server);
        r.set(GameRules.ADVANCE_WEATHER, true, server);
        r.set(GameRules.SPAWN_MOBS, true, server);
        r.set(GameRules.SPAWN_MONSTERS, true, server);
        r.set(GameRules.SPAWN_PATROLS, true, server);
        r.set(GameRules.SPAWN_PHANTOMS, true, server);
        r.set(GameRules.SPAWN_WANDERING_TRADERS, true, server);
        r.set(GameRules.SPAWN_WARDENS, true, server);
        server.setDifficulty(Difficulty.HARD, true);
        server.getPlayerList().setViewDistance(6);
        server.getPlayerList().setSimulationDistance(6);
    }

    /** The fixed, documented environment: survival conditions with the allowances stated in GOAL.md. */
    private void applyWorldRules() {
        GameRules r = level.getGameRules();
        r.set(GameRules.BLOCK_DROPS, false, server);          // broken blocks leave no items ("losing scaffold items is fine"); keeps the world free of item entities
        r.set(GameRules.FALL_DAMAGE, false, server);          // "the player has fall protection"
        r.set(GameRules.RANDOM_TICK_SPEED, 0, server);        // no crop growth / grass spread / leaf decay while building
        r.set(GameRules.ADVANCE_TIME, false, server);
        r.set(GameRules.ADVANCE_WEATHER, false, server);
        r.set(GameRules.SPAWN_MOBS, false, server);
        r.set(GameRules.SPAWN_MONSTERS, false, server);
        r.set(GameRules.SPAWN_PATROLS, false, server);
        r.set(GameRules.SPAWN_PHANTOMS, false, server);
        r.set(GameRules.SPAWN_WANDERING_TRADERS, false, server);
        r.set(GameRules.SPAWN_WARDENS, false, server);
        server.setDifficulty(Difficulty.PEACEFUL, true);      // no hunger drain, no hostile mobs
        server.getPlayerList().setViewDistance(3);
        server.getPlayerList().setSimulationDistance(3);
    }

    public void tickServer() {
        if (live != null) { live.run(); serverTicks++; return; }
        try {
            tickServer.invoke(server, NO_TIME);
        } catch (RuntimeException | Error e) {
            throw e;
        } catch (Throwable t) {
            throw new RuntimeException(t);
        }
        // what the server's own loop does between ticks: run the queued main-thread tasks (chunk loading and
        // delivery, among others). The test server's version does this without sleeping.
        try {
            waitUntilNextTick.invoke(server);
        } catch (ReflectiveOperationException e) {
            throw new RuntimeException(e.getCause() != null ? e.getCause() : e);
        }
        // ... and the chunk system's own queue, which the server only drains when it has spare time in a tick
        // (it decides that from its real-time schedule, which does not exist here)
        int guard = 0;
        while (level.getChunkSource().pollTask() && ++guard < 10000) { }
        serverTicks++;
    }

    /** Adds the bot's player to the world in survival mode with an empty inventory. */
    public BotClient join(String name, double x, double y, double z) {
        GameProfile profile = new GameProfile(UUID.nameUUIDFromBytes(("mcb:" + name).getBytes()), name);
        BotPlayer player = new BotPlayer(server, level, profile, viewDistance);
        FakeConnection conn = new FakeConnection();
        BotClient client = new BotClient(this, player, conn);
        // join where the work is, not at the world spawn (which would load and send the whole spawn area first)
        player.snapTo(x, y, z, 0.0f, 0.0f);
        server.getPlayerList().placeNewPlayer(conn, player, CommonListenerCookie.createInitial(profile, false));
        player.setGameMode(GameType.SURVIVAL);
        player.getInventory().clearContent();
        client.attach();
        client.adminTeleport(x, y, z);
        if (mcb.bot.Cheat.REACH) client.setReach(8.0);
        return client;
    }
}
