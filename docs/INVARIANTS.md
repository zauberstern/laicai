# Invariants

These are the things laicai promises. Each one names the tests that would
fail if it stopped being true; if you find a way to break one that no test
catches, that is the most valuable bug report this project can receive
(see [`SECURITY.md`](../SECURITY.md) if it is exploitable).

The simulator checks the starred ones after every tick of every seed.

## Money

**M1. Bookings never create or destroy value.** On every ledger, posted
debits equal posted credits, and pending debits equal pending credits.\*
`book`: `moves_value_and_keeps_both_sides_equal`,
`invariants_hold_and_replay_is_exact` ·
`gate`: `checked_bookings_never_break_the_book`

**M2. Arithmetic is exact.** No floating point; every rounding is named;
allocation hands out exactly the total.
`core`: `allocation_conserves_every_unit`, `parse_display_round_trips`, `half_even_matches_the_textbook` · workspace lint
`clippy::float_arithmetic = "deny"`

**M3. Guarded balances never go below zero,** counting open reservations.\*
`book`: `refuses_to_overdraw_a_guarded_account`,
`a_reservation_counts_against_the_balance_until_resolved`

**M4. A chain is all or nothing.**
`book`: `a_linked_chain_is_all_or_nothing`, `a_batch_cannot_end_mid_chain`

**M5. Within a small scope, M1 to M4 hold without exception.** Two
accounts, amounts of one to three, and every history of four commands
(payments, reservations with and without a deadline, full and partial
settlements, voids, chains, the passing of time): the book agrees with a
second, plainer telling of the rules after every command of every one of
them. This is a check of all cases in a small world, not a proof about
the large one; M6 is the proof, about a smaller piece of the code.
`book`: `every_history_of_four_commands_agrees_with_the_rules_told_plainly`

**M6. The arithmetic behind M1 to M3 is proven.** For any two accounts
and any amount in 128 bits, a movement or a settlement changes both
sides alike and leaves both accounts within their constraints, and an
open reservation can always be released. Rounding goes the way its name
says for every quotient and remainder. Checked by Kani on the code that
runs. A split between two or three parts gives each leftover unit to the
largest remainder. What is assumed and what is left out is in
[decision 0018](decisions/0018-proofs-are-about-the-code-that-runs.md).
`scripts/prove.sh`: `a_movement_creates_nothing_and_overdraws_nobody`,
`settling_moves_what_was_settled_and_frees_the_rest`,
`a_reservation_can_always_be_released`, `rounding_goes_where_it_says`,
`leftovers_between_three_all_go_out`

## Bookings

**B1. A dividend carries its withholding.** Missing withholding is refused;
a rate other than the statutory one goes to review.\*
`gate`: `a_dividend_without_withholding_is_refused`, `a_treaty_rate_goes_to_review`

**B2. Capital is returned only up to its basis,** including across open
reservations.\*
`gate`: `capital_cannot_be_returned_beyond_its_basis_even_across_reservations`

**B3. A split conserves value** to within half a minor unit, and pays cash
for exactly the fractional remainder.
`gate`: `splits_conserve_value`, `a_three_for_two_split_pays_cash_for_the_half_share`

**B4. Nothing is owed on what is not held or not known,** nor by a bank
that does not keep it: a dividend is booked at the custodian that paid
it and moves cash nowhere else.\*
`gate`: `nothing_is_owed_on_what_is_not_held_or_not_known` · `sim`:
`a_dividend_is_booked_at_the_bank_that_paid_it`

**B5. A private holding never draws more than it was promised.**\* What
was promised is what is drawn and what is not, always; a call beyond
what is left is refused, counting calls still waiting for a person; a
distribution marks recallable no more than it pays or than was ever
drawn.
`gate`: `a_capital_call_uses_up_the_promise_it_draws_on`,
`a_call_beyond_the_promise_is_refused_even_across_calls_still_waiting`,
`nothing_is_called_by_a_fund_nothing_was_promised_to`,
`a_recallable_distribution_goes_back_onto_the_promise_and_no_further` ·
`sim`: `a_call_is_refused_beyond_the_promise_or_from_a_stranger` · `sim`

**B6. A purchase moves units, cost and cash together, or nothing
moves.**\* It is refused for more than the cash kept at that bank,
counting purchases still waiting for a person, and what it pays in
charges is part of what the units cost.
`gate`: `a_purchase_moves_units_cost_and_cash_together_and_only_once_approved`,
`a_purchase_for_more_than_the_cash_there_is_refused_across_reservations`,
`a_first_purchase_opens_the_accounts_it_needs_and_no_cash` · `sim`:
`a_purchase_changes_nothing_until_a_person_approves_it` · `sim`

**B7. A sale takes its share of the cost and no cost outlives its
units.**\* No more is sold than that bank keeps. The cost released is
the average over everything the client holds of the security, at every
bank; the last unit takes the last cent, and what the sale fetched
beyond that, less charges, is gain or loss to the cent.
`gate`: `a_sale_takes_its_share_of_the_cost_and_books_the_rest_as_gain_or_loss`,
`a_sale_of_more_than_is_kept_there_is_refused`,
`a_sale_at_one_bank_takes_the_average_over_what_every_bank_keeps`,
`trades_never_leave_cost_without_units_or_lose_a_cent` · `sim`:
`a_trade_is_the_same_after_a_restart_whether_decided_or_waiting` · `sim`

**B8. A security has one booking of its units or cost waiting at a
time.** A purchase, a sale and a split are worked out from the holding
as it is when they are proposed. While one of them, or a return of
capital, waits for a person, another is refused and says why; a
dividend is not held up, and neither is another security.
`gate`: `a_security_has_one_booking_of_its_units_or_cost_waiting_at_a_time`,
`no_cost_is_left_behind_by_selling_out_while_a_return_of_capital_waits`

## People and agents

**P1. Agents propose; only people post.**\* An agent's capability is
not heard where decisions are made, and a reviewer's opens no tool.
`flow`: `agents_propose_but_never_post`,
`a_reviewers_grant_opens_no_tool_and_an_agents_reviews_nothing` · `gate`:
`a_routine_dividend_reserves_then_posts_after_a_second_pair_of_eyes`

**P1a. Every decision is on the record with a name:** posted, declined,
or denied by the policy.
`wire`: `a_person_decides_at_their_own_door_and_it_goes_on_the_record`

**P2. Nobody approves their own proposal.**\*
`flow`: `a_second_pair_of_eyes_is_required`

**P3. Untrusted text never posts unreviewed,** and a proposal it shaped
is never routine.\*
`flow`: `untrusted_inputs_need_a_reviewer_before_posting` · `gate`:
`untrusted_bookings_need_the_reviewer_to_say_so`

**P4. Doubt reaches a person.** Disagreeing readings, a single reading,
material amounts: all go to review.\*
`gate`: `doubt_sends_a_proposal_to_a_person`

**P4a. Nobody vouches for themselves.**\* A second reading by whoever
made the first is not a second opinion: the proposal goes to review, and
the reviewer is told that both readings are the agent's own.
`gate`: `a_reader_who_agrees_with_themselves_is_one_reader` · `wire`:
`an_agent_cannot_vouch_for_its_own_reading` · `sim`

**P5. A lapsed reservation never posts.**\*
`book`: `an_unresolved_reservation_lapses_on_time` · `sim`

**P5a. What waited for a person before a restart waits for them after
it,** with the same findings, and can be posted or declined as before.
Money the book holds for a proposal the log cannot account for is shown
too, and can only be let go.\*
`sim`: `what_waited_for_a_person_waits_for_them_after_a_restart`,
`what_the_log_cannot_explain_can_only_be_let_go`, every 200 ticks ·
`laicai`: `what_waits_for_a_person_survives_the_server`

**P6. A figure the source document contradicts is never reserved.** Where
a proposal cites its place in the document, that place must state the
figure exactly; a field left uncited, or read without confidence, goes to
a person.
`wire`: `a_reading_is_held_against_the_document_it_came_from` · `gate`:
`doubt_sends_a_proposal_to_a_person`

**P6a. A capital call whose documents ask for payment anywhere but
where the holding is paid is booked by two people or not at all.**\* When
a call is proposed with a notice as its evidence, or with any document
named as a source, the gateway searches every one of them for accounts,
however they are spaced or cased. One person may approve only if the
proposal ties the holding and the amount to places in its notice, the
documents name at least one account, every account they name is on file
for the holding, and the word IBAN never stands without an account after
it. Otherwise the first approval books nothing, the second has to come
under another login name (capitals and blanks aside), a restart remembers
the first, and a deadline that has passed ends it for both. The reviewers
are shown which notice was searched and what it asks for. Where a holding
is paid is in the office file and nothing an agent calls can change it.
The check reads IBANs; a holding paid any other way always takes two. A
call typed in with no document named is not checked: there is nothing to
search.
`sim`: `a_call_to_an_account_that_is_not_on_file_waits_for_two_people`,
`anything_but_the_account_on_file_and_only_it_takes_two`,
`every_document_a_call_names_is_searched_for_where_to_pay`,
`the_first_approval_of_two_is_remembered_across_a_restart`,
`a_name_written_another_way_is_not_another_person`,
`one_person_is_enough_to_say_no`,
`a_call_whose_deadline_has_passed_takes_nobodys_approval`,
`a_holding_is_not_named_by_the_beginning_of_anothers_name`,
`the_office_file_keeps_where_a_holding_is_paid` · `wire`:
`an_iban_is_known_by_its_country_its_length_and_its_check_digits`,
`an_account_is_found_however_it_is_written`,
`the_word_with_no_account_after_it_counts_against_the_notice` · `laicai`:
`the_first_of_two_approvals_survives_the_server` · `sim`

**P7. A page shows nothing its parts would not.** `overview`
asks `nav`, `custody`, `exposure` and `private_assets` as the session
would, each with the grant and the policy deciding; refused one, it is
refused.
`sim`: `the_first_screen_is_its_parts_side_by_side_and_no_more_than_them`

**P8. A reviewer is told which shapes a payment would complete, and an
agent never is.**\* When a person looks at a capital call or a fee that
waits, the gateway lays out the client's own payments of the window and
looks for three shapes the new payment would be the last part of: money
that comes back to where it started, one source that reaches the same
account by several ways, and several smaller payments in that this one
passes on. The reviewers are shown the payments that make the shape.
Nothing is refused for it and nobody is accused of anything: the approval
has to say that they looked. It counts for what the queue last listed to
that person and nothing else, so a payment proposed after they looked and
before they decide has them look again, whoever else has seen it. Where it
takes two people the first approval is of what they were shown as well: if
the payment has come to complete something since, the next to approve is the
first, and it takes one more. What they were shown is logged with the
decision, and what they never listed is logged as that.

It is looked for twice: among what the book had when the proposal was
reserved, and among what it has now with the client's other waiting calls.
So neither a later booking nor a restart takes back what was found, and two
halves of a spread proposed together are seen together. A call counts as
paid to every account its documents name, before it is booked and after.
The shortest loop and the widest spread are shown, `others_like_it` says
how many more there are, and all of it is done again with only the payments
in this one's currency that are at least about a tenth of it, so that a
cent sent round hides nothing. The window is the day of the latest line on
the client's statements when the proposal was reserved, the thirty days
before it, and all that came since. Of a payment that came through the
queue the day is the proposer's word, who also chooses when to propose. So
it is in the window if it was booked, or is dated, or the statements next
went on, in it; and there what came in counts as first of all and what went
out as last. Statements have no hours: of one day, what came in is taken
first and what went out last. A gathering is the latest payments in that
cover this one, so there it matters which are the latest: all of the day on
which they cover it count. For loops and gatherings the client is one party
whatever the bank; for spreads their banks are what the money goes through.
A line that has the client's name or account in it, beside anything else,
may be a transfer or somebody's payment, and of two others that a line
names one has paid it. The name counts with or without its accents, umlauts
and blanks, and in the middle of a longer word, so that somebody whose name
begins with the client's is taken for them too. A word of it with less than
four letters counts only by itself or in its place in the whole name: OTT
FAMILIE is Familie Ott, and OTTFAMILIE is not known, nor is an
abbreviation. Such a line, and money that came through the queue,
can make a gathering and never hides one: it is counted beside the others
and covers nothing by itself.

Nothing is worked out when the agent proposes. Its answer, the receipt with
it, what it can hash and how much the log grows are the same whether there
is a shape or not.

