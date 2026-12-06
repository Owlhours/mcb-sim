package mcb.bot;

import mcb.build.ItemInfo;
import mcb.game.Stack;
import mcb.game.Vec3;
import mcb.game.SlotClick;
import mcb.build.StateInfo;
import mcb.game.Client;
import mcb.game.Oracle;

/**
 * Low-level skills: keeping the grid in sync, walking a path cell by cell, jumping, dropping, aiming and clicking,
 * holding the right item. Everything goes through {@link Client}; every method that lets time pass does so by
 * calling {@link #tick()}.
 */
public class Body {
    public final Client c;
    public final Grid g;
    public final Ray ray = new Ray();
    public long ticks;
    /** (cheat ladder) Ticks that ran but are not billed against the tick budget. */
    public long freed, freedUp, freedDown;
    public long maxTicks = Long.MAX_VALUE;
    public long placed, broken, failedClicks;
    public boolean verbose;
    /** True while the bot itself has its inventory screen open (to tell that from a screen opened by a stray click). */
    protected boolean inventoryOpenByMe;

    public static final class OutOfTime extends RuntimeException { }

    /** What the world is like (fall damage, whose blocks are around, whether the world is re-read): see {@link Rules}. */
    public final Rules rules;

    public Body(Client c, Grid g) { this(c, g, Rules.headless()); }

    public Body(Client c, Grid g, Rules rules) {
        this.c = c;
        this.g = g;
        this.rules = rules;
        Ray.init();
    }

    // ------------------------------------------------------------------ time & sync
    public void tick() {
        if (ticks - freed >= maxTicks) throw new OutOfTime();
        c.tick();
        g.outsideEpoch++;   // (Grid.OUTSIDE_CACHE: the world outside the grid may have changed)
        ticks++;
        float hp = c.health();
        if (hp < lastHealth && lastHealth >= 0) { hurts++; Gap.hpLost += lastHealth - hp; if (hurtAt == null) hurtAt = String.format("%.1f,%.1f,%.1f", c.x() - g.ox, c.y() - g.oy, c.z() - g.oz); }
        if (hp < lastHealth && lastHealth >= 0) hpLost += lastHealth - hp;
        if (hp < lastHealth && lastHealth >= 0 && Trace.sink != null) Trace.sink.event(ticks, "hurt", Trace.NO, 0, 0, String.format(java.util.Locale.ROOT, "%.1f -> %.1f", lastHealth, hp));
        lastHealth = hp;
        descentStats();
        trackFall();
        if (c.dead()) { died = true; Gap.deaths++; if (Trace.sink != null) Trace.sink.event(ticks, "death", cx(), cy(), cz(), "health " + hp); throw new OutOfTime(); }
        sync();
    }

    // ---- (descent experiment) how the bot gets down: falls (airborne drops), slow descent, ticks going down
    /** Falls of >= 2 blocks (peak to landing), their total and the longest; falls of 1-2 blocks; health lost. */
    public long falls2, fallsSmall, downTicks, upTicks, downClimb, downAir, descendLevels, digLevels;
    /** True when the last tick took the bot lower. */
    protected boolean wentDown;
    public double fall2Dist, fallMax, downDist, upDist, hpLost;
    private double lastY = Double.NaN, airPeak = Double.NaN, bouncePeak;
    private long bounceAt = -1;
    public long bounces, bounceTicks;
    private String bounceTag = "";
    /** Falls of 2+ and bounces, by what the bot was doing when it fell. */
    public final java.util.TreeMap<String, Long> fallsBy = new java.util.TreeMap<>(), bouncesBy = new java.util.TreeMap<>();
    protected String fallTag() { return "?"; }
    static final boolean FALLLOG = System.getenv("MCB_FALLLOG") != null;
    private void descentStats() {
        double y = c.y();
        if (!Double.isNaN(lastY)) {
            wentDown = y < lastY - 1e-4;
            if (wentDown) { downTicks++; downDist += lastY - y; } else if (y > lastY + 1e-4) { upTicks++; upDist += y - lastY; }
        }
        lastY = y;
        // a fall of 2+ and back up to where it came from within 600 ticks: a bounce (the fall was undone by a climb)
        if (bounceAt >= 0) {
            if (ticks - bounceAt > 600) bounceAt = -1;
            else if (y >= bouncePeak - 1.01) { bounces++; bounceTicks += ticks - bounceAt; bounceAt = -1; bouncesBy.merge(bounceTag, 1L, Long::sum); }
        }
        // airborne and not held by a climbable: track the highest point; on landing, the fall is peak - here
        boolean free = !c.onGround();
        int fx = (int) Math.floor(c.x()), fy = (int) Math.floor(y), fz = (int) Math.floor(c.z());
        boolean climb = false;
        if (free && g.in(fx, fy, fz)) { int w = g.get(fx, fy, fz); if (StateInfo.scaffolding[w] || g.rung(fx, fy, fz) != 0) { airPeak = y; climb = true; } }   // held by a climbable: no fall
        if (wentDown) { if (climb) downClimb++; else if (free) downAir++; }
        if (free) { if (Double.isNaN(airPeak) || y > airPeak) airPeak = y; }
        else if (!Double.isNaN(airPeak)) {
            double f = airPeak - y;
            if (FALLLOG && f >= 3) System.out.println(String.format("FALL t%d %.2f from %.2f to %.2f at %d,%d hp=%.1f landOn=%s", ticks, f, airPeak - g.oy, y - g.oy, fx - g.ox, fz - g.oz, c.health(), StateInfo.name(g.get(fx, fy - 1, fz))));
            if (f >= 2 && Trace.sink != null) Trace.sink.event(ticks, "fall", fx, fy, fz, String.format(java.util.Locale.ROOT, "%.2f blocks", f));
            if (f >= 2) { falls2++; fall2Dist += f; if (f > fallMax) fallMax = f; bouncePeak = airPeak; bounceAt = ticks; bounceTag = fallTag(); fallsBy.merge(bounceTag, 1L, Long::sum); } else if (f >= 1) fallsSmall++;
            airPeak = Double.NaN;
        }
    }
    public String descentCounters() {
        return String.format(java.util.Locale.ROOT, "bounces:%d,bounceTicks:%d,descendLv:%d,digLv:%d,falls2:%d,fall2m:%.0f,fallMax:%.1f,falls1:%d,downTicks:%d,downAir:%d,downClimb:%d,downM:%.0f,upTicks:%d,upM:%.0f,hpLost:%.0f,hurts:%d,died:%d,",
            bounces, bounceTicks, descendLevels, digLevels, falls2, fall2Dist, fallMax, fallsSmall, downTicks, downAir, downClimb, downDist, upTicks, upDist, hpLost, hurts, died ? 1 : 0);
    }

