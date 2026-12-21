# 0003: Policies are validated against a schema at load

Status: accepted (2026-12-20)

`Policy::parse` validates the policy text against
`crates/laicai-flow/policies/laicai.cedarschema` in Cedar's strict mode and
refuses to load a set that fails.

Without a schema, a forbid rule that misspells an attribute is not an
error. It is a rule that never matches, and a safety rule that silently
never matches is the worst way for one to fail. With the schema, the typo
is a start-up failure with a line number.

Cost: the context of a request has to be typed. The proposer of a booking
is either an agent or a person, Cedar will not compare the two, and so
"nobody approves their own proposal" is written once for each. Read
actions carry an empty context.

Would change if: Cedar's schema language could not express something the
policies need. It has not come close.