What is not seen, and how a reviewer knows: where no document says where a
call is to be paid, `loops_not_looked_for` says so; where more was booked
than is read, `all_payments_read` is false and the approval has to say that
they looked; statement lines without a counterparty are counted in
`payments_that_name_nobody`. Whoever a statement names in words and not by
an account number is not matched with the account a notice names, and one
payer whom two banks name in different words is two; a line
that names two accounts of others counts as paid by, or to, each, and for a
gathering as one payment. The source
of a spread has to have paid each of the client's banks itself: money that
came in at one and was moved to the other by the client is no spread. Several
payments are not added up: what came in and leaves again in two halves is
no gathering, waiting together or not. And an agent that keeps proposing
can keep a reviewer looking again; whoever grants it can take that back. A loop
back to a holding on file is left out, since calling again what was sent
back is what such holdings do. Of a fee nobody says who is paid, so only
what it gathers is looked for. Who is who comes from the office file as it
is now. And only the client's own payments are looked at: a loop through
accounts of others that never touches the client's statements is not there
to be seen.
`sim`: `a_reviewer_sees_which_payments_a_shape_is_made_of`,
`money_that_would_come_back_to_a_stranger_is_a_loop`,
`a_holding_that_calls_again_what_it_sent_back_is_not_a_loop`,
`one_source_through_both_banks_to_one_account_is_a_spread`,
`a_booked_call_is_one_of_the_payments_and_a_declined_one_is_not`,
`two_calls_that_wait_together_show_the_shape_they_make_together`,
`a_booked_call_counts_as_paid_to_where_its_notice_said`,
`a_cent_that_goes_round_hides_nothing`,
`a_smaller_loop_in_any_currency_does_not_hide_a_larger_one`,
`an_approval_counts_for_the_shape_that_was_listed_and_no_other`,
`what_was_booked_before_the_statements_went_on_is_still_seen`,
`money_passed_on_the_same_day_is_followed_in_whatever_order_the_file_has_it`,
`an_account_beside_others_in_a_line_is_found`,
`a_payer_who_names_the_clients_account_is_still_the_payer`,
`an_account_that_begins_as_another_does_is_not_that_one`,
`no_two_decisions_have_a_salt_that_can_be_guessed`,
`the_clients_name_is_known_however_a_bank_writes_it`,
`a_line_that_names_three_accounts_is_one_payment`,
`the_log_does_not_say_that_somebody_saw_what_they_never_listed`,
`a_first_approval_does_not_count_for_a_shape_that_came_later`,
`payments_long_before_the_latest_make_no_shape`,
`the_window_is_thirty_whole_days_before_the_latest_statement_line`,
`a_booked_call_dated_far_off_hides_nothing`,
`the_agent_is_told_nothing_of_a_shape`,
`a_payment_that_completes_a_shape_is_approved_as_reviewed_or_not_at_all`,
`what_was_found_stays_when_later_payments_are_booked`,
`a_call_with_no_document_says_that_no_loop_was_looked_for`,
`what_was_not_read_is_said_and_has_to_be_looked_at`,
`payments_that_name_nobody_are_counted_for_the_reviewer`,
`the_clients_own_account_is_theirs_however_it_is_written`,
`an_account_in_a_line_is_found_however_it_is_written`,
`money_in_at_one_bank_and_out_at_another_is_followed`,
`holdings_that_share_an_account_are_one`,
`holdings_joined_by_a_third_are_one`,
`a_long_shape_is_shown_by_its_latest_payments` · `wire`:
`what_was_not_read_is_owned_up_to`,
`what_a_book_had_more_of_is_not_called_whole`,
`a_salt_takes_the_secret_the_client_and_the_place` · `sim`

**P8a. Shapes are counted, not estimated, and only from what came
before.** For every payment, loops of up to eight payments, spreads and
gatherings are those an exhaustive search of the window finds. The work
for one payment is bounded, and where the bound was met the answer says
so: what it counts is there, and there may be more. A payment dated
before the last one is refused.
`lens`: `every_answer_is_the_one_the_rules_told_plainly_give`,
`a_short_answer_says_so_and_never_too_much`,
`a_busy_account_costs_no_more_than_the_rules_allow_and_the_answer_says_so`,
`what_is_too_much_to_forget_at_once_is_said_and_forgotten_in_time`,
`a_payment_from_before_the_last_is_not_taken`, `asking_adds_nothing`,
`a_spread_from_a_source_that_pays_thousands_is_shown_all_the_same`,
`the_end_of_time_is_not_a_time` ·
`laicai`: `a_payment_that_closes_a_loop_is_printed_with_the_lines_that_make_it`,
`a_line_that_cannot_be_read_is_named_and_nothing_after_it_is_answered`,
`a_line_in_another_encoding_is_named`,
`a_line_without_end_is_not_read_to_its_end`

**P9. A reviewer is told when a payment touches an account the office
watches, and an agent is not.** The office file may list accounts that a
court froze or a bank warned of. If a call or a fee that waits would go to
one, or can be made of money that came from one, the reviewers are shown which, and
the most of this payment that can have come from there. That figure is no
smaller than the truth: whatever is not known, such as the hour of a line or
which of two others paid it, is taken so that it is larger. Money that came
in another currency is named with its sum, and not how much of this
payment it can be.
`sim`: `a_reviewer_sees_how_much_can_have_come_from_a_watched_account`,
`money_that_was_spent_cannot_have_come_from_a_watched_account`,
`a_payment_to_a_watched_account_is_pointed_out`,
`a_transfer_between_the_client_s_banks_hides_no_watched_money`,
`a_watched_name_is_found_in_whatever_else_the_line_says`,
`watched_money_in_another_currency_is_said_to_have_come`,
`the_other_account_of_a_holding_is_not_the_one_that_is_paid`

**P10. A reviewer sees whose account a notice says it is, beside the name on
file,** and whether the two are the same, close or different. A name with
anything after it is not the same name. A notice that names no holder says
nothing, and nothing is made of that.
`wire`: `a_holder_is_found_by_the_word_before_the_name`,
`what_goes_on_after_the_right_name_is_not_the_right_name` · `lens`:
`a_name_is_the_same_however_a_bank_writes_it`,
`a_slip_is_counted_and_more_than_two_are_another_name` · `sim`:
`a_reviewer_sees_whether_the_holder_of_the_account_is_the_holding`

**P11. A call that may have been paid already says so to whoever approves
it.** The reviewers are shown every payment of the same amount to the same
payee, whether a statement has it, the queue paid it, it waits as well or the
office file has it as called before it opened, and on whatever day: when a call is due is the agent's word. The payee is the same
if it is the same holding, by the call, by its account or by its name where the
statement says who was paid, also when this notice names another account. A name
that goes on to be another fund's on file is that fund's. The
approval has to say that they looked. A payment of another amount, or whose
payee the books cannot tell to be the same, is not shown, and neither is a
fee: the same fee every month is what a fee is.
`sim`: `a_reviewer_sees_that_the_same_amount_went_to_the_same_payee_before`,
`one_call_proposed_twice_is_shown_beside_each_of_the_two`,
`a_call_is_known_again_without_its_notice_and_with_another_account`,
`a_day_the_agent_made_up_hides_no_earlier_payment`,
`a_call_paid_before_the_office_opened_is_known_too`,
`a_payment_to_a_fund_whose_name_goes_on_is_not_one_to_this_fund`,
`a_fee_is_never_a_payment_made_twice`

## Isolation

**I1. Value never crosses cells.**
`book`: `never_moves_value_across_cells`

**I2. An agent sees one client, through the tools its capability names,
until it expires.**
`flow`: `agents_read_their_own_cell_and_no_other`,
`tokens_are_scoped_signed_and_mortal` · `wire`:
`the_listing_is_pinned_and_scoped_to_the_capability`,
`an_expired_capability_stops_working_mid_session`

**I2a. Agents sharing a server share the books and nothing else.** What
one was told backs no other's claims; two may use the same proposal
number; a consolidated view takes the owned share of what the client
owns and no more.
`wire`: `two_agents_share_the_books_and_nothing_else`,
`a_token_is_checked_once_and_expires_for_everyone`,
`a_capability_is_one_session_however_it_is_spelled`,
`a_consolidated_breakdown_takes_the_owned_share_and_no_more`

**I2b. A capability can be taken back, and then opens nothing from the
next request on,** in the middle of a session too and however its holder
spells it. What it was tried for is on the record. While the list of what
was taken back cannot be read, nobody is served.
`flow`: `a_token_is_revoked_by_what_it_grants_and_not_by_how_it_is_spelled`
· `sim`: `a_capability_taken_back_ends_the_session_it_is_used_in` ·
`laicai`: `a_capability_is_taken_back_while_the_server_runs`

**I2c. The server cannot make a capability.** It checks them with a public
key, and does not start in the presence of the seed that signs them.
`laicai`: `a_server_checks_capabilities_with_a_key_that_cannot_make_one`

**I2d. A deployment's own policy cannot lower the floor.** Whatever a
policy file permits, agents never post or open a memo, nobody approves
their own proposal, untrusted text never posts unread, and nobody reaches
a client who is not theirs.
`flow`: `a_deployments_own_policy_cannot_lower_the_floor` · `laicai`:
`an_office_serves_by_its_own_rules`

**I2e. A company login opens what the deployment's rules say, and only for
a token its provider signed for this server.** The algorithm is the key's
and never the token's choice; issuer and audience match to the byte; a
name that can change hands is not taken for an identity. The provider's
keys are read again when they change, and a session goes on only while its
token still checks out. A token that opens any tool never opens the review
queue.
`flow`: `the_standards_own_examples_are_read_and_nothing_near_them_is`,
`a_token_for_somebody_else_or_another_time_is_no_token`,
`a_company_token_opens_what_the_rules_say_and_no_more`,
`the_token_that_calls_tools_never_reviews`,
`a_rules_file_that_could_mean_more_than_it_says_is_refused` · `laicai`:
`people_and_agents_come_in_by_the_companys_own_login`

**I3. Memo text never reaches an agent; client identifiers leave only as
pseudonyms.**\*
`flow`: `sealed_memos_open_only_for_their_cell` · `wire`:
`memos_arrive_sealed_and_counterparties_pseudonymised`

**I3a. That holds for a real office and not only for the demo.** An office
file carries the custodians' statement lines and the notices they sent.
The lines are booked, once, in the order given; memos and notices are
sealed and counterparties pseudonymised as they are read in; and a notice
waits, unbooked, for an agent to propose it by handle.\* What a payer
calls itself withholds nobody's answer.
`sim`: `a_statement_is_booked_and_what_it_says_is_sealed`,
`a_notice_that_came_in_is_read_booked_and_never_shown`,
`lines_added_to_the_statement_are_booked_at_the_next_start`,
`what_a_payer_calls_itself_withholds_nobodys_answer`,
`what_is_wrong_with_a_line_is_named_with_its_place` · `sim`

**I4. What the gateway reads from a sealed document stays in the
gateway.**\* The agent learns what kind of document it was. The figures
go to the accounting gate by reference, inside a plan, and to no tool
whose answer the agent sees. When a step that was given such figures is
refused, the reason goes to the log and the agent is told only that
there is one. Of a bank's file the agent also learns the bank whose
account it names, the day it is of, how many movements it reports and,
from `reconcile`, on which of the book's own lines it differs: never a
figure of the file, nor the name of a security the office does not know.
Of a capital call it learns whether it will take two people, in a fixed
sentence, and never the account the notice names.
`wire`: `a_document_is_read_for_the_agent_and_not_to_it`,
`a_plan_books_a_notice_the_model_never_saw`,
`what_cannot_be_read_one_way_is_not_read`,
`a_call_that_can_be_read_two_ways_is_not_read` · `sim`:
`a_capital_call_is_booked_from_its_notice_and_not_from_the_agents_reading_of_it`,
`a_call_is_held_to_the_holding_its_notice_names`,
`a_refused_step_does_not_say_what_the_file_said`,
`a_file_is_held_against_the_book_and_only_for_what_it_covers` · `sim`

**I5. A plan is refused whole or runs whole,** and each of its steps is
granted, permitted and logged as if it had been called alone.
`wire`: `a_plan_is_checked_whole_before_any_of_it_runs`,
`a_plan_passes_figures_between_tools_without_the_model_retyping_them`

## Evidence

**E1. Every answer has a receipt that verifies against the notary's key,
and only for the exact bytes served.**\* Answers given together may share
one signature. Each still has a receipt of its own, and the same question
asked twice among them has the later one's.
`seal`: `a_receipt_proves_the_payload_and_nothing_else` · `wire`:
`every_answer_carries_a_receipt_that_checks_out`,
`answers_given_together_share_a_signature_and_each_has_its_own_receipt` ·
`site/test`: a second
verifier, in JavaScript, accepts every answer of the real server and
refuses one changed digit

**E2. A receipt proves freshness:** a superseded answer gets no receipt,
and splicing an old answer onto a new head fails.
`seal`: `a_stale_entry_gets_no_receipt`,
`a_receipt_from_an_old_head_fails_the_freshness_check`

**E2a. A question costs what it costs, however many came before it.**
Signing an answer hashes one path of the freshness map, whose length is
the logarithm of the number of distinct questions, so an agent that never
repeats itself does not slow the others.
`seal`: `a_new_question_costs_no_more_after_many_others`,
`the_freshness_map_is_the_one_told_plainly`,
`a_freshness_proof_answers_for_one_key_and_one_entry`

**E2b. What the log forgets changes nothing it says.** Once a head is
signed and the receipts under it are made, the log keeps of the entries
before it only what later heads and receipts need. Those are the ones it
would have given with everything in memory.
`seal`: `a_tree_that_forgets_says_the_same_about_what_it_kept`,
`a_log_that_forgets_signs_and_proves_the_same`

**E3. History cannot be rewritten unnoticed.** Every consistency proof
between two heads verifies, and none does for an edited history; the
archive audit catches one flipped bit.\*
`seal`: `every_consistency_proof_verifies`, `the_archive_catches_a_single_flipped_bit`

**E3a. In a log of up to eight entries, no forged proof is accepted,**
whatever hashes it is made of, provided the hash function has no
collisions. This is proven of the verifiers themselves and not sampled;
beyond eight, E1 and E3 rest on the property tests.
`scripts/prove.sh`: `inclusion_is_sound_for_8`,
`consistency_is_sound_for_8` and the sizes below

