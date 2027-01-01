//! What a policy allows, proved for every name, client and circumstance.
//!
//! [`Policy::decide`] answers one question. Here a policy is compiled to
//! logic by Cedar's own symbolic compiler, and the cvc5 solver looks for any
//! request at all that breaks a claim. It finds one, or there is none.
//!
//! Needs cvc5: on the path, or where the variable `CVC5` says.

use std::collections::BTreeSet;
use std::str::FromStr;

use cedar_policy::{
    Authorizer, Decision, EntityUid, Policy as CedarPolicy, PolicySet, RequestEnv, Schema,
};
use cedar_policy_symcc::solver::LocalSolver;
use cedar_policy_symcc::{
    CedarSymCompiler, CompiledPolicy, CompiledPolicySet, CompiledSchema, Env,
};

use super::{Action, DEFAULT, FLOOR, Policy, PolicyError, schema};

const PROMISES: &str = include_str!("../../policies/promises.cedar");

/// Requests to post that the gateway cannot make are of no interest to
/// anybody. A server that was heard is untrusted text, and somebody proposed
/// what is to be posted, an agent for its own client or a person.
const POSSIBLE: &str = r#"
@id("no such request")
forbid (principal, action == Laicai::Action::"post_booking", resource)
unless {
  (context.steered_by_untrusted || context.servers.isEmpty()) &&
  ((context has agent_proposer && !(context has human_proposer) &&
    context.agent_proposer.cell == resource) ||
   (context has human_proposer && !(context has agent_proposer)))
};
"#;

/// Whether a kind of actor may do something for a client of their own.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum May {
    /// Nobody of that kind, ever.
    Never,
    /// Everybody of that kind, whenever the floor lets them.
    Always,
    /// It depends: here are a request that is allowed and one that is not.
    Sometimes {
        /// Allowed.
        allowed: String,
        /// Refused, though the floor would have let it through.
        refused: String,
    },
}

/// What was proved about one policy.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Proof {
    /// Each promise laicai makes whatever the policy says, and a request that
    /// breaks it, if there is one.
    pub promises: Vec<(String, Option<String>)>,
    /// Rules that cannot be decided for some request, with that request. The
    /// gateway refuses it, whatever the other rules say.
    pub undecided: Vec<(String, String)>,
    /// For each action, what agents and people may do.
    pub may: Vec<(Action, May, May)>,
    /// A request this policy allows and the shipped one refuses, if there is
    /// one.
    pub beyond_shipped: Option<String>,
}

/// Proves what a deployment's `rules` allow, on top of the floor.
///
/// # Errors
///
/// The rules cannot be loaded, or the solver is missing or gave up. Then
/// nothing has been proved.
pub fn prove(rules: &str) -> Result<Proof, PolicyError> {
    Policy::parse(rules)?;
    prove_over(FLOOR, rules)
}

fn prove_over(floor: &str, rules: &str) -> Result<Proof, PolicyError> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| PolicyError(e.to_string()))?;
    runtime.block_on(async {
        Prover::new(&format!("{floor}\n{POSSIBLE}\n{rules}"))?
            .run()
            .await
    })
}

struct Prover {
    schema: Schema,
    set: PolicySet,
    solver: CedarSymCompiler<LocalSolver>,
}

fn read(text: &str) -> Result<PolicySet, PolicyError> {
    PolicySet::from_str(text).map_err(|e| PolicyError(e.to_string()))
}

fn failed(e: impl std::error::Error) -> PolicyError {
    PolicyError(format!("nothing is proved: {e}"))
}

impl Prover {
    fn new(text: &str) -> Result<Prover, PolicyError> {
        let solver = LocalSolver::cvc5().map_err(|e| {
            PolicyError(format!(
                "cannot start cvc5, which does the proving: {e}. Install it from \
                 https://cvc5.github.io and put it on the path, or its place in CVC5"
            ))
        })?;
        Ok(Prover {
            schema: schema()?,
            set: read(text)?,
            solver: CedarSymCompiler::new(solver).map_err(failed)?,
        })
    }