    /** (gaps experiment) Falls as the game counts them (from the highest point since leaving the ground, reset on
     *  ladders, vines and scaffolding): falls of 2+ blocks, and the damage each would do with fall damage on. */
    private double fallTop = Double.NaN;
    private void trackFall() {
        double y = c.y();
        if (!c.onGround()) {
            int s = g.get((int) Math.floor(c.x()), (int) Math.floor(y), (int) Math.floor(c.z()));
            if (Double.isNaN(fallTop) || y > fallTop || StateInfo.climbable[s] || StateInfo.scaffolding[s] || StateInfo.fluid[s]) fallTop = y;
            return;
        }
        if (Double.isNaN(fallTop)) return;
        double f = fallTop - y;
        fallTop = Double.NaN;
        if (f < 2) return;
        Gap.falls2++;
        Gap.fallMax = Math.max(Gap.fallMax, f);
        int dmg = (int) Math.floor(f + 1e-6 - 3);
        if (dmg > 0) { Gap.fallsHurt++; Gap.fallDamage += dmg; }
    }

    /** Damage taken (number of times), where first, and whether it ended the run. */
    public long hurts;
    public String hurtAt;
    public boolean died;
    private float lastHealth = -1;

    /** ({@link Rules#readWorld}) Chunks that arrived: their cells are read again; and now and then the cells around the
     *  bot are compared with the client's world (a change the bot was not told of is taken over). */
    long reconciled;
    protected void refreshFromWorld() {
        for (long cp : c.takeLoadedChunks()) {
            int ccx = Client.chunkX(cp) << 4, ccz = Client.chunkZ(cp) << 4;
            readCells(Math.max(g.x0, ccx), Math.min(g.x0 + g.nx - 1, ccx + 15), g.y0, g.y0 + g.ny - 1, Math.max(g.z0, ccz), Math.min(g.z0 + g.nz - 1, ccz + 15));
        }
        if ((ticks & 127) == 0) readCells(Math.max(g.x0, cx() - 6), Math.min(g.x0 + g.nx - 1, cx() + 6), Math.max(g.y0, cy() - 4), Math.min(g.y0 + g.ny - 1, cy() + 6), Math.max(g.z0, cz() - 6), Math.min(g.z0 + g.nz - 1, cz() + 6));
    }
    private void readCells(int x0, int x1, int y0, int y1, int z0, int z1) {
        if (x0 > x1 || z0 > z1 || y0 > y1) return;
        if (!c.loaded(x0, z0) || !c.loaded(x1, z1) || !c.loaded(x0, z1) || !c.loaded(x1, z0)) return;
        for (int y = y0; y <= y1; y++) for (int z = z0; z <= z1; z++) for (int x = x0; x <= x1; x++) {
            int id = c.blockAt(x, y, z);
            int have = g.cur[g.idx(x, y, z)];
            if (have != (StateInfo.air[id] ? 0 : id)) { reconciled++; onBlockChange(x, y, z, id); }
        }
    }

    protected void sync() {
        if (rules.readWorld) refreshFromWorld();
        int n = c.changeCount();
        if (n == 0) return;
        int[] ch = c.changes();
        for (int i = 0; i < n; i++) {
            int k = i * 4;
            onBlockChange(ch[k], ch[k + 1], ch[k + 2], ch[k + 3]);
        }
        c.clearChanges();
    }

    protected void onBlockChange(int x, int y, int z, int state) { g.set(x, y, z, state); }

    public void idle(int n) { c.releaseKeys(); for (int i = 0; i < n; i++) tick(); }

    // ------------------------------------------------------------------ where am I
    public int cx() { return (int) Math.floor(c.x()); }
    public int cz() { return (int) Math.floor(c.z()); }
    public int cy() { return (int) Math.floor(c.y() + 1e-4); }
    public double hspeed() { Vec3 v = c.velocity(); return Math.sqrt(v.x * v.x + v.z * v.z); }
    public double feetOf(int x, int y, int z) { int h = g.stand16(x, y, z); return h < 0 ? Double.NaN : y + h / 16.0; }

    public static float yawTo(double dx, double dz) { return (float) Math.toDegrees(Math.atan2(-dx, dz)); }

    public void lookAt(double tx, double ty, double tz) {
        Vec3 e = c.eye();
        double dx = tx - e.x, dy = ty - e.y, dz = tz - e.z;
        double h = Math.sqrt(dx * dx + dz * dz);
        float yaw = h < 1e-6 ? c.yaw() : yawTo(dx, dz);
        c.look(yaw, (float) -Math.toDegrees(Math.atan2(dy, h)));
    }

    // ------------------------------------------------------------------ walking
    /**
     * Walks/jumps/drops through the given cells (x,y,z triples of feet cells; consecutive ones adjacent in the
     * plane). Returns false if the body ended up somewhere unexpected or got stuck (the caller replans).
     */
    /** After a failed {@link #follow}: index of the path step that was not completed. */
    public int failedStep = -1;
    /** SLIDE (Nav.SLIDE): follow holds sneak while airborne (see there). */
    protected boolean slideSneak;

    /** WALK_FAST (candidate "walkfast"; off, flips to System.getenv("MCB_NO_WALKFAST") == null on acceptance): see follow0. */
    static final boolean WALK_FAST = System.getenv("MCB_WALKFAST") != null;

    /** GAP_RUN: the next follow does not stop at its last cell (a gap jump follows straight on). */
    public boolean runThrough;

    public boolean follow(int[] path, int from, int n) {
        boolean ok = follow0(path, from, n);
        return ok;
    }

    /** Profile: ticks and count of follow's steps by kind (0 level, 1 up, 2 down), and of the stop at the end (3). */
    public final long[] stepTicks = new long[4], stepCount = new long[4];

