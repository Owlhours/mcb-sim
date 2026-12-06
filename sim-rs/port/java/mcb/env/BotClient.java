package mcb.env;

import it.unimi.dsi.fastutil.ints.Int2ObjectMaps;
import java.util.ArrayDeque;
import net.minecraft.world.level.LightLayer;
import net.minecraft.core.BlockPos;
import net.minecraft.world.entity.ai.attributes.Attributes;
import net.minecraft.core.Direction;
import net.minecraft.network.HashedStack;
import net.minecraft.network.protocol.Packet;
import net.minecraft.network.protocol.game.ClientboundBlockUpdatePacket;
import net.minecraft.network.protocol.game.ClientboundChunkBatchFinishedPacket;
import net.minecraft.network.protocol.game.ServerboundChunkBatchReceivedPacket;
import net.minecraft.network.protocol.game.ClientboundContainerClosePacket;
import net.minecraft.network.protocol.game.ClientboundOpenScreenPacket;
import net.minecraft.network.protocol.game.ClientboundPlayerPositionPacket;
import net.minecraft.network.protocol.game.ClientboundSectionBlocksUpdatePacket;
import net.minecraft.network.protocol.game.ServerboundContainerClickPacket;
import net.minecraft.network.protocol.game.ServerboundContainerClosePacket;
import net.minecraft.network.protocol.game.ServerboundPlayerActionPacket;
import net.minecraft.network.protocol.game.ServerboundPlayerLoadedPacket;
import net.minecraft.network.protocol.game.ServerboundSetCarriedItemPacket;
import net.minecraft.network.protocol.game.ServerboundUseItemOnPacket;
import net.minecraft.server.network.ServerGamePacketListenerImpl;
import net.minecraft.world.InteractionHand;
import net.minecraft.world.entity.player.Input;
import net.minecraft.world.inventory.AbstractContainerMenu;
import net.minecraft.world.inventory.ContainerInput;
import net.minecraft.world.item.ItemStack;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.phys.BlockHitResult;
import net.minecraft.world.phys.HitResult;
import net.minecraft.world.phys.Vec3;

/**
 * The bot's game client for a server-side bot player (the singleplayer mod and the headless runs): the planner's
 * {@link mcb.game.Client} on a {@link BotPlayer}. This is the only way the bot may observe or affect the world, and it offers exactly what
 * a person at a keyboard and mouse has: turn the view, hold movement keys, left/right click, pick a hotbar slot,
 * click slots in an open inventory/chest screen. One call to {@link #tick()} is one client tick followed by one
 * server tick.
 *
 * Fidelity notes. Movement is computed by the vanilla player physics from the key states (see {@link BotPlayer}).
 * Clicks follow the vanilla client's Minecraft.tick/handleKeybinds/startUseItem/startAttack/continueAttack and
 * MultiPlayerGameMode block-breaking logic, and reach the server through the server's real packet handlers
 * (ServerGamePacketListenerImpl.handleUseItemOn, handlePlayerAction, handleContainerClick ...), so every server-side
 * check (reach, placement rules, break timing, container validity) applies. What the crosshair points at is found
 * with the same ray cast the client uses (Entity.pick over block outline shapes, block interaction range).
 *
 * Where the vanilla client differs between game versions (the arm-swing packets, the teleport confirmation, ...) this
 * class asks {@link ClientProtocol}, which each version implements in its own overlay (adapter/versions/&lt;mc&gt;).
 */
public final class BotClient implements mcb.game.Client {
    private final Env env;
    public final BotPlayer player;
    private final FakeConnection conn;
    private ServerGamePacketListenerImpl net;

    // ---- inputs for the next tick ----
    private float yaw, pitch;
    private boolean kForward, kBack, kLeft, kRight, kJump, kSneak, kSprint;
    private boolean useHeld, attackHeld;
    private boolean useClick, attackClick;
    private int wantSlot = -1;
    private final ArrayDeque<int[]> screenClicks = new ArrayDeque<>();
    private boolean wantCloseScreen, wantOpenInventory;

