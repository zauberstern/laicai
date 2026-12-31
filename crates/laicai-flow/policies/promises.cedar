// What `floor.cedar` promises, said a second time and the other way round:
// each rule here permits everything except what one promise rules out.
// `laicai check-policy --prove` proves that whatever a deployment's policy
// allows, every one of these allows too. No gateway loads this file.

@id("agents never leave their own client")
permit (principal is Laicai::Agent, action, resource)
when { principal.cell == resource };

@id("agents never leave their own client")
permit (principal is Laicai::Human, action, resource);

@id("people never leave the clients they serve")
permit (principal is Laicai::Agent, action, resource);

@id("people never leave the clients they serve")
permit (principal is Laicai::Human, action, resource)
when { principal.cells.contains(resource) };

@id("agents never post")
permit (principal, action, resource)
unless { principal is Laicai::Agent && action == Laicai::Action::"post_booking" };

@id("agents never read a sealed memo")
permit (principal, action, resource)
unless { principal is Laicai::Agent && action == Laicai::Action::"reveal_memo" };

@id("nobody approves their own proposal")
permit (principal, action, resource)
when { action != Laicai::Action::"post_booking" };

@id("nobody approves their own proposal")
permit (principal is Laicai::Human, action == Laicai::Action::"post_booking", resource)
unless { context has human_proposer && context.human_proposer == principal };

@id("nobody approves their own proposal")
permit (principal is Laicai::Agent, action == Laicai::Action::"post_booking", resource)
unless { context has agent_proposer && context.agent_proposer == principal };

@id("untrusted text never posts unreviewed")
permit (principal, action, resource)
when { action != Laicai::Action::"post_booking" };

@id("untrusted text never posts unreviewed")
permit (principal, action == Laicai::Action::"post_booking", resource)
when { !context.steered_by_untrusted || context.reviewed };
