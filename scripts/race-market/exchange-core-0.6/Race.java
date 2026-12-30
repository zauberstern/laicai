// exchange-core 0.6.0 through the same file of asks as every other engine.
// The client for 0.5.3 is in ../exchange-core: users and orders were
// numbers there and are UUIDs here, and nothing else differs.
// Usage: java Race FILE.ops MAX_OPS [revelator-]base|direct|latency, or throughput
import exchange.core2.core.ExchangeApi;
import exchange.core2.core.ExchangeCore;
import exchange.core2.core.common.*;
import exchange.core2.core.common.api.*;
import exchange.core2.core.common.api.binary.BatchAddSymbolsCommand;
import exchange.core2.core.common.cmd.CommandResultCode;
import exchange.core2.core.common.cmd.OrderCommand;
import exchange.core2.core.common.cmd.OrderCommandType;
import exchange.core2.core.common.config.*;
import exchange.core2.core.orderbook.IOrderBook;
import exchange.core2.core.orderbook.OrderBookDirectImpl;

import java.nio.ByteBuffer;
import java.nio.ByteOrder;
import java.nio.channels.FileChannel;
import java.nio.file.Paths;
import java.util.UUID;
import java.util.concurrent.CountDownLatch;

public class Race {
    static final int OP = 32, USD = 840;
    static long trades, quantity, refused, seen;
    static long[] per = new long[1 << 16];
    static volatile long last = Long.MAX_VALUE;
    static volatile boolean counting;
    static CountDownLatch done;

    public static void main(String[] args) throws Exception {
        ByteBuffer ops;
        try (FileChannel f = FileChannel.open(Paths.get(args[0]))) {
            long n = Math.min(f.size() / OP, Long.parseLong(args[1]));
            ops = ByteBuffer.allocateDirect((int) (n * OP)).order(ByteOrder.LITTLE_ENDIAN);
            while (ops.hasRemaining() && f.read(ops) > 0) { }
            ops.flip();
        }
        int count = ops.limit() / OP;
        // Once on the first tenth to let the compiler see the code, then
        // the run that counts, in a new exchange.
        run(ops, Math.max(1, count / 10), args, false);
        long nanos = run(ops, count, args, true);
        int instruments = 0;
        for (int i = 0; i < count; i++) instruments = Math.max(instruments, ops.getShort(i * OP + 2) & 0xffff);
        long hash = 0xcbf29ce484222325L;
        // Up to the last instrument that traded, as the others fold it.
        int lastTraded = -1;
        for (int s = 0; s <= instruments; s++) if (per[s] != 0xcbf29ce484222325L) lastTraded = s;
        for (int s = 0; s <= lastTraded; s++) {
            hash = (hash ^ s) * 0x100000001b3L;
            hash = (hash ^ per[s]) * 0x100000001b3L;
        }
        System.out.printf("{\"engine\":\"exchange-core-0.6-%s\",\"ops\":%d,\"nanos\":%d,\"trades\":%d,\"quantity\":%d,"
                + "\"digest\":\"%016x\",\"refused\":%d}%n",
                args[2], count, nanos, trades, quantity, hash, refused);
        System.exit(0);
    }

    static UUID uuid(long number) {
        return new UUID(0, number);
    }

