// The default rules of the gateway, in Cedar.
//
// Cedar is deny-by-default: anything no `permit` below covers is refused, and
// any matching `forbid` wins over every `permit`. So the permits say what
// agents and advisers are for, and the forbids hold the lines that must never
// move, whatever someone adds above them later.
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

@id("agents never post")
forbid (
  principal is Laicai::Agent,
  action == Laicai::Action::"post_booking",
  resource
);

@id("agents never read sealed memos")
forbid (
  principal is Laicai::Agent,
  action == Laicai::Action::"reveal_memo",
  resource
);

// One rule, written once per kind of actor: Cedar's validator will not
// compare an agent with a human, which is a fair thing to insist on.
@id("nobody approves their own proposal")
forbid (
  principal is Laicai::Agent,
  action == Laicai::Action::"post_booking",
  resource
)
when { context has agent_proposer && context.agent_proposer == principal };

@id("nobody approves their own proposal")
forbid (
  principal is Laicai::Human,
  action == Laicai::Action::"post_booking",
  resource
)
when { context has human_proposer && context.human_proposer == principal };

@id("untrusted text never posts on its own")
forbid (principal, action == Laicai::Action::"post_booking", resource)
when { context.steered_by_untrusted && !context.reviewed };