    private boolean follow0(int[] path, int from, int n) {
        c.note("follow");
        int i = from;
        int pi = -1; long pt = ticks;
        failedStep = -1;
        int stuck = 0;
        double lastX = c.x(), lastZ = c.z(), lastY = c.y();
        int budget = 40 + 30 * (n - from);
        for (int k = Math.max(from, 1); k < n; k++) budget += 9 * Math.max(0, path[k * 3 - 2] - path[k * 3 + 1]); // falling takes time (more so past ladders or vines)
        c.holdAttack(false);
        while (i < n) {
            int wx = path[i * 3], wy = path[i * 3 + 1], wz = path[i * 3 + 2];
            boolean last = i == n - 1 && !runThrough;   // (GAP_RUN: the end of the stretch is a take-off: no stop)
            double tx = wx + 0.5, tz = wz + 0.5;
            double dx = tx - c.x(), dz = tz - c.z();
            double dist = Math.sqrt(dx * dx + dz * dz);
            double feet = feetOf(wx, wy, wz);
            failedStep = i;
            if (i != pi) {
                if (pi >= 0) { int kd = pi == n - 1 ? 3 : kindOf(path, pi); stepTicks[kd] += ticks - pt; stepCount[kd]++; }
                pi = i; pt = ticks;
            }
            if (Double.isNaN(feet)) { c.releaseKeys(); return false; }
            boolean atHeight = c.onGround() && Math.abs(c.y() - feet) < 0.02;
            if (atHeight && cx() == wx && cz() == wz && (last ? dist < 0.18 && hspeed() < 0.03 : dist < 0.38)) { i++; continue; }
            // OM_NOSETTLE: the end of the route, coasting with nothing held: where the body will come to rest (it slows to
            // 0.546 of its speed each tick on the ground) is already within the stop's tolerance - arrived; the clicks
            // that follow are aimed from wherever the eyes are at that tick
            if (last && fastEnd && atHeight && cx() == wx && cz() == wz && hspeed() < 0.15) {
                Vec3 v = c.velocity();
                double px = c.x() + v.x * 1.2 - tx, pz = c.z() + v.z * 1.2 - tz;
                if (px * px + pz * pz < 0.18 * 0.18 && Math.floor(c.x() + v.x * 1.2) == wx && Math.floor(c.z() + v.z * 1.2) == wz) { fastEnds++; i++; continue; }
            }
            if (--budget < 0) { c.releaseKeys(); return false; }
            boolean fwd = true, jump = false, sneak = false;
            double rise = feet - c.y();
            if (c.onGround()) {
                if (rise > 0.6) {
                    if (dist < 1.25) jump = true;
                } else if (last && rise > -0.6) {
                    double coast = hspeed() * 2.2;
                    if (dist <= coast + 0.02) fwd = false;
                    else if (dist < 0.45 && !onTower()) sneak = true; // fine approach (sneaking on scaffolding means sinking into it)
                }
            }
            // SLIDE: sneak held in the air, so that the column's top lets the player in; let go just above the level wanted
            if (slideSneak && !c.onGround()) sneak = c.y() > feet + 0.155;
            // sprint along straight, level stretches (and stop sprinting well before the end or a turn)
            boolean sprint = false;
            if (WALK_FAST) {
                // WALK_FAST: sprint on any level run with two more steps beyond the next, turns and staircases too (not on the
                // last two steps); the off-line test stays
                int ddx = i + 1 < n ? path[(i + 1) * 3] - wx : 0, ddz = i + 1 < n ? path[(i + 1) * 3 + 2] - wz : 0;
                sprint = fwd && !sneak && !jump && c.onGround() && i + 2 < n
                        && path[(i + 1) * 3 + 1] == wy && feetOf(path[(i + 1) * 3], wy, path[(i + 1) * 3 + 2]) == feet
                        && path[(i + 2) * 3 + 1] == wy && feetOf(path[(i + 2) * 3], wy, path[(i + 2) * 3 + 2]) == feet
                        && !(Math.abs(dx) > 0.3 && ddx == 0 || Math.abs(dz) > 0.3 && ddz == 0);
            } else if (fwd && !sneak && !jump && c.onGround() && i + 3 < n) {
                sprint = true;
                int ddx = path[(i + 1) * 3] - wx, ddz = path[(i + 1) * 3 + 2] - wz;
                for (int k = i; k < i + 3 && sprint; k++) {
                    if (path[(k + 1) * 3 + 1] != wy || path[(k + 1) * 3] - path[k * 3] != ddx || path[(k + 1) * 3 + 2] - path[k * 3 + 2] != ddz) sprint = false;
                }
                // only when already heading that way (not while turning into the stretch)
                if (sprint && (Math.abs(dx) > 0.3 && ddx == 0 || Math.abs(dz) > 0.3 && ddz == 0)) sprint = false;
            }
            if (!walkTick(path, i, n, yawTo(dx, dz), fwd, jump, sneak, sprint)) {
                c.look(yawTo(dx, dz), c.pitch());
                c.keys(fwd, false, false, false, jump, sneak, sprint);
                tick();
            }
            if (walkStop) { c.releaseKeys(); return true; }   // (ONMOVE OM_STOP: what the route was for got placed on the way)
            double moved = Math.abs(c.x() - lastX) + Math.abs(c.z() - lastZ) + Math.abs(c.y() - lastY);
            if (moved < 1e-4) { if (++stuck > 25) { c.releaseKeys(); return false; } } else stuck = 0;
            lastX = c.x(); lastZ = c.z(); lastY = c.y();
            // fell somewhere we did not mean to go?
            if (c.onGround() && c.y() < feet - 0.6 && c.y() < Math.min(feet, feetOf(path[Math.max(0, i - 1) * 3], path[Math.max(0, i - 1) * 3 + 1], path[Math.max(0, i - 1) * 3 + 2])) - 0.6
                && !(cx() == wx && cz() == wz)) { c.releaseKeys(); return false; }
        }
        if (pi >= 0) { int kd = pi == n - 1 ? 3 : kindOf(path, pi); stepTicks[kd] += ticks - pt; stepCount[kd]++; }
        c.releaseKeys();
        return true;
    }

    /** ONMOVE (Placing.walkTick): one tick of a walk along a route, with the view turned elsewhere (a click on the way).
     *  True when the hook ran the tick itself; false: follow0 looks along the way and ticks as before. */
    protected boolean walkTick(int[] path, int i, int n, float walkYaw, boolean fwd, boolean jump, boolean sneak, boolean sprint) { return false; }

    /** ONMOVE (OM_STOP): set by walkTick when the cell the route was going for got placed on the way: the walk ends there. */
    protected boolean walkStop;
    /** OM_NOSETTLE: set by travel() for the last walking stretch of a route to a stand for clicking: see follow0. */
    protected boolean fastEnd;
    public long fastEnds;

    /** ONMOVE: the route travel() is walking now (set around the walking steps; null otherwise) and its length. */
    protected int[] walkRoute; protected int walkRouteLen, walkRouteAt;

    /** ONMOVE: looks at (lookYaw, lookPitch) for this tick and keeps walking towards walkYaw: of the eight key
     *  combinations the one whose direction, relative to the new view, is nearest the way (within 22.5 degrees). */
    protected void keysLookingAway(float lookYaw, float lookPitch, float walkYaw, boolean fwd, boolean jump, boolean sneak, boolean sprint) {
        c.look(lookYaw, lookPitch);
        if (!fwd) { c.keys(false, false, false, false, jump, sneak, false); return; }
        double wx = -Math.sin(Math.toRadians(walkYaw)), wz = Math.cos(Math.toRadians(walkYaw));
        double cl = Math.cos(Math.toRadians(lookYaw)), sl = Math.sin(Math.toRadians(lookYaw));
        int bf = 1, bs = 0; double best = -9;
        for (int f = -1; f <= 1; f++) for (int s = -1; s <= 1; s++) {
            if (f == 0 && s == 0) continue;
            double vx = s * cl - f * sl, vz = f * cl + s * sl, len = Math.sqrt(vx * vx + vz * vz);
            double dot = (vx * wx + vz * wz) / len;
            if (dot > best) { best = dot; bf = f; bs = s; }
        }
        c.keys(bf > 0, bf < 0, bs > 0, bs < 0, jump, sneak, sprint && bf > 0);
    }