    // ---- client-side state (mirrors Minecraft / MultiPlayerGameMode fields) ----
    private int rightClickDelay, missTime;
    private boolean isDestroying;
    private BlockPos destroyPos = new BlockPos(-1, -1, -1);
    private Direction destroyFace;        // MultiPlayerGameMode.destroyDirection (only kept where the version has it)
    private ItemStack destroyingItem = ItemStack.EMPTY;
    private float destroyProgress;
    private int destroyDelay;
    private int sequence;
    private boolean inventoryScreen;      // own inventory screen (client-side only)
    private int openContainerId = -1;     // server-opened container screen
    private HitResult hit;
    public long ticks;

    // ---- observations ----
    /** Block changes the server told this client about since the last drain: {x, y, z, stateId}. */
    private int[] changes = new int[256];
    private int nChanges;
    public long teleports;

    BotClient(Env env, BotPlayer player, FakeConnection conn) {
        this.env = env;
        this.player = player;
        this.conn = conn;
        conn.sink = this::onPacket;
    }

    void attach() {
        net = player.connection;
        net.handleAcceptPlayerLoad(new ServerboundPlayerLoadedPacket());
        yaw = player.getYRot();
        pitch = player.getXRot();
    }

    private final ArrayDeque<Integer> pendingTeleports = new ArrayDeque<>();

    public final java.util.TreeMap<String, Integer> packetStats = new java.util.TreeMap<>();
    public boolean collectPacketStats;

    private void onPacket(Packet<?> p) {
        if (collectPacketStats) packetStats.merge(p.getClass().getSimpleName(), 1, Integer::sum);
        if (p instanceof ClientboundBlockUpdatePacket b) {
            addChange(b.getPos(), b.getBlockState());
        } else if (p instanceof ClientboundSectionBlocksUpdatePacket s) {
            s.runUpdates(this::addChange);
        } else if (p instanceof ClientboundPlayerPositionPacket t) {
            pendingTeleports.add(t.id());
        } else if (p instanceof ClientboundChunkBatchFinishedPacket) {
            pendingBatchAcks++;
        } else if (p instanceof ClientboundOpenScreenPacket o) {
            openContainerId = o.getContainerId();
            if (tap != null) tap.screen(true, true);
        } else if (p instanceof ClientboundContainerClosePacket) {
            openContainerId = -1;
            if (tap != null) tap.screen(false, true);
        }
    }

    /** (MCB_REPLAY) The replay trace writer, or null (the default): see {@link TraceTap}. */
    public TraceTap tap;
    private boolean hitForced;

    private void addChange(BlockPos pos, BlockState state) {
        if (tap != null) tap.change(pos.getX(), pos.getY(), pos.getZ(), Block.getId(state));
        if (nChanges * 4 + 4 > changes.length) changes = java.util.Arrays.copyOf(changes, changes.length * 2);
        int i = nChanges++ * 4;
        changes[i] = pos.getX(); changes[i + 1] = pos.getY(); changes[i + 2] = pos.getZ(); changes[i + 3] = Block.getId(state);
    }

    private int pendingBatchAcks;

    /**
     * Protocol housekeeping a real client does on its own: confirm teleports, and acknowledge chunk batches (the
     * server only reports block changes in chunks it has finished sending, and only sends more chunks once the
     * previous batch is acknowledged).
     */
    private void acceptTeleports() {
        while (pendingBatchAcks > 0) {
            pendingBatchAcks--;
            net.handleChunkBatchReceived(new ServerboundChunkBatchReceivedPacket(25.0f));
        }
        while (!pendingTeleports.isEmpty()) {
            // ClientPacketListener.handleMovePlayer: confirm, and (since 26.3) stop breaking
            ClientProtocol.acceptTeleport(net, pendingTeleports.poll(), player);
            if (ClientProtocol.STOP_BREAK_ON_TELEPORT) stopDestroyBlock();
            teleports++;
        }
        if (nChanges < 0) throw new IllegalStateException();
    }