    static long run(ByteBuffer ops, int count, String[] args, boolean real) throws Exception {
        java.util.Arrays.fill(per, 0xcbf29ce484222325L); trades = 0; quantity = 0; refused = 0; seen = 0;
        counting = false; last = Long.MAX_VALUE; done = new CountDownLatch(1);
        var builder = args[2].equals("throughput") ? PerformanceConfiguration.throughputPerformanceBuilder()
                : args[2].endsWith("latency") ? PerformanceConfiguration.latencyPerformanceBuilder()
                : PerformanceConfiguration.baseBuilder();
        // The default keeps its order book in plain trees. "direct" is the
        // default with the order book the other two configurations have.
        if (args[2].endsWith("direct")) builder.orderBookFactory((IOrderBook.ConfiguredOrderBookFactory) OrderBookDirectImpl::new);
        if (args[2].startsWith("revelator")) builder.pipelineType(PipelineType.REVELATOR);
        PerformanceConfiguration perf = builder.build();
        String id = "race" + System.nanoTime();
        ExchangeConfiguration conf = ExchangeConfiguration.defaultBuilder()
                .performanceCfg(perf)
                .serializationCfg(SerializationConfiguration.DEFAULT)
                .initStateCfg(InitialStateConfiguration.cleanStart(id))
                .build();
        ExchangeCore core = ExchangeCore.builder().resultsConsumer(Race::result).exchangeConfiguration(conf).build();
        core.startup();
        ExchangeApi api = core.getApi();

        int instruments = 0;
        for (int i = 0; i < count; i++) instruments = Math.max(instruments, ops.getShort(i * OP + 2) & 0xffff);
        java.util.List<CoreSymbolSpecification> symbols = new java.util.ArrayList<>();
        for (int s = 0; s <= instruments; s++) {
            symbols.add(CoreSymbolSpecification.builder().symbolId(s + 1).type(SymbolType.CURRENCY_EXCHANGE_PAIR)
                    .baseCurrency(1000 + s).quoteCurrency(USD).baseScaleK(1).quoteScaleK(1).takerFee(0).makerFee(0).build());
        }
        api.submitBinaryDataAsync(new BatchAddSymbolsCommand(symbols)).get();
        // Every trader gets dollars, and the token of each instrument they
        // come to. This is before the clock starts.
        long tx = 1;
        java.util.concurrent.CompletableFuture<CommandResultCode> lastSetup = null;
        long[] pairs = new long[count];
        for (int i = 0; i < count; i++) {
            pairs[i] = ((long) ops.getInt(i * OP + 24) << 16) | (ops.getShort(i * OP + 2) & 0xffff);
        }
        java.util.Arrays.sort(pairs);
        long before = -1, user = -1;
        for (long pair : pairs) {
            if (pair == before) continue;
            before = pair;
            long u = pair >>> 16;
            if (u != user) {
                user = u;
                api.submitCommandAsync(ApiAddUser.builder().uid(uuid(u)).build());
                api.submitCommandAsync(ApiAdjustUserBalance.builder().uid(uuid(u)).currency(USD).amount(1_000_000_000_000_000_000L).transactionId(tx++).build());
            }
            lastSetup = api.submitCommandAsync(ApiAdjustUserBalance.builder().uid(uuid(u)).currency(1000 + (int) (pair & 0xffff)).amount(1_000_000_000_000_000_000L).transactionId(tx++).build());
        }
        if (lastSetup.get() != CommandResultCode.SUCCESS) throw new IllegalStateException("setup " + lastSetup.get());

        seen = 0; refused = 0;
        last = count;
        counting = true;
        long started = System.nanoTime();
        for (int i = 0; i < count; i++) {
            int at = i * OP;
            byte kind = ops.get(at);
            int symbol = (ops.getShort(at + 2) & 0xffff) + 1;
            long orderId = ops.getLong(at + 16);
            long uid = ops.getInt(at + 24);
            if (kind == 2) {
                api.submitCommand(ApiCancelOrder.builder().uid(uuid(uid)).orderId(uuid(orderId)).symbol(symbol).build());
            } else {
                long price = ops.getInt(at + 4);
                boolean buy = ops.get(at + 1) == 1;
                api.submitCommand(ApiPlaceOrder.builder().uid(uuid(uid)).orderId(uuid(orderId)).price(price).reservePrice(price)
                        .size(ops.getLong(at + 8)).action(buy ? OrderAction.BID : OrderAction.ASK)
                        .orderType(kind == 1 ? OrderType.IOC : OrderType.GTC).symbol(symbol).build());
            }
        }
        done.await();
        long nanos = System.nanoTime() - started;
        counting = false;
        core.shutdown();
        return nanos;
    }

    // Called on one thread, in the order the commands were sent.
    static void result(OrderCommand cmd, long seq) {
        if (!counting) return;
        if (cmd.command != OrderCommandType.PLACE_ORDER && cmd.command != OrderCommandType.CANCEL_ORDER) return;
        if (cmd.resultCode != CommandResultCode.SUCCESS) refused++;
        if (cmd.command == OrderCommandType.PLACE_ORDER) {
            for (MatcherTradeEvent e = cmd.matcherEvent; e != null; e = e.nextEvent) {
                if (e.eventType != MatcherEventType.TRADE) continue;
                long[] words = {e.matchedOrderIdLo, cmd.orderIdLo, e.price, e.size};
                long h = per[cmd.symbol - 1];
                for (long w : words) h = (h ^ w) * 0x100000001b3L;
                per[cmd.symbol - 1] = h;
                trades++; quantity += e.size;
            }
        }
        if (++seen == last) done.countDown();
    }
}
