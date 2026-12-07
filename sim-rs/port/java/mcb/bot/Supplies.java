package mcb.bot;

import mcb.build.ItemInfo;
import mcb.game.Stack;
import mcb.game.SlotClick;
import it.unimi.dsi.fastutil.ints.IntArrayList;
import it.unimi.dsi.fastutil.ints.IntOpenHashSet;
import java.util.ArrayList;
import java.util.BitSet;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.TreeMap;
import mcb.build.Site;
import mcb.build.StateInfo;
import mcb.game.Client;
import mcb.game.Oracle;

/** Trips to the supply chests: what to carry for the work ahead, what to put back, in which order to fetch. */
abstract class Supplies extends Scaffolds {
    Supplies(Client c, Grid g, Site site, Oracle oracle, Rules rules) { super(c, g, site, oracle, rules); }

    int scaffoldTrips, towerTrips, chestLogs;

    /** OFF_STOCK_A / OFF_STOCK_B (candidate "offstock"; off, flips to System.getenv("MCB_NO_OFFSTOCK") == null on acceptance; MCB_OFFSTOCK_A / MCB_OFFSTOCK_B
     *  switch one part on): see restock and Builder.deferredPass. */
    static final boolean OFF_STOCK_A = System.getenv("MCB_OFFSTOCK") != null || System.getenv("MCB_OFFSTOCK_A") != null;
    static final boolean OFF_STOCK_B = System.getenv("MCB_OFFSTOCK") != null || System.getenv("MCB_OFFSTOCK_B") != null;

    int missingNow(Map<Integer, Integer> need, int it) {
        Integer n = need.get(it);
        return n == null ? 0 : n - count(it);
    }

    /** (Registered containers) How far round the bot dropped temporary blocks are looked for. */
    static final double COLLECT_R = 12;
    /** (hugefix: DROPWATCH widens it for its sweeps) */
    double collectR = COLLECT_R;
    static final boolean NO_COLLECT = System.getenv("MCB_NO_COLLECT") != null;
    long lastCollect = Long.MIN_VALUE / 2;
    public long collectWalks, collected;
    final it.unimi.dsi.fastutil.ints.Int2LongOpenHashMap collectFailed = new it.unimi.dsi.fastutil.ints.Int2LongOpenHashMap();

    /** Inventory slots that the temporary blocks still to be taken on this trip need (those to be had). */
    int tempSlotsWanted(Map<Integer, Integer> need) {
        int n = 0;
        for (var e : need.entrySet()) {
            int it = e.getKey();
            if (!(isLoose(it) || it == towerItem) || inDepot(it) == 0) continue;
            int m = e.getValue() - count(it);
            if (m > 0) n += (Math.min(m, inDepot(it)) + ItemInfo.maxStack(it) - 1) / ItemInfo.maxStack(it);
        }
        return n;
    }

    public long swapsIn;
    /** Off with MCB_NO_SWAPIN: see swapIn. */
    static final boolean SWAP_IN = System.getenv("MCB_NO_SWAPIN") == null;

    /** (Client) The inventory is full and this chest has no room either (the build material fills it): the temporary
     *  blocks in slot s change places with the carried stack least wanted - one not needed at all first - through the
     *  cursor. The chest's contents are read off the screen afterwards. */
    boolean swapIn(Site.Stock s, Map<Integer, Integer> need) {
        int victim = -1; long worst = Long.MIN_VALUE;
        for (int inv = 0; inv < 36; inv++) {
            Stack st = c.inventorySlot(inv);
            if (st.isEmpty() || isLoose(st.getItem()) || st.getItem() == towerItem || st.getItem() == mustFetch) continue;
            int it = st.getItem();
            long left = need.containsKey(it) ? Math.max(0, need.get(it) - (count(it) - st.getCount())) : 0;
            // what is carried beyond the need first, then the least needed
            long score = left <= 0 ? 1_000_000L + st.getCount() : -left;
            if (score > worst) { worst = score; victim = inv; }
        }
        if (victim < 0) return false;
        int menuSlot = invSlot(victim);
        if (menuSlot >= c.menuSize()) return false;
        int before = count(s.item);
        c.clickSlot(menuSlot, 0, SlotClick.PICKUP); tick();
        c.clickSlot(s.slot, 0, SlotClick.PICKUP); tick();
        c.clickSlot(menuSlot, 0, SlotClick.PICKUP); tick();
        if (!c.cursor().isEmpty()) { c.clickSlot(s.slot, 0, SlotClick.PICKUP); tick(); }
        if (verbose) log("swapped " + s.item + " in for slot " + victim + ": now " + count(s.item) + " (was " + before + ")");
        return count(s.item) > before;
    }

    boolean isLoose(int it) {
        if (it == scaffoldItem) return true;
        for (int st : looseStates) if (StateInfo.item[st] == it) return true;
        return false;
    }

    /** THRIFT (client sites; off with MCB_NO_THRIFT, threshold MCB_THRIFT_MIN, default 160): the loose temporary blocks
     *  the bot still has - carried and in the containers - are fewer than THRIFT_MIN. From then on what its breaking
     *  drops is picked up whenever there is room, not only once it carries fewer than 16: lying about, it vanishes
     *  after five minutes, and on tall builds that was a third of the 320 the bench gives. Builds that never run low
     *  never get here. */
    static final boolean THRIFT = System.getenv("MCB_NO_THRIFT") == null;
    static final int THRIFT_MIN = Integer.parseInt(System.getenv().getOrDefault("MCB_THRIFT_MIN", "160"));

    /** PICKUP (off with MCB_NO_PICKUP; threshold MCB_PICKUP_MIN, default 1000): the temporary blocks the bot has in all -
     *  loose blocks and scaffolding, carried and in the supplies - are fewer than PICKUP_MIN, so the supply is finite and
     *  what its breaking drops is worth picking up again. A depot whose chests hold only that few (a capped depot: the
     *  stand-in for the client's ~320 temporary blocks) is then treated as the client treats its registered containers:
     *  their real counts are used (looseInStock, thrifty, reclaimLoose, collectDrops) instead of "always plenty". And on
     *  any site, its own drops lying close by are picked up whenever it has room for them (collectDrops), not only once
     *  it runs low (THRIFT: fewer than 160): left lying they despawn after 6000 ticks. A plentiful depot never gets here
     *  (latched once found: a depot is not refilled), so nothing changes there. */
    static final boolean PICKUP = System.getenv("MCB_NO_PICKUP") == null;
    static final int PICKUP_MIN = Integer.parseInt(System.getenv().getOrDefault("MCB_PICKUP_MIN", "1000"));
    private boolean pickupLatched;
    public long pickupCollects;
    /** (pickup experiment, counts) collectDrops: throttled, on rope, in the air, nothing wanted, none lying, none takeable, done */
    public final long[] pickWhy = new long[7];

    /** Are the temporary blocks to be had few enough to count (see PICKUP)? Client sites: always (as before). */
    boolean finiteSupply() {
        if (!depot) return true;
        if (!PICKUP) return false;
        if (pickupLatched) return true;
        long n = looseCarried() + inDepot(scaffoldItem) + count(towerItem) + inDepot(towerItem);
        return pickupLatched = n < PICKUP_MIN;
    }

    /** PICKUP: drops of temporary blocks are picked up whenever there is room (see PICKUP). */
    /** PICKUP: items walked to in one go (was 8: a long way taken in drops more than that) - MCB_PICK_ROUNDS */
    static final int PICK_ROUNDS = Integer.parseInt(System.getenv().getOrDefault("MCB_PICK_ROUNDS", "48"));
    static final boolean PICK_DIAG = System.getenv("MCB_PICK_DIAG") != null;
    static final boolean PICK_CLIMB = System.getenv("MCB_NO_PICKCLIMB") == null;
    static final int PICK_CLIMB_MIN = Integer.parseInt(System.getenv().getOrDefault("MCB_PICK_CLIMB_MIN", "1"));
    public long pickClimbs;
    /** Own drops (loose blocks, scaffolding) lying within 2 blocks of (x, y, z) at the same level, from a lyingItems list. */
    int lyingAt(int[] li, int x, int y, int z) {
        int n = 0;
        for (int k = 0; k + 4 < li.length; k += 5)
            if ((isLoose(li[k + 3]) || li[k + 3] == towerItem) && li[k + 1] == y && Math.abs(li[k] - x) <= 2 && Math.abs(li[k + 2] - z) <= 2) n += li[k + 4];
        return n;
    }
    static final boolean PICK_ROPE = System.getenv("MCB_NO_PICKROPE") == null;
    static final int PICK_ROOM = System.getenv("MCB_NO_PICKROOM") != null ? 0 : Integer.parseInt(System.getenv().getOrDefault("MCB_PICK_ROOM", "4"));