    private static int kindOf(int[] path, int i) {
        if (i < 1) return 0;
        int d = path[i * 3 + 1] - path[i * 3 - 2];
        return d > 0 ? 1 : d < 0 ? 2 : 0;
    }

    /** True if what carries the bot is (or may be) a scaffolding block: sneaking would make it sink. */
    public boolean onTower() {
        int y = (int) Math.floor(c.y() - 0.02);
        double px = c.x(), pz = c.z();
        for (int k = 0; k < 4; k++) {
            int x = (int) Math.floor(px + ((k & 1) == 0 ? -0.3 : 0.3)), z = (int) Math.floor(pz + ((k & 2) == 0 ? -0.3 : 0.3));
            if (g.isTower(x, y, z)) return true;
        }
        return false;
    }

    /** Shuffles to the middle of column (x,z) so that the body does not overlap (and rest on) anything beside it. */
    public boolean middle(int x, int z) {
        for (int n = 0; n < 40; n++) {
            double dx = x + 0.5 - c.x(), dz = z + 0.5 - c.z();
            double dist = Math.sqrt(dx * dx + dz * dz);
            if (dist < 0.12 && hspeed() < 0.01) { c.releaseKeys(); return true; }
            c.look(yawTo(dx, dz), c.pitch());
            c.keys(dist > hspeed() * 2.2 + 0.05, false, false, false, false, false, false);
            tick();
        }
        c.releaseKeys();
        return Math.abs(x + 0.5 - c.x()) < 0.2 && Math.abs(z + 0.5 - c.z()) < 0.2;
    }

    /** Inside a scaffolding column at (x,z): rise (jump held) until the feet are at level toY, on top of the block below it.
     *  ({@link Rules#timedClimb}) The jump is let go at a tick chosen so that the hop out of the top does not end a hair above the top
     *  of the column: a player that comes to rest there one tick before it lands (airborne, within a thousandth of a
     *  block of the surface) is set back by the server. The vanilla climbing physics are simulated for that (CLIMB_SIM). */
    public boolean climb(int x, int toY, int z) {
        c.note("climb>" + toY);
        c.holdAttack(false);
        int budget = 30 + 12 * Math.max(0, toY - cy());
        for (int n = 0; n < budget && c.y() < toY; n++) {
            double dx = x + 0.5 - c.x(), dz = z + 0.5 - c.z();
            boolean drift = dx * dx + dz * dz > 0.01;
            if (drift) c.look(yawTo(dx, dz), c.pitch());
            boolean jump = true;
            if (rules.timedClimb && CLIMB_SIM && !nearTouch(c.y(), c.velocity().y, c.onGround(), false, toY) && nearTouch(c.y(), c.velocity().y, c.onGround(), true, toY)) { jump = false; climbGaps++; }
            c.keys(drift, false, false, false, jump, false, false);
            tick();
        }
        c.releaseKeys();
        for (int n = 0; n < 30 && !(c.onGround() && hspeed() < 0.003); n++) tick();
        return c.onGround() && cy() == toY && cx() == x && cz() == z;
    }

    public static final boolean CLIMB_SIM = System.getenv("MCB_NO_CLIMBSIM") == null;
    public long climbGaps;

    /**
     * Vanilla vertical motion in a scaffolding column whose cells below toY are climbable: from feet y, velocity v, with
     * jump held this tick if {@code jumpNow} and afterwards while the feet are below toY (the climb() policy). True if the
     * way out of the top ends a tick airborne within 0.002 of the top (a near touch), or does not get out within 80 ticks
     * (then holding is worse only if the other choice is clean - see the caller).
     */
    static boolean nearTouch(double y, double v, boolean ground, boolean jumpNow, int toY) {
        final double G = 0.08, D = 0.98F;
        boolean first = true;
        for (int t = 0; t < 80; t++) {
            boolean climbable = Math.floor(y) < toY;
            boolean jump = first ? jumpNow : y < toY;
            first = false;
            double move;
            if (ground && jump) { move = 0.42F; ground = false; }
            else move = climbable ? Math.max(v, -0.15) : v;
            if (ground && move < 0) move = 0;
            double ny = y + move;
            if (!climbable && move < 0 && ny <= toY) {
                // lands on the top of the column this tick; the tick before it ended at y
                return y - toY > 0 && y - toY < 0.002;
            }
            if (climbable && ny < toY - 1 + 1e-9 && move < 0) return false;   // (slid back to the floor inside: no landing on top)
            y = ny;
            v = ((jump && climbable) ? 0.2 : move) - G;
            v *= D;
        }
        return false;
    }

    /** On or inside a scaffolding column at (x,z): sink (sneak held) until the feet are at level toY. */
    public boolean descend(int x, int toY, int z) {
        c.note("descend>" + toY);
        c.holdAttack(false);
        int budget = 30 + 10 * Math.max(0, cy() - toY);
        c.keys(false, false, false, false, false, true, false);
        for (int n = 0; n < budget && c.y() > toY + 0.155; n++) tick();
        c.releaseKeys();
        for (int n = 0; n < 30 && !(c.onGround() && hspeed() < 0.003); n++) tick();
        return c.onGround() && cy() == toY && cx() == x && cz() == z;
    }

    /** Lets the body come to rest (on the ground, not sliding). */
    public void settle() {
        // (SWIM) in water: come up to the surface (jump held) instead of sinking to the bottom
        if (Grid.SWIM && inWaterCell()) { surface(); return; }
        // (a bot sneaking at an edge keeps sneaking: letting go would drop it off)
        if (holdSneak) c.keys(false, false, false, false, false, true, false); else c.releaseKeys();
        long t0 = ticks;
        for (int i = 0; i < 40 && !(c.onGround() && hspeed() < 0.003); i++) tick();
        settleTicks += ticks - t0;
    }
    /** (SWIM) Feet or eyes in a water cell and not standing. */
    boolean inWaterCell() {
        if (c.onGround()) return false;
        int x = cx(), z = cz();
        return mcb.build.StateInfo.water[g.get(x, cy(), z)] || mcb.build.StateInfo.water[g.get(x, (int) Math.floor(c.eye().y), z)];
    }
    /** (SWIM) Hold jump until the body floats in a surface cell (Grid.swimCell) or stands; at most 80 ticks. */
    void surface() {
        long t0 = ticks;
        for (int i = 0; i < 80 && !c.dead(); i++) {
            if (c.onGround() && hspeed() < 0.003) break;
            if (g.swimCell(cx(), cy(), cz()) && c.velocity().y > -0.05 && c.velocity().y < 0.08 && i > 3) break;
            c.keys(false, false, false, false, true, false, false);
            tick();
        }
        c.releaseKeys();
        surfaceTicks += ticks - t0;
    }
    public long surfaceTicks;
    /** (experiment onmove) ticks spent in settle() waiting to stand still */
    public long settleTicks;

    /** Set while the bot leans out over an edge. */
    protected boolean holdSneak;

    // ------------------------------------------------------------------ items
    public int count(int item) { return c.count(item); }

