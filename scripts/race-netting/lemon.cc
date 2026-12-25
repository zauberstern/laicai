// LEMON's side of the netting race. See src/main.rs for the graph file.
//
//   lemon <graph> <solver> <question>
//
// solver: ns-first ns-best ns-block ns-candidate ns-altering cs-push
//         cs-augment cs-partial cap
// question: most (cancel the most: costs of -1, nothing brought) or
//           least (leave the least owed: costs of 1, net positions kept)

#include <lemon/capacity_scaling.h>
#include <lemon/cost_scaling.h>
#include <lemon/network_simplex.h>
#include <lemon/static_graph.h>

#include <chrono>
#include <cstdint>
#include <cstdio>
#include <iostream>
#include <string>
#include <vector>

using namespace lemon;
typedef StaticDigraph Graph;
typedef std::int64_t Int;

struct Debt { std::uint32_t from, to; std::uint64_t amount; };

int main(int argc, char** argv) {
  if (argc != 4) return 2;
  std::uint32_t head[2];
  FILE* file = std::fopen(argv[1], "rb");
  if (!file || std::fread(head, 4, 2, file) != 2) return 2;
  std::vector<Debt> debts(head[1]);
  if (std::fread(debts.data(), 16, debts.size(), file) != debts.size()) return 2;
  const std::string solver = argv[2];
  const bool most = std::string(argv[3]) == "most";
  Int gross = 0;
  for (const Debt& d : debts) gross += d.amount;

  std::string line;
  while (std::getline(std::cin, line)) {
    const auto start = std::chrono::steady_clock::now();
    // The debts come sorted by debtor, as a static graph wants them.
    std::vector<std::pair<int, int>> arcs(debts.size());
    for (std::size_t i = 0; i < debts.size(); ++i) arcs[i] = {int(debts[i].from), int(debts[i].to)};
    Graph graph;
    graph.build(head[0], arcs.begin(), arcs.end());
    Graph::ArcMap<Int> amount(graph), flow(graph);
    ConstMap<Graph::Arc, Int> cost(most ? -1 : 1);
    Graph::NodeMap<Int> supply(graph, 0);
    for (std::size_t i = 0; i < debts.size(); ++i) {
      amount[graph.arc(i)] = debts[i].amount;
      if (!most) {
        supply[graph.node(debts[i].from)] += debts[i].amount;
        supply[graph.node(debts[i].to)] -= debts[i].amount;
      }
    }
    bool good = false;
    auto run = [&](auto& s, auto... how) {
      s.upperMap(amount).costMap(cost).supplyMap(supply);
      good = s.run(how...) == s.OPTIMAL;
      s.flowMap(flow);
    };
    typedef NetworkSimplex<Graph, Int, Int> Simplex;
    typedef CostScaling<Graph, Int, Int> Scaling;
    if (solver[0] == 'n') {
      Simplex s(graph);
      run(s, solver == "ns-first" ? Simplex::FIRST_ELIGIBLE
           : solver == "ns-best" ? Simplex::BEST_ELIGIBLE
           : solver == "ns-candidate" ? Simplex::CANDIDATE_LIST
           : solver == "ns-altering" ? Simplex::ALTERING_LIST : Simplex::BLOCK_SEARCH);
    } else if (solver == "cap") {
      CapacityScaling<Graph, Int, Int> s(graph);
      run(s);
    } else {
      Scaling s(graph);
      run(s, solver == "cs-push" ? Scaling::PUSH
           : solver == "cs-augment" ? Scaling::AUGMENT : Scaling::PARTIAL_AUGMENT);
    }
    const auto took = std::chrono::steady_clock::now() - start;
    if (!good) return 1;
    Int sum = 0;
    for (std::size_t i = 0; i < debts.size(); ++i) sum += flow[graph.arc(i)];
    std::cout << (most ? sum : gross - sum) << ' '
              << std::chrono::duration_cast<std::chrono::nanoseconds>(took).count() << " 0" << std::endl;
  }
}