    boolean pickupMode() { return PICKUP && finiteSupply() && freeSlots() > 0; }

    boolean thrifty() {
        if (!THRIFT || !finiteSupply()) return false;
        int n = looseCarried();
        if (looseStates.length == 0) n += inDepot(scaffoldItem);
        else for (int k = 0; k < looseStates.length; k++) {
            int it = StateInfo.item[looseStates[k]];
            boolean seen = false;
            for (int j = 0; j < k && !seen; j++) seen = StateInfo.item[looseStates[j]] == it;
            if (!seen) n += inDepot(it);
        }
        return n < THRIFT_MIN;
    }

    int looseCarried() {
        if (looseStates.length == 0) return count(scaffoldItem);
        int n = 0;
        for (int st : looseStates) n += count(StateInfo.item[st]);
        return n;
    }

    /**
     * (Registered containers, on a real server: what the bot breaks drops) Short of temporary blocks: the loose blocks
     * and scaffolding lying round about - its own, broken on the way - are walked over and picked up, nearest first,
     * before they vanish (a route without new temporary blocks or breaking anything). True if it got any.
     */
    boolean looseInStock() {
        if (!finiteSupply() || inDepot(scaffoldItem) > 0) return true;
        for (int st : looseStates) if (inDepot(StateInfo.item[st]) > 0) return true;
        return false;
    }

    /** Client: when the loose blocks run low and the chests have none left, the bot takes back temporary loose blocks
     *  that stand in the build from earlier (pieces of ways it could not take down at the time) - first those within
     *  reach, then the nearest one it can walk to - except a block its way back to the chests needs. What drops is
     *  picked up (collectDrops). Off with MCB_NO_RECLAIM. */
    static final boolean RECLAIM = System.getenv("MCB_NO_RECLAIM") == null;
    long lastReclaim;
    public long reclaimed;

    boolean reclaimLoose() {
        if (!finiteSupply() || !RECLAIM || ticks - lastReclaim < 200 || !rope.isEmpty() || !c.onGround() || cleaning) return false;
        if (looseCarried() >= 16 || looseInStock()) return false;
        lastReclaim = ticks;
        String old = enter("reclaim");
        int got = 0;
        try {
            boolean open = wayOut(cx(), cy(), cz());
            int x = cx(), y = cy(), z = cz();
            var e = c.eye();
            for (int dy = 5; dy >= -4; dy--) for (int dz = -4; dz <= 4; dz++) for (int dx = -4; dx <= 4; dx++) {
                int tx = x + dx, ty = y + dy, tz = z + dz;
                if (!g.in(tx, ty, tz) || (dx == 0 && dz == 0 && dy <= -1)) continue;
                int si = g.idx(tx, ty, tz);
                if (!scaffold.contains(si) || StateInfo.scaffolding[g.cur[si]] || !isLoose(StateInfo.item[g.cur[si]])) continue;
                if (open && cutsOff(si)) continue;
                if (findBreak(tx, ty, tz, e.x, e.y, e.z, click) && breakBlock(tx, ty, tz, click.ax, click.ay, click.az, Math.max(80, breakTicks(g.get(tx, ty, tz))))) {
                    got++;
                    if (!c.onGround()) settle();
                    e = c.eye();
                }
            }
            if (got == 0) {
                // nothing within reach: the nearest one it can get at (by walking: no new temporary blocks for it)
                int best = -1; long bd = Long.MAX_VALUE;
                for (int i : scaffold) {
                    if (StateInfo.scaffolding[g.cur[i]] || !isLoose(StateInfo.item[g.cur[i]]) || reclaimFailed.contains(i)) continue;
                    long d = Math.abs(g.xOf(i) - x) + Math.abs(g.yOf(i) - y) * 2L + Math.abs(g.zOf(i) - z);
                    if (d < bd && d <= 48) { bd = d; best = i; }
                }
                if (best >= 0) {
                    boolean ok;
                    noScaffoldNav = true;
                    try { ok = removeScaffold(best); } finally { noScaffoldNav = false; }
                    if (ok) got++; else reclaimFailed.add(best);
                }
            }
        } finally { activity = old; }
        reclaimed += got;
        if (got > 0) { lastCollect = 0; collectDrops(); }
        return got > 0;
    }
    final it.unimi.dsi.fastutil.ints.IntOpenHashSet reclaimFailed = new it.unimi.dsi.fastutil.ints.IntOpenHashSet();

    /** Would the bot, with the block in cell gone, have no way back to the chests from where it stands? */
    boolean cutsOff(int cell) {
        char was = g.cur[cell];
        g.cur[cell] = 0;
        boolean usableWas = witnessUsable, learnWas = witnessLearn;
        witnessUsable = false; witnessLearn = false;
        try { return !wayOut(cx(), cy(), cz()); }
        finally { witnessUsable = usableWas; witnessLearn = learnWas; g.cur[cell] = was; }
    }

    boolean collectDrops() { return collectDrops(ItemInfo.NONE); }

    /** ... and (want: a build block none of which is carried or in the containers any more) what of it lies about -
     *  build blocks the bot broke (taken up again, or mined through) drop like any other. */
    boolean collectDrops(int want) { return collectDrops(want, false); }

    /** PICKUP: right after the bot took pieces down - what they dropped lies by it now; not held back by the 100-tick pause. */
    void undoPick() {
        if (!finiteSupply() || !c.onGround() || cy() - g.oy < 3) return;
        int before = looseCarried() + count(towerItem);
        String old = enter("collect");
        boolean nsn = noScaffoldNav;
        noScaffoldNav = true;
        try {
            for (int round = 0; round < 12; round++) {
                int[] li = c.lyingItems(UNDO_PICK_R);
                int best = -1; double bd = Double.MAX_VALUE;
                for (int k = 0; k + 4 < li.length; k += 5) {
                    int it = li[k + 3];
                    if (!isLoose(it) && it != towerItem) continue;
                    int x = li[k], y = li[k + 1], z = li[k + 2];
                    if (!g.in(x, y, z) || Math.abs(y - cy()) > 2 || (cx() == x && cy() == y && cz() == z)) continue;
                    if (ticks - collectFailed.getOrDefault(g.idx(x, y, z), Long.MIN_VALUE / 2) < 1200) continue;
                    double dx = x + 0.5 - c.x(), dz = z + 0.5 - c.z(), d = dx * dx + dz * dz;
                    if (d < bd) { bd = d; best = k; }
                }
                if (best < 0) break;
                int x = li[best], y = li[best + 1], z = li[best + 2];
                int had = looseCarried() + count(towerItem);
                boolean ok = search(x, y, z, 6000) && travel();
                for (int w = 0; w < 3; w++) tick();
                if (!ok || looseCarried() + count(towerItem) <= had) collectFailed.put(g.idx(x, y, z), ticks);
            }
        } finally { noScaffoldNav = nsn; activity = old; }
        int got = looseCarried() + count(towerItem) - before;
        undoPicks++;
        if (got > 0) { undoPickGot += got; collected += got; checkScaffold(); }
    }

    boolean collectFresh() { return pickupMode() && collectDrops(ItemInfo.NONE, PICK_FRESH); }
    /** PICK_FRESH (with PICKUP; off with MCB_NO_PICKFRESH): see collectFresh. */
    static final boolean PICK_FRESH = System.getenv("MCB_NO_PICKFRESH") == null;