    public int freeSlots() {
        int n = 0;
        for (int i = 0; i < 36; i++) if (c.inventorySlot(i).isEmpty()) n++;
        return n;
    }

    private int hotbarUse = 0;
    private final long[] hotbarStamp = new long[9];

    /** Makes the main hand hold the item (number key, or a swap in the inventory screen). False if the bot has none. */
    public boolean hold(int item) { return hold(item, true); }

    /**
     * @param mayOpenInventory false while sneaking at an edge: opening the inventory screen lets go of every key,
     *                         sneak included, and the player would drop off
     */
    public boolean hold(int item, boolean mayOpenInventory) {
        Stack cur = c.inventorySlot(c.selectedSlot());
        if (!cur.isEmpty() && cur.getItem() == item) {
            hotbarStamp[c.selectedSlot()] = ++hotbarUse;
            c.selectSlot(c.selectedSlot());   // cancels a slot change asked for earlier that has not taken effect yet
            return true;
        }
        for (int i = 0; i < 9; i++) {
            Stack s = c.inventorySlot(i);
            if (!s.isEmpty() && s.getItem() == item) { c.selectSlot(i); hotbarStamp[i] = ++hotbarUse; tickSelect(); return true; }
        }
        if (!mayOpenInventory) return false;
        for (int i = 9; i < 36; i++) {
            Stack s = c.inventorySlot(i);
            if (!s.isEmpty() && s.getItem() == item) {
                // least recently used hotbar slot (prefer an empty one)
                int best = 0;
                long bestStamp = Long.MAX_VALUE;
                for (int h = 0; h < 9; h++) {
                    long st = c.inventorySlot(h).isEmpty() ? -1 : hotbarStamp[h];
                    if (st < bestStamp) { bestStamp = st; best = h; }
                }
                c.releaseKeys();
                inventoryOpenByMe = true;
                c.openInventory(); tick();
                c.clickSlot(i, best, SlotClick.SWAP); tick();   // inventory screen: main slots keep their index 9..35
                c.closeScreen(); tick();
                inventoryOpenByMe = false;
                c.selectSlot(best); hotbarStamp[best] = ++hotbarUse; tickSelect();
                Stack now = c.inventorySlot(best);   // (the slot change itself takes effect with the next tick)
                return !now.isEmpty() && now.getItem() == item;
            }
        }
        return false;
    }

    /** The slot change takes effect at the start of the next client tick, before that tick's clicks; nothing to wait for. */
    private void tickSelect() { }

    /** The item in the main hand, or ItemInfo.NONE. */
    public int heldItem() { Stack s = c.inventorySlot(c.selectedSlot()); return s.isEmpty() ? ItemInfo.NONE : s.getItem(); }

    // ------------------------------------------------------------------ clicking
    /** Result of {@link #findClick}: the neighbour block face to click, the point to aim at and the view angles. */
    public static final class Click {
        public int nx, ny, nz, face;
        public double ax, ay, az;
        public float yaw, pitch;
        /** (cheat ladder) the click goes at the cell itself (air) or through a wall (sight): the hit is forced. */
        public boolean air, forced;
    }

    protected static final int[] DX = {0, 0, 0, 0, -1, 1}, DY = {-1, 1, 0, 0, 0, 0}, DZ = {0, 0, -1, 1, 0, 0};
    protected static final int[] OPP = {1, 0, 3, 2, 5, 4};
    // aim offsets from the face centre: {u, v}; for side faces v is the vertical one
    private static final double[][] FREE = {{0, 0}, {0.3, 0.3}, {-0.3, 0.3}, {0.3, -0.3}, {-0.3, -0.3}, {0.42, 0}, {-0.42, 0}, {0, 0.42}, {0, -0.42}};
    private static final double[][] QUAD = {{0.25, 0.25}, {-0.25, 0.25}, {0.25, -0.25}, {-0.25, -0.25}, {0.4, 0.4}, {-0.4, 0.4}, {0.4, -0.4}, {-0.4, -0.4}, {0.1, 0.25}, {-0.1, 0.25}, {0.1, -0.25}, {-0.1, -0.25}};
    public double reach = Cheat.REACH ? 8.0 : 4.5;
    /** ANYFACE (MCB_ANYFACE=1; scaffold experiment 2026-12-03): the server checks reach to the clicked block, never that
     *  the clicked face can be seen (ServerGamePacketListenerImpl.handleUseItemOn, ServerPlayerGameMode). Any face within
     *  reach whose block can take the click will do - a back face, one behind a wall: the click is sent as a forced hit
     *  (the exact block, face and point), placements and breaks alike. */
    public static final boolean ANYFACE = Sw.env("MCB_ANYFACE") != null;
    public long anyfaceClicks, anyfaceBreaks, anyfaceUses;
    static final boolean BRK_STACK = System.getenv("MCB_BRKSTACK") != null;
    int brkStacks;
    /** ANYNEAR (MCB_ANYNEAR=1, with ANYFACE): the first aim point tried on a face is the one nearest the eye. */
    public static final boolean ANYNEAR = ANYFACE && Sw.env("MCB_ANYNEAR") != null;
    /** ANYLAST (MCB_ANYLAST=1, with ANYFACE): the last-resort placements too (from inside the cell, the fine search beside
     *  it: Placing.insideClick / placeFromInside / closeAim) - no ray, no facing test, a forced hit. */
    public static final boolean ANYLAST = ANYFACE && Sw.env("MCB_ANYLAST") != null;
    public boolean debugClick;

    /** GATE_PLACE (MCB_NO_GATEPLACE turns it off; see Builder.doCell0): an open fence gate goes in with the facing of
     *  its target, not merely along the right axis - in every placing path (doCell, sweeps, close, inside). */
    static final boolean GATE_PLACE = System.getenv("MCB_NO_GATEPLACE") == null;
    /** GATE_PLACE: gate cells for which no such click was found by the end: they go in either way round, as before. */
    final it.unimi.dsi.fastutil.ints.IntOpenHashSet gateLoose = new it.unimi.dsi.fastutil.ints.IntOpenHashSet();
    /** GATE_PLACE: may the click that gives state st go into cell (x,y,z) on the way to `want`? */
    boolean gateOk(int st, int want, int x, int y, int z) {
        if (!GATE_PLACE || !StateInfo.fenceGate[want] || StateInfo.closedGate[want] || !StateInfo.fenceGate[st]) return true;
        int fw = Placing.gateDir(want);
        return fw < 0 || Placing.gateDir(st) == fw || (g.in(x, y, z) && gateLoose.contains(g.idx(x, y, z)));
    }