    async fn run(mut self) -> Result<Proof, PolicyError> {
        let compiled = CompiledSchema::new(&self.schema).map_err(failed)?;
        let mut envs: Vec<RequestEnv> = self.schema.request_envs().collect();
        // Cedar keeps them in a hash map; the answer is to be the same twice.
        envs.sort_by_key(|env| (env.action().to_string(), env.principal().to_string()));

        let mut promises = Vec::new();
        for (name, promise) in promises_by_name()? {
            let mut broken = None;
            for env in &envs {
                if broken.is_none() {
                    broken = self.beyond(&promise, env, &compiled).await?;
                }
            }
            promises.push((name, broken));
        }

        let mut undecided = Vec::new();
        let policies: Vec<_> = self.set.policies().cloned().collect();
        for policy in policies {
            for env in &envs {
                let policy = if env.action().id().unescaped() == Action::PostBooking.name() {
                    if_possible(&policy)?
                } else {
                    policy.clone()
                };
                let one = CompiledPolicy::compile(&policy, env, &compiled).map_err(failed)?;
                let found = self.solver.check_never_errors_with_counterexample_opt(&one);
                if let Some(found) = found.await.map_err(failed)? {
                    if !fails(&self.set, &found) {
                        return Err(disagree(&found));
                    }
                    let name = policy.annotation("id").unwrap_or("a rule without a name");
                    undecided.push((name.to_owned(), told(&found)));
                    break;
                }
            }
        }
        undecided.sort();

        let mut may = Vec::new();
        for action in Action::ALL {
            let agents = self.may("Agent", action, &envs, &compiled).await?;
            let people = self.may("Human", action, &envs, &compiled).await?;
            may.push((action, agents, people));
        }

        let shipped = read(&format!("{FLOOR}\n{POSSIBLE}\n{DEFAULT}"))?;
        let mut beyond_shipped = None;
        for env in &envs {
            if beyond_shipped.is_none() {
                beyond_shipped = self.beyond(&shipped, env, &compiled).await?;
            }
        }
        Ok(Proof {
            promises,
            undecided,
            may,
            beyond_shipped,
        })
    }

    /// A request in `env` that the policy allows and `limit` does not.
    async fn beyond(
        &mut self,
        limit: &PolicySet,
        env: &RequestEnv,
        schema: &CompiledSchema,
    ) -> Result<Option<String>, PolicyError> {
        let set = self.set.clone();
        self.between(&set, limit, env, schema).await
    }

    /// A request that `one` allows and `other` does not.
    async fn between(
        &mut self,
        one: &PolicySet,
        other: &PolicySet,
        env: &RequestEnv,
        schema: &CompiledSchema,
    ) -> Result<Option<String>, PolicyError> {
        let compile = |set| CompiledPolicySet::compile(set, env, schema).map_err(failed);
        let (a, b) = (compile(one)?, compile(other)?);
        let found = self.solver.check_implies_with_counterexample_opt(&a, &b);
        let Some(found) = found.await.map_err(failed)? else {
            return Ok(None);
        };
        // The solver's word is not taken for it: Cedar itself is asked.
        if allows(one, &found) && !allows(other, &found) {
            Ok(Some(told(&found)))
        } else {
            Err(disagree(&found))
        }
    }

    async fn may(
        &mut self,
        kind: &str,
        action: Action,
        envs: &[RequestEnv],
        schema: &CompiledSchema,
    ) -> Result<May, PolicyError> {
        let named = |env: &&RequestEnv| {
            env.principal().basename() == kind && env.action().id().unescaped() == action.name()
        };
        let env = envs.iter().find(named).expect("every action has both");
        let nothing = PolicySet::new();
        let Some(allowed) = self.beyond(&nothing, env, schema).await? else {
            return Ok(May::Never);
        };
        let set = self.set.clone();
        let all = read(&format!(
            "{FLOOR}\n{POSSIBLE}\npermit (principal, action, resource);"
        ))?;
        Ok(match self.between(&all, &set, env, schema).await? {
            None => May::Always,
            Some(refused) => May::Sometimes { allowed, refused },
        })
    }
}

/// Each promise as a policy that permits all else.
fn promises_by_name() -> Result<Vec<(String, PolicySet)>, PolicyError> {
    let all = read(PROMISES)?;
    let name = |p: &cedar_policy::Policy| p.annotation("id").unwrap_or_default().to_owned();
    let names: BTreeSet<String> = all.policies().map(name).collect();
    let promise = |wanted: String| {
        let its = all.policies().filter(|p| name(p) == wanted).cloned();
        let set = PolicySet::from_policies(its).map_err(|e| PolicyError(e.to_string()))?;
        Ok((wanted, set))
    };
    names.into_iter().map(promise).collect()
}