    /** Administrator action (site setup only, never used by the bot): put the player somewhere. */
    public void adminTeleport(double x, double y, double z) {
        net.teleport(x, y, z, yaw, pitch);
        acceptTeleports();
        player.setDeltaMovement(Vec3.ZERO);
        env.level.getChunkSource().move(player);
    }

    // ------------------------------------------------------------------ observation
    @Override public double x() { return player.getX(); }
    @Override public double y() { return player.getY(); }
    @Override public double z() { return player.getZ(); }
    @Override public mcb.game.Vec3 velocity() { Vec3 v = player.getDeltaMovement(); return new mcb.game.Vec3(v.x, v.y, v.z); }
    @Override public boolean onGround() { return player.onGround(); }
    @Override public boolean horizontalCollision() { return player.horizontalCollision; }
    @Override public float yaw() { return yaw; }
    @Override public float pitch() { return pitch; }
    @Override public mcb.game.Vec3 eye() { Vec3 e = player.getEyePosition(); return new mcb.game.Vec3(e.x, e.y, e.z); }
    @Override public double reach() { return player.blockInteractionRange(); }
    private BlockHitResult forcedHit;
    @Override public void forceHit(mcb.game.Hit h) {
        forcedHit = new BlockHitResult(new Vec3(h.px, h.py, h.pz), Direction.from3DDataValue(h.face), new BlockPos(h.x, h.y, h.z), false);
    }
    @Override public void setReach(double r) {
        var a = player.getAttribute(Attributes.BLOCK_INTERACTION_RANGE);
        if (a != null) a.setBaseValue(r);
    }
    @Override public boolean sneaking() { return player.isShiftKeyDown(); }
    @Override public float health() { return player.getHealth(); }
    @Override public boolean dead() { return player.isDeadOrDying(); }
    @Override public int food() { return player.getFoodData().getFoodLevel(); }
    @Override public long dayTime() { return Math.floorMod(env.level.getOverworldClockTime(), 24000L); }
    @Override public boolean thunder() { return env.level.isThundering(); }
    @Override public boolean sleeping() { return player.isSleeping(); }
    @Override public boolean usingItem() { return player.isUsingItem(); }
    @Override public int hostilesNear(double r) {
        return env.level.getEntities((net.minecraft.world.entity.Entity) null, player.getBoundingBox().inflate(r), e -> e instanceof net.minecraft.world.entity.monster.Enemy && e.isAlive() && e.distanceTo(player) <= r).size();
    }
    @Override public int blockLight(int x, int y, int z) { return env.level.getBrightness(LightLayer.BLOCK, new BlockPos(x, y, z)); }
    @Override public void allowItemUse(boolean on) { itemUse = on; }
    /** (survival) A use click that hits no block uses the held item (Minecraft.startUseItem's item branch). */
    boolean itemUse;

    /** What the client knows of the world (loaded chunks around the player). */
    public BlockState block(BlockPos pos) { return env.level.getBlockState(pos); }
    @Override public int blockAt(int x, int y, int z) { return Block.getId(env.level.getBlockState(new BlockPos(x, y, z))); }
    public net.minecraft.world.level.Level level() { return env.level; }
    @Override public boolean loaded(int x, int z) { return loaded(env.level, x, z); }
    @Override public boolean neighborSignal(int x, int y, int z) { return env.level.hasNeighborSignal(new BlockPos(x, y, z)); }

    /** Whether the chunk holding (x, z) is loaded in {@code level}. */
    public static boolean loaded(net.minecraft.world.level.Level level, int x, int z) { return level.hasChunk(x >> 4, z >> 4); }
    /** Chunks that arrived since the last call, as ChunkPos longs. The server-side bot is never sent chunks it has to
     *  read again (its site is pinned): always none. */
    @Override public long[] takeLoadedChunks() { return NO_CHUNKS; }
    private static final long[] NO_CHUNKS = new long[0];