    boolean collectDrops(int want, boolean fresh) {
        boolean pick = pickupMode();
        // PICK_ROPE (with PICKUP; off with MCB_NO_PICKROPE): up on its own way too (the rope not yet taken in), for drops on
        // the floor it stands on, close by - most of what is lost lies on the build's upper floors, where the bot was
        boolean onRope = !rope.isEmpty();
        if (!finiteSupply() || NO_COLLECT) return false;
        if (!fresh && ticks - lastCollect < 100) { pickWhy[0]++; return false; }
        if (onRope && !(pick && PICK_ROPE)) { pickWhy[1]++; return false; }
        if (!c.onGround()) { pickWhy[2]++; return false; }
        boolean wantLoose = (looseCarried() < 16 && !looseInStock()) || (thrifty() && freeSlots() > 0) || pick, wantTower = (count(towerItem) < 8 && inDepot(towerItem) == 0) || pick;
        boolean wantItem = want != ItemInfo.NONE && count(want) == 0 && inDepot(want) == 0;
        if (!wantLoose && !wantTower && !wantItem) { pickWhy[3]++; if (verbose && PICK_DIAG) log("PICKDIAG nothing wanted free=" + freeSlots() + " fresh=" + fresh); return false; }
        lastCollect = ticks;
        String old = enter("collect");
        int before = looseCarried() + count(towerItem) + (wantItem ? count(want) : 0);
        try {
            // PICKUP: a piece that went a moment ago - what it dropped is still falling (only items on the ground are seen)
            if (pick) for (int w = 0; w < 16 && ticks - lastTempGone < 16; w++) tick();
            for (int round = 0; round < (pick ? PICK_ROUNDS : 8); round++) {
                int[] li = c.lyingItems(onRope ? 8 : collectR);
                int best = -1;
                double bd = Double.MAX_VALUE;
                for (int k = 0; k + 4 < li.length; k += 5) {
                    int it = li[k + 3];
                    if (!((wantLoose && isLoose(it)) || (wantTower && it == towerItem) || (wantItem && it == want))) continue;
                    int x = li[k], y = li[k + 1], z = li[k + 2];
                    if (!g.in(x, y, z) || (cx() == x && cy() == y && cz() == z)) continue;
                    if (onRope && Math.abs(y - cy()) > 1) continue;
                    int key = g.idx(x, y, z);
                    if (ticks - collectFailed.getOrDefault(key, Long.MIN_VALUE / 2) < 1200) continue;
                    double dx = x + 0.5 - c.x(), dy = y - c.y(), dz = z + 0.5 - c.z();
                    double d = dx * dx + dy * dy * 4 + dz * dz;
                    if (d < bd) { bd = d; best = k; }
                }
                if (best < 0) { pickWhy[round == 0 ? (li.length == 0 ? 4 : 5) : 6]++; break; }
                int x = li[best], y = li[best + 1], z = li[best + 2];
                int had = looseCarried() + count(towerItem) + (wantItem ? count(want) : 0);
                boolean ok;
                noScaffoldNav = true;
                try {
                    ok = search(x, y, z, 20000);
                    // PICK_CLIMB (with PICKUP; off with MCB_NO_PICKCLIMB): a heap of its own drops up on the build, out of
                    // walking reach - most of what is lost lies on its upper floors - is climbed to with the usual ways,
                    // which it takes in again (and picks up) after; only with loose blocks enough to climb, and not from
                    // its own way up
                    if (!ok && pick && PICK_CLIMB && !onRope && looseCarried() >= 16 && lyingAt(li, x, y, z) >= PICK_CLIMB_MIN) {
                        noScaffoldNav = false;
                        ok = search(x, y, z, 20000);
                        if (ok) pickClimbs++;
                    }
                    ok = ok && travel();
                } finally { noScaffoldNav = false; }
                for (int w = 0; w < 3; w++) tick();
                collectWalks++;
                if (!ok || looseCarried() + count(towerItem) + (wantItem ? count(want) : 0) <= had) collectFailed.put(g.idx(x, y, z), ticks);
                if (verbose && PICK_DIAG) log("PICKDIAG item " + rel(x, y, z) + " ok=" + ok + " got=" + (looseCarried() + count(towerItem) - had) + " free=" + freeSlots() + " fresh=" + fresh + " round=" + round);
                if (wantItem && count(want) > 0) break;
            }
        } finally { activity = old; }
        int got = looseCarried() + count(towerItem) + (wantItem ? count(want) : 0) - before;
        if (got > 0) { collected += got; if (pick) pickupCollects += got; checkScaffold(); }
        return got > 0;
    }

    /** LOOSE_ALL (client sites with several loose kinds; off with MCB_NO_LOOSEALL): the loose blocks carried are all
     *  kinds together (Builder's "loose blocks low"), and restock keeps the kinds it carries; see restock0Impl. */
    static final boolean LOOSE_ALL = System.getenv("MCB_NO_LOOSEALL") == null;

    /**
     * (The client mod, after a death) Picks up what lies within r of (x, y, z), where the player died: everything
     * there is its own. Walks to each item it sees, nearest first, without new temporary blocks (it carries none);
     * if it sees none, it first walks to the ground under the spot and looks again. Gives up on an item it cannot
     * get to, and stops after maxTicks. Returns the number of items it picked up.
     */

    public int pickUpAround(int x, int y, int z, double r, long maxTicks) { return pickUpAround(x, y, z, r, maxTicks, false); }

    /** (restock) Fetch just this, not the usual load; null: the usual. */
    Map<Integer, Integer> fetchOnly;

    /**
     * (The client mod, after a death, when what it picked up with {@link #pickUpAround} and what the containers hold
     * is not enough) The rest of what lies within r of (x, y, z) is where the bot cannot walk: on the walls or the
     * roof where it died. A second try that climbs to it: first temporary blocks from the containers (only those) if
     * it carries too few, then each item with the usual ways up, which are all taken down again after (the rope, then
     * a clean-up of whatever else it put up). Call it after
     * {@link #survey}. Returns the number of items it picked up there.
     */
    public int pickUpAroundClimbing(int x, int y, int z, double r, long maxTicks) {
        long start = ticks;
        int before = lyingAround(x, y, z, r);
        if (before == 0) return 0;
        if (looseCarried() < 32 && looseInStock()) {
            fetchOnly = new LinkedHashMap<>();
            fetchOnly.put(scaffoldItem, 64);
            try { restock0(0); } finally { fetchOnly = null; }
            checkScaffold();
        }
        pickUpAround(x, y, z, r, Math.max(1, maxTicks - (ticks - start)), true);
        if (!rope.isEmpty()) undoRope();
        // (what it put up on the way and could not take down with the rope: the build that follows does not know it)
        if (!scaffold.isEmpty()) cleanup();
        return Math.max(0, before - lyingAround(x, y, z, r));
    }

    /** The items lying within r of (x, y, z). */
    public int lyingAround(int x, int y, int z, double r) {
        int[] li = c.lyingItems(96);
        int n = 0;
        for (int k = 0; k + 4 < li.length; k += 5) {
            double sx = li[k] - x, sy = li[k + 1] - y, sz = li[k + 2] - z;
            if (sx * sx + sy * sy + sz * sz <= r * r) n += li[k + 4];
        }
        return n;
    }

    int pickUpAround(int x, int y, int z, double r, long maxTicks, boolean climb) {
        long start = ticks;
        int before = carriedItems();
        String old = enter("collect");
        noScaffoldNav = !climb;
        it.unimi.dsi.fastutil.ints.Int2IntOpenHashMap failed = new it.unimi.dsi.fastutil.ints.Int2IntOpenHashMap();
        boolean walkedThere = false;
        try {
            for (int round = 0; round < 200 && ticks - start < maxTicks; round++) {
                int[] li = c.lyingItems(96);
                int best = -1;
                double bd = Double.MAX_VALUE;
                for (int k = 0; k + 4 < li.length; k += 5) {
                    int ix = li[k], iy = li[k + 1], iz = li[k + 2];
                    double sx = ix - x, sy = iy - y, sz = iz - z;
                    if (sx * sx + sy * sy + sz * sz > r * r) continue;
                    // (one cell outside the grid: picked up from the edge cell beside it - the reach is a block)
                    int jx = Math.max(g.x0, Math.min(g.x0 + g.nx - 1, ix)), jz = Math.max(g.z0, Math.min(g.z0 + g.nz - 1, iz));
                    if (Math.abs(jx - ix) > 1 || Math.abs(jz - iz) > 1 || !g.in(jx, iy, jz) || failed.get(g.idx(jx, iy, jz)) >= 2) continue;
                    li[k] = jx; li[k + 2] = jz; ix = jx; iz = jz;
                    double dx = ix + 0.5 - c.x(), dy = iy - c.y(), dz = iz + 0.5 - c.z();
                    double d = dx * dx + dy * dy * 4 + dz * dz;
                    if (d < bd) { bd = d; best = k; }
                }
                if (best < 0) {
                    if (walkedThere) break;
                    walkedThere = true;
                    int gy = groundUnder(x, y, z);
                    if (gy != Integer.MIN_VALUE && !(cx() == x && cy() == gy && cz() == z) && search(x, gy, z, 200000)) travel();
                    for (int w = 0; w < 10; w++) tick();
                    continue;
                }
                int ix = li[best], iy = li[best + 1], iz = li[best + 2];
                int had = carriedItems();
                boolean ok = (cx() == ix && cy() == iy && cz() == iz) || (search(ix, iy, iz, 100000) && travel());
                for (int w = 0; w < 12 && ok && carriedItems() <= had; w++) tick();   // (an item can be picked up only after a moment)
                collectWalks++;
                if (!ok || carriedItems() <= had) {
                    failed.addTo(g.idx(ix, iy, iz), ok ? 1 : 2);
                    if (verbose) log("pick up: no item from " + rel(ix, iy, iz) + (ok ? " (got there)" : " (no way there)") + " climb=" + climb + " loose=" + looseCarried() + " cell=" + StateInfo.name(g.get(ix, iy, iz)) + " below=" + StateInfo.name(g.get(ix, iy - 1, iz)));
                }
            }
        } finally { noScaffoldNav = false; activity = old; }
        int got = Math.max(0, carriedItems() - before);
        collected += got;
        return got;
    }