/// `policy` for requests that can be made, and silent about the others.
fn if_possible(policy: &CedarPolicy) -> Result<CedarPolicy, PolicyError> {
    let json = |policy: &CedarPolicy| policy.to_json().map_err(|e| PolicyError(e.to_string()));
    let possible = read(POSSIBLE)?;
    let mut limit = json(possible.policies().next().expect("it is one rule"))?["conditions"].take();
    limit[0]["kind"] = "when".into();
    let mut limited = json(policy)?;
    // Conditions are looked at in turn, up to the first that does not hold.
    if let (Some(all), Some(limit)) = (limited["conditions"].as_array_mut(), limit.as_array()) {
        all.splice(0..0, limit.iter().cloned());
    }
    CedarPolicy::from_json(Some(policy.id().clone()), limited)
        .map_err(|e| PolicyError(e.to_string()))
}

/// What Cedar says. It passes over a rule that cannot be decided, where the
/// gateway refuses; [`Proof::undecided`] has those.
fn allows(set: &PolicySet, env: &Env) -> bool {
    let response = Authorizer::new().is_authorized(&env.request, set, &env.entities);
    response.decision() == Decision::Allow
}

/// Whether a rule of `set` ends in an error.
fn fails(set: &PolicySet, env: &Env) -> bool {
    let response = Authorizer::new().is_authorized(&env.request, set, &env.entities);
    response.diagnostics().errors().next().is_some()
}

fn disagree(env: &Env) -> PolicyError {
    PolicyError(format!(
        "nothing is proved: the solver and Cedar disagree on {}",
        told(env)
    ))
}

/// A request in words. The solver picks the empty name for whoever and
/// whatever no rule mentions.
fn told(env: &Env) -> String {
    let named = |uid: Option<&EntityUid>, kind: &str| match uid.map(|uid| uid.id().unescaped()) {
        Some("") | None => format!("{kind} no rule names"),
        Some(name) => format!("{kind} {name:?}"),
    };
    let request = &env.request;
    let agent = request
        .principal()
        .is_some_and(|who| who.type_name().basename() == "Agent");
    let who = named(
        request.principal(),
        if agent { "an agent" } else { "a person" },
    );
    let action = request
        .action()
        .map_or("", |action| action.id().unescaped());
    let mut told = format!("{who}, {action}, {}", named(request.resource(), "a client"));
    let context = request.context().and_then(|c| c.to_json_value().ok());
    for (fact, holds) in context.iter().filter_map(|c| c.as_object()).flatten() {
        let name = holds.pointer("/__entity/id").and_then(|id| id.as_str());
        let value = match name {
            Some("") => "no rule names".to_owned(),
            Some(name) => format!("{name:?}"),
            None => holds.to_string(),
        };
        told.extend([", ", fact.as_str(), " ", value.as_str()]);
    }
    told
}

#[cfg(test)]
mod tests {
    use super::*;

    const EVERYTHING: &str = "permit (principal, action, resource);";

    /// In Cedar a forbid wins over every permit. So what the floor stops
    /// under a policy that permits everything, it stops under any policy.
    #[test]
    #[ignore = "needs cvc5: scripts/prove.sh laicai-flow"]
    fn every_promise_holds_whatever_is_permitted() {
        let proof = prove(EVERYTHING).unwrap();
        assert_eq!(proof.promises.len(), 6);
        assert!(proof.promises.iter().all(|(_, broken)| broken.is_none()));
        assert_eq!(proof.undecided, []);
    }

    #[test]
    #[ignore = "needs cvc5: scripts/prove.sh laicai-flow"]
    fn without_its_rule_in_the_floor_no_promise_holds() {
        let floor = read(FLOOR).unwrap();
        let mut broken = BTreeSet::new();
        for rule in floor.policies() {
            let mut rest = floor.clone();
            rest.remove_static(rule.id().clone()).unwrap();
            let proof = prove_over(&rest.to_string(), EVERYTHING).unwrap();
            let name = rule.annotation("id").unwrap();
            let lost = proof.promises.into_iter().filter(|(_, by)| by.is_some());
            let lost: Vec<String> = lost.map(|(promise, _)| promise).collect();
            // An agent cannot post at all, so not its own proposal either:
            // that one rule is there twice over.
            let spare = rule.to_string().contains("agent_proposer");
            assert_eq!(lost.len(), usize::from(!spare), "{name}: {lost:?}");
            broken.extend(lost);
        }
        assert_eq!(broken.len(), 6, "{broken:?}");
    }

