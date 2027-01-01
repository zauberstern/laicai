// The race's way into tidelock, whose engine only its own module may use:
// run.py puts this file into a copy of it.
//
//	race once <script> <runs>
//	race day <script> <seconds at most>
//
// Reading the commands is not timed: they are parsed beforehand, and what is
// timed is admitting and settling them, as its server would one by one. In
// `once` an offsetting cycle runs when all have come, in `day` after each.
package main

import (
	"bytes"
	"encoding/json"
	"fmt"
	"os"
	"strconv"
	"strings"
	"time"

	"github.com/iMaNno7/tidelock/go/internal/engine"
)

func must[T any](v T, err error) T {
	if err != nil {
		panic(err)
	}
	return v
}

type object = map[string]any

func config(balances []string, every int) []byte {
	parties := []object{}
	for n, balance := range balances {
		account := object{"currency": "USD", "balance": must(strconv.ParseInt(balance, 10, 64)),
			"creditLine": 0, "urgentReserve": 0, "maxPayment": 0, "dailyCap": 0}
		parties = append(parties, object{"id": name(n + 1), "active": true, "accounts": []object{account}})
	}
	return must(json.Marshal(object{"type": "config", "queuePolicy": "fifo", "cycleEvery": every,
		"maxAmount": 1000000000000, "maxPending": 1000000, "currencies": []string{"USD"}, "participants": parties}))
}

// Names sort as their numbers do.
func name(n int) string { return fmt.Sprintf("P%04d", n) }

func main() {
	what, much := os.Args[1], must(strconv.Atoi(os.Args[3]))
	var balances []string
	var lines [][]byte
	for _, line := range strings.Split(strings.TrimSpace(string(must(os.ReadFile(os.Args[2])))), "\n") {
		if f := strings.Fields(line); f[0] == "open" {
			balances = append(balances, f[2])
		} else {
			from, to := name(must(strconv.Atoi(f[2]))), name(must(strconv.Atoi(f[3])))
			lines = append(lines, []byte(fmt.Sprintf(
				`{"type":"pay","id":"%s","day":1,"currency":"USD","from":"%s","to":"%s","amount":%s,"priority":"normal"}`,
				f[1], from, to, f[4])))
		}
	}
	every, runs, limit := len(lines), much, time.Hour
	if what == "day" {
		every, runs, limit = 1, 1, time.Duration(much)*time.Second
	}
	cfg := must(engine.ParseConfig(config(balances, every)))
	parser := engine.NewParser(cfg)
	commands := make([]engine.Command, len(lines))
	for n, line := range lines {
		commands[n] = parser.Parse(line)
	}
	var said []byte
	done := 0
	for range runs {
		begin := time.Now()
		// Its record of what happened is how it answers, so it is kept here
		// as the others keep theirs.
		e := engine.New(cfg, engine.Options{KeepDump: true, Clock: func() int64 { return time.Since(begin).Nanoseconds() }})
		start := time.Now()
		before, slowest := start, time.Duration(0)
		for n := range commands {
			route := e.Sequencer.Admit(int64(n+2), &commands[n])
			e.Partitions[route.Currency].Apply(&route.Op)
			done = n + 1
			if what == "day" {
				now := time.Now()
				slowest, before = max(slowest, now.Sub(before)), now
				if now.Sub(start) >= limit {
					break
				}
			}
		}
		all := time.Since(start).Nanoseconds()
		if what == "day" {
			fmt.Println(all, slowest.Nanoseconds(), done)
		} else {
			fmt.Println(all, e.Stats().CycleNanos, 0)
		}
		said = e.Dump()
	}
	answer(said, len(lines), what == "day")
}

// answer reads from its record with which payment each settled. A payment's
// own event is the first that names it, and all until the next one's follow
// from it.
func answer(said []byte, count int, day bool) {
	with := make([]string, count)
	for n := range with {
		with[n] = "-"
	}
	latest := -1
	for _, line := range bytes.Split(said, []byte("\n")) {
		f := strings.Split(string(line), ",")
		switch f[0] {
		case "queue":
			latest = must(strconv.Atoi(f[1]))
		case "settle":
			n := must(strconv.Atoi(f[1]))
			latest = max(latest, n)
			with[n] = strconv.Itoa(latest)
		case "reject":
			panic("it refused a payment: " + string(line))
		}
	}
	if !day {
		for n := range with {
			if with[n] != "-" {
				with[n] = strconv.Itoa(count - 1)
			}
		}
	}
	fmt.Println(strings.Join(with, "\n"))
}