    /** The first cell at or below (x, y, z) the bot could stand in: two free cells over a solid one. */
    int groundUnder(int x, int y, int z) {
        for (int yy = Math.min(y, g.y0 + g.ny - 2); yy > g.y0; yy--) {
            if (!g.in(x, yy, z)) return Integer.MIN_VALUE;
            if (g.get(x, yy, z) == 0 && g.get(x, yy + 1, z) == 0 && g.get(x, yy - 1, z) != 0) return yy;
        }
        return Integer.MIN_VALUE;
    }

    int carriedItems() {
        int n = 0;
        for (int i = 0; i < 36; i++) n += c.inventorySlot(i).getCount();
        return n;
    }

    /** Goes to the chests and loads up for the cells still to do, lowest layers first. */
    static final boolean RESTOCK_GUARD = System.getenv("MCB_NO_RESTOCKGUARD") == null;
    public long restockGuards;
    // ---- STARVE (huge experiment; MCB_STARVE=1, armed from a checkpoint's tick): with a finite supply that has run out
    // (carried + in the chests < STARVE_MIN temporary blocks) while many of the bot's own pieces still stand (>=
    // STARVE_STAND: ropes it could not walk back to, columns, pillars at the build's edge), the scaffolding clean-up of the
    // end game is had now, mid-build, and what falls is picked up: the supply is back in the bot's hands instead of
    // standing about while the main pass puts off every cell that needs a stand.
    static final int STARVE_MIN = Integer.parseInt(System.getenv().getOrDefault("MCB_STARVE_MIN", "24"));
    static final int STARVE_STAND = Integer.parseInt(System.getenv().getOrDefault("MCB_STARVE_STAND", "40"));
    static final long STARVE_GAP = Long.parseLong(System.getenv().getOrDefault("MCB_STARVE_GAP", "20000"));
    long lastStarve = -1000000, starveRuns, starveTicks, starveFreed;
    boolean starving;
    void starveCheck() {
        if (starving || cleaning || !Ckpt.cand("MCB_STARVE", ticks) || !finiteSupply()) return;
        long have = looseCarried() + count(towerItem) + inDepot(scaffoldItem) + inDepot(towerItem);
        if (have >= STARVE_MIN || scaffold.size() < STARVE_STAND || ticks - lastStarve < STARVE_GAP) return;
        starving = true;
        lastStarve = ticks;
        long t0 = ticks; int s0 = scaffold.size();
        if (verbose) log("STARVE: " + have + " temporary blocks to hand, " + s0 + " standing: clean-up now");
        boolean wasMain = mainDone;
        try {
            if (!rope.isEmpty()) undoRope();
            cleanup();
            collectDrops();
        } finally { starving = false; }
        starveRuns++; starveTicks += ticks - t0; starveFreed += s0 - scaffold.size();
        if (verbose) log("STARVE: done in " + (ticks - t0) + " ticks, standing " + s0 + " -> " + scaffold.size() + ", carried loose/scaffolding " + looseCarried() + "/" + count(towerItem));
    }

    // ---- BOUND (huge experiment; MCB_BOUND=1, armed from a checkpoint's tick): with a finite supply the bot keeps its
    // standing temporary pieces bounded. When more than BOUND_FRAC of all the temporary blocks it has (standing +
    // carried + in the containers, taken at the first check) stand, it takes down its own pieces within BOUND_R
    // blocks of where it is (not the rope in use), nearest first, with nothing new put up, until BOUND_LOW of them
    // stand or none near is left; the drops are picked up as with any take-down. Checked every BOUND_GAP ticks.
    static final double BOUND_FRAC = Double.parseDouble(System.getenv().getOrDefault("MCB_BOUND_FRAC", "0.4"));
    static final double BOUND_LOW = Double.parseDouble(System.getenv().getOrDefault("MCB_BOUND_LOW", "0.2"));
    static final int BOUND_R = Integer.parseInt(System.getenv().getOrDefault("MCB_BOUND_R", "12"));
    static final long BOUND_GAP = Long.parseLong(System.getenv().getOrDefault("MCB_BOUND_GAP", "1500"));
    long boundRuns, boundTicks, boundFreed, lastBound = -1000000, boundTotal = -1;
    /** MCB_BOUND_IDLE (with BOUND): only pieces that serve no cell still to be built (none within BOUND_IDLE_D across and
     *  8 below to 2 above) are taken down - the others are the ones the next cells need. */
    static final boolean BOUND_IDLE = Sw.env("MCB_BOUND_IDLE") != null;
    static final int BOUND_IDLE_D = Integer.parseInt(System.getenv().getOrDefault("MCB_BOUND_IDLE_D", "4"));
    boolean idlePiece(int x, int y, int z) {
        for (int yy = Math.max(g.oy, y - 8); yy <= Math.min(g.oy + g.sy - 1, y + 2); yy++)
            for (int zz = Math.max(g.oz, z - BOUND_IDLE_D); zz <= Math.min(g.oz + g.sz - 1, z + BOUND_IDLE_D); zz++)
                for (int xx = Math.max(g.ox, x - BOUND_IDLE_D); xx <= Math.min(g.ox + g.sx - 1, x + BOUND_IDLE_D); xx++)
                    if (needs(g.idx(xx, yy, zz))) return false;
        return true;
    }
    boolean bounding;

    void boundCheck() {
        if (bounding || cleaning || starving || quarrying || restocking || !Ckpt.cand("MCB_BOUND", ticks) || !finiteSupply() || ticks - lastBound < BOUND_GAP) return;
        lastBound = ticks;
        long carried = looseCarried() + count(towerItem);
        for (int st : looseStates) carried += inDepot(StateInfo.item[st]);
        if (looseStates.length == 0) carried += inDepot(scaffoldItem);
        carried += inDepot(towerItem);
        long total = scaffold.size() + carried;
        if (boundTotal < 0 || total > boundTotal) boundTotal = total;   // (what the bot has had at most: lost pieces still count)
        if (scaffold.size() <= BOUND_FRAC * boundTotal || !c.onGround()) return;
        bounding = true;
        long t0 = ticks; int s0 = scaffold.size();
        String old = enter("bound");
        boolean nsn = noScaffoldNav;
        noScaffoldNav = true;
        try {
            if (!rope.isEmpty()) undoRope();
            it.unimi.dsi.fastutil.ints.IntOpenHashSet tried = new it.unimi.dsi.fastutil.ints.IntOpenHashSet();
            for (int k = 0; k < 400 && scaffold.size() > BOUND_LOW * boundTotal; k++) {
                int best = -1; long bestD = Long.MAX_VALUE;
                int bx = cx(), by = cy(), bz = cz();
                for (int i : scaffold) {
                    if (tried.contains(i)) continue;
                    int x = g.xOf(i), y = g.yOf(i), z = g.zOf(i);
                    int dh = Math.max(Math.abs(x - bx), Math.abs(z - bz));
                    if (dh > BOUND_R) continue;
                    if (BOUND_IDLE && !idlePiece(x, y, z)) continue;
                    // highest first within a column (pillars come down from the top), then nearest
                    long d = dh * 1000L - y;
                    if (d < bestD) { bestD = d; best = i; }
                }
                if (best < 0) break;
                tried.add(best);
                removeScaffold(best);
            }
        } finally { noScaffoldNav = nsn; activity = old; bounding = false; }
        boundRuns++; boundTicks += ticks - t0; boundFreed += s0 - scaffold.size();
        if (verbose) log("BOUND: " + s0 + " -> " + scaffold.size() + " standing (of " + boundTotal + ") in " + (ticks - t0) + " ticks");
    }