    /**
     * Finds a way to put the wanted state into cell (x,y,z) by clicking a face of one of its six neighbours, as
     * seen from eye position (ex,ey,ez): the face must point at the cell, lie within reach, be the first thing the
     * line of sight meets, and - when a placement table is given - clicking it at that spot with that view
     * direction must produce the wanted state. faceMask restricts the neighbour directions (bit d).
     */
    public boolean findClick(int x, int y, int z, int want, char[] table, double ex, double ey, double ez, boolean sneak, int faceMask, Click out) {
        int wantCanon = StateInfo.loose[want];
        for (int d = 0; d < 6; d++) {
            if ((faceMask & (1 << d)) == 0) continue;
            int nx = x + DX[d], ny = y + DY[d], nz = z + DZ[d];
            int s = g.get(nx, ny, nz);
            if (debugClick) System.out.println("   click dbg: d=" + d + " neighbour " + StateInfo.name(s) + " replaceable=" + StateInfo.replaceable[s] + " interactive=" + StateInfo.interactive[s] + " boxes=" + Ray.outline(s).length);
            if (s == 0 || StateInfo.replaceable[s]) continue;
            if (StateInfo.interactive[s] && !sneak) continue;
            float[] boxes = Ray.outline(s);
            if (boxes.length == 0) continue;
            int face = OPP[d];
            double[][] offs = table == null ? FREE : QUAD;
            for (int b = 0; b < boxes.length; b += 6) {
                // the face of this box that looks towards the cell: plane coordinate and the rectangle (u, v) it spans
                double plane, u0, u1, v0, v1;
                switch (face) {
                    case 0: plane = ny + boxes[b + 1]; if (!ANYFACE && ey >= plane - 0.02) continue; u0 = boxes[b]; u1 = boxes[b + 3]; v0 = boxes[b + 2]; v1 = boxes[b + 5]; break;
                    case 1: plane = ny + boxes[b + 4]; if (!ANYFACE && ey <= plane + 0.02) continue; u0 = boxes[b]; u1 = boxes[b + 3]; v0 = boxes[b + 2]; v1 = boxes[b + 5]; break;
                    case 2: plane = nz + boxes[b + 2]; if (!ANYFACE && ez >= plane - 0.02) continue; u0 = boxes[b]; u1 = boxes[b + 3]; v0 = boxes[b + 1]; v1 = boxes[b + 4]; break;
                    case 3: plane = nz + boxes[b + 5]; if (!ANYFACE && ez <= plane + 0.02) continue; u0 = boxes[b]; u1 = boxes[b + 3]; v0 = boxes[b + 1]; v1 = boxes[b + 4]; break;
                    case 4: plane = nx + boxes[b]; if (!ANYFACE && ex >= plane - 0.02) continue; u0 = boxes[b + 2]; u1 = boxes[b + 5]; v0 = boxes[b + 1]; v1 = boxes[b + 4]; break;
                    default: plane = nx + boxes[b + 3]; if (!ANYFACE && ex <= plane + 0.02) continue; u0 = boxes[b + 2]; u1 = boxes[b + 5]; v0 = boxes[b + 1]; v1 = boxes[b + 4]; break;
                }
                if (u1 - u0 < 0.05 || v1 - v0 < 0.05) continue;
                for (int oi = ANYNEAR ? -1 : 0; oi < offs.length; oi++) {
                    // offsets are given for a unit face; keep the aim point inside this (possibly smaller) rectangle
                    // (ANYFACE: first the point of the face nearest the eye - the most reach for the click)
                    double ou, ov;
                    if (oi < 0) { ou = face < 2 ? ex - nx : face < 4 ? ex - nx : ez - nz; ov = face < 2 ? ez - nz : ey - ny; }
                    else { ou = 0.5 + offs[oi][0]; ov = 0.5 + offs[oi][1]; }
                    double u = Math.max(u0 + 0.02, Math.min(u1 - 0.02, ou)), v = Math.max(v0 + 0.02, Math.min(v1 - 0.02, ov));
                    double ax, ay, az;
                    if (face < 2) { ax = nx + u; az = nz + v; ay = plane; }
                    else if (face < 4) { ax = nx + u; ay = ny + v; az = plane; }
                    else { az = nz + u; ay = ny + v; ax = plane; }
                    int quad = (u > 0.5 ? 1 : 0) | (v > 0.5 ? 2 : 0);
                    double dx = ax - ex, dy = ay - ey, dz = az - ez;
                    double dist = Math.sqrt(dx * dx + dy * dy + dz * dz);
                    if (dist > reach - 0.05) continue;
                    double hd = Math.sqrt(dx * dx + dz * dz);
                    float yaw = hd < 1e-6 ? 0f : yawTo(dx, dz);
                    float pitch = (float) -Math.toDegrees(Math.atan2(dy, hd));
                    if (table != null) {
                        int st = table[Oracle.index(face, quad, Oracle.yawClass(yaw), Oracle.pitchClass(pitch), sneak)];
                        if (debugClick) System.out.println("   click dbg: face " + face + " aim " + ax + "," + ay + "," + az + " yaw " + yaw + " pitch " + pitch + " table says " + StateInfo.name(st) + " want " + StateInfo.name(want));
                        if (st == 0 || StateInfo.loose[st] != wantCanon || !gateOk(st, want, x, y, z)) continue;
                    }
                    if (debugClick) { boolean hitAny = ray.cast(g, ex, ey, ez, ax + dx * 0.01, ay + dy * 0.01, az + dz * 0.01, reach); System.out.println("   click dbg: ray " + hitAny + " hit " + ray.hx + "," + ray.hy + "," + ray.hz + " face " + ray.face + " wanted " + nx + "," + ny + "," + nz + " face " + face); }
                    boolean seen = !ANYFACE && ray.cast(g, ex, ey, ez, ax + dx * 0.01, ay + dy * 0.01, az + dz * 0.01, reach) && ray.hx == nx && ray.hy == ny && ray.hz == nz && ray.face == face;
                    if (seen || Cheat.SIGHT || ANYFACE) {
                        // the table is coarse (view direction in steps): ask for this very click
                        if (table != null && !exactClick(x, y, z, want, nx, ny, nz, face, ax, ay, az, yaw, pitch, sneak)) continue;
                        out.air = false; out.forced = !seen;
                        out.nx = nx; out.ny = ny; out.nz = nz; out.face = face; out.ax = ax; out.ay = ay; out.az = az; out.yaw = yaw; out.pitch = pitch;
                        return true;
                    }
                    if (u1 - u0 < 0.3 && v1 - v0 < 0.3) break; // tiny face: one aim point is enough
                }
            }
        }
        if (StateInfo.scaffolding[want] && findScaffoldClick(x, y, z, want, ex, ey, ez, sneak, out)) { out.air = false; out.forced = scafForced; scafForced = false; return true; }
        return Cheat.AIR && airClick(x, y, z, want, ex, ey, ez, sneak, out);
    }

    /** (cheat ladder: air) A click at the empty cell itself, where no face gives the block. */
    protected boolean airClick(int x, int y, int z, int want, double ex, double ey, double ez, boolean sneak, Click out) { return false; }