**E4. Numbers in prose are checked against numbers served,** in both
German and English notation, at the precision shown, and by kind: a
percentage is backed only by a ratio, an amount only by money in that
currency. A round amount in a letter, `985,000 EUR`, is read as rounded to
its zeros, with two digits always meant. The digits in a name the session
was given are not a figure. The calculator and the reader of documents
round nothing.\*
`seal`: `claims_are_read_in_both_number_cultures`,
`a_figure_is_backed_only_by_a_fact_of_its_kind`, `brackets_may_mean_minus`,
`a_round_amount_in_a_letter_is_read_as_rounded`,
`the_digits_in_a_name_are_not_a_figure`,
`a_zero_in_front_hides_no_figure`,
`a_share_may_be_rounded_from_the_share_that_was_shown`,
`spaces_may_set_thousands_apart_in_a_letter_and_never_in_a_document`,
`one_million_is_written_without_its_plural` · `sim`

**E4a. The gateway does arithmetic only on figures it served.**\*
`wire`: `the_gateway_does_the_arithmetic_and_only_on_what_it_served` · `sim`

**E4b. Every figure an answer shows is one a letter may quote,** the limits
and the shares over them included.
`wire`: `every_figure_an_answer_shows_is_one_a_letter_may_quote`

**E5. A notary cannot show two histories to a witness.** A witness
countersigns a head only when it extends the last one it accepted; a fork
yields two signed heads that convict the notary, and neither a rollback
nor a stranger's log is countersigned.
`seal`: `a_witness_countersigns_a_log_that_only_grows`,
`a_notary_with_two_histories_is_convicted_by_its_own_signatures`,
`a_witness_refuses_rollbacks_and_strangers`,
`honest_growth_is_always_countersigned`

**E6. A log is one history across restarts.** A restarted gateway audits
its archive and extends it; what a crash left after the last signed head
is dropped, and nothing before it is forgiven. One flipped bit anywhere
in the file, its last entry included, stops the restart.
`seal`: `a_restarted_log_carries_on_where_the_archive_ends`,
`a_log_does_not_resume_someone_elses_archive_or_a_damaged_one`,
`a_torn_tail_is_cut_back_to_the_last_promise`,
`no_flipped_bit_in_an_archive_is_taken_for_a_crash`

**E6a. A signature need not be checked twice, a byte is always checked.**
The log records its own digest now and then. A restart that finds the
bytes up to there unchanged does not go over their signatures again; it
still hashes every one of them, and audits what follows in full. When
anything does not add up, everything is audited. `verify-log`, a witness
and `follow` take nobody's word and check every signature.
`seal`: `a_vouched_archive_gives_the_log_a_full_audit_gives`,
`no_flipped_bit_in_a_vouched_archive_is_missed`,
`what_counts_is_that_the_bytes_are_the_ones_vouched_for`,
`an_auditor_does_not_take_the_notarys_word` · `sim`:
`a_long_log_records_its_own_digest_and_still_shows_any_damage`

**E7. Refusals are on the record.** A refused call is logged and signed
like an answer, under a key no other refusal shares.
`wire`: `a_refusal_is_on_the_record_and_a_restart_keeps_it`

**E7a. The record says who was told what.** Before each answer stands an
entry naming the agent, the client, the tool, the question in full and
the time, under the same signed head; a refusal names the same.
`laicai read-log` prints them side by side once the log has audited.
`laicai`: `the_archive_says_who_asked_what_and_what_they_were_told` ·
`sim`: `the_record_says_who_asked_a_vendor_what`

**E8. Every attack in the threat model is mounted, and stopped.**
`laicai attacks` runs the board; a gate proves the board can fail.
`sim`: `every_attack_on_the_board_is_stopped`,
`arbitrary_bytes_are_answered_or_ignored`,
`arbitrary_requests_are_answered_in_protocol`

**E8a. Bytes from outside are refused and never fatal.** Whatever reads
what a stranger, a bank, a vendor or a disk hands over takes any bytes at
all without a panic, and in a time that grows with their length and not its
square.
`sim`: `every_reader_takes_its_own_samples_and_everybody_elses`,
`no_reader_is_slowed_down_by_repetition` · `scripts/fuzz.sh`

## A bank's files

What a custodian sends while the server runs: SWIFT MT535, MT536 and
MT940, and camt.053 of ISO 20022, dropped into `serve --inbox`.

**F1. A file is filed as it came, and books nothing.**\* It goes to the
client whose account it names, as one more document that an agent sees as
a handle, and the bank is the one that keeps that account; who sent the
file is not checked, so the folder is for the banks' files and nobody
else's. A file that names no account the office knows, or more than one,
is filed with nobody, and the server says so. What cannot be read whole
is not read in part: several messages in one file, a statement in several
pages, a security or a currency twice, a holding counted by face amount.
The book's clock does not move when a file comes.
`sim`: `a_days_files_are_filed_with_the_client_whose_account_they_name`,
`a_file_about_two_accounts_is_filed_with_neither` · `wire`:
`a_file_that_cannot_be_read_whole_is_refused_with_the_reason`,
`a_statement_in_iso_20022_reads_as_the_same_one_in_swift`,
`a_statement_in_iso_20022_that_cannot_be_read_whole_is_refused`,
`a_day_that_does_not_exist_is_not_a_day` · `laicai`:
`a_days_files_are_taken_from_the_folder_and_a_restart_changes_nothing`,
`a_file_finished_later_under_the_same_name_is_read_then` · `sim`

**F2. The same file twice changes nothing.**\* Whatever it is called the
second time, it is not filed again and the signed log does not note it
again, in the same run or after a restart. The log audits at any moment,
also when a file was the last thing that happened.
`sim`: `the_same_file_twice_changes_nothing`,
`a_restart_files_the_inbox_again_and_logs_nothing_twice` · `laicai`:
`a_log_that_ends_with_a_file_coming_in_still_audits` · `sim`

**F3. A statement speaks for what it states and nothing else.**\*
`reconcile` with a filed statement compares holdings with a statement of
holdings and cash with a statement of cash, and a statement of the euro
account says nothing of the dollars kept at the same bank. A file that
says what the book says is clean; one line changed is one break. A break
names the line and the book's side of it, and none of the file's own
figures (I4).
`sim`: `a_file_is_held_against_the_book_and_only_for_what_it_covers`,
`a_statement_of_the_euro_account_says_nothing_of_the_dollars_kept_there` ·
`sim`

**F4. A booking that cites a bank's file as its evidence is a movement
that file reports, at the bank whose account it names.**\* It is refused
unless its reading is, whole, one of the file's movements, and it waits
for a person like anything read off a document. Only a receipt or a
delivery against payment is such a movement: a reversal, a corporate
action or a transfer free of payment is counted, said to be something
else, and left to a person. A file is one that came in as a file; a
notice or a memo worded like one is not.
`sim`: `what_a_file_reports_is_proposed_without_its_figures_and_closes_the_difference`,
`a_reading_the_file_does_not_report_is_refused_whatever_it_cites`,
`a_movement_that_is_no_plain_trade_is_counted_and_left_to_a_person`,
`a_file_is_one_that_came_as_a_file` · `wire`:
`only_a_plain_trade_against_payment_is_read_as_one` · `sim`