    // ---- DROPWATCH (huge experiment; MCB_DROPWATCH=1, armed from a checkpoint's tick): with a finite supply, every
    // DW_GAP ticks (well inside the 6,000-tick despawn time) the bot looks for its own temporary drops within DW_R blocks
    // and, if there are any, goes to collect them (the usual collect, with its climb for heaps up on the build). Most of
    // what was lost lay on the build's upper floors, inside the footprint, where pieces were taken down from beside.
    static final long DW_GAP = Long.parseLong(System.getenv().getOrDefault("MCB_DW_GAP", "2500"));
    static final double DW_R = Double.parseDouble(System.getenv().getOrDefault("MCB_DW_R", "96"));
    long dwRuns, dwGot, lastDw = -1000000;
    boolean dwBusy;
    void dropWatch() {
        if (dwBusy || cleaning || restocking || !Ckpt.cand("MCB_DROPWATCH", ticks) || !finiteSupply() || ticks - lastDw < DW_GAP || !rope.isEmpty() || !c.onGround()) return;
        lastDw = ticks;
        int[] li = c.lyingItems(DW_R);
        int n = 0;
        for (int k = 0; k + 4 < li.length; k += 5) if (isLoose(li[k + 3]) || li[k + 3] == towerItem) n += li[k + 4];
        if (n == 0) return;
        dwBusy = true;
        int before = looseCarried() + count(towerItem);
        collectR = DW_R;
        try { collectDrops(ItemInfo.NONE, true); } finally { collectR = COLLECT_R; dwBusy = false; }
        dwRuns++; dwGot += Math.max(0, looseCarried() + count(towerItem) - before);
    }

    // ---- QUARRY (huge experiment; MCB_QUARRY=1, armed from a checkpoint's tick): the finite supply of temporary blocks is
    // renewed from the ground, as a survival player digs dirt. When the bot is down to fewer than QUARRY_MIN temporary
    // blocks (carried + in the containers), it digs ground blocks (grass, dirt) of the grid's margin - outside the build
    // box and two blocks clear of it and of the containers - standing on each and breaking it underfoot (a 1-block drop;
    // the item lands on the bot and is picked up), up to QUARRY_N blocks a trip. Needs a loose-block kind that the target
    // does not use and that the ground drops (client sites: dirt is one of looseStates). Only those cells become
    // breakable outside the box (Rules.ownBlocksOnly otherwise).
    static final int QUARRY_MIN = Integer.parseInt(System.getenv().getOrDefault("MCB_QUARRY_MIN", "32"));
    static final int QUARRY_N = Integer.parseInt(System.getenv().getOrDefault("MCB_QUARRY_N", "192"));
    static final boolean QUARRY_WALK = Sw.env("MCB_QUARRYWALK") != null;
    static final long QUARRY_GAP = Long.parseLong(System.getenv().getOrDefault("MCB_QUARRY_GAP", "4000"));
    long quarryRuns, quarryDug, quarryTicks, quarryFails, lastQuarry = -1000000;
    boolean quarrying;
    final it.unimi.dsi.fastutil.ints.IntOpenHashSet quarryBad = new it.unimi.dsi.fastutil.ints.IntOpenHashSet();

    int quarryItem() {
        int dirt = StateInfo.defaultState("dirt");
        int it = StateInfo.item[dirt];
        return isLoose(it) ? it : ItemInfo.NONE;
    }

    void quarryCheck() { quarryCheck(0); }

    /** True if it dug (the bot has moved). need: loose blocks the next climb takes. */
    boolean quarryCheck(int need) {
        if (quarrying || cleaning || !Ckpt.cand("MCB_QUARRY", ticks) || !finiteSupply() || ticks - lastQuarry < QUARRY_GAP) return false;
        int qi = quarryItem();
        if (qi == ItemInfo.NONE) return false;
        long have = looseCarried() + count(towerItem);
        for (int st : looseStates) have += inDepot(StateInfo.item[st]);
        have += inDepot(scaffoldItem) + inDepot(towerItem);
        if (have >= Math.max(QUARRY_MIN, need) || freeSlots() < 2) return false;
        lastQuarry = ticks;
        quarrying = true;
        long t0 = ticks, d0 = quarryDug;
        String old = enter("quarry");
        try { quarry(qi); } finally { activity = old; quarrying = false; quarryAllow = -1; }
        quarryRuns++; quarryTicks += ticks - t0;
        if (verbose) log("QUARRY: dug " + (quarryDug - d0) + " in " + (ticks - t0) + " ticks; carried loose " + looseCarried());
        // go on with the dug kind when it is now the one carried most (several loose kinds: the planner counts only the one in use)
        if (scaffoldItem != qi && count(qi) > count(scaffoldItem)) {
            for (int st : looseStates) if (StateInfo.item[st] == qi) { scaffoldState = st; scaffoldItem = qi; looseSwitches++; unreachable.clear(); break; }
        }
        return quarryDug > d0;
    }

    void quarry(int qi) {
        int y = g.oy - 1;
        if (!g.in(g.ox, y, g.oz)) return;
        int grass = StateInfo.block[StateInfo.defaultState("grass_block")], dirtB = StateInfo.block[StateInfo.defaultState("dirt")];
        int bx = cx(), bz = cz();
        for (int round = 0; round < QUARRY_N && freeSlots() > 1; round++) {
            // the nearest diggable ground cell
            int best = -1; long bestD = Long.MAX_VALUE;
            for (int z = g.z0 + 1; z < g.z0 + g.nz - 1; z++) for (int x = g.x0 + 1; x < g.x0 + g.nx - 1; x++) {
                if (x >= g.ox - 2 && x < g.ox + g.sx + 2 && z >= g.oz - 2 && z < g.oz + g.sz + 2) continue;   // clear of the box
                int i = g.idx(x, y, z);
                if (quarryBad.contains(i)) continue;
                int w = g.cur[i];
                if (w == 0 || (StateInfo.block[w] != grass && StateInfo.block[w] != dirtB)) continue;
                if (g.cur[g.idx(x, y + 1, z)] != 0 || g.cur[g.idx(x, y + 2, z)] != 0) continue;
                boolean nearChest = false;
                for (int dz = -2; dz <= 2 && !nearChest; dz++) for (int dx = -2; dx <= 2 && !nearChest; dx++) for (int dy = 0; dy <= 2 && !nearChest; dy++) nearChest = isSupplyChest(x + dx, y + dy, z + dz);
                if (nearChest) { quarryBad.add(i); continue; }
                long d = (long) Math.abs(x - bx) + Math.abs(z - bz);
                if (d < bestD) { bestD = d; best = i; }
            }
            if (best < 0) return;
            int x = g.xOf(best), z = g.zOf(best);
            boolean ok = false;
            // QUARRYWALK (MCB_QUARRYWALK; int2, where falls hurt): route() only plans the way, so the bot walks it (travel)
            // before breaking the cell; without, centre() went straight at the cell from wherever the bot stood and walked
            // off its pillar (a 36-block fall to death, 4517063c client). Depot and capped runs (no fall damage) as before.
            if (route(x, y + 1, z, 6000) && (!(QUARRY_WALK && rules.fallDamage) || travel())) {
                quarryAllow = best;
                try { ok = breakUnderfoot(x, y + 1, z, x, y, z); } finally { quarryAllow = -1; }
                if (ok) { for (int t = 0; t < 10; t++) tick(); collectFresh(); }
            }
            if (ok) { quarryDug++; bx = x; bz = z; } else { quarryFails++; quarryBad.add(best); }
        }
    }

    /** (hugefix) counters for the row's acts column. */
    String hugeCounters() { return "futile:" + futileGuards + ",ropeRoofs:" + ropeRoofs + ",ropeRoofSelf:" + ropeRoofSelf + ",fallKept:" + fallKept + ",undoPicks:" + undoPicks + ",undoPickGot:" + undoPickGot + ",starveRuns:" + starveRuns + ",starveTicks:" + starveTicks + ",starveFreed:" + starveFreed + ",quarryRuns:" + quarryRuns + ",quarryDug:" + quarryDug + ",quarryFails:" + quarryFails + ",quarryTicks:" + quarryTicks + ",boundRuns:" + boundRuns + ",boundTicks:" + boundTicks + ",boundFreed:" + boundFreed + ",dwRuns:" + dwRuns + ",dwGot:" + dwGot + ","; }

    void restock(int fromLayer) {
        restocking = true;
        if (Trace.sink != null) Trace.sink.event(ticks, "restock_start", Trace.NO, 0, 0, "carried temp " + count(scaffoldItem) + "/" + count(towerItem) + (mustFetch != mcb.build.ItemInfo.NONE ? ", for " + mcb.build.ItemInfo.name(mustFetch) : ""));
        try {
            restock0(fromLayer);
        } finally {
            restocking = false;
        }
        if (Trace.sink != null) Trace.sink.event(ticks, "restock_end", Trace.NO, 0, 0, "carried temp " + count(scaffoldItem) + "/" + count(towerItem) + (stranded ? ", stranded" : ""));
        if (Trace.sink != null && count(scaffoldItem) == 0) Trace.sink.event(ticks, "out_of_temp", Trace.NO, 0, 0, "no loose blocks after restock");
        starveCheck();
        quarryCheck();
        dropWatch();
        if (verbose) log("after restock: " + inventorySummary());
        if (count(scaffoldItem) == 0) looseOut++;
        if (verbose && count(scaffoldItem) == 0) {
            StringBuilder sb = new StringBuilder("no loose blocks after restock; item=" + scaffoldItem + " depot:");
            int n = 0;
            for (Site.Stock st : stock) if (st.item == scaffoldItem && n++ < 6) sb.append(' ').append(st.count).append('@').append(rel(st.chestX, st.chestY, st.chestZ)).append('/').append(st.slot);
            log(sb.toString());
        }
    }