    @Override public int changeCount() { return nChanges; }
    /** Returns the backing array of {x,y,z,stateId} quadruples; valid entries: changeCount(). Call clearChanges() after. */
    @Override public int[] changes() { return changes; }
    @Override public void clearChanges() { nChanges = 0; }

    /** MCB_RECOVER: items floating in water count as lying (seen and picked up; the bot swims to them with MCB_SWIM). */
    static final boolean RECOVER_WATER = mcb.bot.Sw.env("MCB_RECOVER") != null;
    @Override public int[] lyingItems(double r) {
        var list = player.level().getEntitiesOfClass(net.minecraft.world.entity.item.ItemEntity.class, player.getBoundingBox().inflate(r), e -> e.isAlive() && (e.onGround() || RECOVER_WATER && e.isInWater()));
        int[] out = new int[list.size() * 5];
        int k = 0;
        for (var e : list) {
            net.minecraft.core.BlockPos p = e.blockPosition();
            out[k++] = p.getX(); out[k++] = p.getY(); out[k++] = p.getZ();
            out[k++] = mcb.mc.BlockFacts.itemId(e.getItem().getItem()); out[k++] = e.getItem().getCount();
        }
        return out;
    }
    @Override public mcb.game.Stack inventorySlot(int i) { return stack(player.getInventory().getItem(i)); } // 0-8 hotbar, 9-35 main
    @Override public int count(int item) { return mcb.mc.Convert.count(player.getInventory(), item); }
    @Override public int selectedSlot() { return player.getInventory().getSelectedSlot(); }
    @Override public boolean screenOpen() { return inventoryScreen || openContainerId >= 0; }
    @Override public boolean containerOpen() { return openContainerId >= 0; }
    public AbstractContainerMenu menu() { return player.containerMenu; }
    @Override public int menuSize() { return player.containerMenu.slots.size(); }
    @Override public mcb.game.Stack menuSlot(int slot) { return stack(player.containerMenu.getSlot(slot).getItem()); }
    @Override public mcb.game.Stack cursor() { return stack(player.containerMenu.getCarried()); }
    @Override public String menuName() { return player.containerMenu.getClass().getSimpleName(); }
    /** The block face under the crosshair as of the last tick's pick (null if none within reach). */
    @Override public mcb.game.Hit lastHit() { return hit instanceof BlockHitResult b && b.getType() == HitResult.Type.BLOCK ? mcb.mc.Convert.hit(b) : null; }
    @Override public boolean isBreaking() { return isDestroying; }

    static mcb.game.Stack stack(ItemStack s) { return mcb.mc.Convert.stack(s); }

    // ------------------------------------------------------------------ inputs
    @Override public void look(float yaw, float pitch) {
        this.yaw = yaw;
        this.pitch = Math.max(-90.0f, Math.min(90.0f, pitch));
    }

    @Override public void keys(boolean forward, boolean back, boolean left, boolean right, boolean jump, boolean sneak, boolean sprint) {
        kForward = forward; kBack = back; kLeft = left; kRight = right; kJump = jump; kSneak = sneak; kSprint = sprint;
    }

    @Override public void releaseKeys() { keys(false, false, false, false, false, false, false); }
    @Override public void sneak(boolean s) { kSneak = s; }
    @Override public void jump(boolean j) { kJump = j; }

    /** Number key 1-9. */
    @Override public void selectSlot(int slot) { wantSlot = slot; }
    /** One press of the use button (right click) during the next tick. */
    @Override public void clickUse() { useClick = true; }
    /** One press of the attack button (left click) during the next tick. */
    @Override public void clickAttack() { attackClick = true; }
    @Override public void holdAttack(boolean held) { attackHeld = held; }
    @Override public void holdUse(boolean held) { useHeld = held; }

