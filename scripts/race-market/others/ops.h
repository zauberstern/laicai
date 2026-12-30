// What the C++ engines' clients share: the file of asks and the digest of
// trades, both as src/lib.rs has them.
#pragma once
#include <chrono>
#include <cstdint>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <vector>

struct Op {
    uint8_t kind;  // 0 a limit order, 1 takes and leaves, 2 cancels
    uint8_t buy;
    uint16_t instrument;
    uint32_t price;
    uint64_t quantity;
    uint64_t id;
    uint32_t trader;
    uint32_t pad;
};
static_assert(sizeof(Op) == 32, "a row of the file");

inline std::vector<Op> load(const char* path) {
    FILE* f = std::fopen(path, "rb");
    if (!f) { std::perror(path); std::exit(1); }
    std::fseek(f, 0, SEEK_END);
    std::vector<Op> ops(std::ftell(f) / sizeof(Op));
    std::rewind(f);
    if (std::fread(ops.data(), sizeof(Op), ops.size(), f) != ops.size()) std::exit(1);
    std::fclose(f);
    return ops;
}

constexpr uint64_t FNV = 0xcbf29ce484222325, PRIME = 0x100000001b3;

struct Digest {
    std::vector<uint64_t> per;
    uint64_t trades = 0, quantity = 0;
    explicit Digest(size_t instruments) : per(instruments, FNV) {}

    void trade(uint16_t instrument, uint64_t maker, uint64_t taker, uint64_t price, uint64_t size) {
        uint64_t h = per[instrument];
        for (uint64_t w : {maker, taker, price, size}) h = (h ^ w) * PRIME;
        per[instrument] = h;
        ++trades;
        quantity += size;
    }

    uint64_t hash() const {
        // Up to the last instrument that traded, as the others fold it.
        size_t last = per.size();
        while (last > 0 && per[last - 1] == FNV) --last;
        uint64_t all = FNV;
        for (size_t i = 0; i < last; ++i) all = (((all ^ i) * PRIME) ^ per[i]) * PRIME;
        return all;
    }
};

inline size_t instruments(const std::vector<Op>& ops) {
    size_t most = 0;
    for (const Op& op : ops) most = op.instrument >= most ? op.instrument + 1u : most;
    return most;
}

template <class Run>
void race(const char* engine, const std::vector<Op>& ops, const Digest& digest, Run run) {
    auto started = std::chrono::steady_clock::now();
    for (const Op& op : ops) run(op);
    auto nanos = std::chrono::duration_cast<std::chrono::nanoseconds>(std::chrono::steady_clock::now() - started).count();
    std::printf("{\"engine\":\"%s\",\"ops\":%zu,\"nanos\":%lld,\"trades\":%llu,\"quantity\":%llu,\"digest\":\"%016llx\"}\n",
                engine, ops.size(), (long long)nanos, (unsigned long long)digest.trades,
                (unsigned long long)digest.quantity, (unsigned long long)digest.hash());
    std::fflush(stdout);
    std::_Exit(0);  // giving the memory back is nobody's time, and nobody's wait
}