    void restock0(int fromLayer) {
        String old = enter("restock");
        try { restock0Impl(fromLayer); } finally { activity = old; }
    }

    void restock0Impl(int fromLayer) {
        looseFails.clear();
        looseBlocked.clear();
        nav.blockedEdges.clear();   // (steps that failed once: the build has moved on since, let them be tried again)
        endLean();
        if (!rope.isEmpty()) undoRope();
        // (WALK_WAY: Rust takes its walkway down here when wing_recs is not empty - only with `walkdown`, left out)
        trips++;
        Map<Integer, Integer> need = new LinkedHashMap<>();
        int slotsUsed = 0;
        loadCells.clear();   // (ONMOVE OM_PLAN: the cells this load is for)
        // first what the cell in hand needs, and what the cells put off until later need
        if (mustFetch != ItemInfo.NONE) { need.put(mustFetch, ItemInfo.maxStack(mustFetch)); slotsUsed++; }
        // scaffolding is used up (broken blocks drop nothing): carry more of it the more the build turns out to need
        int wantLoose = Math.min(64 * 4, 64 + 64 * scaffoldTrips), wantTower = Math.min(64 * 6, 128 + 64 * towerTrips);
        need.merge(scaffoldItem, wantLoose, Integer::sum);
        if (count(scaffoldItem) < 16) scaffoldTrips++;
        need.merge(towerItem, wantTower, Integer::sum);
        if (count(towerItem) < 16) towerTrips++;
        int reserved = (wantLoose + 63) / 64 + (wantTower + 63) / 64;
        // (client mod sites) the loose block in use is running out in the containers: take the next kind along
        if (looseStates.length > 1 && count(scaffoldItem) + inDepot(scaffoldItem) < wantLoose) {
            // LOOSE_ALL: the other kinds it carries stay with it (not put back to make room) and count; the next kind
            // is one it carries, if any. (It used to take the first kind in the containers and put back the one it
            // fetched the trip before: a trip to the chests every few blocks, with a full stack of loose blocks on it.)
            int have = count(scaffoldItem) + inDepot(scaffoldItem);
            if (LOOSE_ALL) for (int st : looseStates) {
                int it = StateInfo.item[st];
                if (it == scaffoldItem || count(it) == 0 || need.containsKey(it)) continue;
                need.put(it, count(it));
                reserved += (count(it) + 63) / 64;
                have += count(it);
            }
            if (have < wantLoose)
                for (int pass = LOOSE_ALL ? 0 : 1; pass < 2; pass++) {
                    int pick = ItemInfo.NONE;
                    for (int st : looseStates) {
                        int it = StateInfo.item[st];
                        if (it == scaffoldItem || inDepot(it) == 0 || (pass == 0 && count(it) == 0)) continue;
                        pick = it;
                        break;
                    }
                    if (pick == ItemInfo.NONE) continue;
                    int add = LOOSE_ALL ? wantLoose - (have - count(pick)) : wantLoose;
                    int was = need.getOrDefault(pick, 0);
                    need.put(pick, LOOSE_ALL ? Math.max(was, add) : was + add);
                    reserved += (LOOSE_ALL ? (Math.max(was, add) + 63) / 64 - (was + 63) / 64 : (wantLoose + 63) / 64);
                    break;
                }
        }
        // (what was put off is fetched when its time comes, at the end; until then it would only fill the inventory)
        for (int cell : deferred) {
            if (!mainDone || !needs(cell) || slotsUsed >= 16) continue;
            if (!lateToo && isLate(cell)) continue;
            int t = g.tgt[cell];
            int it = StateInfo.item[t];
            if (it == ItemInfo.AIR || StateInfo.itemCount[t] == 0) continue;
            int now = need.getOrDefault(it, 0);
            if (now == 0) slotsUsed++;
            need.put(it, now + StateInfo.itemCount[t]);
            loadCells.add(cell);
        }
        int capacity = 35 - reserved;
        // then what the bot will be doing next: the cells that may go in now, nearest first; then what follows them
        // in their columns; then the same for columns that have to wait for a neighbour - until the inventory is full
        int bx = Math.max(g.ox, Math.min(g.ox + g.sx - 1, cx())), bz = Math.max(g.oz, Math.min(g.oz + g.sz - 1, cz()));
        int maxR = Math.max(g.sx, g.sz);
        long budget = 36L * 64 * 3;
        int topY = g.oy + g.sy;
        outer:
        for (int pass = 0; pass < 4 && colNext != null; pass++) {
            int from = pass < 2 ? 0 : pass == 2 ? 1 : 4, to = pass < 2 ? 1 : pass == 2 ? 4 : 10;   // cells above the column's next one
            if (slotsUsed >= capacity && pass >= 2) break;
            for (int r = 0; r <= maxR; r++) {
                for (int dz = -r; dz <= r; dz++) {
                    int z = bz + dz;
                    if (z < g.oz || z >= g.oz + g.sz) continue;
                    int step = (dz == -r || dz == r) ? 1 : 2 * r;
                    for (int dx = -r; dx <= r; dx += Math.max(1, step)) {
                        int x = bx + dx;
                        if (x < g.ox || x >= g.ox + g.sx) continue;
                        int y0 = colNext[col(x, z)];
                        if (y0 == NONE) continue;
                        if (pass == 0 && !eligible(x, z)) continue;
                        if (pass == 1 && eligible(x, z)) continue;
                        for (int y = y0 + from; y < Math.min(y0 + to, topY); y++) {
                            int i = g.idx(x, y, z);
                            if (!needs(i) || deferred.contains(i)) continue;
                            if (blocked.containsKey(i) && blocked.get(i) == surroundings(i)) continue;   // cannot go in as things stand
                            int t = g.tgt[i];
                            int it = StateInfo.item[t];
                            if (it == ItemInfo.AIR || StateInfo.itemCount[t] == 0 || isLate(i) || !spec(t).placeable) continue;
                            int max = ItemInfo.maxStack(it);
                            int now = need.getOrDefault(it, 0);
                            int add = StateInfo.itemCount[t];
                            if (now == 0 || (now + add - 1) / max != (now - 1) / max) {
                                if (slotsUsed + 1 > capacity) continue;   // no room for another stack: this cell waits for the next trip
                                slotsUsed++;
                            }
                            need.put(it, now + add);
                            loadCells.add(i);
                            int extra = StateInfo.contentItem[t];
                            if (extra != ItemInfo.NONE) { if (!need.containsKey(extra)) slotsUsed++; need.merge(extra, 1, Integer::sum); }
                            if (--budget < 0) break outer;
                        }
                    }
                }
            }
        }
        // OFF_STOCK_A (candidate "offstock", part a): after the main pass the list is the sum of all put-off cells, and that does not
        // fit: the first kind on it took every slot and the next cell of another kind sent the bot back to swap the whole
        // load again. The load is planned by slots instead: what the bot is sent for and the kinds it holds first, one slot
        // each, then the slots left in proportion to what each kind's cells still take; nothing beyond its share is missing.
        if (mainDone && OFF_STOCK_A) {
            List<Integer> kinds = new ArrayList<>();
            List<Integer> slotsOf = new ArrayList<>();
            int total = 0;
            for (var e : need.entrySet()) {
                int it = e.getKey();
                if (it == scaffoldItem || it == towerItem || e.getValue() <= 0) continue;
                int st = ItemInfo.maxStack(it);
                int sl = (e.getValue() + st - 1) / st;
                kinds.add(it); slotsOf.add(sl); total += sl;
            }
            if (total > capacity && capacity > 0) {
                int nk = kinds.size();
                int[] held = new int[nk];
                Integer[] order = new Integer[nk];
                for (int k = 0; k < nk; k++) { held[k] = count(kinds.get(k)); order[k] = k; }
                // order: the kind the trip is for, kinds held (most first), the rest as listed (a stable sort)
                java.util.Arrays.sort(order, java.util.Comparator.<Integer, Boolean>comparing(k -> kinds.get(k) != mustFetch)
                        .thenComparing(k -> held[k] == 0).thenComparing(k -> -held[k]));
                int[] alloc = new int[nk];
                int left = capacity;
                for (int k : order) { if (left == 0) break; alloc[k] = 1; left--; }
                long rest = 0;
                for (int k : order) if (alloc[k] == 1) rest += slotsOf.get(k) - 1;
                if (rest > 0 && left > 0) {
                    long pool = left;
                    for (int k : order) if (alloc[k] == 1) { int add = (int) (pool * (slotsOf.get(k) - 1) / rest); alloc[k] += add; left -= add; }
                    for (int k : order) { if (left == 0) break; if (alloc[k] > 0 && alloc[k] < slotsOf.get(k)) { alloc[k]++; left--; } }
                }
                for (int k = 0; k < nk; k++) {
                    int it = kinds.get(k);
                    int cap = alloc[k] * ItemInfo.maxStack(it);
                    need.put(it, Math.min(need.get(it), cap));
                }
            }
        }
        // (multibot) a bot takes no more of a kind than its own share of the build still needs: the chests hold the
        // build's needs plus a small reserve, and a full stack fetched for one cell leaves a partner without
        if (sharedSupply) {
            Map<Integer, Integer> own = new java.util.HashMap<>();
            for (int y = g.oy; y < g.oy + g.sy; y++) for (int z = g.oz; z < g.oz + g.sz; z++) for (int x = g.ox; x < g.ox + g.sx; x++) {
                int i = g.idx(x, y, z);
                if (!needs(i)) continue;
                int t = g.tgt[i];
                own.merge(StateInfo.item[t], Math.max(1, StateInfo.itemCount[t]), Integer::sum);
                int extra = StateInfo.contentItem[t];
                if (extra != ItemInfo.NONE) own.merge(extra, 1, Integer::sum);
            }
            for (var e : need.entrySet()) {
                int it = e.getKey();
                if (it == scaffoldItem || it == towerItem) continue;
                e.setValue(Math.min(e.getValue(), own.getOrDefault(it, 0) + 2));
            }
        }
        if (fetchOnly != null) { need.clear(); need.putAll(fetchOnly); }
        List<Site.Stock> todo = new ArrayList<>();
        Map<Integer, Integer> missing = new LinkedHashMap<>();
        for (var e : need.entrySet()) { int m = e.getValue() - count(e.getKey()); if (m > 0) missing.put(e.getKey(), m); }
        if (missing.isEmpty()) return;
        for (Site.Stock s : stock) {
            if (s.count <= 0) continue;
            Integer m = missing.get(s.item);
            if (m == null || m <= 0) continue;
            todo.add(s);
            missing.put(s.item, m - s.count);
        }
        if (todo.isEmpty()) return;
        log("restock: " + todo.size() + " stacks");
        // most urgent first (the order in which the needs were collected)
        List<Integer> order = new ArrayList<>(need.keySet());
        todo.sort(java.util.Comparator.comparingInt(st -> order.indexOf(st.item)));
        boolean tidied = false;
        int k = 0, roundsK = 0, lastK = -1;
        while (k < todo.size()) {
            Site.Stock first = todo.get(k);
            if (first.count <= 0) { k++; continue; }
            // RESTOCK_GUARD (bridging experiment; off with MCB_NO_RESTOCKGUARD): with a full inventory two wanted stacks of one
            // chest could be swapped for each other for ever (the least urgent one put back to take the other, and back) -
            // after 20 rounds at the same stack the bot goes on with what it has
            if (k == lastK) { if (++roundsK > 20 && RESTOCK_GUARD) { restockGuards++; k++; continue; } } else { lastK = k; roundsK = 0; }
            int ax = standX(first), ay = standY(first), az = standZ(first);
            if (!(cx() == ax && cy() == ay && cz() == az)) {
                boolean ok = false;
                for (int attempt = 0; attempt < 2 && !ok; attempt++) {
                    // a route may not need more scaffolding than the bot still carries
                    ok = search(ax, ay, az, 200000);
                    if (ok && shortOfScaffold()) { noScaffoldNav = true; ok = search(ax, ay, az, 200000); noScaffoldNav = false; }
                    ok = ok && travel();
                }
                for (int attempt = 0; attempt < 2 && !ok && !mendOnly; attempt++) {
                    // shut in: break a way out through the build (what is broken is put back at the end)
                    nav.mine = this::mineTicks;
                    nav.effort = 20;
                    ok = search(ax, ay, az, 200000);
                    if ((ok && shortOfScaffold()) || (!ok && attempt == 1)) { noScaffoldNav = true; ok = search(ax, ay, az, 400000); noScaffoldNav = false; }
                    if (!ok && attempt == 1) { pocket = enclosed(); desperate = true; ok = search(ax, ay, az, 400000); if (!ok && pocket && Moves.LAST_BREAK) { reckless = true; try { ok = search(ax, ay, az, 400000); } finally { reckless = false; } if (ok) recklessWays++; } desperate = false; if (ok && pocket) pocketWays++; pocket = false; }
                    nav.mine = null;
                    nav.effort = 1;
                    ok = ok && travel();
                }
                if (!ok) {
                    if (verbose) {
                        StringBuilder sb2 = new StringBuilder("cannot reach chest; pos=" + String.format("%.2f,%.2f,%.2f", c.x() - g.ox, c.y() - g.oy, c.z() - g.oz) + " ground=" + c.onGround() + " stand=" + g.stand16(cx(), cy(), cz()) + " expanded=" + nav.expanded + " around (y+2..y-1; rows z-1..z+1, cols x-1..x+1):");
                        for (int dy = 2; dy >= -1; dy--) { sb2.append(" | y").append(dy >= 0 ? "+" : "").append(dy).append(':'); for (int dz = -1; dz <= 1; dz++) for (int dx = -1; dx <= 1; dx++) sb2.append(' ').append(StateInfo.name(g.get(cx() + dx, cy() + dy, cz() + dz))); }
                        log(sb2.toString());
                    }
                    stranded = true; strandedTick = ticks; return;
                }
                stranded = false;
            }
            settle();
            lookAt(lookX(first), lookY(first), lookZ(first));
            c.clickUse();
            tick();
            // (registered containers) the screen opens when the server says so: wait for it a while (latency, Timer)
            for (int w = 0; w < 40 && !c.containerOpen() && c.waitingForServer(w); w++) tick();
            if (!c.containerOpen()) { tick(); if (!c.containerOpen()) {
                if (verbose && chestLogs++ < 20) log("chest at " + rel(first.chestX, first.chestY, first.chestZ) + " did not open; hit=" + (c.lastHit() == null ? "none" : rel(c.lastHit().x, c.lastHit().y, c.lastHit().z) + " " + StateInfo.name(g.get(c.lastHit().x, c.lastHit().y, c.lastHit().z))) + " above=" + StateInfo.name(g.get(first.chestX, first.chestY + 1, first.chestZ)) + " pos=" + String.format("%.2f,%.2f,%.2f", c.x() - g.ox, c.y() - g.oy, c.z() - g.oz) + " screen=" + c.screenOpen() + " sneaking=" + c.sneaking());
                k++; continue; } }
            // make room: put back what this load does not call for, and whole stacks beyond what it calls for
            boolean deposited = false;
            for (int inv = 0; inv < 36 && !tidied; inv++) {
                Stack st = c.inventorySlot(inv);
                if (st.isEmpty()) continue;
                Integer want = need.get(st.getItem());
                if (want != null && count(st.getItem()) - st.getCount() < want) continue;
                // (MCB_CATCH, where falls hurt: the catch's reserve stays carried; put back, the next fall had nothing to
                // place - 7f854a1f, ca52dff3 "noitem")
                if (CATCH && rules.fallDamage && st.getItem() == mcb.build.ItemInfo.SCAFFOLDING && c.count(st.getItem()) - st.getCount() < CATCH_RESERVE) { catchKept++; continue; }
                int menuSlot = invSlot(inv);
                if (menuSlot >= c.menuSize()) break;
                int before = st.getCount();
                c.clickSlot(menuSlot, 0, SlotClick.QUICK_MOVE);
                tick();
                if (c.inventorySlot(inv).isEmpty() || c.inventorySlot(inv).getCount() != before) deposited = true;
            }
            // still crowded (the chest took nothing more)? then the tidying goes on at the next chest
            int unneeded = 0;
            for (int inv = 0; inv < 36; inv++) { Stack st = c.inventorySlot(inv); if (!st.isEmpty() && !need.containsKey(st.getItem())) unneeded++; }
            tidied = unneeded == 0 || freeSlots() >= 6;
            // everything on the list that this chest holds
            for (int j = k; j < todo.size(); j++) {
                Site.Stock s = todo.get(j);
                if (s.count <= 0 || s.chestX != first.chestX || s.chestY != first.chestY || s.chestZ != first.chestZ) continue;
                if (j != k && missingNow(need, s.item) <= 0) continue;
                Stack inSlot = c.menuSlot(s.slot);
                if (inSlot.isEmpty() || inSlot.getItem() != s.item) {
                    // not what the list says is here: believe the chest
                    log("chest slot " + s.slot + " at " + rel(s.chestX, s.chestY, s.chestZ) + " holds " + inSlot + ", expected " + s.item + " x" + s.count);
                    s.count = inSlot.isEmpty() || inSlot.getItem() != s.item ? 0 : inSlot.getCount();
                    continue;
                }
                // (registered containers, where the loose blocks may lie in the last container visited) build material
                // does not take the slots still wanted for temporary blocks
                if (finiteSupply() && s.item != mustFetch && !isLoose(s.item) && s.item != towerItem && freeSlots() <= tempSlotsWanted(need)) { if (j == k) s.count = -s.count - 1; continue; }
                // PICK_ROOM (with PICKUP; off with MCB_NO_PICKROOM): nor the last PICK_ROOM free slots - the drops it picks up need room
                if (PICK_ROOM > 0 && pickupMode() && s.item != mustFetch && !isLoose(s.item) && s.item != towerItem && freeSlots() <= PICK_ROOM) { if (j == k) s.count = -s.count - 1; continue; }
                int before = count(s.item);
                if (freeSlots() == 0 && order.indexOf(s.item) < 8) {
                    // no room for something urgent: the least urgent stack carried goes back into this chest
                    int victim = -1, worst = order.indexOf(s.item);
                    for (int inv = 0; inv < 36; inv++) {
                        Stack st = c.inventorySlot(inv);
                        if (st.isEmpty() || st.getItem() == scaffoldItem || st.getItem() == towerItem) continue;
                        int pr = order.indexOf(st.getItem());
                        if (pr < 0) pr = Integer.MAX_VALUE;
                        if (pr > worst) { worst = pr; victim = inv; }
                    }
                    if (victim >= 0) {
                        int menuSlot = invSlot(victim);
                        if (menuSlot < c.menuSize()) { c.clickSlot(menuSlot, 0, SlotClick.QUICK_MOVE); tick(); deposited = true; }
                    }
                }
                if (SWAP_IN && finiteSupply() && freeSlots() == 0 && (isLoose(s.item) || s.item == towerItem) && swapIn(s, need)) { deposited = true; swapsIn++; continue; }
                c.clickSlot(s.slot, 0, SlotClick.QUICK_MOVE);
                tick();
                if ((sharedSupply || exactStacks.contains(s)) && EXACT_TAKE && s.item != scaffoldItem && s.item != towerItem && need.containsKey(s.item)) putBack(s, count(s.item) - need.get(s.item));
                s.count = c.menuSlot(s.slot).getCount();
                if (count(s.item) == before) { if (verbose) log("taking " + s.item + " from slot " + s.slot + " did not arrive; free=" + freeSlots()); if (j == k) s.count = -s.count - 1; }
            }
            // (a stack that would not come - no room - is left for the next trip)
            if (first.count < 0) { first.count = -first.count - 1; k++; }
            if (deposited && c.menuSize() > 36) {
                int nSlots = c.menuSize() - 36;
                // the chest's contents changed in ways the list does not know: read them off the open screen
                for (Site.Stock s : stock) if (s.chestX == first.chestX && s.chestY == first.chestY && s.chestZ == first.chestZ) s.count = 0;
                for (int slot = 0; slot < nSlots; slot++) {
                    Stack st = c.menuSlot(slot);
                    if (st.isEmpty()) continue;
                    Site.Stock found = null;
                    for (Site.Stock s : stock) if (s.chestX == first.chestX && s.chestY == first.chestY && s.chestZ == first.chestZ && s.slot == slot) { found = s; break; }
                    if (found == null) { Site.Stock ns = new Site.Stock(st.getItem(), st.getCount(), first.chestX, first.chestY, first.chestZ, slot); ns.setAccess(first); stock.add(ns); }
                    else { found.item = st.getItem(); found.count = st.getCount(); }
                }
            }
            c.closeScreen();
            tick();
        }
    }

