// CppTrader's matching engine through the race's file of asks.
// Usage: cpptrader FILE.ops
#include "ops.h"
#include "trader/matching/market_manager.h"

using namespace CppTrader::Matching;

struct Trades : MarketHandler {
    Digest digest;
    uint64_t taker = 0;
    explicit Trades(size_t n) : digest(n) {}
    // Called for both sides of a trade; the one that waited is written down.
    void onExecuteOrder(const Order& order, uint64_t price, uint64_t quantity) override {
        if (order.Id != taker) digest.trade(uint16_t(order.SymbolId), order.Id, taker, price, quantity);
    }
};

int main(int, char** argv) {
    auto ops = load(argv[1]);
    size_t n = instruments(ops);
    Trades trades(n);
    MarketManager market(trades);
    market.EnableMatching();
    for (size_t i = 0; i < n; ++i) {
        const char name[8] = {'U', 'P'};
        Symbol symbol(uint32_t(i), name);
        if (market.AddSymbol(symbol) != ErrorCode::OK || market.AddOrderBook(symbol) != ErrorCode::OK) return 1;
    }
    race("cpptrader", ops, trades.digest, [&](const Op& op) {
        ErrorCode said;
        if (op.kind == 2) {
            said = market.DeleteOrder(op.id);
        } else {
            trades.taker = op.id;
            said = market.AddOrder(Order::Limit(op.id, op.instrument, op.buy ? OrderSide::BUY : OrderSide::SELL, op.price,
                                                op.quantity, op.kind == 1 ? OrderTimeInForce::IOC : OrderTimeInForce::GTC));
        }
        if (said != ErrorCode::OK) std::abort();
    });
}