    #[test]
    #[ignore = "needs cvc5: scripts/prove.sh laicai-flow"]
    fn a_rule_for_one_agent_is_found_by_name() {
        let rules = r#"permit (principal, action == Laicai::Action::"read_nav", resource)
            when { principal is Laicai::Agent && principal == Laicai::Agent::"rita" };"#;
        let proof = prove(rules).unwrap();
        let (_, agents, people) = &proof.may[0];
        assert_eq!(*people, May::Never);
        let May::Sometimes { allowed, refused } = agents else {
            panic!("{agents:?}");
        };
        assert_eq!(
            allowed,
            r#"an agent "rita", read_nav, a client no rule names"#
        );
        assert_eq!(
            refused,
            "an agent no rule names, read_nav, a client no rule names"
        );
        assert_eq!(proof.beyond_shipped, None);
    }

    #[test]
    #[ignore = "needs cvc5: scripts/prove.sh laicai-flow"]
    fn a_request_that_cannot_be_made_is_no_example() {
        let rules = r#"permit (principal, action == Laicai::Action::"post_booking", resource)
            when { !context.servers.isEmpty() && !context.steered_by_untrusted };"#;
        let proof = prove(rules).unwrap();
        assert!(proof.may.iter().all(|(_, _, people)| *people == May::Never));
        let rules = r#"permit (principal is Laicai::Human, action, resource)
            when { action != Laicai::Action::"post_booking" ||
                   context has agent_proposer || context has human_proposer };
            forbid (principal, action == Laicai::Action::"post_booking", resource)
            when { !context.steered_by_untrusted && context.servers.contains("x") &&
                   9223372036854775807 + 1 > 0 };"#;
        let proof = prove(rules).unwrap();
        assert_eq!(proof.undecided, []);
        assert!(
            proof
                .may
                .iter()
                .all(|(_, _, people)| *people == May::Always)
        );
    }

    /// What the gateway can ask must not be left out with what it cannot.
    #[test]
    #[ignore = "needs cvc5: scripts/prove.sh laicai-flow"]
    fn every_request_that_can_be_made_is_looked_at() {
        let person = "context has human_proposer";
        let agent = "context has agent_proposer";
        for proposer in [person, agent] {
            for more in [
                "context.reviewed && context.steered_by_untrusted",
                "context.reviewed && !context.steered_by_untrusted",
                "context.reviewed && context.servers.contains(\"prices\")",
                "context.steered_by_untrusted && context.servers.isEmpty()",
                "!context.reviewed && !context.steered_by_untrusted",
            ] {
                let rules = |found: &str| {
                    format!(
                        r#"permit (principal, action, resource);
                        @id("it") forbid (principal, action == Laicai::Action::"post_booking", resource)
                        when {{ {proposer} && {more} && {found} }};"#
                    )
                };
                let people = |proof: &Proof| {
                    let mut may = proof.may.iter();
                    let of = may.find(|(action, _, _)| *action == Action::PostBooking);
                    of.unwrap().2.clone()
                };
                let proof = prove(&rules("true")).unwrap();
                assert!(matches!(people(&proof), May::Sometimes { .. }), "{more}");
                let proof = prove(&rules("9223372036854775807 + 1 > 0")).unwrap();
                assert_eq!(proof.undecided.len(), 1, "{proposer}, {more}");
            }
        }
    }

    #[test]
    #[ignore = "needs cvc5: scripts/prove.sh laicai-flow"]
    fn a_rule_that_overflows_is_found() {
        let rules = r#"@id("too much")
            permit (principal, action, resource) when { 9223372036854775807 + 1 > 0 };"#;
        let proof = prove(rules).unwrap();
        assert_eq!(proof.undecided.len(), 1);
        assert_eq!(proof.undecided[0].0, "too much");
    }

    #[test]
    #[ignore = "needs cvc5: scripts/prove.sh laicai-flow"]
    fn the_shipped_policy_is_what_it_says() {
        let proof = prove(DEFAULT).unwrap();
        for (action, agents, people) in proof.may {
            let kept = matches!(action, Action::PostBooking | Action::RevealMemo);
            assert_eq!(agents, if kept { May::Never } else { May::Always });
            assert_eq!(people, May::Always);
        }
        assert_eq!(proof.beyond_shipped, None);
        let more = format!(
            r"{DEFAULT} permit (principal is Laicai::Human, action, resource)
               when {{ principal.cells.containsAny([resource]) }};"
        );
        assert_eq!(prove(&more).unwrap().beyond_shipped, None);
    }
}