    /** (multibot; MCB_NO_EXACT_TAKE turns it off) A partner draws on the same chests: what was taken beyond what is
     *  wanted goes back, by hand - the stack picked up, then one right click per item either back into the chest slot or
     *  into the inventory slot, whichever is fewer, and the rest put down where it belongs. */
    static final boolean EXACT_TAKE = System.getenv("MCB_NO_EXACT_TAKE") == null;
    public long putBackItems, putBackClicks;
    void putBack(Site.Stock s, int over) {
        for (int inv = 35; inv >= 0 && over > 0; inv--) {
            Stack st = c.inventorySlot(inv);
            if (st.isEmpty() || st.getItem() != s.item) continue;
            Stack ch = c.menuSlot(s.slot);
            if (!ch.isEmpty() && ch.getItem() != s.item) return;
            int q = st.getCount(), back = Math.min(over, q), keep = q - back;
            int menuSlot = invSlot(inv);
            if (menuSlot >= c.menuSize()) return;
            c.clickSlot(menuSlot, 0, SlotClick.PICKUP);
            if (back <= keep) {
                for (int r = 0; r < back; r++) c.clickSlot(s.slot, 1, SlotClick.PICKUP);
                c.clickSlot(menuSlot, 0, SlotClick.PICKUP);
            } else {
                for (int r = 0; r < keep; r++) c.clickSlot(menuSlot, 1, SlotClick.PICKUP);
                c.clickSlot(s.slot, 0, SlotClick.PICKUP);
            }
            putBackClicks += Math.min(back, keep) + 2;
            while (c.queuedSlotClicks() > 0) tick();
            tick();
            putBackItems += back;
            over -= back;
        }
    }

