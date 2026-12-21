//! The two checks every call passes before it touches the books: is the
//! capability token genuine, and does the policy allow the action.

use criterion::{BatchSize, Criterion, criterion_group, criterion_main};
use laicai_core::CellId;
use laicai_flow::{Action, Actor, Circumstances, Grant, Issuer, Policy, Tool, capability};

fn bench(c: &mut Criterion) {
    let policy = Policy::shipped();
    let agent = Actor::Agent {
        id: "bench".to_owned(),
        cell: CellId(1),
    };
    let nothing = Circumstances::default();
    let mut group = c.benchmark_group("flow");
    // Cedar itself, on a question this policy has not been asked.
    for (name, action) in [
        ("policy_allow", Action::ReadNav),
        ("policy_deny", Action::PostBooking),
    ] {
        group.bench_function(name, |b| {
            b.iter_batched_ref(
                Policy::shipped,
                |policy| policy.decide(&agent, action, CellId(1), &nothing),
                BatchSize::SmallInput,
            );
        });
    }
    // And the same question the second time.
    group.bench_function("policy_asked_before", |b| {
        b.iter(|| policy.decide(&agent, Action::ReadNav, CellId(1), &nothing));
    });

    let issuer = Issuer::from_seed(&[3; 32]);
    let token = issuer.issue(&Grant::new("bench", CellId(1), &Tool::ALL, u64::MAX, 1));
    let key = issuer.public();
    group.bench_function("token_verify", |b| {
        b.iter(|| capability::verify(&token, &key, 1));
    });
    group.finish();
}

criterion_group!(benches, bench);
criterion_main!(benches);