    /** 'E': open the own-inventory screen. While any screen is open, movement keys and world clicks are ignored. */
    @Override public void openInventory() { wantOpenInventory = true; }
    /** Esc. */
    @Override public void closeScreen() { wantCloseScreen = true; }
    /** A mouse click on a slot of the open screen (processed one per tick). */
    @Override public void clickSlot(int slot, int button, mcb.game.SlotClick type) { screenClicks.add(new int[] {slot, button, ContainerInput.valueOf(type.name()).ordinal()}); }
    @Override public int queuedSlotClicks() { return screenClicks.size(); }

    // ------------------------------------------------------------------ the tick
    /**
     * A fingerprint of everything the bot did, tick by tick: the view, the keys, the clicks, the slot and screen
     * actions it asked for, and where the player then was. Two runs with the same trace played the same course.
     * Observation only; it changes nothing.
     */
    public long trace = 0xcbf29ce484222325L;
    private void traceIn(long v) { trace = (trace ^ v) * 0x100000001b3L; }

    /** (multibot) The team this bot ticks with, and the thread its planner runs on; null: alone. */
    public Team team;
    Thread thread;

    /** (checks) Run at the end of each tick; null: nothing. */
    public Runnable afterTick;

    @Override public void tick() {
        tick0();
        if (tap != null) tap.tickEnd();
        if (afterTick != null) afterTick.run();
    }

    private void tick0() {
        ticks++;
        traceIn(Float.floatToIntBits(yaw)); traceIn(Float.floatToIntBits(pitch));
        traceIn((kForward ? 1 : 0) | (kBack ? 2 : 0) | (kLeft ? 4 : 0) | (kRight ? 8 : 0) | (kJump ? 16 : 0) | (kSneak ? 32 : 0) | (kSprint ? 64 : 0)
            | (useHeld ? 128 : 0) | (attackHeld ? 256 : 0) | (useClick ? 512 : 0) | (attackClick ? 1024 : 0) | (wantCloseScreen ? 2048 : 0) | (wantOpenInventory ? 4096 : 0));
        traceIn(wantSlot); traceIn(screenClicks.size());
        acceptTeleports();
        // view direction: the mouse turns the player continuously; by tick time the new angles are in effect
        player.setYRot(yaw);
        player.setXRot(pitch);
        player.setYHeadRot(yaw);

        // --- Minecraft.tick ---
        if (rightClickDelay > 0) rightClickDelay--;
        // MultiPlayerGameMode.tick -> ensureHasSentCarriedItem
        if (wantSlot >= 0 && wantSlot != player.getInventory().getSelectedSlot() && !screenOpen()) {
            net.handleSetCarriedItem(new ServerboundSetCarriedItemPacket(wantSlot));
            if (tap != null) tap.slot(wantSlot);
        }
        wantSlot = -1;
        if (!screenOpen()) {
            hit = player.pick(player.blockInteractionRange(), 1.0f, false);
            hitForced = forcedHit != null;
            if (forcedHit != null) { hit = forcedHit; forcedHit = null; }
            handleKeybinds();
            if (missTime > 0) missTime--;
        } else {
            hit = null;
            missTime = 10000;
            handleScreen();
        }
        useClick = false;
        attackClick = false;

        // --- LocalPlayer tick: movement from key states (no keys reach the player while a screen is open) ---
        player.pendingKeys = screenOpen() ? Input.EMPTY : new Input(kForward, kBack, kLeft, kRight, kJump, kSneak, kSprint);
        player.doTick();
        // On a real connection the client now reports its new position and the server's move handler updates
        // which chunks are kept loaded around the player; do that part here.
        if (!env.pinned()) env.level.getChunkSource().move(player);

        // --- the server's tick --- (multibot: once per round of the team, see Team)
        if (team != null) team.endTurn(this); else env.tick(player);
        acceptTeleports();
        traceIn(Double.doubleToLongBits(player.getX())); traceIn(Double.doubleToLongBits(player.getY())); traceIn(Double.doubleToLongBits(player.getZ()));
    }

