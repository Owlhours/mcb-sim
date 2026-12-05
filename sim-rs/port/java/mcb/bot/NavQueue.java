package mcb.bot;

/**
 * The open list of a route search (Nav): entries (key << 32 | cell), always taken smallest first. The entries are
 * totally ordered and two equal entries are the same entry, so every correct priority queue hands them out in the same
 * order: how the queue is kept is a matter of speed only, never of the routes found.
 *
 * A 4-ary heap (MCB_NAVQ=bin: the binary heap Nav had before): half as many levels, and the four children of an entry
 * side by side in memory. On a corpus build under the client's rules (ClientGate, rows identical) it took 4-5 % less
 * CPU than the binary heap; one small min-heap of cells per key (a bucket queue) took 1.5 % less. MCB_NAVQ_CHECK keeps
 * a binary heap of everything alongside and compares every entry taken.
 */
final class NavQueue {
    static final boolean BIN = "bin".equals(System.getenv("MCB_NAVQ")), CHECK = System.getenv("MCB_NAVQ_CHECK") != null;

    private long[] heap = new long[256];
    private int size;
    private final boolean quad;
    private final NavQueue shadow;

    NavQueue() { quad = !BIN; shadow = CHECK && quad ? new NavQueue(false) : null; }
    private NavQueue(boolean quad) { this.quad = quad; shadow = null; }

    int size() { return size; }

    void clear() { size = 0; if (shadow != null) shadow.clear(); }

    void push(long v) {
        if (shadow != null) shadow.push(v);
        if (size == heap.length) heap = java.util.Arrays.copyOf(heap, heap.length * 2);
        int i = size++, sh = quad ? 2 : 1;
        while (i > 0) {
            int p = (i - 1) >> sh;
            if (heap[p] <= v) break;
            heap[i] = heap[p];
            i = p;
        }
        heap[i] = v;
    }

    long pop() {
        long top = heap[0];
        int n = --size;
        long v = heap[n];
        int i = 0;
        if (quad) {
            while (true) {
                int c = 4 * i + 1;
                if (c >= n) break;
                int m = c;
                long mv = heap[c];
                for (int j = c + 1, e = Math.min(c + 4, n); j < e; j++) if (heap[j] < mv) { mv = heap[j]; m = j; }
                if (mv >= v) break;
                heap[i] = mv;
                i = m;
            }
        } else {
            while (true) {
                int l = 2 * i + 1;
                if (l >= n) break;
                int m = l + 1 < n && heap[l + 1] < heap[l] ? l + 1 : l;
                if (heap[m] >= v) break;
                heap[i] = heap[m];
                i = m;
            }
        }
        heap[i] = v;
        if (shadow != null) {
            long s = shadow.pop();
            if (s != top) throw new IllegalStateException("NavQueue: took " + Long.toHexString(top) + ", the binary heap " + Long.toHexString(s));
        }
        return top;
    }

    /** Every entry (in no particular order); the queue is empty afterwards. */
    long[] drain() {
        long[] all = java.util.Arrays.copyOf(heap, size);
        clear();
        return all;
    }
}