    /**
     * Scaffolding goes by rules of its own: used on the side of a scaffolding block it lands on top of that column,
     * used on the top of one it lands beside it, in the direction the player faces. So for a scaffolding block of
     * the build: the side of the one below it, or the top of one beside it seen from behind.
     */
    private boolean findScaffoldClick(int x, int y, int z, int want, double ex, double ey, double ez, boolean sneak, Click out) {
        if (sneak) return false;
        ray.scaffoldSolid = true;
        try {
            for (int k = 0; k < 8; k++) {
                int bx, by, bz, face;
                double ax, ay, az;
                if (k < 4) {
                    // a side of the block below
                    bx = x; by = y - 1; bz = z; face = 2 + k;
                    if (!g.isTower(bx, by, bz)) continue;
                    ax = bx + 0.5 + (face == 4 ? -0.5 : face == 5 ? 0.5 : 0); az = bz + 0.5 + (face == 2 ? -0.5 : face == 3 ? 0.5 : 0); ay = by + 0.5;
                } else {
                    // the top of a neighbour on the level
                    int d = k - 4;
                    bx = x + (d == 0 ? 1 : d == 1 ? -1 : 0); bz = z + (d == 2 ? 1 : d == 3 ? -1 : 0); by = y; face = 1;
                    if (!g.isTower(bx, by, bz)) continue;
                    ax = bx + 0.5; az = bz + 0.5; ay = by + 1;
                }
                double dx = ax - ex, dy = ay - ey, dz = az - ez;
                double dist = Math.sqrt(dx * dx + dy * dy + dz * dz), hd = Math.sqrt(dx * dx + dz * dz);
                if (dist > reach - 0.05 || dist < 1e-6) continue;
                float yaw = hd < 1e-6 ? 0f : yawTo(dx, dz), pitch = (float) -Math.toDegrees(Math.atan2(dy, hd));
                if (!ANYFACE && (!ray.cast(g, ex, ey, ez, ax + dx * 0.01, ay + dy * 0.01, az + dz * 0.01, reach) || ray.hx != bx || ray.hy != by || ray.hz != bz || ray.face != face)) continue;
                if (!exactClick(x, y, z, want, bx, by, bz, face, ax, ay, az, yaw, pitch, false)) continue;
                scafForced = ANYFACE;
                out.nx = bx; out.ny = by; out.nz = bz; out.face = face; out.ax = ax; out.ay = ay; out.az = az; out.yaw = yaw; out.pitch = pitch;
                return true;
            }
            return false;
        } finally {
            ray.scaffoldSolid = false;
        }
    }

    private boolean scafForced;

    /** Would this exact click (aim point on a face of block n, view direction) put the wanted state into cell (x,y,z)? */
    protected boolean exactClick(int x, int y, int z, int want, int nx, int ny, int nz, int face, double ax, double ay, double az, float yaw, float pitch, boolean sneak) { return true; }

    /** True if the player's body currently overlaps cell (x,y,z). */
    public boolean bodyIn(int x, int y, int z) {
        double px = c.x(), py = c.y(), pz = c.z();
        return px + 0.3 > x && px - 0.3 < x + 1 && pz + 0.3 > z && pz - 0.3 < z + 1 && py + 1.8 > y && py < y + 1;
    }

    /** NO_STAND (revision "nostand", taken 2026-11-20 on the owner's direction; off with MCB_NO_NOSTAND): the bot keeps the block
     *  under its feet when it would come down where it cannot stand - a floor of hoppers or cauldrons, where from the first
     *  step on no search had a move. Part 1: breakBlock (below). Part 2: the push-about in Moves (unstuck). */
    static final boolean NO_STAND = System.getenv("MCB_NO_NOSTAND") == null;

    /** NO_STAND: the bot stands on the block at (x,y,z), has footing there, and with the block gone would come down in a cell
     *  where its footing table has nowhere to stand (by the bot's picture of the world). */
    boolean noFootingUnder(int x, int y, int z) {
        if (!c.onGround() || cx() != x || cy() != y + 1 || cz() != z || !g.in(x, y, z)) return false;
        if (g.stand16(x, y + 1, z) < 0) return false;   // (no footing where it is: nothing to lose)
        int i = g.idx(x, y, z);
        char was = g.cur[i];
        boolean hf = g.hangFloor;
        g.cur[i] = 0;   // (the block gone, in thought; put back below)
        // (WALK_WAY: Rust `stand16_gone` has no thin floor of hanging scaffolding - the two looks below are made without it)
        g.hangFloor = false;
        try {
            // the cell the feet come to rest in: down through what can be passed
            int f = y;
            while (f > g.y0 && g.passable(x, f - 1, z)) f--;
            if (f <= g.y0) return false;
            // (resting on the block below, or inside it: a slab, a carpet - or the bowl of a hopper, which is no footing)
            return g.stand16(x, f, z) < 0 && g.stand16(x, f - 1, z) < 0;
        } finally { g.cur[i] = was; g.hangFloor = hf; }
    }

    /** Breaks the block at (x,y,z) by aiming at the given point on it and holding attack. */
    /** (multibot trace) what was broken, by kind; null: not kept. */
    public java.util.Map<String, Integer> BREAK_LOG = System.getenv("MCB_MTRACE") == null ? null : new java.util.TreeMap<>();
    /** (survival) MCB_FLOODSEAL: before a block that holds water back is broken, the water cells beside and above it get
     *  a loose block each (Builder.beforeBreak), so that opening it does not let the water run in; ice is broken with the
     *  silk-touch axe (it drops itself instead of turning to water); water in a cell the target wants filled is placed
     *  into (water is replaceable). */
    public static final boolean FLOOD_SEAL = Sw.env("MCB_FLOODSEAL") != null;
    protected void beforeBreak(int x, int y, int z, int before) { }
    public boolean breakBlock(int x, int y, int z, double ax, double ay, double az, int maxTicks) {
        c.note("break " + x + "," + y + "," + z);
        int before = g.get(x, y, z);
        if (BRK_STACK && g.in(x, y, z) && g.tgt[g.idx(x, y, z)] != 0 && before != 0 && mcb.build.StateInfo.block[g.tgt[g.idx(x, y, z)]] == mcb.build.StateInfo.block[before] && brkStacks++ < 40)
            System.out.println("BRKSTACK " + mcb.build.StateInfo.name(before) + " want " + mcb.build.StateInfo.name(g.tgt[g.idx(x, y, z)]) + " " + StackWalker.getInstance().walk(st -> st.skip(1).limit(8).map(f -> f.getMethodName()).toList()));
        if (before == 0) return true;
        // (Rules.ownBlocksOnly) only cells of the build box and the bot's own temporary blocks are ever broken
        if (!mayBreak(x, y, z)) { refusedBreaks++; return false; }
        // (Rules.fallDamage) not when it would drop the bot further than is safe
        if (dangerousBreak(x, y, z)) { fallBreaksRefused++; return false; }
        // NO_STAND: not the block the bot stands on, when it would come down where it has no footing (a hopper's rim, a
        // cauldron). The block stays: a temporary one for the clean-up or for a stand beside it.
        if (NO_STAND && noFootingUnder(x, y, z)) return false;
        // (survival) FLOOD_SEAL: water beside or above the block is shut off first (a loose block into each water cell)
        if (FLOOD_SEAL) beforeBreak(x, y, z, before);
        if (TOOLS && tools != null) holdTool(before);
        mcb.game.Hit fh = ANYFACE ? forcedBreakHit(x, y, z, ax, ay, az) : null;
        if (fh != null) { anyfaceBreaks++; lookAt(ax, ay, az); c.forceHit(fh); }
        c.clickAttack();
        c.holdAttack(true);
        for (int t = 0; t < maxTicks; t++) {
            lookAt(ax, ay, az);
            if (fh != null && t > 0) c.forceHit(fh);
            tick();
            if (g.get(x, y, z) == 0) { c.holdAttack(false); broken++; if (BREAK_LOG != null && g.in(x, y, z)) { int ti = g.tgt[g.idx(x, y, z)]; BREAK_LOG.merge((ti == 0 ? "air:" : mcb.build.StateInfo.block[ti] == mcb.build.StateInfo.block[before] ? "target:" : "other:") + mcb.build.StateInfo.name(before).replaceAll("\\[.*", ""), 1, Integer::sum); } return true; }
            var hit = c.lastHit();
            if (t > 2 && (hit == null || hit.x != x || hit.y != y || hit.z != z)) break;
        }
        c.holdAttack(false);
        tick();
        return g.get(x, y, z) == 0;
    }

