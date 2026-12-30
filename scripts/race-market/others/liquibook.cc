// Liquibook through the race's file of asks.
// Usage: liquibook FILE.ops
#define LIQUIBOOK_IGNORES_DEPRECATED_CALLS
#include "ops.h"
#include <book/order.h>
#include <book/order_book.h>
#include <memory>

namespace lb = liquibook::book;

struct Order {
    uint64_t id, quantity_;
    uint32_t price_;
    uint16_t instrument;
    bool buy;
    bool is_limit() const { return true; }
    bool is_buy() const { return buy; }
    lb::Price price() const { return price_; }
    lb::Price stop_price() const { return 0; }
    lb::Quantity order_qty() const { return quantity_; }
    bool all_or_none() const { return false; }
    bool immediate_or_cancel() const { return false; }
};

struct Trades : lb::OrderListener<Order*> {
    Digest digest;
    explicit Trades(size_t n) : digest(n) {}
    void on_accept(Order* const&) override {}
    void on_reject(Order* const&, const char*) override { std::abort(); }
    void on_fill(Order* const& taker, Order* const& maker, lb::Quantity quantity, lb::Price price) override {
        digest.trade(taker->instrument, maker->id, taker->id, price, quantity);
    }
    void on_cancel(Order* const&) override {}
    void on_cancel_reject(Order* const&, const char*) override { std::abort(); }
    void on_replace(Order* const&, const int64_t&, lb::Price) override {}
    void on_replace_reject(Order* const&, const char*) override {}
};

int main(int, char** argv) {
    auto ops = load(argv[1]);
    size_t n = instruments(ops);
    Trades trades(n);
    std::vector<std::unique_ptr<lb::OrderBook<Order*>>> books;
    for (size_t i = 0; i < n; ++i) {
        books.emplace_back(new lb::OrderBook<Order*>("UP"));
        books.back()->set_order_listener(&trades);
    }
    // Liquibook wants the caller to own the orders and to cancel by pointer.
    // The file's numbers are dense, so a plain array finds them: the
    // quickest there is, made and touched before the clock starts.
    uint64_t most = 0;
    for (const Op& op : ops) most = op.id > most ? op.id : most;
    std::vector<Order> orders(most + 1);
    race("liquibook", ops, trades.digest, [&](const Op& op) {
        Order& order = orders[op.id];
        if (op.kind == 2) {
            books[op.instrument]->cancel(&order);
            return;
        }
        order = Order{op.id, op.quantity, op.price, op.instrument, op.buy == 1};
        books[op.instrument]->add(&order, op.kind == 1 ? lb::oc_immediate_or_cancel : lb::oc_no_conditions);
    });
}
