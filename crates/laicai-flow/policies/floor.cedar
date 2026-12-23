// The lines that must never move.
//
// Every policy laicai loads, the shipped one or a deployment's own, is read
// together with these rules. In Cedar any matching `forbid` wins over every
// `permit`, so nothing written anywhere else can allow what is forbidden
// here.
//
// Language reference: https://docs.cedarpolicy.com/

@id("agents never leave their own cell")
forbid (principal is Laicai::Agent, action, resource is Laicai::Cell)
unless { principal.cell == resource };

@id("advisers never leave the cells they serve")
forbid (principal is Laicai::Human, action, resource is Laicai::Cell)
unless { principal.cells.contains(resource) };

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