    private void handleKeybinds() {
        if (wantOpenInventory) {
            wantOpenInventory = false;
            inventoryScreen = true;
            if (tap != null) tap.screen(true, false);
            return;
        }
        wantCloseScreen = false;
        boolean attackedInstantly = false;
        if (attackClick) attackedInstantly = startAttack();
        if (useClick) startUseItem();
        if (useHeld && rightClickDelay == 0 && !player.isUsingItem()) startUseItem();
        if (itemUse && !useHeld && player.isUsingItem()) net.handlePlayerAction(new ServerboundPlayerActionPacket(ServerboundPlayerActionPacket.Action.RELEASE_USE_ITEM, BlockPos.ZERO, Direction.DOWN));
        continueAttack(!attackedInstantly && attackHeld);
    }

    private void handleScreen() {
        env.noteAction();
        wantOpenInventory = false;
        if (wantCloseScreen) {
            wantCloseScreen = false;
            screenClicks.clear();
            boolean wasContainer = openContainerId >= 0;
            if (openContainerId >= 0) net.handleContainerClose(new ServerboundContainerClosePacket(openContainerId));
            else net.handleContainerClose(new ServerboundContainerClosePacket(player.inventoryMenu.containerId));
            openContainerId = -1;
            inventoryScreen = false;
            if (tap != null) tap.screen(false, wasContainer);
            return;
        }
        int[] c = screenClicks.poll();
        if (c != null) {
            AbstractContainerMenu menu = player.containerMenu;
            if (tap != null) tap.slotClick(c[0], c[1], c[2]);
            net.handleContainerClick(new ServerboundContainerClickPacket(menu.containerId, menu.getStateId(), (short) c[0], (byte) c[1],
                ContainerInput.values()[c[2]], Int2ObjectMaps.emptyMap(), HashedStack.EMPTY));
        }
    }

    // ---- Minecraft.startUseItem (main hand; the bot keeps its off hand empty) ----
    private void startUseItem() {
        if (isDestroying) return;
        rightClickDelay = 4;
        if (hit instanceof BlockHitResult b && b.getType() == HitResult.Type.BLOCK) {
            env.noteAction();
            if (tap != null) tap.beforeClick(TraceTap.USE, b.getBlockPos(), b.getDirection(), b.getLocation().x, b.getLocation().y, b.getLocation().z, hitForced);
            net.handleUseItemOn(new ServerboundUseItemOnPacket(InteractionHand.MAIN_HAND, b, ++sequence));
            if (tap != null) tap.afterClick();
            ClientProtocol.useSwing(net);
            if (tap != null) tap.swing(false);
        } else if (itemUse && !player.getMainHandItem().isEmpty()) {
            env.noteAction();
            net.handleUseItem(new net.minecraft.network.protocol.game.ServerboundUseItemPacket(InteractionHand.MAIN_HAND, ++sequence, yaw, pitch));
        }
    }

    // ---- Minecraft.startAttack, block case ----
    private boolean startAttack() {
        if (missTime > 0) return false;
        boolean instant = false;
        if (hit instanceof BlockHitResult b && b.getType() == HitResult.Type.BLOCK && !env.level.getBlockState(b.getBlockPos()).isAir()) {
            startDestroyBlock(b.getBlockPos(), b.getDirection());
            if (env.level.getBlockState(b.getBlockPos()).isAir()) instant = true;
        } else {
            missTime = 10;
        }
        ClientProtocol.attackSwing(net);
        if (tap != null) tap.swing(true);
        return instant;
    }