    /** (survival) MCB_TOOLS: break with the kit tool that fits the block (StateInfo.tool), when it is carried. */
    static final boolean TOOLS = Sw.env("MCB_TOOLS") != null;
    /** (survival) Item ids of the pickaxe, axe, shovel, hoe and shears (index = StateInfo.tool - 1); null = none. */
    public int[] tools;
    public long toolSwaps;
    void holdTool(int state) {
        int k = mcb.build.StateInfo.tool[state];
        // (FLOOD_SEAL) ice with the silk-touch axe: it drops itself and leaves no water behind
        if (FLOOD_SEAL && mcb.build.StateInfo.ice[state] && tools.length > 1) k = 2;
        if (k <= 0 || k > tools.length) return;
        int item = tools[k - 1];
        if (heldItem() == item || count(item) == 0) return;
        if (hold(item, !c.sneaking() && c.onGround())) toolSwaps++;
    }

    /** ANYFACE: the hit for breaking block (x,y,z) at aim point (ax,ay,az): the face is the side of the cell the point is
     *  nearest to. */
    static mcb.game.Hit forcedBreakHit(int x, int y, int z, double ax, double ay, double az) {
        double[] d = {ay - y, y + 1 - ay, az - z, z + 1 - az, ax - x, x + 1 - ax};
        int f = 0;
        for (int k = 1; k < 6; k++) if (d[k] < d[f]) f = k;
        return new mcb.game.Hit(ax, ay, az, f, x, y, z, false);
    }

    /** ({@link Rules#ownBlocksOnly}) May the block at (x,y,z) be broken? Overridden where the bot knows its own
     *  temporary blocks. */
    protected boolean mayBreak(int x, int y, int z) { return !rules.ownBlocksOnly || g.inBox(x, y, z); }
    public long refusedBreaks, fallBreaksRefused;
    protected boolean dangerousBreak(int x, int y, int z) { return false; }

    /** A point on a visible face of block (x,y,z) from the eye, or false. Used for breaking. */
    public boolean findBreak(int x, int y, int z, double ex, double ey, double ez, Click out) {
        int s = g.get(x, y, z);
        if (s == 0) return false;
        if (!Ray.fullOutline(s)) {
            // a small or odd shape: aim at the middle of its boxes
            float[] b = Ray.outline(s);
            // (then at points just inside each of their faces: the middle may be hidden behind an edge)
            for (int pass = 0; pass < 7; pass++) {
                for (int k = 0; k < b.length; k += 6) {
                    double ax = x + (b[k] + b[k + 3]) / 2, ay = y + (b[k + 1] + b[k + 4]) / 2, az = z + (b[k + 2] + b[k + 5]) / 2;
                    switch (pass) {
                        case 1: ay = y + b[k + 4] - 0.01; break;
                        case 2: ay = y + b[k + 1] + 0.01; break;
                        case 3: ax = x + b[k] + 0.01; break;
                        case 4: ax = x + b[k + 3] - 0.01; break;
                        case 5: az = z + b[k + 2] + 0.01; break;
                        case 6: az = z + b[k + 5] - 0.01; break;
                        default: break;
                    }
                    double dx = ax - ex, dy = ay - ey, dz = az - ez;
                    double dist = Math.sqrt(dx * dx + dy * dy + dz * dz);
                    if (dist > reach - 0.05 || dist < 1e-6) continue;
                    if (ANYFACE) { out.nx = x; out.ny = y; out.nz = z; out.face = forcedBreakHit(x, y, z, ax, ay, az).face; out.ax = ax; out.ay = ay; out.az = az; return true; }
                    if (ray.cast(g, ex, ey, ez, ax, ay, az, reach) && ray.hx == x && ray.hy == y && ray.hz == z) {
                        out.nx = x; out.ny = y; out.nz = z; out.face = ray.face; out.ax = ax; out.ay = ay; out.az = az;
                        return true;
                    }
                }
            }
            return false;
        }
        for (int face = 0; face < 6; face++) {
            for (int o = 0; o < 5; o++) {
                double u = 0.5 + FREE[o][0], v = 0.5 + FREE[o][1];
                double ax, ay, az;
                switch (face) {
                    case 0: ax = x + u; ay = y; az = z + v; if (!ANYFACE && ey >= ay) continue; break;
                    case 1: ax = x + u; ay = y + 1; az = z + v; if (!ANYFACE && ey <= ay) continue; break;
                    case 2: ax = x + u; ay = y + v; az = z; if (!ANYFACE && ez >= az) continue; break;
                    case 3: ax = x + u; ay = y + v; az = z + 1; if (!ANYFACE && ez <= az) continue; break;
                    case 4: ax = x; ay = y + v; az = z + u; if (!ANYFACE && ex >= ax) continue; break;
                    default: ax = x + 1; ay = y + v; az = z + u; if (!ANYFACE && ex <= ax) continue; break;
                }
                double dx = ax - ex, dy = ay - ey, dz = az - ez;
                double dist = Math.sqrt(dx * dx + dy * dy + dz * dz);
                if (dist > reach - 0.05) continue;
                if (ANYFACE) { out.nx = x; out.ny = y; out.nz = z; out.face = face; out.ax = ax; out.ay = ay; out.az = az; return true; }
                if (ray.cast(g, ex, ey, ez, ax + dx * 0.01, ay + dy * 0.01, az + dz * 0.01, reach) && ray.hx == x && ray.hy == y && ray.hz == z) {
                    out.nx = x; out.ny = y; out.nz = z; out.face = ray.face; out.ax = ax; out.ay = ay; out.az = az;
                    return true;
                }
            }
        }
        return false;
    }
}
