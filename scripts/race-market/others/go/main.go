// i25959341/orderbook, in Go, through the race's file of asks.
// Usage: gobook FILE.ops
package main

import (
	"encoding/binary"
	"fmt"
	"os"
	"strconv"
	"time"

	"github.com/i25959341/orderbook"
	"github.com/shopspring/decimal"
)

const (
	fnv   = uint64(0xcbf29ce484222325)
	prime = uint64(0x100000001b3)
	row   = 32
)

func main() {
	b, err := os.ReadFile(os.Args[1])
	if err != nil {
		panic(err)
	}
	n := len(b) / row
	most := 0
	for i := 0; i < n; i++ {
		most = max(most, int(binary.LittleEndian.Uint16(b[i*row+2:])))
	}
	books := make([]*orderbook.OrderBook, most+1)
	per := make([]uint64, most+1)
	for i := range books {
		books[i] = orderbook.NewOrderBook()
		per[i] = fnv
	}
	var trades, quantity uint64
	started := time.Now()
	for i := 0; i < n; i++ {
		o := b[i*row : i*row+row]
		at := binary.LittleEndian.Uint16(o[2:])
		id := binary.LittleEndian.Uint64(o[16:])
		name := strconv.FormatUint(id, 10)
		if o[0] == 2 {
			if books[at].CancelOrder(name) == nil {
				panic("no such order")
			}
			continue
		}
		side := orderbook.Sell
		if o[1] == 1 {
			side = orderbook.Buy
		}
		price := decimal.New(int64(binary.LittleEndian.Uint32(o[4:])), 0)
		size := decimal.New(int64(binary.LittleEndian.Uint64(o[8:])), 0)
		done, partial, left, err := books[at].ProcessLimitOrder(side, name, size, price)
		if err != nil {
			panic(err)
		}
		trade := func(maker *orderbook.Order, traded decimal.Decimal) {
			number, _ := strconv.ParseUint(maker.ID(), 10, 64)
			h := per[at]
			for _, w := range [4]uint64{number, id, uint64(maker.Price().IntPart()), uint64(traded.IntPart())} {
				h = (h ^ w) * prime
			}
			per[at] = h
			trades++
			quantity += uint64(traded.IntPart())
		}
		// Its own order is among those done, and may be the partial one.
		for _, maker := range done {
			if maker.ID() != name {
				trade(maker, maker.Quantity())
			}
		}
		if partial != nil && partial.ID() != name {
			trade(partial, left)
		}
	}
	nanos := time.Since(started).Nanoseconds()
	last := len(per)
	for last > 0 && per[last-1] == fnv {
		last--
	}
	all := fnv
	for i := 0; i < last; i++ {
		all = (all ^ uint64(i)) * prime
		all = (all ^ per[i]) * prime
	}
	fmt.Printf("{\"engine\":\"go-orderbook\",\"ops\":%d,\"nanos\":%d,\"trades\":%d,\"quantity\":%d,\"digest\":\"%016x\"}\n", n, nanos, trades, quantity, all)
}
