// CoralME through the race's file of asks.
// Usage: java Race FILE.ops
import com.coralblocks.coralme.Order;
import com.coralblocks.coralme.OrderBook;
import com.coralblocks.coralme.OrderBookAdapter;

import java.nio.ByteBuffer;
import java.nio.ByteOrder;
import java.nio.channels.FileChannel;
import java.nio.file.Paths;
import java.util.Arrays;

public class Race {
    static final int OP = 32;
    static final long FNV = 0xcbf29ce484222325L, PRIME = 0x100000001b3L;
    static long trades, quantity, taker;
    static long[] per = new long[1 << 16];

    static final class Trades extends OrderBookAdapter {
        final int at;
        Trades(int at) { this.at = at; }

        // Called for both sides of a trade; the one that waited is written down.
        @Override
        public void onOrderExecuted(OrderBook book, long time, Order order, Order.ExecuteSide side, long size, long price, long id, long match) {
            if (side != Order.ExecuteSide.MAKER) return;
            long h = per[at];
            h = (h ^ order.getExchangeOrderId()) * PRIME;
            h = (h ^ taker) * PRIME;
            h = (h ^ price) * PRIME;
            h = (h ^ size) * PRIME;
            per[at] = h;
            trades++;
            quantity += size;
        }
    }

    public static void main(String[] args) throws Exception {
        ByteBuffer ops;
        try (FileChannel f = FileChannel.open(Paths.get(args[0]))) {
            ops = ByteBuffer.allocateDirect((int) f.size()).order(ByteOrder.LITTLE_ENDIAN);
            while (ops.hasRemaining() && f.read(ops) > 0) { }
            ops.flip();
        }
        int count = ops.limit() / OP;
        // Once on the first tenth to let the compiler see the code, then the
        // run that counts, with new books.
        run(ops, Math.max(1, count / 10));
        long nanos = run(ops, count);
        int last = per.length;
        while (last > 0 && per[last - 1] == FNV) last--;
        long all = FNV;
        for (int i = 0; i < last; i++) all = (((all ^ i) * PRIME) ^ per[i]) * PRIME;
        System.out.printf("{\"engine\":\"coralme\",\"ops\":%d,\"nanos\":%d,\"trades\":%d,\"quantity\":%d,\"digest\":\"%016x\"}%n",
                count, nanos, trades, quantity, all);
        System.exit(0);
    }

    static long run(ByteBuffer ops, int count) {
        Arrays.fill(per, FNV);
        trades = 0;
        quantity = 0;
        int most = 0;
        for (int i = 0; i < count; i++) most = Math.max(most, ops.getShort(i * OP + 2) & 0xffff);
        long[] clock = {0};
        OrderBook[] books = new OrderBook[most + 1];
        for (int i = 0; i <= most; i++) books[i] = new OrderBook("UP", () -> ++clock[0], new Trades(i), true);
        long started = System.nanoTime();
        for (int i = 0; i < count; i++) {
            int at = i * OP;
            byte kind = ops.get(at);
            OrderBook book = books[ops.getShort(at + 2) & 0xffff];
            long id = ops.getLong(at + 16);
            if (kind == 2) {
                book.getOrder(id).cancel();
                continue;
            }
            taker = id;
            book.createLimit(ops.getInt(at + 24), "r", id, ops.get(at + 1) == 1 ? Order.Side.BUY : Order.Side.SELL,
                    ops.getLong(at + 8), (long) ops.getInt(at + 4), kind == 1 ? Order.TimeInForce.IOC : Order.TimeInForce.GTC);
        }
        return System.nanoTime() - started;
    }
}
