#!/bin/sh
# The records of PROTOCOL.md at the revisions it names, about 600 MB: fetch.sh FOLDER
set -eu
H=https://huggingface.co/datasets; D=$1; mkdir -p "$D/coins" "$D/us" "$D/px" "$D/hl"
get() { curl -sSfL --retry 5 -o "$1" "$2"; }
C=$H/takashi-doyle/binance-futures-daily-every-coin/resolve/c2ceac7e5ff217ca08fa74f038c88cda2786904d
for y in 2020 2021 2022 2023 2024 2025 2026; do get "$D/coins/daily_$y.parquet" "$C/daily_$y.parquet"; done
# The revision first used, 08b1f8e4, has left the server. This one gives every
# published figure again.
U=$H/defeatbeta/yahoo-finance-data/resolve/7384fb04c2f1d3fd5cc715c15a6f3f0b0efdc7c1/data/US
for f in stock_prices stock_dividend_events stock_earning_calendar stock_profile daily_treasury_yield; do get "$D/us/$f.parquet" "$U/$f.parquet"; done
P=$H/linxy/USDT-M_Perpetual_Futures/resolve/8b26060efaa8d0ffbf39f0ec1d0358af8731e060
get "$D/px/BTCUSDT_1h.parquet" "$P/BTCUSDT/BTCUSDT_1h.parquet"
for s in BTCUSDT ETHUSDT; do get "$D/px/${s}_indexPrice_1d.parquet" "$P/$s/${s}_indexPrice_1d.parquet"; done
O=$H/ironflow/hyperliquid-outcomes/resolve/eb98f9e61e64a8cf42b9b7f59a83fb1e1153a045/data
get "$D/hl/markets.parquet" "$O/markets.parquet"
for d in $(seq -w 1 31); do get "$D/hl/2026-08-$d.parquet" "$O/fills/2026-08-$d.parquet"; done
for d in $(seq -w 1 29); do get "$D/hl/2026-09-$d.parquet" "$O/fills/2026-09-$d.parquet"; done
