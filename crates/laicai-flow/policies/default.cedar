// The default rules of the gateway, in Cedar.
//
// Cedar is deny-by-default: anything no `permit` below covers is refused.
// So the permits say what agents and advisers are for. A deployment may put
// its own file in the place of this one. What no file can permit is in
// `floor.cedar`, which every policy is read together with.
//
// Language reference: https://docs.cedarpolicy.com/

@id("agents read their own cell")
permit (
  principal is Laicai::Agent,
  action in [
    Laicai::Action::"read_nav",
    Laicai::Action::"read_exposure",
    Laicai::Action::"read_custody",
    Laicai::Action::"read_private",
    Laicai::Action::"read_transactions",
    Laicai::Action::"read_performance",
    Laicai::Action::"check_trade",
    Laicai::Action::"what_if",
    Laicai::Action::"calculate",
    Laicai::Action::"verify_claims"
  ],
  resource is Laicai::Cell
)
when { principal.cell == resource };

@id("agents propose bookings in their own cell")
permit (
  principal is Laicai::Agent,
  action == Laicai::Action::"propose_booking",
  resource is Laicai::Cell
)
when { principal.cell == resource };

// Reading is done by the gateway, and what it read stays there: the agent
// learns that a dividend notice was found, not what the notice says. That
// is a different thing from `reveal_memo`, which agents never get.
@id("agents have sealed documents read, and are shown none of the words")
permit (
  principal is Laicai::Agent,
  action == Laicai::Action::"read_document",
  resource is Laicai::Cell
)
when { principal.cell == resource };

@id("advisers act for the cells they serve")
permit (principal is Laicai::Human, action, resource is Laicai::Cell)
when { principal.cells.contains(resource) };
