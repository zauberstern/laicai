#!/usr/bin/env bash
# Fetches and builds the rivals that are not Rust crates, each at the commit
# that was raced, into others/build (which git ignores).
#
#     others/build.sh [cpptrader liquibook go coralme]
#
# Needs git, g++ 13 or later, Go 1.22 or later, and a JDK of 21 or later.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
mkdir -p "$here/build/src" && cd "$here/build/src"

# fetch NAME URL COMMIT
fetch() {
    [ -d "$1" ] || git clone --quiet "$2" "$1"
    git -C "$1" checkout --quiet "$3"
}

cpptrader() {
    fetch CppTrader https://github.com/chronoxor/CppTrader d9625c8
    fetch CppCommon https://github.com/chronoxor/CppCommon b6b9927
    fetch fmt https://github.com/fmtlib/fmt 11.1.4
    local flags=(-O3 -DNDEBUG -DFMT_HEADER_ONLY -std=c++20 -ICppTrader/include -ICppCommon/include
        -Ifmt/include "-I$here")
    local source=("$here/cpptrader.cc" CppTrader/source/trader/matching/*.cpp)
    g++ "${flags[@]}" "${source[@]}" -o ../cpptrader
    g++ "${flags[@]}" -flto -march=native "${source[@]}" -o ../cpptrader-native
}

liquibook() {
    fetch liquibook https://github.com/enewhuis/liquibook c2bc8e6
    g++ -O3 -DNDEBUG -std=c++17 -Iliquibook/src "-I$here" "$here/liquibook.cc" -o ../liquibook
    g++ -O3 -DNDEBUG -std=c++17 -flto -march=native -Iliquibook/src "-I$here" "$here/liquibook.cc" \
        -o ../liquibook-native
}

go() {
    fetch orderbook https://github.com/i25959341/orderbook 0d883ab
    rm -rf go-race && mkdir go-race && cp "$here/go/main.go" go-race/
    (cd go-race && command go mod init race &&
        command go mod edit -require github.com/i25959341/orderbook@v0.0.0 \
            -replace github.com/i25959341/orderbook=../orderbook &&
        command go mod tidy && command go build -o ../../go-orderbook .)
}

coralme() {
    fetch CoralPool https://github.com/coralblocks/CoralPool 1.5.1
    fetch CoralDS https://github.com/coralblocks/CoralDS 1.3.5
    fetch CoralME https://github.com/coralblocks/CoralME dd838b3
    mkdir -p ../coralme
    find CoralPool/src/main CoralDS/src/main CoralME/src/main -name '*.java' >coral.txt
    javac -nowarn -d ../coralme @coral.txt "$here/coralme/Race.java"
}

for one in "${@:-cpptrader liquibook go coralme}"; do
    for name in $one; do "$name"; done
done