**F5. A movement the bank reports once is booked once.**\* While a
proposal of it waits, and once it is booked, a second proposal of the
same movement is refused, from the same file or from another that
reports it again, before a restart or after. If the first was declined or
lapsed, it may be proposed again. Two trades alike in every figure on one
day are one movement to laicai; the second is entered by hand. **Known to
fail** with `--history`: once the first booking has left the memory for the
disk, a second proposal is not refused
([#56](https://github.com/zauberstern/laicai/pull/56) mends it).
`sim`: `a_movement_the_bank_reports_once_is_booked_once`,
`a_movement_whose_proposal_was_declined_can_be_proposed_again` · `laicai`:
`a_days_files_are_taken_from_the_folder_and_a_restart_changes_nothing` ·
`sim`

## Prices, and what a day was worth

What a security cost on each day a price was given for, from the office
file and from files of prices dropped into `serve --inbox`.

**W1. A day is valued with what was held that day, at prices of that day
or before.**\* `nav` with `on` reads the book for that day and values
each holding at the last price given for that day or an earlier one. A
price given for a later day changes no earlier day. Other currencies are
converted at the one rate on file, whatever the day. No day before the
books open is valued.
`lens`: `a_day_without_a_price_takes_the_last_one_before_it`,
`a_later_price_never_stands_in_for_an_earlier_day` · `sim`:
`a_days_value_is_the_book_of_that_day_at_the_prices_of_that_day`,
`a_later_price_never_reaches_back` · `sim`

**W2. A holding with no price yet is not valued at nothing.** If a
security held on the day asked about has no price for that day or any
before it, the answer is a refusal that names it, and a return over a
period with such a day is not measured on the other days. The same
holds from the day of a split until the security has a price again: the
units a split made are not valued at the price from before it.
`sim`: `a_holding_with_no_price_yet_is_not_valued_at_nothing_or_at_a_later_one`,
`units_a_split_made_are_not_valued_at_the_price_from_before`

**W3. The last of all days is worth what the office is worth now.**\*
`nav` for a day after every movement and every price is `nav`, position
for position, and `custody` adds up to it, to the cent, also where cash
in another currency lies at several banks.
`sim`: `the_value_of_the_last_day_is_what_nav_says_now`,
`cash_at_two_banks_is_worth_on_the_last_day_what_it_is_worth_now` · `sim`

**W4. A file of prices books nothing, and is taken whole, once, or not at
all.**\* The book's clock does not move. One line that cannot be read,
a date that never was, two prices for one security and day, a price
finer than the currency's smallest unit or in a currency that is not the
security's: nothing of the file is taken. Lines for securities the
office does not have are counted and left. The same prices again, under
any name, in any order and however written, in the same run or after a
restart, change nothing, so a file read or sent again cannot undo a
correction that came after it.
`wire`: `one_bad_line_and_nothing_of_the_file_is_read`,
`a_price_finer_than_a_cent_is_refused_and_not_rounded`,
`two_prices_for_one_security_and_day_are_one_too_many`,
`only_a_file_that_begins_as_one_is_one` · `sim`:
`a_file_of_prices_books_nothing_and_is_taken_whole_or_not_at_all`,
`the_same_file_twice_changes_nothing_and_an_old_file_cannot_undo_a_correction`,
`the_same_prices_written_another_way_are_the_same_file` · `sim`

**W5. A price that came is in the signed log, and outlasts its file.**\*
Each file's changes are logged with it, a correction with the price it
replaced, and the log is signed at once. A server that starts again has
the prices it had, whether or not the files are still in the folder. An
archived answer reproduces at the prices of its moment: the office
file's, and those that had come by its place in the log (D5a).
`sim`: `prices_that_came_while_it_ran_are_there_after_a_restart`,
`a_correction_is_in_the_log_with_what_the_price_was` · `laicai`:
`prices_from_the_folder_value_the_office_and_outlast_the_file` · `sim`

**W6. A return is measured on values laicai worked out, and on money the
book says came or went.**\* The days are those a price was given for
something held, those money came or went, and those the client was told
a figure for. Money that came or went is what the book has between the
client's cash and their capital or their private holdings, so a capital
call is money that went and not a loss; a dividend, a fee and a trade
are results. A return begins no earlier than the day the books open,
whatever was booked late for a day before. Where a day the client was
told of is now valued otherwise, `performance` lists it as it was told
and as it is, and lists no day whose figure did not change. An office file that
hands in values is refused. How a client's flows are timed is on file
for them or said with the question, and the question cannot contradict
the file.
`sim`: `a_return_is_measured_on_the_days_the_book_and_the_prices_give`,
`a_capital_call_is_money_that_went_and_not_a_loss`,
`a_corrected_price_restates_the_days_the_client_was_told_of`,
`only_a_figure_that_changed_is_shown_as_restated`,
`a_booking_dated_before_the_books_open_does_not_move_where_a_return_begins`,
`how_a_clients_returns_are_measured_is_not_chosen_with_the_question`,
`the_office_file_gives_one_price_a_day_and_hands_in_no_values`,
`it_answers_as_the_fixture_does` · `wire`:
`performance_is_measured_and_a_restatement_is_explained` · `sim`

**W7. What is kept of a client's days is what working them out afresh
gives.**\* The value of each day a return is measured on, and the return
linked up to it, are kept between questions and brought forward when
somebody asks. A price reaches its day and the days up to the security's
next price, for the clients who ever held it; a booking reaches its day
and those after; a client it does not reach is not valued again, and
changes that piled up are taken together. Whichever way is cheapest (the days one at a time, one
sweep compared with what was kept, or everything anew), and after a
restart, which keeps nothing, the answer is the same to the last digit.
`refresh` says what was done, and is the one part of an answer that
depends on what was kept.
`lens`: `whichever_way_is_chosen_what_is_kept_is_what_working_it_out_afresh_gives`,
`what_must_be_done_again_comes_before_what_is_cheap`,
`the_way_is_chosen_by_what_values_and_return_cost_together`,
`an_estimate_is_corrected_by_how_estimates_turned_out`,
`valuing_that_read_next_to_nothing_does_not_make_valuing_free` · `wire`:
`two_bookings_that_cancel_in_cash_still_change_what_came_from_outside`,
`an_answer_from_before_the_days_were_kept_is_held_against_what_it_said` ·
`sim`:
`a_question_asked_again_values_nothing`,
`a_corrected_old_price_values_the_days_it_touches_and_no_others`,
`a_price_for_a_day_that_had_none_makes_one_more_day`,
`a_price_of_something_the_client_does_not_hold_values_nothing`,
`corrections_that_pile_up_are_taken_together`,
`a_correction_that_changes_no_figure_links_nothing_again`,
`a_booking_values_its_day_and_the_days_after_it`,
`counting_money_from_the_open_links_again_and_values_nothing`,
`a_kept_return_that_cannot_be_measured_says_which_day_is_in_the_way` ·
`sim`

## Rechecking

These hold for anyone's figure, laicai's or not, and are kept by a crate
that reads none of laicai's own records.

**R1. A net asset value is confirmed only if it is what the signed
documents come to,** to the minor unit, and so is every other figure the
claim makes. A holding without a price or a balance without a rate is a
refusal, never a smaller sum.
`proof`: `a_true_claim_is_confirmed_with_the_names_it_rests_on`,
`a_claim_off_by_a_cent_is_shown_beside_the_right_figure`,
`a_position_claimed_or_left_out_is_a_difference`,
`a_holding_without_a_price_or_a_rate_is_never_left_out` · `laicai`:
`what_the_gateway_says_a_family_is_worth_is_what_its_banks_signed`

**R2. An account left out is noticed.** The client signs the list of their
accounts; one without a statement, or a statement without one, is a
refusal even when the claimed figure agrees with the rest.
`proof`: `a_bank_left_out_is_missed_even_when_the_claim_agrees_with_the_rest`,
`a_statement_nobody_registered_or_given_twice_is_refused`,
`without_one_register_of_this_client_nothing_is_confirmed`

**R3. A document counts only from whom the auditor accepts it.** Its key
must be in the auditor's own file, for that kind of document and, for a
register or a statement, under the name it speaks for; and it must be for
the claim's day.
`proof`: `a_good_signature_by_the_wrong_party_is_refused`,
`a_document_altered_after_signing_is_refused`,
`a_document_for_another_day_is_refused`

**R4. Two programs give one verdict.** The Rust and the JavaScript recheck
agree on every single-field change, omission and repetition in the example
pack, and to the cent on portfolios made up at random. A text that could
be read two ways is read by neither.
`proof`: `what_could_be_read_two_ways_is_not_read` ·
`site/test/recheck.test.mjs`

**R5. A verdict is on everything that was asked, and looks like one only
if it is.** An argument the command does not use is an error, and text out
of a pack is cut short and cannot move the cursor, or be padded to the
start of a line.
`laicai`: `a_verdict_is_never_on_less_than_was_asked` · `proof`:
`a_refusal_cannot_draw_on_the_auditors_terminal`,
`padding_cannot_put_words_at_the_start_of_a_line`,
`a_claim_full_of_inventions_does_not_scroll_the_refusal_away`

## Analysis

**A1. A breakdown adds up.** By country, sector or currency, the parts
and what could not be classified sum to the total; a hedge moves
exposure between labels and changes no total. `exposure` gives the same
total as every breakdown of the client's own holdings, to the cent.\*
`lens`: `slicing_and_hedging_conserve_the_total`, `a_hedge_moves_exposure_and_makes_none`
· `wire`: `a_breakdown_adds_up_and_shows_what_is_unclassified` · `sim`:
`every_tool_gives_the_same_total_after_a_fraction_of_a_fund_is_sold` · `sim`

**A2. A return comes with its rounding.** Time-weighted and modified
Dietz returns are exact rationals bounded above and below; the figure
shown says whether it is exact to the last digit.
`lens`: `the_bounds_hold_the_exact_answer` · `wire`:
`performance_is_measured_and_a_restatement_is_explained`

**A3. A trade is checked against the mandate before it exists,** and the
check moves nothing.\*
`lens`: `a_trade_is_judged_by_what_it_changes` · `wire`:
`a_trade_is_checked_against_the_mandate_before_it_exists` · `sim`

**A4. Net asset value counts cash in every currency,** converted at
the rate on file; with no rate on file the answer is a refusal and not
a smaller number.
`sim`: `cash_in_another_currency_counts_toward_net_asset_value`,
`a_position_with_no_exchange_rate_is_not_worth_zero`

**A5. An office file is read strictly.** An amount written as a JSON
number, a key the format does not have, a reference to something not in
the file or a ring of funds that holds nothing else is refused, with the
place named;
and the example file is the fictional office, to the cent.
`lens`: `a_fund_that_holds_itself_is_what_the_rest_of_it_is` ·
`wire`: `what_is_wrong_is_named_with_its_place`,
`a_day_the_calendar_lacks_and_a_rate_given_twice_are_refused`,
`an_office_opens_with_the_cash_and_holdings_it_states` · `sim`:
`the_example_file_is_the_fictional_office`, `it_answers_as_the_fixture_does`

**A6. What the banks keep adds up to what the client is worth,** as far
as banks keep it: listed holdings and cash. Private holdings are at no bank
and are shown beside them.\* A
holding is valued once, whole, and shared among its custodians by
units, so the parts of `custody` sum to `nav` to the cent however the
holding is split and whatever the price. The same share at two banks is
one holding and one exposure.
`sim`: `splitting_a_holding_among_banks_loses_no_cent`,
`what_the_banks_keep_adds_up_to_what_the_family_is_worth`,
`a_share_kept_at_two_banks_is_one_holding_and_one_exposure` · `sim`

**A7. A statement is checked line by line, and checking changes
nothing.**\* Every position and cash balance on which a custodian's
statement and the book differ is reported with both figures, including
what only one side has; the book always agrees with its own figures.
`sim`: `a_statement_that_agrees_is_clean_and_one_that_does_not_says_where`,
`a_statement_is_refused_when_it_cannot_be_read` · `sim`

**A8. A rate of return is two bounds, or nothing.** The internal rate
of return of a private holding lies between the two figures computed,
which are a few parts per billion apart; when the cash flows admit more
than one rate, or no valuation is on file, none is named. A valuation
is quoted with its date and carried forward only by money the book saw
move since.
`lens`: `the_bounds_hold_the_rate_the_flows_were_built_from`,
`two_rates_that_both_fit_are_not_chosen_between`,
`a_fund_that_calls_again_after_distributing_still_has_one_rate`,
`a_rate_beyond_the_range_is_refused_and_not_clamped` · `sim`:
`a_fund_mid_life_shows_what_the_book_knows_and_what_the_manager_said`,
`when_two_rates_fit_neither_is_named`,
`a_capital_call_is_paid_from_one_bank_and_carries_the_valuation_forward`

**A9. A short answer leaves nothing out of the sum.** `nav` lists the
largest twenty-five positions and `custody` the largest five at each
custodian, and both count the rest: `holdings` and `held` are of
everything, and paging with `skip` shows every holding exactly once. A
client with two thousand holdings at three banks is answered in under
ten kilobytes. An answer in the log from before, which listed
everything, still reproduces.
`sim`: `a_client_with_two_thousand_holdings_gets_a_short_answer_that_adds_up`,
`paging_shows_every_holding_once_and_the_largest_first`,
`an_answer_from_before_the_short_ones_still_reproduces`

**A10. How much of an account's money can have come from another has two
ends, and both are proved.** `laicai trace` gives the least and the most
over every way the payments could have been made up, in the order they were
made. The most comes with the payments it cannot get past, which add up to
it. Taking the money that came in first to go out first gives a figure
between the two.
`lens`: `the_bounds_are_the_least_and_the_most_of_every_way`,
`a_way_is_as_short_as_any_and_goes_forward`,
`a_mixed_account_is_told_apart_no_further_than_it_can_be`,
`money_that_goes_round_is_counted_once`,
`what_nobody_can_have_done_is_refused` · `laicai`:
`what_came_from_an_account_has_two_ends_and_what_proves_the_upper_one`,
`a_long_chain_is_traced_and_money_that_came_twice_is_named_so`,
`a_euro_does_not_come_out_as_a_dollar`

**A11. A pattern somebody drew is found exactly as often as it is there,**
with its payments in the order and within the time the drawing asks for; and
a group or a go-between is what the definition says and nothing vaguer.
`lens`: `a_figure_is_found_as_often_as_it_is_there`,
`a_group_is_what_is_left_when_the_lonely_go`,
`a_go_between_is_one_without_whom_others_are_apart`,
`a_pattern_that_cannot_be_looked_for_is_refused` · `laicai`:
`groups_and_go_betweens_are_named`,
`a_pattern_from_a_file_is_found_where_it_is_completed`

**A12. A statement is paired with a book as well as it can be, and a pair is
called sure only if it rests on no guess.** All lines are weighed
together, and no pairing costs less than the one given. A pair is sure if every
way to pair as many lines has it, whatever the days and words, or if the two
have words in common that no other line either could be has as many of. One line is given as
several only if one set of lines adds up to it.
`lens`: `no_pairing_costs_less_and_a_sure_pair_is_in_every_best`,
`a_split_is_the_only_one_or_it_is_not_given`,
`taking_the_nearest_first_would_be_wrong` · `wire`:
`the_nearest_first_is_not_the_best_together`,
`words_decide_between_two_of_one_amount_and_nothing_else_does`,
`one_line_is_found_as_several_on_either_side_unless_two_want_it`,
`a_sum_that_rests_on_a_guess_is_not_sure`,
`a_sum_is_not_sure_if_very_many_lines_add_up_to_it_too`,
`too_many_that_are_alike_are_refused` · `laicai`:
`a_statement_is_paired_with_a_book_and_the_rest_is_named`

**A13. A plan of which account pays which bill costs the least there is, or
names the bills that nobody could pay.** Those need more together than all
that can reach them in time, and both sums are given.
`lens`: `a_plan_is_the_cheapest_and_no_means_no`,
`money_is_moved_early_enough_and_no_more_than_needed`,
`who_is_short_is_named_and_nobody_else`,
`nothing_sends_more_or_for_less`, `what_passes_is_the_best` · `laicai`:
`bills_are_paid_for_the_least_or_it_is_said_which_cannot_be`

**A14. Who controls whom, and what a client leans on, go through every
holding between.** Somebody controls a company if they and those they
control hold more than half of it. What passes a fund on the way to its
issuers counts once, also in a ring of funds.
`lens`: `control_is_the_least_set_that_holds_more_than_half`,
`a_small_share_can_be_control_and_a_large_one_none`,
`what_goes_through_a_fund_is_what_every_way_down_brings_there`,
`a_ring_is_passed_once` · `laicai`:
`an_office_is_told_who_is_behind_whom_and_what_it_leans_on`

**A15. Exchange rates that contradict each other are noticed.** If money
taken round a loop of an office's rates comes back as more than rounding
explains, `check-office` names the loop and by how much. It does not say
which of the rates is wrong.
`lens`: `three_rates_that_do_not_meet_are_all_named`,
`a_rate_and_its_inverse_are_held_against_each_other`,
`a_wrong_loop_is_found_though_every_rate_has_a_shorter_one`,
`nothing_is_found_only_if_every_loop_closes`,
`rates_from_one_price_list_hold_and_a_wrong_one_is_noticed` · `laicai`:
`a_rate_that_contradicts_two_others_is_noticed`

## Durability

**D1. Replaying the journal rebuilds the book exactly.**\*
`book`: `the_journal_rebuilds_the_book_exactly`,
`invariants_hold_and_replay_is_exact`

**D2. Only a crash is taken for a crash.**\* What a crash leaves, some of
the sectors of the last write, is dropped, and a batch cut short is
dropped whole. A sector that is missing before a later batch is damage.
Anything else is refused wherever it is, the last record included: one
flipped bit, or a record taken out, moved or repeated. Recovery never
returns a command that was not written. A journal alone cannot tell a
lost end from a crash; D9 can.
`book`: `no_flipped_bit_anywhere_is_taken_for_a_crash` (every bit of three
journals), `a_crash_at_any_byte_keeps_what_was_whole_and_opens`,
`blocks_reserved_and_never_written_are_a_crash`,
`any_sectors_of_a_write_into_zeroed_space_may_be_missing` (every
combination),
`packed_rows_that_are_nearly_all_zeros_do_not_pass_for_a_crash`,
`a_record_that_could_pass_for_a_crash_is_not_written`,
`damage_in_front_of_zeroed_space_is_no_crash`,
`a_sector_lost_behind_a_later_batch_is_no_crash`,
`what_is_left_of_a_later_batch_is_not_taken_for_the_rest_of_a_torn_one`,
`a_journal_file_is_zeroed_ahead_and_reads_back`,
`a_batch_survives_whole_or_not_at_all`,
`a_frame_taken_out_moved_or_repeated_is_refused`,
`a_torn_tail_is_a_crash_and_is_dropped`,
`damage_before_good_frames_is_corruption_and_refuses_to_open`

**D3. A failed `fsync` is final.**
`book`: `a_failed_sync_poisons_the_journal`

**D4. The server lets no reply go before its record is on disk,**
however many replies share the sync. An answer that is not signed for and
stored cannot be read by the code that would send it: that does not compile.
`laicai`: `no_answer_leaves_before_its_record_is_on_disk_and_waiting_answers_share_a_sync`,
`every_answer_given_under_load_is_on_the_record` · `wire`: the examples in
`reply.rs` · `book`:
`a_batch_of_commands_is_made_durable_with_one_sync`

**D5. Two books that differ have different digests,** and replaying a
journal always arrives at the same one.
`book`: `a_digest_tells_two_books_apart_and_nothing_else`,
`invariants_hold_and_replay_is_exact` · `laicai`:
`a_journal_is_replayed_checked_and_summed_up_in_one_digest`,
`a_torn_tail_is_reported_and_left_alone`

**D5a. The past can be asked again.**\* A statement for any day, as known
at any reading the book's clock has reached, reads the same whatever was
booked since, and `report` says so when a moment is still ahead of it. An
archived answer that came from the books alone is what the journal,
replayed to that moment, still gives. An answer that depended on its
session (`verify_claims`, `calculate`, documents, plans, proposals, a
`reconcile` against a filed statement) is said to be so and not
reproduced; which documents had come by then is not held against
`transactions`. Prices, rates and names are not in the
journal: they are taken from the office file, and if one the answer rests
on has changed it does not reproduce. A price that came as a file is
taken from the log, if it had come by the answer's place in it (W5). An answer whose book was already
past the moment it was signed at, because the machine's clock was set
back, reproduces too; if it carries no `as_of`, `reproduce` says that the
two times disagree.
`sim`: `a_statement_reads_the_same_after_the_day_it_is_for_was_restated`,
`an_answer_is_reproduced_from_the_journal_after_the_books_have_moved_on`,
`a_changed_answer_or_another_price_does_not_reproduce`,
`a_statement_quoted_by_an_answers_own_clock_does_not_change_later`,
`an_answer_given_after_the_machines_clock_was_set_back_still_reproduces`,
`a_book_that_is_ahead_of_every_signed_head_still_reproduces_its_answers`,
`an_answer_given_after_a_banks_file_came_reproduces_but_for_the_file` ·
`laicai`:
`an_archived_answer_is_reproduced_or_the_difference_is_shown`,
`a_report_reads_the_journal_at_a_day_and_a_moment`,
`every_client_is_reported_as_it_is_alone` · `sim`: a sample at
the end of every run

**D6. What an earlier laicai wrote, every later one reads.** Journals
in all three formats and archives in both are kept in the repository.
The journals must replay to the same book digest and stand at the same
position, and the archives must audit to the same signed heads. Today's
writer must still produce the newest of each byte for byte, and a file
begun in an older format goes on in the newest. A digest of a command that
the log keeps comes out the same in every version. History on disk is the
exception: it can be made from the journal, so what an earlier format has
is not read but built again. The old files stay until the new ones count, and
if the journal does not read, nothing of them has been touched.
`book`: `a_journal_from_the_first_release_opens_to_the_same_book`,
`all_formats_of_one_history_are_at_one_position`,
`todays_writer_still_writes_the_same_bytes`,
`packed_batches_are_written_as_ever_and_read_back_as_given`,
`a_journal_is_carried_on_from_where_an_earlier_version_left_it`,
`a_digest_of_a_command_is_the_same_in_every_version`,
`history_from_an_earlier_release_is_built_again`,
`a_journal_of_an_earlier_release_is_carried_on_in_todays_format` · `seal`:
`an_archive_from_the_first_release_still_audits`,
`todays_writer_still_writes_the_second_formats_bytes`,
`a_log_begun_in_the_first_format_goes_on_in_the_second`

**D6a. An office may grow without starting over.** A client added to the
office file is opened in the existing book at the next start, after
everything already recorded. A client whose opening changed, or who is
gone from the file, stops the server from opening the journal. That holds
as well when a restart begins at a checkpoint and never reads the openings
in the journal. A new statement line may spend what a booking brought in,
and a proposal that holds the money it needs gives way to it, the last one
made first, on the record before the server answers anybody. The
accounts a first purchase opened are bookings and not openings: they stop
nothing, and a file that claims the holding as its own is refused.
`sim`: `a_trade_is_the_same_after_a_restart_whether_decided_or_waiting`,
`a_bought_holding_written_into_the_office_file_too_stops_the_restart`,
`a_client_added_to_the_office_is_opened_in_the_journal_it_has`,
`an_opening_a_crash_cut_short_is_finished`,
`an_office_that_has_changed_is_held_to_the_openings_in_its_history`,
`a_proposal_gives_way_to_a_line_that_needs_its_money`,
`a_proposal_gives_way_as_well_when_the_start_is_at_a_checkpoint`,
`a_line_may_spend_what_a_booking_brought` · `laicai`:
`a_proposal_that_gave_way_at_the_start_is_on_the_record_unasked`

**D6b. Nobody locks the others out by holding connections,** whether they
say nothing, never read their answers, wait with too many requests or have
used up the files the process may open. When every connection is taken, a
new one is given the place of the one that has waited longest among the
agent with the most of them or, if they are more, among all who showed no
valid token. An agent's call that is being answered is never cut off for it.
`laicai`: `silent_connections_lock_nobody_out`,
`clients_that_never_read_lock_nobody_out`,
`an_agent_that_takes_every_seat_makes_room_itself`,
`an_agent_with_too_much_at_once_waits_and_does_not_fill_the_room`,
`a_full_room_shows_out_the_largest_crowd_and_nobody_at_work`,
`whoever_waits_outside_can_be_shown_out`,
`running_out_of_files_shuts_nobody_out`

**D6c. A stranger costs a signature check.** The token is checked before
the body is read, and nothing a stranger sends reaches the books' thread.
`laicai`: `what_will_be_refused_is_refused_before_the_body` · `wire`: the
examples in `reply.rs`

**D6d. An agent that asks a lot keeps itself waiting and nobody else.**
Agents take turns at the books, one request each. There is so much one agent
may have in the server at once, in requests, in bytes on their way and in
bytes being read, and so much for all of them.
`laicai`: `an_agent_that_asks_a_lot_keeps_only_itself_waiting`,
`everybody_has_a_turn_and_nobody_overtakes_themselves`,
`there_is_room_for_so_much_altogether_and_the_large_are_not_overtaken`,
`large_requests_do_not_add_up_to_more_than_there_is_memory_for`,
`one_agent_has_so_much_space_for_what_it_has_begun_to_send`,
`a_client_that_takes_an_answer_by_drops_does_not_get_all_of_it`,
`a_large_request_counts_for_its_size`, `the_review_door_reads_nothing_long`

**D6e. Told to stop, the server answers what it was asked.** It takes no
new requests, lets the answers go once their record is on disk, and ends.
Nothing rests on it: a server that is killed has lost only questions.
`laicai`: `told_to_stop_it_answers_what_it_was_asked_and_ends_well`

**D7. A standby copy grows only by what was checked.** `laicai follow`
appends to its copy of a journal only what replays to a book that
holds, and to its copy of an archive only what audits under the
notary's key; a source that no longer begins with the copy is refused
and the copy left as it was. Copies of both files open together.
`laicai`: `a_journal_is_copied_as_it_grows_and_never_past_what_is_whole`,
`a_rewritten_or_damaged_journal_is_refused_and_the_copy_kept`,
`an_archive_is_copied_only_under_the_notary_that_signed_it`,
`a_standby_copy_of_both_files_can_be_served_from`

**D8. An account's totals are the sum of its recorded movements.** The
book's self-check walks each account's history and compares, and holds
every movement to the one it names as the account's last before it, which is
the way a statement goes.
`book`: `invariants_hold_and_replay_is_exact`,
`every_history_of_four_commands_agrees_with_the_rules_told_plainly` · `sim`: every tick

**D9. The books and the log tell one story.**\* The signed log records the
journal's position after every flush that changed the book. A restart
holds the journal to it: what was acknowledged is there, a booking whose
approval never reached the log is taken back and the log says so, and two
files that are not of one history do not start. After a crash at any byte
of either file the book is the one before the flush or the one after it.
`sim`: `a_crash_at_any_byte_of_a_flush_comes_back_to_one_story`,
`a_flipped_bit_in_either_file_stops_the_restart`,
`files_that_do_not_belong_together_do_not_start`,
`an_operator_can_take_the_journal_as_it_is_and_the_log_says_so` ·
`laicai`: `one_flipped_bit_in_the_last_booking_is_not_shrugged_off`,
`a_journal_that_lost_its_end_is_caught_by_the_log` · `sim`

**D10. History on disk answers as history in memory does.**\* With
`serve --history`, the same commands get the same replies, reads and
digest whether the past is in memory or in pages. Whenever the machine
dies while pages are written, merged or removed, the restart comes back to
the same book. A page is held to a digest that leads up to the
checkpoint's, so a damaged one is an error and never an answer. What a
restart reads to have the accounts is in proportion to the accounts, and
not to how often they changed.
`book`: `it_answers_as_the_book_in_memory_does`,
`every_field_of_a_transfer_comes_back`,
`a_crash_at_any_step_leaves_the_same_book`,
`no_flipped_bit_is_answered_from`,
`a_restart_reads_the_accounts_and_not_their_history`,
`however_many_read_the_accounts_they_read_the_same`,
`plain_rows_come_back`, `threaded_rows_come_back`,
`no_bytes_are_too_strange_to_look_at`,
`history_being_cleared_when_the_machine_dies_still_opens` · `laicai`:
`a_running_server_moves_its_history_to_the_disk` · `sim`

**D11. History counts only if the signed log names it.** A checkpoint is
written down, named in the log, and only when the log is on the disk does
it take effect. A restart that finds one the log does not name builds
history again from the journal, and a journal cut short is refused whatever
history lies beside it, also if zeros take the place of its end. An adopted
journal starts afresh: what the log named before it counts no more. What the journal holds *before* the checkpoint is
not read at a restart, so damage there does not stop one;
`laicai check-journal` reads all of it. The first start after an upgrade
that changes the format of history does read it, and stops at such damage.
`book`: `a_checkpoint_counts_from_when_it_is_published`,
`zeros_where_the_journal_was_are_not_where_a_checkpoint_left_it` · `sim`:
`what_the_log_named_before_a_journal_was_adopted_no_longer_counts`,
`a_restart_begins_at_the_last_checkpoint_the_log_names`,
`a_checkpoint_the_log_has_not_named_does_not_count`,
`history_nobody_vouched_for_is_built_again_from_the_journal`,
`history_that_is_gone_is_built_again_and_the_log_names_it`,
`a_journal_taken_as_it_is_brings_its_own_history`,
`a_journal_cut_short_does_not_start_for_having_a_history` · `laicai`:
`history_is_kept_beside_a_journal_and_not_without_one` · `sim`

**D12. With `--replicas`, nothing is answered that too few machines
hold.** A flush is on the server's disk, then sent to the machines named;
the answer leaves when those that hold it are enough by `--agree`: more
than half of all, more than half of the server's own group, or all. One
machine away is not in the way where the rest are enough. Where they are
not, the server stops and nobody is told. A machine that comes back is
sent what it missed. One whose copies are not the beginning of the
server's files is not written to and does not count. A copy counts as
the last whole state its machine said it holds, whatever a broken line
left after it, and a server starts from it as from its own files. A
replica takes the server that comes, also when the one before went
without a word. A slow or silent machine is waited for by nobody where
the rest are enough. A server serves nobody before enough machines
hold what it holds, and a setting under which it alone is enough is
refused. Asking a copy what it holds changes nothing. Whoever only
knocks at a replica takes nobody's place, and a line that broke while
nothing was sent is mended before the next record needs it. A replica
reached under two addresses counts once.
`laicai`: `what_is_answered_is_on_the_other_machines_and_a_server_starts_from_any`,
`one_machine_away_is_not_in_the_way_and_is_sent_what_it_missed`,
`with_too_few_machines_nothing_is_answered`,
`where_all_must_hold_it_one_machine_away_is_too_few`,
`within_a_group_the_machine_in_the_other_city_is_not_waited_for`,
`a_machine_with_another_history_is_not_written_to_and_does_not_count`,
`a_machine_that_lost_its_disk_counts_for_what_it_holds_now`,
`a_copy_cut_off_in_the_middle_counts_as_what_it_last_said`,
`a_replica_cut_off_while_it_catches_up_goes_on_from_where_it_was`,
`what_a_power_cut_may_have_damaged_is_not_gone_on_from`,
`a_server_on_one_file_of_a_replicas_two_does_not_start`,
`a_replicas_file_under_another_name_is_still_a_replicas`,
`copies_put_there_by_hand_are_noted_before_any_server_hears_of_them`,
`whoever_only_knocks_takes_nobodys_place`,
`a_line_that_broke_in_a_quiet_hour_is_mended_before_the_next_booking`,
`a_replica_whose_server_went_without_a_word_takes_the_next_one`,
`a_machine_that_takes_connections_and_says_nothing_is_not_in_the_way`,
`a_server_whose_records_the_others_do_not_hold_serves_nobody`,
`the_settings_are_checked_before_anything_is_served`,
`a_replica_reached_under_two_addresses_counts_once`

**D13. Whoever may take over has all that was acknowledged.** What is
enough to acknowledge is one function, and the test for which machines a
takeover may start from is made from it: every set that is enough has a
member among them. A copy is a state the server was in, journal and log
together, so of two copies of one server's files one holds all the other
does, and the longest among them holds every acknowledged record. The files
of a machine that was itself the server before an earlier takeover are no
such copy: they may end in a flush nobody was told of. They count once the
machine has been emptied and sent everything again. Checked for every set of
five machines in two groups, under each agreement.
`wire`: `whoever_may_take_over_has_all_that_was_acknowledged`,
`what_is_agreed_is_the_longest_copy_that_enough_machines_hold`,
`enough_is_what_the_setting_says`

**D14. The tables in DuckDB say what the book says, and reading them
changes nothing.** `extensions/duckdb` replays the journal with the
book's own code: the digest, the accounts, their totals and the
postings are the book's. Every transfer of the journal is a row, a
refused one with the reason. Settled history is read from its pages
and gives the same rows as the journal alone; a damaged page that is
read gives an error and no rows. Loading the extension saves nothing
into the user's database. No byte of a file is changed, in the journal or in
the history directory, and a torn tail is counted and left. This holds
for files at rest: decision 0040 says what a server writing meanwhile
can do. These tests are outside the workspace: `make tables` runs
them, `make verify` does not, and `extensions/duckdb/check.sh` asks
DuckDB itself.
`extensions/duckdb`: `the_tables_say_what_the_book_says`,
`settled_history_is_read_where_it_lies_and_says_the_same`,
`a_torn_tail_is_counted_and_left_alone`, `every_column_gets_its_type`

**D15. An early answer is the final one.** While a book comes back it can
be asked for one account. It then says what the whole book will say, or
that it cannot tell yet. It rests on the checkpoint, on pages that the
checkpoint's digests cover and on the whole of the journal after it, and
all of that is checked first. It cannot tell if a reservation, a linked
chain, a limit on the other account, an identifier used twice or an enormous
amount could have a say, or if the journal does not end cleanly. Damage that
the answer does not depend on is found when the rest is read, and then the
book does not open. `laicai serve` does not answer early.
`book`: `an_early_answer_is_the_one_the_whole_book_gives`,
`an_identifier_that_comes_back_much_later_is_noticed`,
`an_open_reservation_is_not_forgotten`,
`the_remains_of_a_batch_are_not_passed_over`,
`a_damaged_journal_is_not_answered_from`,
`a_frame_that_cannot_be_found_is_missed`,
`a_damaged_page_is_not_answered_from`,
`a_long_journal_with_one_flipped_bit_does_not_open`

**D16. One process writes a file, and only a file of its own kind.** A
journal, an archive and a replica's directory are one process's from when it
opens them until it ends, however it ends, and a second is refused before it
changes anything. So is a second `laicai follow` into the same directory; a
server started on that copy takes it over, and `follow` writes no more. `laicai net` takes the archive before it reads the
journal, so no run decides on what another is changing; every run of it
finishes what the last one left, so each counts as a writer. The commands
that only read are not held up. A file that cannot
be the beginning of an archive is not cut back to the last signed head it
does not have: it is refused and left as it was. A file
system that cannot lock is taken as it is.
`laicai`: `one_process_writes_a_file_and_any_number_read_it`,
`a_file_that_is_no_archive_is_left_as_it_is`,
`a_first_write_that_was_cut_off_is_dropped_and_begun_again`,
`a_directory_is_one_process_s_at_a_time`,
`a_standby_copy_is_kept_by_one`,
`of_two_runs_at_once_the_second_does_not_begin`

**D17. A command does what it was told, or nothing.** A flag it does not
know, one without its value, one given twice, one that says nothing beside
the others and a word too many are errors before any file is opened.
`--polcy` would otherwise serve by the shipped rules and never say so.
`laicai`: `what_a_command_would_pass_over_is_refused`,
`the_usage_and_what_is_taken_are_the_same`,
`what_is_not_understood_is_refused_before_anything_is_done`

## Look-through

**L1. Flattening is exact:** every instrument's weights sum to one
billion parts, the remainder in `UNMAPPED`.
`lens`: `flattening_is_exact_and_conserves_weight`

**L2. Incremental equals full,** to the unit, after any sequence of
trades, rebalancings and redefinitions.
`lens`: `incremental_equals_full_recompute`

**L3. Bad graphs are refused by name:** funds that hold nothing but each
other or themselves, overweight funds, missing constituents. Every fund
of such a ring is named, and none that merely holds one of them. A ring
any part of which is held elsewhere is not refused but solved (L4).
`lens`: `cycles_are_named_not_looped`,
`a_ring_that_holds_nothing_else_is_refused_and_only_it`,
`overweight_and_dangling_funds_are_refused`

**L3a. Reading less changes nothing.** The kernel that reads only the
issuers a portfolio reaches yields what a from-scratch computation
does, each issuer once, through any run of portfolios over one working
space.
`lens`: `reading_only_what_was_touched_reads_everything_that_matters`

**L4. Funds that hold each other are solved exactly.** What each holds in
the end is the solution of the ring's equations in whole numbers, given
the finished lines of what the ring holds outside itself, rounded once
to parts per billion by the largest remainder, ties to the lower issuer.
It adds to one billion, and does not depend on the number of threads.
`lens`: `every_line_solves_its_equation`,
`a_ring_that_leaks_a_billionth_is_still_looked_through`,
`two_funds_that_hold_each_other_are_looked_through`

**L5. A corrected graph is the one built afresh,** line for line, after
any run of corrections, whether they open rings or close them. One that
is refused leaves the graph as it was, and exposures kept forward follow.
`lens`: `a_corrected_graph_is_the_one_built_afresh`,
`exposures_follow_a_correction_round_a_ring`

**L6. What a fund files is what is looked through,**\* from then on and
after a restart: the filing for the latest day, and of two for one day
the one that came last. A file is taken whole or not at all, and one
refused for closing a ring stays refused. An answer that went through
funds holding each other names them.
`laicai`: `a_fund_that_files_anew_is_looked_through_anew_and_after_a_restart`,
`a_filing_that_was_refused_is_not_taken_at_the_next_start`,
`a_logged_filing_gives_way_to_a_newer_office_file_and_not_to_one_it_does_not_fit` ·
`wire`: `one_bad_line_and_nothing_of_the_file_is_read`

## Other people's servers

**V1. Behind the proxy, an agent sees a tool only as an operator
approved it.** A definition that differs from its pin by a byte, or
has no pin, is not listed, and a call to it never reaches the vendor.
`sim`: `the_agent_is_shown_what_was_approved_and_nothing_that_came_after`,
`a_schema_changed_by_one_character_is_a_different_tool`,
`a_call_is_checked_even_when_the_agent_never_asked_for_the_list` ·
`laicai`: `an_agent_reaches_another_server_through_pins_and_a_log`

**V2. A proxied answer is on the signed log before the agent has it,**
with a receipt over everything the vendor said.
`sim`: `an_answer_arrives_with_a_receipt_over_what_the_vendor_said`

**V3. Nothing marked sensitive passes the proxy,** in an answer or in an
error, and nothing but tools is passed at all. An error is on the record
like any answer.
`sim`: `what_is_marked_sensitive_does_not_pass`,
`an_error_is_read_for_sensitive_strings_like_any_answer`,
`an_error_is_on_the_record_before_the_agent_has_it`,
`nothing_but_tools_is_passed_on`

**V4. Behind one server, an agent reaches another vendor's tool only if
its capability says `servers`, and then as the operator's rules have it.** The rules name the clients and agents a
server is for and the tools it may be used for; whatever is not named is
answered as if it did not exist, and is logged. A definition is held
against its pin when a server starts and every minute after.
`sim`: `each_agent_reaches_the_servers_and_tools_its_rules_name`,
`a_definition_that_changed_is_out_of_reach_and_said_so_once`,
`a_capability_reaches_vendors_only_if_it_says_so`,
`a_call_let_go_before_the_tools_changed_can_be_told_from_one_after`,
`a_file_of_servers_that_leaves_something_open_is_refused` · `laicai`:
`several_servers_are_reached_through_one`

**V5. A call whose rule is `review` goes out only after a person of that
client let it go:** that call, word for word, from that agent, once, within
a day. If the server could not take it and nothing was sent, that once is
not used up.
`sim`: `a_call_that_needs_a_person_goes_once_and_as_they_saw_it`,
`a_declined_call_is_not_sent_and_an_old_release_is_none`,
`a_call_that_was_not_sent_leaves_the_leave_for_it_standing`,
`one_agent_cannot_fill_the_queue_for_the_rest`,
`whatever_the_order_nothing_reaches_a_vendor_that_was_not_let_go`

**V6. What goes to a vendor is on the signed log before it goes, and what
comes back before the agent has it.** Nothing marked sensitive goes out or
comes in, and a capability taken back meanwhile gets no answer.
`sim`: `the_question_is_on_the_record_before_it_is_sent_and_the_answer_before_it_is_given`,
`what_is_marked_sensitive_goes_neither_out_nor_in`,
`an_answer_for_a_capability_taken_back_meanwhile_is_not_given`

**V7. A vendor's words count as a stranger's.** Whatever an agent proposes
after hearing from one is marked as shaped by untrusted text, for any
client, under any token and after any restart that has the archive.
`sim`: `a_booking_proposed_after_a_vendor_spoke_says_so`,
`a_restart_does_not_forget_who_heard_a_vendor`

**V8. A vendor's trouble is the vendor's.** One that is slow, silent or
dead delays nobody but those who called it, and none is handed laicai's
seeds.
`laicai`: `several_servers_are_reached_through_one`,
`a_server_that_says_nothing_is_not_waited_for_for_ever`,
`a_server_that_stops_reading_is_not_waited_for_either`,
`what_a_wrapper_started_ends_with_it`,
`a_server_that_cannot_be_ended_is_not_started_for_ever`

**V9. A server with `bytes_a_day` is sent no more than that in a day for
one client without a person having read it.** What a person let go does not count. The
count is taken from the signed log and outlives a restart.
`sim`: `a_client_s_words_reach_a_vendor_only_so_fast_before_a_person_reads_them`,
`whatever_the_order_no_day_sends_more_than_its_bytes_unread`

## Markets

`laicai market` runs a continuous market in each instrument it is given. The simulator
does not drive it yet, so none of these is starred; they are held by
random histories, by every history of four orders against a second model,
and by a journal cut at every byte.

**K1. An order that waits is one open reservation in the book, and is
written down nowhere else.** A buyer's cash or a seller's units, held and
still theirs. The order book in memory can be thrown away and read back
from the book alone.
`market`: `an_order_that_waits_is_one_reservation_and_the_book_alone_says_so`,
`whatever_is_asked_the_market_and_the_book_agree_and_nothing_is_made_or_lost`,
`a_book_that_does_not_hold_a_market_is_seen_for_what_it_is`,
`a_reservation_is_an_order_only_if_the_market_could_have_made_it`,
`what_is_left_of_an_order_that_trades_waits_as_one_reservation`

**K2. A trade happens whole or not at all, and makes and loses nothing.**
Cash goes one way and units the other in one chain that the book takes
entire or refuses entire, and nothing of a trade stays in escrow. An order
its trader cannot cover at its own price changes nothing, and what is held
for one order covers no other. An order that trades at once and is
covered pays the orders it meets without being held first; it comes to
the same as holding it first, in every answer and every balance, up to
where the running total of what an account ever held stops counting, at
2¹²⁸. Holding first adds to that total and paying directly does not, so
there the one is refused an order earlier than the other.
`market`: `a_trade_moves_cash_one_way_and_units_the_other`,
`an_order_the_trader_cannot_cover_changes_nothing`,
`whatever_is_asked_the_market_and_the_book_agree_and_nothing_is_made_or_lost`,
`a_market_that_has_lost_an_order_is_stopped_by_the_book`,
`the_largest_order_there_can_be_is_refused_and_not_wrapped_round`,
`a_market_opens_whole_or_not_at_all`,
`an_order_that_trades_and_is_covered_holds_nothing_of_its_own`,
`a_buyer_must_cover_his_own_price_though_he_would_pay_less`,
`paying_straight_away_and_holding_first_come_to_the_same`

**K3. The best price trades first, at one price whoever came first, and
at the price that was waiting.** An order filled in part keeps its place.
A buyer and a seller who agree on a price are never both left waiting.
`market`: `the_best_price_trades_first_and_at_one_price_whoever_came_first`,
`a_trade_is_at_the_price_of_the_order_that_was_waiting`,
`a_buyer_pays_the_price_that_was_waiting_and_keeps_the_difference`,
`an_order_filled_in_part_keeps_its_place_in_the_queue`,
`any_run_of_orders_ends_as_a_plain_list_says_it_should`,
`every_history_of_four_asks_ends_as_the_plain_telling_says`

**K4. Nobody trades with themselves.** An order that would meet its own
trader's order stops there, and the rest of it is dropped: the newer
order gives way.
`market`: `nobody_trades_with_themselves`,
`nobody_trades_with_themselves_and_the_newer_order_gives_way`

**K5. A trader's key is taken once.** An order sent again under its key
is answered with the number of the order that has it, and changes
nothing, also after that order has traded or been cancelled and after a
restart. An order that was refused took no key.
`market`: `a_key_is_taken_once`,
`an_order_that_does_nothing_leaves_nothing_held_and_still_takes_its_key`
· `laicai`: `orders_sent_twice_happen_once`

**K6. Only its owner cancels an order,** and gets back all that was still
held for it. To anyone else the order is not there.
`market`: `only_its_owner_cancels_an_order_and_gets_back_all_that_was_held`,
`a_cancelled_order_is_gone_and_nothing_else_moves`

**K7. After a restart or a crash, the orders waiting are those of the
last whole command in the journal,** with their prices, quantities and
places in the queue. Orders torn by the crash, one or all that shared a
flush, were never answered and can be sent again under the same keys.
`market`: `a_market_starts_again_from_its_journal_alone`,
`a_crash_at_any_byte_leaves_the_orders_of_the_last_whole_command` ·
`laicai`: `orders_wait_through_a_restart_and_trade_after_it`,
`a_journal_cut_short_loses_only_the_order_that_was_never_answered`,
`a_crash_in_a_shared_flush_leaves_none_of_its_orders`,
`a_journal_is_one_venues_and_stays_untouched_by_another`

**K8. The same orders into the same venue write the same commands to its
journal, in the same sequence, chained to the same digest.** An order's
number is the book's own count of what it has done, and no clock is read.
Orders that were waiting together may share a flush, and the journal marks
which did: that mark is all that may differ between two runs, and nothing
is read from it but what a crash left whole.
`laicai`: `the_same_orders_write_the_same_commands_however_they_are_sent`,
`the_journal_passes_the_checker_and_holds_the_same_state`

**K9. A file says one thing.** A venue file or a line of orders with a
field laicai does not know, a field named twice, a price that is not an
amount written as text, or a date before the venue opened is refused
where it stands, and nothing after it runs.
`laicai`: `a_venue_file_with_a_mistake_in_it_opens_nothing`,
`a_line_that_cannot_be_read_stops_the_run_and_keeps_what_came_before`,
`a_venue_where_nobody_brings_anything_is_not_opened`,
`nothing_is_dated_before_the_venue_opened`

**K10. Who does the work changes nothing.** Several instruments may be
worked by any number of threads. Each instrument's orders are taken in
the sequence they came, one at a time, and leave the answers, the commands
in the journal and the book they would have left had it been open alone. Answers are
given in the sequence of the lines. A line that cannot be read stops
every instrument there. If a journal fails the run ends with that round:
the other instruments' orders in it have happened and are answered, and
the failed one's say they were not. Two venues for one instrument are not
opened together.
`market`: `every_desk_does_its_own_asks_in_their_sequence_whoever_works`,
`a_market_on_a_floor_is_the_market_it_is_alone`,
`a_desk_that_panics_is_not_passed_over` ·
`laicai`:
`several_instruments_on_any_number_of_threads_are_each_the_market_they_are_alone`,
`an_order_is_answered_without_waiting_for_the_next`,
`a_bad_line_stops_every_desk_there_and_nothing_after_it_runs`,
`a_journal_that_fails_ends_the_run_and_takes_no_answer_from_the_others`,
`venues_that_could_be_taken_for_each_other_are_not_opened_together`

## Training grounds

`laicai gym` has agents trade among the orders of a recorded day. The
order book is the market's own; the money is in a book of each game's.
The simulator does not drive it. These are held by random days with
random agents, by a server killed in the middle, and in Python by a
made-up day.

**T1. A game nobody plays in is the recording.** Every size at every price
is what the source said it was at that moment, and size that went is a
trade only where the source says somebody traded. A source can report a
trade before it reports that better-priced orders have gone. In a game
that trade meets those orders first, as any order would, at their better
price; `gym build` says how much was traded that way.
`market`: `a_game_nobody_plays_in_is_the_record`,
`a_rebuilt_day_shows_the_sizes_its_source_showed`,
`a_drop_is_a_trade_only_where_the_source_says_so`,
`of_orders_alike_the_newest_is_the_one_that_went`,
`a_recorded_order_meets_as_many_as_it_met`,
`what_is_left_of_a_recorded_order_that_met_very_many_still_waits`,
`rows_that_make_no_sense_are_refused_or_counted`

**T2. An agent's order waits its turn.** What waited at its price before
it trades first, its place is kept for as long as it is left where it is,
and an order that moves goes to the back. What an agent is told waits
ahead of it is what waits ahead of it.
`market`: `an_agent_waits_its_turn_and_is_told_how_long`,
`an_order_left_where_it_is_keeps_its_place_and_one_that_moves_loses_it`,
`prices_are_counted_from_the_best_of_the_others`,
`an_agent_that_moves_up_does_not_meet_its_own_order`,
`an_agents_two_orders_give_way_to_each_other_alike`,
`when_an_agent_was_met_first_the_order_it_stood_before_still_goes`

**T3. A score is money in the book.** Every trade of an agent and every fee
is a booking, nothing is made or lost over a game, and at its end what an
agent holds is traded to its goal in the same order book, at what that
costs. What could not be traded counts as the worst it could cost. How far
an agent may go is for the rules to say, however much it has lost.
`market`: `whatever_agents_do_the_books_add_up_and_it_can_be_played_again`,
`a_taker_pays_the_price_and_the_fee_and_both_are_in_the_book`,
`a_flat_fee_is_a_part_of_what_is_paid_and_a_maker_can_owe_one`,
`at_the_end_everything_is_closed_in_the_book_and_the_score_is_cash`,
`what_could_not_be_bought_costs_the_most_there_is`,
`an_agent_holds_no_more_than_the_rules_let_it`,
`an_agent_that_has_lost_money_may_still_go_as_far_as_the_rules_say`

**T4. The same day, rules, seed and moves are the same game,** to the
digest of its book, on any number of threads and next to any other games.
`market`: `whatever_agents_do_the_books_add_up_and_it_can_be_played_again`,
`threads_change_nothing`, `who_moves_first_is_decided_by_the_seed`

**T5. A record brings a server back to where it was killed,** and is enough
to say how its games ended. Only a last request that was cut short is
dropped. A record of other rules or another day, one in which anything was
changed, and a file that is no record are refused and left as they are. If
two servers are given one record, the first that writes goes on and the
other ends; if both write in the same instant both end, and the record is
refused as damaged from then on.
`laicai`: `a_server_stopped_in_the_middle_goes_on_from_its_record`,
`a_record_belongs_to_its_rules_and_its_days`,
`of_two_servers_with_one_record_only_one_goes_on`

**T6. A step moves all games or none, and a start starts all or none.** A
request that makes no sense is answered with the reason and changes
nothing.
`market`: `a_hall_moves_all_its_games_or_none`,
`a_game_that_cannot_be_is_not_opened`,
`a_day_that_makes_no_sense_is_none`,
`a_days_file_is_the_day_and_a_damaged_one_is_none` · `laicai`:
`a_request_that_makes_no_sense_is_answered_and_changes_nothing`,
`a_flag_or_a_file_that_makes_no_sense_starts_nothing`

**T7. Nothing an agent sees knows what comes later,** and an agent's score
does not depend on who else is scored. These two, and that the rewards of
a game add up to its score, are held by the Python tests, which
`make gym` runs and `make verify` does not.
`extensions/gym`: `test_nothing_that_is_seen_knows_what_comes_later`,
`test_an_agents_score_does_not_depend_on_who_else_is_scored`,
`test_the_rewards_of_a_game_add_up_to_its_worth`

**T8. What another choice would have ended with is asked in the very
game.** At a moment of a game a rule plays, each choice is tried from that
moment with the rule playing on, and what is reported for it is the end of
exactly that game less the end of the rule's own; for the rule's own
choice that is zero. An agent taught from it plays as its rule wherever
no choice is said to be worth the margin more, and is replaced by its rule
if it was not surely better on the days it was judged on.
`extensions/gym`: `test_what_a_choice_gains_is_asked_in_the_very_same_game`,
`test_what_was_asked_is_what_playing_it_out_by_hand_ends_with`,
`test_asking_starts_no_games_but_those_it_asks_about`,
`test_the_agent_leaves_its_rule_only_for_a_choice_worth_the_margin`,
`test_an_agent_that_did_not_surely_gain_gives_way_to_its_rule`

**T9. A price from outside the market is shown as it was heard.** A day
can carry another venue's price. An agent sees the last one heard before
now, what it was a second ago and what it was when the market opened, the
same whether the game began earlier or just now, and hearing it moves no
order and no money. A day that carries none shows zeros there. In the slow market's task a choice reaches the book as many steps
later as the venue held an order, and a taking order whose price has gone
by then is not sent.
`market`: `an_agent_sees_the_outside_price_now_a_second_ago_and_at_the_opening`,
`a_day_that_hears_nothing_shows_zeros_and_is_the_day_it_was`,
`what_was_heard_is_in_the_days_file_and_comes_from_its_rows` · `laicai`:
`a_price_from_outside_goes_from_the_rows_to_what_an_agent_sees` ·
`extensions/gym`:
`test_a_choice_reaches_the_book_as_many_steps_later_as_the_venue_holds_it`,
`test_a_taking_order_whose_price_is_gone_is_not_sent`,
`test_the_rule_takes_the_side_the_outside_price_moved_to_once`,
`test_what_is_seen_of_the_outside_price_is_what_had_been_heard`

## A slow market

`laicai lag` asks of recorded days whether orders sent when one market
moved would have caught another before it answered. It sends nothing. The
simulator does not drive it; days written by hand do, and a second program
in Python (`scripts/lag/judge.py`) sent the same orders and ended with the
same money to the cent on 41 recorded days.

**Q1. An order knows only what had arrived.** Its price and size are the
last quote the machine had heard, also where the venue had already changed
it, and cutting off everything after an order was sent changes nothing in
it. A feed that had been silent for five seconds is not a price.
`market`: `what_is_sent_depends_on_nothing_that_came_later`,
`nothing_is_sent_late_in_a_round_or_far_from_even`,
`an_order_is_for_what_was_shown_and_no_more`,
`a_feed_that_went_silent_is_not_a_price`

**Q2. It buys what stood when it was matched, or nothing.** Never at a
worse price than it was sent for, never more than was offered, and with
the venue's fee paid. An order that bought nothing still counts as one.
`market`: `an_order_buys_only_what_still_stood_when_it_was_matched`,
`a_move_down_buys_the_other_share`;
`laicai`: `a_window_is_caught_by_who_is_in_time_and_by_nobody_else`

**Q3. A match that comes back moves no balance.** Its money was reserved
and is free again. The book and the list of orders tell one story, and a
round nobody saw the end of is neither won nor lost.
`market`: `a_match_that_comes_back_moves_no_balance`,
`half_the_winners_coming_back_is_every_second_one`,
`matches_due_back_are_carried_from_day_to_day`,
`the_book_and_the_orders_tell_one_story`,
`a_round_nobody_saw_the_end_of_is_neither_won_nor_lost`;
`laicai`: `matches_that_come_back_can_undo_a_window`

**Q4. Luck is counted in days.** A thousand orders on one day are one
observation, and a day given twice is refused. "Caught" is printed only if
the gain is unlikely to be luck both by the later quotes and by how the
rounds ended, the book ended with more money than it began with, and the
same orders a minute late show no gain. Every delay asked about shares the
one allowance for luck.
`market`: `luck_is_counted_in_days_and_not_in_orders`;
`laicai`: `a_window_is_caught_by_who_is_in_time_and_by_nobody_else`,
`a_gain_a_share_that_lost_money_is_not_caught`,
`a_day_counts_once_and_every_delay_asked_about_is_paid_for`

**Q5. A tape that cannot have happened is refused,** at the line or the
event where it goes wrong, and nothing is printed as a result: a feed that
runs backwards, a quote heard before it was so, a price that is none. An
account that has lost the ten million dollars it began with stops there and
says when.
`market`: `a_tape_that_cannot_have_happened_is_refused`,
`an_account_that_lost_everything_stops_and_says_when`;
`laicai`: `a_tape_with_a_mistake_in_it_is_refused_where_it_stands`

## A strategy's account

`laicai replay` keeps the account of a strategy through recorded days. It
sends nothing. The simulator does not drive it; days written by hand and at
random do, and a program in Python with floating point
(`scripts/strategies/rules.py`) agrees with it within 0.21% of the account on
every one of 1,454 recorded days.

**S1. Every gain and loss is a booking.** What the account has is what it
began with and what the venue and the fees gave or took, to the millionth
of a dollar. Its commands, written to a journal, give the same book again.
`market`: `nothing_is_made_up_and_nothing_is_foreseen`,
`every_dollar_is_a_booking_and_the_margin_is_held`;
`laicai`: `its_journal_is_a_book_like_any_other_and_is_not_written_over`

**S2. An account that cannot hold its margin is closed, and stays closed.**
The margin is a reservation, and it is the book that has no room for it. No
balance goes below nothing, and no later day brings the money back. What was
lost beyond what the account had is in no booking, and is said: `unpaid`.
`market`: `an_account_that_lost_everything_does_not_come_back`,
`the_book_has_the_last_word_on_the_margin`,
`trading_does_not_get_round_the_margin_of_what_was_held`,
`the_worst_moment_counts_only_if_asked_for`,
`an_account_closed_at_the_worst_moment_pays_its_fee_there`;
`laicai`: `it_says_whether_the_account_lived`

**S3. What is wanted at a close earns from the next day.** No day depends on
a later one. What is held of a contract that stopped trading is given up at
its last price.
`market`: `what_is_wanted_at_a_close_earns_from_the_next_day`,
`nothing_is_made_up_and_nothing_is_foreseen`,
`a_contract_that_ended_is_given_up_at_its_last_price`

**S4. A day that cannot have happened is refused,** where it goes wrong, and
the account is as it was: a date out of turn, a close outside the day's
range, a price a thousand times yesterday's while it is held, more money than
a trillion dollars.
`market`: `a_day_that_cannot_have_happened_changes_nothing`,
`a_refused_day_takes_nothing_out_of_the_account`,
`an_account_worth_more_than_there_is_is_refused_and_not_made_up`;
`laicai`: `a_tape_that_is_none_is_refused_where_it_goes_wrong`

## Debts around loops

`laicai net` keeps who owes whom among the parties of a circle and
cancels debts that run in loops. The simulator does not drive it yet, so
none of these is starred; they are held by random circles, by a search
that tries every amount, and by a journal cut where a crash would cut it.

**C1. A clearing is fair.** Nobody's net position moves, except by the
cash they bring or are paid. No debt is cancelled beyond its amount, and
no cash is taken beyond what was offered.
`gate`: `clearing_any_circle_moves_nobody`,
`an_answer_that_was_touched_is_not_believed`,
`cash_goes_in_at_one_end_and_out_at_the_other` ·
`laicai`: `cash_is_taken_up_to_what_was_offered`

**C2. A clearing cancels the most there is to cancel, with the least cash
that does it, and carries the proof.** The proof is a level for every
party. A checker reads it in one pass over the debts, sharing with the
search only the test that the question makes sense, once when a clearing is proposed and again when it is
approved, and refuses a clearing whose proof does not hold.
`gate`: `nothing_better_can_be_found_by_trying_everything`,
`a_false_proof_is_not_believed`,
`no_proof_at_all_makes_a_worse_answer_believed`,
`an_answer_of_another_shape_or_to_no_question_is_refused`,
`a_proposal_that_was_tampered_with_is_not_approved`

**C3. A clearing is booked in chains that are each whole or not at all
and each fair, and once.** A clearing that fits one linked chain is one.
A longer one is split into whole loops, and its chains are filled with
those: after every chain nobody is worth more or less than before, and
both sides of everybody are even. The chains together cancel and pay what
was approved and nothing else, and a chain is built only on the debts the
chains before it left. The book itself refuses a chain that sets a party
off for more than was settled. One that sets it off for less leaves an
account uneven; that is looked for on a copy of the book, after every
chain, before anything is written, and at every start.
`gate`: `a_set_off_too_large_is_refused_and_a_missing_one_is_seen`,
`no_clearing_is_booked_twice`,
`the_longest_chain_fits_the_journal_and_a_longer_clearing_is_two`,
`a_debt_on_two_loops_is_cancelled_a_chain_at_a_time`,
`a_clearing_in_parts_is_the_clearing_and_every_part_is_fair`,
`a_part_is_as_full_as_whole_loops_make_it`,
`what_moves_somebody_is_not_split`

**C4. An open debt is one open reservation in the book, and nothing else is
asked what is owed.** A proposal in the archive says what was owed when it
was made. A file of debts is taken in whole or not at all, also if the
machine dies halfway. What a clearing leaves of a debt keeps its number and
its date. A debt's number is used once.
`gate`: `a_clearing_is_booked_whole_and_the_rest_stays_owed`,
`a_debt_has_one_number_and_one_story`,
`a_reservation_that_is_no_debt_is_noticed` ·
`laicai`: `a_file_of_debts_is_taken_whole_and_once`,
`a_file_of_debts_cut_short_by_a_crash_is_not_taken`

**C5. A person approves a clearing, and not one they proposed.** They
approve it for the debts it was worked out from: if any debt has changed
since, it has to be proposed again.
`gate`: `an_agent_proposes_and_a_person_approves`,
`a_proposal_is_for_the_debts_it_was_made_of` ·
`laicai`: `only_a_person_approves_and_only_with_a_good_token`,
`a_person_does_not_approve_their_own_proposal`,
`an_outdated_or_decided_proposal_is_not_booked`

**C6. An approval is on the signed log before its clearing is in the
journal, and is carried out after a crash.** If the journal has none or
only some of an approved clearing's chains, the next run books the others
before it does anything else. A journal with a clearing that the log has
no approval of is refused.
`wire`: `a_record_is_of_one_circle_and_goes_with_one_book`,
`a_book_with_more_in_it_than_a_circle_is_not_taken` ·
`laicai`: `a_run_that_died_after_the_approval_is_finished_by_the_next`,
`a_clearing_too_long_for_one_chain_is_booked_in_several_and_finished_after_a_crash`,
`a_journal_and_an_archive_that_do_not_belong_together_are_refused`,
`an_edited_archive_is_refused`

**C7. Every party a clearing touches gets a statement of its own debts,
with a receipt.** The statement says which debts got smaller and what the
party is worth in the circle before and after. The notary's key is enough
to check the receipt, and it shows nothing of what others owe but how many
entries the log has.
`wire`: `a_statement_has_the_receipt_of_its_own_entry_before_and_after_a_restart` ·
`laicai`: `a_statement_has_a_receipt_from_the_notary`,
`debts_from_a_file_are_cleared_when_a_person_says_so`

**C8. Closing out a party touches only what it owes and is owed.** Between
it and each other party the smaller of the two sums is set off, which leaves
each pair owing one way at most, and no debt between two others changes. It
is proposed, proved, approved and booked as any clearing is. In a party's
statement of a close-out, what it is worth before and after counts only the
debts between it and the party that is closed out.
`gate`: `closing_out_a_party_sets_off_what_two_owe_each_other_and_touches_nobody_else`,
`after_a_close_out_each_pair_owes_one_way` ·
`laicai`: `a_party_that_fails_is_closed_out_against_each_of_the_others`

**C9. Asked for the oldest debts first, a clearing still cancels the most,**
and of all the clearings that do, no other cancels debts that are older on
the whole. The proof covers that too, is checked before anything is approved,
and is the same after a restart.
`gate`: `no_other_way_to_cancel_the_most_cancels_older_debts`,
`the_older_of_two_loops_goes_and_a_worse_choice_is_not_believed` ·
`laicai`: `the_oldest_debts_go_first_when_that_is_asked_for_and_still_do_after_a_restart`

**C10. Settling everything that is open leaves everybody where their debts
would have,** in at most one payment fewer than there are parties. Up to a
number of parties the plan has the fewest payments there can be, and beyond
it the answer says how few there might be.
`gate`: `nobody_settles_with_fewer_payments`,
`what_does_not_add_up_is_not_settled_and_many_have_a_bound`,
`the_largest_amounts_are_settled_and_larger_ones_refused` · `laicai`:
`what_is_open_is_settled_in_few_payments_and_a_failure_is_followed`,
`more_than_one_payment_can_be_of_is_not_called_settled`

**C11. Whoever is said to fail with somebody else does.** Given who cannot pay,
what everybody has on top of just enough to pay while all others do, each party named as failing
cannot pay in full whatever the others do. Where rounding hides whether more
do, the answer says that more may. It moves nothing in the book.
`gate`: `whoever_is_said_to_fail_does_and_nobody_else`,
`a_failure_goes_as_far_as_the_money_was_only_passing_through`,
`what_rounding_hides_is_said` · `laicai`:
`what_is_open_is_settled_in_few_payments_and_a_failure_is_followed`

## A payment house

`laicai pay` keeps money for its parties and moves it between them. The
simulator runs one beside the office, from files of orders as the command
does. It adds up what everybody has from the answers alone, holds the house to
a twin that never crashes, tears and damages its journal, and slips orders
into the file that nobody gave. What it cannot see is held by random
histories, by a search that tries every answer, and by a journal cut at every
byte.

**H1. A payment is final or it waits.** It is made with money that is there
and nothing undoes it: not the end of the day, not the failure of a party.
Nobody's money goes below nothing.\*
`gate`: `a_payment_there_is_money_for_settles_at_once_and_for_good`,
`a_payment_there_is_no_money_for_waits_and_settles_when_there_is`,
`a_day_that_closes_lets_go_of_what_waits_and_undoes_nothing`,
`a_suspended_party_neither_pays_nor_is_paid_and_what_settled_stays`

**H2. Nothing waits that could settle.** After every order, no set of the
waiting payments could settle together with the money there is, in the
sequence and within the limits their payers have set. Every release is
proved to be the greatest before it is booked, and an answer that could go
further is refused.\*
`gate`: `whatever_happens_nothing_waits_that_could_settle`,
`nothing_that_works_goes_further_down_any_queue`,
`a_changed_proof_never_passes_a_wrong_answer`,
`an_answer_that_could_go_further_or_cannot_be_done_is_seen_for_it`,
`an_answer_that_goes_over_a_limit_is_seen_for_it`,
`payments_that_wait_for_each_other_settle_together_with_no_money`

**H3. Both halves of a trade settle in one instant, or neither does.**
`gate`: `both_halves_of_a_trade_settle_in_one_instant_or_neither_does`,
`both_halves_of_a_trade_settle_or_neither`

**H4. A payer's word is kept.** Payments of one priority go in the sequence
they were given. Money kept back is used for urgent ones only. No more goes
to another party, or to all, than the limit allows over what came back;
trades are not counted, because each brings its own price back. A payment
does not settle before its time and does not wait past it, and when the clock
jumps, whatever was to happen on the way happens in its turn.
`gate`: `nobody_overtakes_unless_the_payer_says_so`,
`a_small_payment_does_not_pass_a_large_one_before_it`,
`money_kept_back_is_there_for_what_is_urgent`,
`a_limit_holds_payments_until_enough_comes_back_or_a_day_begins`,
`a_payment_settles_from_its_time_and_is_let_go_at_its_time`,
`time_goes_through_what_was_to_happen_on_the_way`,
`days_that_pass_at_once_each_have_their_limit`

**H5. If everybody brings what the house asks for, everything settles** but
what it said is held for another reason, such as a time that has not come.
`gate`: `if_everybody_brings_what_the_house_asks_for_everything_settles`,
`what_the_house_asks_for_is_enough`,
`what_is_needed_leaves_out_nothing_that_waits_for_its_time`,
`what_is_needed_may_be_more_than_one_payment_could_bring`

**H6. The journal is the house.** A run that died at any byte goes on where
it stopped. The same lines write the same journal. The file of orders that was
done last does nothing when it is given again: the house goes on after the
last line it wrote down as done. If other orders came since, and one of the
lines may do more a second time because it has no key or was refused, it asks
instead. Where orders are signed, only a line that was refused without being
heard, for its signature or its number, may do something the next time. A
payment given again under its key is one payment, whatever file it is in. A book that does not hold this house is
refused untouched.\*
`gate`: `a_crash_at_any_byte_leaves_a_house_that_can_go_on`,
`a_payment_given_twice_is_one_payment`,
`a_book_that_does_not_hold_a_house_is_seen_for_what_it_is` ·
`laicai`: `the_same_lines_write_the_same_journal_and_cut_into_runs_the_same_balances`,
`a_journal_cut_anywhere_goes_on_when_the_file_is_given_again`,
`a_file_of_orders_given_again_does_nothing_again`,
`a_file_given_again_after_other_orders_is_asked_about`,
`an_order_that_was_refused_is_not_done_later_unasked`,
`a_file_done_over_that_breaks_off_is_asked_about`,
`a_file_that_begins_like_the_last_one_is_not_taken_for_it`,
`a_file_that_a_crash_broke_off_is_asked_about_after_other_orders`,
`an_order_that_broke_off_counts_as_one_that_came_since`,
`an_answer_nobody_heard_is_given_again`,
`a_run_that_broke_off_while_doing_a_file_over_is_named`,
`what_was_said_without_a_key_can_be_seen`,
`orders_through_a_pipe_are_all_done`,
`a_file_with_a_mistake_in_it_goes_on_from_there_once_it_is_mended`,
`a_journal_is_one_houses_and_stays_untouched_by_another`

**H7. Everybody can check that the total has their balance in it.** The
notary signs one total for each asset. Each party's proof leads from its
balance to it, and a proof with anything changed fails. A total names its
moment, down to how much was done within the second, so there is never more
than one for a moment. Two parties cannot
be shown one amount as if it were each of theirs. That the money is there is
not in the proof.\*
`seal`: `everybody_in_a_total_can_check_that_they_are`,
`a_node_does_not_let_two_parties_share_one_amount`,
`a_proof_with_anything_changed_is_not_believed`,
`another_notary_or_another_hour_is_not_believed` ·
`laicai`: `everybody_can_check_that_their_balance_is_in_the_total`

**H8. The day's figures are read from the book,** and a plan is what the
same payments do in a house that brings less or more: with the least money
all of them settle, with the most none waits. A plan is about money only. A
payment is given when its time comes and is not let go, and both halves of a
trade are given when the second is. A half without the other is refused, and
so is a time that goes back.
`gate`: `a_days_figures_say_what_it_took_and_what_it_could_have_taken`,
`a_day_goes_through_on_the_least_money_and_waits_for_none_on_the_most` ·
`laicai`: `a_plan_says_how_much_money_a_day_takes`,
`a_plan_is_of_money_and_not_of_time`

**H9. Where orders are signed, nothing is done that its giver did not sign,
and nothing twice in one journal.** An order names its house, the day the house
opened, its signer and the signer's number, and is signed as the text it is.
Changed anywhere, meant for another house, given by somebody whose it is not to
give, or with a number that is past or absurdly far ahead, it leaves nothing in
the journal. If it still reads as a signed order the day goes on; if not, the
run stops there. An order that a crash broke off can be given once more, until
another comes.\*
`laicai`: `an_order_that_is_not_as_it_was_signed_does_nothing`,
`nobody_gives_an_order_that_is_anothers_to_give`,
`a_signed_order_that_was_refused_is_not_done_by_whoever_kept_it`,
`a_signed_order_that_is_in_a_file_twice_is_done_once`,
`a_signed_order_that_was_refused_for_an_old_key_is_done_when_its_file_comes_again`,
`an_order_that_broke_off_is_not_lost_to_a_line_that_has_become_good`,
`the_answer_to_an_order_that_broke_off_comes_before_a_line_that_stops_the_run`,
`no_number_is_so_high_that_its_signer_can_give_no_other_order`,
`an_order_that_broke_off_is_done_once_more_and_only_until_another_comes`,
`a_signed_day_that_crashed_anywhere_goes_on_with_the_same_file`,
`a_signed_day_goes_like_the_same_day_unsigned_and_only_once`,
`a_signed_order_nobody_can_read_does_not_stop_the_day`,
`a_house_has_a_key_for_everybody_or_for_nobody`,
`orders_are_signed_all_or_none_and_only_ones_the_house_would_take`,
`a_plan_reads_signed_orders_and_believes_no_others`

## Determinism

**X1. A seed is a complete description of a run.**
`sim`: `a_seed_replays_exactly`