    // ---- Minecraft.continueAttack ----
    private void continueAttack(boolean down) {
        if (!down) missTime = 0;
        if (missTime > 0 || player.isUsingItem()) return;
        if (down && hit instanceof BlockHitResult b && b.getType() == HitResult.Type.BLOCK) {
            if (!env.level.getBlockState(b.getBlockPos()).isAir()) {
                if (continueDestroyBlock(b.getBlockPos(), b.getDirection())) { ClientProtocol.attackSwing(net); if (tap != null) tap.swing(true); }
            }
            return;
        }
        stopDestroyBlock();
    }

    // ---- MultiPlayerGameMode (survival branch) ----
    private boolean sameDestroyTarget(BlockPos pos) {
        return pos.equals(destroyPos) && ItemStack.isSameItemSameComponents(player.getMainHandItem(), destroyingItem);
    }

    private boolean startDestroyBlock(BlockPos pos, Direction face) {
        env.noteAction();
        if (player.blockActionRestricted(env.level, pos, player.gameMode.getGameModeForPlayer())) return false;
        if (!isDestroying || !sameDestroyTarget(pos)) {
            if (isDestroying) { net.handlePlayerAction(new ServerboundPlayerActionPacket(ServerboundPlayerActionPacket.Action.ABORT_DESTROY_BLOCK, destroyPos, face)); if (tap != null) tap.breakAbort(destroyPos); }
            BlockState state = env.level.getBlockState(pos);
            boolean instant = !state.isAir() && state.getDestroyProgress(player, env.level, pos) >= 1.0f;
            if (!instant) {
                isDestroying = true;
                destroyPos = pos.immutable();
                destroyingItem = player.getMainHandItem().copy();
                destroyProgress = 0.0f;
                if (ClientProtocol.REPORTS_BREAK_FACE) destroyFace = face;
            }
            // the server destroys the block itself when it computes the same instant-break condition
            if (tap != null) tap.beforeClick(TraceTap.BREAK_START, pos, face, 0, 0, 0, hitForced);
            net.handlePlayerAction(new ServerboundPlayerActionPacket(ServerboundPlayerActionPacket.Action.START_DESTROY_BLOCK, pos, face, ++sequence));
            if (tap != null) tap.afterClick();
        }
        return true;
    }

    private void stopDestroyBlock() {
        if (isDestroying) {
            net.handlePlayerAction(new ServerboundPlayerActionPacket(ServerboundPlayerActionPacket.Action.ABORT_DESTROY_BLOCK, destroyPos, Direction.DOWN));
            if (tap != null) tap.breakAbort(destroyPos);
            isDestroying = false;
            destroyProgress = 0.0f;
        }
    }

    private boolean continueDestroyBlock(BlockPos pos, Direction face) {
        if (destroyDelay > 0) {
            destroyDelay--;
            return true;
        }
        if (sameDestroyTarget(pos)) {
            BlockState state = env.level.getBlockState(pos);
            if (state.isAir()) {
                isDestroying = false;
                return false;
            }
            destroyProgress += state.getDestroyProgress(player, env.level, pos);
            if (destroyProgress >= 1.0f) {
                env.noteAction();
                isDestroying = false;
                if (tap != null) tap.beforeClick(TraceTap.BREAK_DONE, pos, face, 0, 0, 0, hitForced);
                net.handlePlayerAction(new ServerboundPlayerActionPacket(ServerboundPlayerActionPacket.Action.STOP_DESTROY_BLOCK, pos, face, ++sequence));
                if (tap != null) tap.afterClick();
                if (ClientProtocol.REPORTS_BREAK_FACE) destroyFace = null;
                destroyProgress = 0.0f;
                destroyDelay = 5;
            } else if (ClientProtocol.REPORTS_BREAK_FACE) {
                if (destroyFace != face) {
                    destroyFace = face;
                    ClientProtocol.breakFaceChanged(net, pos, face);
                }
            }
            return true;
        }
        return startDestroyBlock(pos, face);
    }
}