    /** The open container screen's slot number of player inventory slot inv (0-8 hotbar, 9-35 main),
     *  for a container of any size (a chest, a double chest, a barrel, a shulker box). */
    int invSlot(int inv) {
        int n = c.menuSize() - 36;
        return inv < 9 ? n + 27 + inv : n + (inv - 9);
    }

    /** (The client mod) Reads every registered container once: walks there, opens it, writes down what is in it. */
    public void survey() {
        boolean wasRestocking = restocking;
        restocking = true;
        try { surveyImpl(); } finally { restocking = wasRestocking; }
    }
    private void surveyImpl() {
        java.util.List<Site.Stock> keys = new java.util.ArrayList<>();
        java.util.Set<Long> seen = new java.util.HashSet<>();
        for (Site.Stock s : stock) if (seen.add(mcb.game.Pos.pack(s.chestX, s.chestY, s.chestZ))) keys.add(s);
        for (Site.Stock first : keys) {
            boolean ok = (cx() == standX(first) && cy() == standY(first) && cz() == standZ(first)) || (search(standX(first), standY(first), standZ(first), 200000) && travel());
            if (!ok) { surveyFailures.add(first.chestX + " " + first.chestY + " " + first.chestZ + ": no way there"); continue; }
            settle();
            lookAt(lookX(first), lookY(first), lookZ(first));
            c.clickUse();
            tick();
            for (int w = 0; w < 40 && !c.containerOpen() && c.waitingForServer(w); w++) tick();
            if (!c.containerOpen()) { surveyFailures.add(first.chestX + " " + first.chestY + " " + first.chestZ + ": did not open"); continue; }
            for (int w = 0; w < 5; w++) tick();   // (the contents come just after the screen)
            int nSlots = c.menuSize() - 36;
            stock.removeIf(s -> s.chestX == first.chestX && s.chestY == first.chestY && s.chestZ == first.chestZ);
            boolean any = false;
            for (int slot = 0; slot < nSlots; slot++) {
                Stack st = c.menuSlot(slot);
                if (st.isEmpty()) continue;
                Site.Stock ns = new Site.Stock(st.getItem(), st.getCount(), first.chestX, first.chestY, first.chestZ, slot);
                ns.setAccess(first);
                stock.add(ns);
                any = true;
            }
            if (!any) { Site.Stock ns = new Site.Stock(ItemInfo.AIR, 0, first.chestX, first.chestY, first.chestZ, 0); ns.setAccess(first); stock.add(ns); }
            c.closeScreen();
            tick();
        }
        // the anchor (stock.get(0)) stays a real container
    }
    public final java.util.List<String> surveyFailures = new java.util.ArrayList<>();
}
