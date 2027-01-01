# Agents and people

Who may ask, who may decide, what is kept from whom, and other vendors' servers. [All areas](../INVARIANTS.md).

## People and agents

**P1. Agents propose; only people post.**\* An agent's capability is
not heard where decisions are made, and a reviewer's opens no tool.

<details><summary>3 tests</summary>

`flow`: `agents_propose_but_never_post`,
`a_reviewers_grant_opens_no_tool_and_an_agents_reviews_nothing` · `gate`:
`a_routine_dividend_reserves_then_posts_after_a_second_pair_of_eyes`

</details>

**P1a. Every decision is on the record with a name:** posted, declined,
or denied by the policy.

<details><summary>1 test</summary>

`wire`: `a_person_decides_at_their_own_door_and_it_goes_on_the_record`

</details>

**P2. Nobody approves their own proposal.**\*

<details><summary>1 test</summary>

`flow`: `a_second_pair_of_eyes_is_required`

</details>

**P3. Untrusted text never posts unreviewed,** and a proposal it shaped
is never routine. A figure that a plan takes from a document counts whether or not the
agent says so; the day and the bank in the list of documents do not. Its reviewer is told whose text it was, the memo, the
document or the server, by a name that a restart does not change, and the
signed log has the same names beside the decision.\*

<details><summary>9 tests</summary>

`flow`: `untrusted_inputs_need_a_reviewer_before_posting`,
`servers_are_named_before_the_texts_an_agent_chose_to_cite`,
`a_policy_can_name_the_vendor_that_shaped_a_proposal` · `gate`:
`untrusted_bookings_need_the_reviewer_to_say_so` · `sim`:
`whose_words_shaped_a_proposal_is_said_so_that_a_restart_does_not_change_it`,
`a_plan_that_keeps_its_document_to_itself_is_found_out`,
`what_a_plan_learned_from_a_reconciled_file_is_marked_as_that`,
`a_reviewer_is_not_buried_in_names` · `wire`:
`a_server_that_an_older_log_does_not_name_is_found_in_its_calls`

</details>

**P4. Doubt reaches a person.** Disagreeing readings, a single reading,
material amounts: all go to review.\*

<details><summary>1 test</summary>

`gate`: `doubt_sends_a_proposal_to_a_person`

</details>

**P4a. Nobody vouches for themselves.**\* A second reading by whoever
made the first is not a second opinion: the proposal goes to review, and
the reviewer is told that both readings are the agent's own.

<details><summary>2 tests</summary>

`gate`: `a_reader_who_agrees_with_themselves_is_one_reader` · `wire`:
`an_agent_cannot_vouch_for_its_own_reading` · `sim`

</details>

**P5. A lapsed reservation never posts.**\*

<details><summary>1 test</summary>

`book`: `an_unresolved_reservation_lapses_on_time` · `sim`

</details>

**P5a. What waited for a person before a restart waits for them after
it,** with the same findings, and can be posted or declined as before.
Money the book holds for a proposal the log cannot account for is shown
too, and can only be let go.\*

<details><summary>3 tests</summary>

`sim`: `what_waited_for_a_person_waits_for_them_after_a_restart`,
`what_the_log_cannot_explain_can_only_be_let_go`, every 200 ticks ·
`laicai`: `what_waits_for_a_person_survives_the_server`

</details>

**P6. A figure the source document contradicts is never reserved.** Where
a proposal cites its place in the document, that place must state the
figure exactly; a field left uncited, or read without confidence, goes to
a person.

<details><summary>2 tests</summary>

`wire`: `a_reading_is_held_against_the_document_it_came_from` · `gate`:
`doubt_sends_a_proposal_to_a_person`

</details>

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

<details><summary>13 tests</summary>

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

</details>

**P7. A page shows nothing its parts would not.** `overview`
asks `nav`, `custody`, `exposure` and `private_assets` as the session
would, each with the grant and the policy deciding; refused one, it is
refused.

<details><summary>1 test</summary>

`sim`: `the_first_screen_is_its_parts_side_by_side_and_no_more_than_them`

</details>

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

<details><summary>38 tests</summary>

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

</details>

**P8a. Shapes are counted, not estimated, and only from what came
before.** For every payment, loops of up to eight payments, spreads and
gatherings are those an exhaustive search of the window finds. The work
for one payment is bounded, and where the bound was met the answer says
so: what it counts is there, and there may be more. A payment dated
before the last one is refused.

<details><summary>12 tests</summary>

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

</details>

**P9. A reviewer is told when a payment touches an account the office
watches, and an agent is not.** The office file may list accounts that a
court froze or a bank warned of. If a call or a fee that waits would go to
one, or can be made of money that came from one, the reviewers are shown which, and
the most of this payment that can have come from there. That figure is no
smaller than the truth: whatever is not known, such as the hour of a line or
which of two others paid it, is taken so that it is larger. Money that came
in another currency is named with its sum, and not how much of this
payment it can be.

<details><summary>7 tests</summary>

`sim`: `a_reviewer_sees_how_much_can_have_come_from_a_watched_account`,
`money_that_was_spent_cannot_have_come_from_a_watched_account`,
`a_payment_to_a_watched_account_is_pointed_out`,
`a_transfer_between_the_client_s_banks_hides_no_watched_money`,
`a_watched_name_is_found_in_whatever_else_the_line_says`,
`watched_money_in_another_currency_is_said_to_have_come`,
`the_other_account_of_a_holding_is_not_the_one_that_is_paid`

</details>

**P10. A reviewer sees whose account a notice says it is, beside the name on
file,** and whether the two are the same, close or different. A name with
anything after it is not the same name. A notice that names no holder says
nothing, and nothing is made of that.

<details><summary>5 tests</summary>

`wire`: `a_holder_is_found_by_the_word_before_the_name`,
`what_goes_on_after_the_right_name_is_not_the_right_name` · `lens`:
`a_name_is_the_same_however_a_bank_writes_it`,
`a_slip_is_counted_and_more_than_two_are_another_name` · `sim`:
`a_reviewer_sees_whether_the_holder_of_the_account_is_the_holding`

</details>

**P11. A call that may have been paid already says so to whoever approves
it.** The reviewers are shown every payment of the same amount to the same
payee, whether a statement has it, the queue paid it, it waits as well or the
office file has it as called before it opened, and on whatever day: when a call is due is the agent's word. The payee is the same
if it is the same holding, by the call, by its account or by its name where the
statement says who was paid, also when this notice names another account. A name
that goes on to be another fund's on file is that fund's. The
approval has to say that they looked. A payment of another amount, or whose
payee the books cannot tell to be the same, is not shown, and neither is a
fee: the same fee every month is what a fee is. Two equal fees of one day are
shown by P13.

<details><summary>7 tests</summary>

`sim`: `a_reviewer_sees_that_the_same_amount_went_to_the_same_payee_before`,
`one_call_proposed_twice_is_shown_beside_each_of_the_two`,
`a_call_is_known_again_without_its_notice_and_with_another_account`,
`a_day_the_agent_made_up_hides_no_earlier_payment`,
`a_call_paid_before_the_office_opened_is_known_too`,
`a_payment_to_a_fund_whose_name_goes_on_is_not_one_to_this_fund`,
`a_fee_is_never_a_payment_made_twice`

</details>

**P12. A trial says what the bookings would leave, and leaves nothing.**\* What
`what_if` answers is what `nav` answers once the same bookings are proposed and
approved. It sends the book no command, says of what waits for a person only
that something does, and its figures are not ones a letter may quote. No amount is
too large to be asked about.

<details><summary>10 tests</summary>

`sim`: `what_is_tried_is_what_the_same_bookings_leave_once_approved`,
`a_trial_books_nothing_and_opens_nothing`,
`a_later_event_stands_on_the_earlier_ones_and_a_refusal_ends_it`,
`what_waits_for_a_person_changes_no_trial`,
`a_figure_that_is_not_so_yet_is_no_fact`,
`it_says_what_becomes_of_the_guidelines`,
`it_takes_its_own_grant_and_one_to_sixteen_events`,
`a_capital_call_is_tried_at_the_bank_that_pays_it`,
`no_amount_is_too_large_to_be_asked_about`,
`no_amount_an_agent_can_write_stops_the_server` · every simulator run

</details>

**P13. A reviewer is told what is booked already, and an agent never is.**\*
Beside a proposal the reviewers are shown the client's other bookings, made or
waiting, that came from the same document, and those with the same figures: the
kind of event, the security, the holding or the bank that charged a fee, the day and the cash that moved. The
dividends and distributions of the office file are looked at too. A call is
known by its figures in P11, and here by its document. Nothing is refused for
it. The approval has to say that they looked, and counts for what the queue
last listed to that person, as with P8; what they were shown is logged with the
decision. A proposal that was declined or has lapsed is not shown. A restart
changes none of it, and neither does history on the disk. The agent's answer is
the same either way. At most fifty are listed and the rest are counted. Where
not every booking could be read, `all_bookings_read` is false, and that has to
be looked at too.

<details><summary>17 tests</summary>

`sim`: `a_notice_booked_before_is_shown_to_the_next_reviewer`,
`a_dividend_already_on_the_statement_is_shown_with_its_notice`,
`the_tax_on_a_dividend_is_not_taken_for_a_dividend`,
`a_booking_that_differs_in_the_day_or_the_money_is_not_shown`,
`two_copies_of_a_notice_that_wait_together_are_both_shown`,
`a_call_is_shown_by_its_letter_and_otherwise_as_paid_before`,
`a_notice_whose_proposal_was_declined_is_not_called_booked`,
`a_notice_whose_proposal_lapsed_is_not_called_booked`,
`what_was_booked_before_is_still_known_after_a_restart`,
`what_was_booked_long_ago_is_shown_and_a_book_that_cannot_be_read_says_so`,
`it_is_approved_as_reviewed_and_after_a_look_or_not_at_all`,
`a_copy_proposed_after_the_look_has_the_reviewer_look_again`,
`one_declined_unseen_is_logged_as_not_shown`,
`the_agent_is_told_nothing_of_it`,
`a_long_list_is_cut_and_what_is_left_out_is_counted`,
`a_fee_is_never_a_payment_made_twice`,
`the_log_does_not_hold_a_digest_that_a_guess_can_be_tried_against` · every simulator run

</details>

## Isolation

**I1. Value never crosses cells.**

<details><summary>1 test</summary>

`book`: `never_moves_value_across_cells`

</details>

**I2. An agent sees one client, through the tools its capability names,
until it expires.**

<details><summary>4 tests</summary>

`flow`: `agents_read_their_own_cell_and_no_other`,
`tokens_are_scoped_signed_and_mortal` · `wire`:
`the_listing_is_pinned_and_scoped_to_the_capability`,
`an_expired_capability_stops_working_mid_session`

</details>

**I2a. Agents sharing a server share the books and nothing else.** What
one was told backs no other's claims; two may use the same proposal
number; a consolidated view takes the owned share of what the client
owns and no more.

<details><summary>4 tests</summary>

`wire`: `two_agents_share_the_books_and_nothing_else`,
`a_token_is_checked_once_and_expires_for_everyone`,
`a_capability_is_one_session_however_it_is_spelled`,
`a_consolidated_breakdown_takes_the_owned_share_and_no_more`

</details>

**I2b. A capability can be taken back, and then opens nothing from the
next request on,** in the middle of a session too and however its holder
spells it. What it was tried for is on the record. While the list of what
was taken back cannot be read, nobody is served.

<details><summary>3 tests</summary>

`flow`: `a_token_is_revoked_by_what_it_grants_and_not_by_how_it_is_spelled`
· `sim`: `a_capability_taken_back_ends_the_session_it_is_used_in` ·
`laicai`: `a_capability_is_taken_back_while_the_server_runs`

</details>

**I2c. The server cannot make a capability.** It checks them with a public
key, and does not start in the presence of the seed that signs them.

<details><summary>1 test</summary>

`laicai`: `a_server_checks_capabilities_with_a_key_that_cannot_make_one`

</details>

**I2d. A deployment's own policy cannot lower the floor.** Whatever a
policy file permits, agents never post or open a memo, nobody approves
their own proposal, untrusted text never posts unread, and nobody reaches
a client who is not theirs. `laicai check-policy <file> --prove` proves that
of a file for every name there could be, and fails if it is not so.

<details><summary>4 tests</summary>

`flow`: `a_deployments_own_policy_cannot_lower_the_floor`,
`without_its_rule_in_the_floor_no_promise_holds` · `laicai`:
`an_office_serves_by_its_own_rules`,
`nothing_is_called_proved_without_the_solver`

</details>

**I2e. A company login opens what the deployment's rules say, and only for
a token its provider signed for this server.** The algorithm is the key's
and never the token's choice; issuer and audience match to the byte; a
name that can change hands is not taken for an identity. The provider's
keys are read again when they change, and a session goes on only while its
token still checks out. A token that opens any tool never opens the review
queue.

<details><summary>6 tests</summary>

`flow`: `the_standards_own_examples_are_read_and_nothing_near_them_is`,
`a_token_for_somebody_else_or_another_time_is_no_token`,
`a_company_token_opens_what_the_rules_say_and_no_more`,
`the_token_that_calls_tools_never_reviews`,
`a_rules_file_that_could_mean_more_than_it_says_is_refused` · `laicai`:
`people_and_agents_come_in_by_the_companys_own_login`

</details>

**I3. Memo text never reaches an agent; client identifiers leave only as
pseudonyms.**\*

<details><summary>2 tests</summary>

`flow`: `sealed_memos_open_only_for_their_cell` · `wire`:
`memos_arrive_sealed_and_counterparties_pseudonymised`

</details>

**I3a. That holds for a real office and not only for the demo.** An office
file carries the custodians' statement lines and the notices they sent.
The lines are booked, once, in the order given; memos and notices are
sealed and counterparties pseudonymised as they are read in; and a notice
waits, unbooked, for an agent to propose it by handle.\* What a payer
calls itself withholds nobody's answer.

<details><summary>5 tests</summary>

`sim`: `a_statement_is_booked_and_what_it_says_is_sealed`,
`a_notice_that_came_in_is_read_booked_and_never_shown`,
`lines_added_to_the_statement_are_booked_at_the_next_start`,
`what_a_payer_calls_itself_withholds_nobodys_answer`,
`what_is_wrong_with_a_line_is_named_with_its_place` · `sim`

</details>

**I4. What the gateway reads from a sealed document stays in the
gateway.**\* The agent learns what kind of document it was. The figures
go to the accounting gate by reference, inside a plan, and to no tool
whose answer the agent sees. When a step that was given such figures is
refused, the reason goes to the log and the agent is told only that
there is one. If the gate has something against them the agent hears what, but
no finding with a number in it. While such a proposal waits, it is not told how
much is left of the client's cash either, only whether a proposal fits. Nor can it try
amounts, or what another client's agent asked, against the hashes on its
receipts: what this version logs is filed under a secret salt. Of a bank's file the agent also learns the bank whose
account it names, the day it is of, how many movements it reports and,
from `reconcile`, on which of the book's own lines it differs: never a
figure of the file, nor the name of a security the office does not know.
Of a capital call it learns whether it will take two people, in a fixed
sentence, and never the account the notice names.

<details><summary>12 tests</summary>

`wire`: `a_document_is_read_for_the_agent_and_not_to_it`,
`what_the_gate_has_against_a_sealed_figure_is_not_told_with_the_figure`,
`nothing_an_agent_can_ask_changes_while_a_sealed_amount_waits`,
`a_sealed_figure_cannot_be_guessed_from_the_hashes_of_the_log`,
`when_another_client_asked_something_cannot_be_worked_out_either`,
`a_plan_books_a_notice_the_model_never_saw`,
`what_cannot_be_read_one_way_is_not_read`,
`a_call_that_can_be_read_two_ways_is_not_read` · `sim`:
`a_capital_call_is_booked_from_its_notice_and_not_from_the_agents_reading_of_it`,
`a_call_is_held_to_the_holding_its_notice_names`,
`a_refused_step_does_not_say_what_the_file_said`,
`a_file_is_held_against_the_book_and_only_for_what_it_covers` · `sim`

</details>

**I5. A plan is checked whole before any of it runs,** and each of its steps is
granted, permitted and logged as if it had been called alone. It stops at a
step that is refused, and what it carries between its steps is limited.

<details><summary>3 tests</summary>

`wire`: `a_plan_is_checked_whole_before_any_of_it_runs`,
`a_plan_passes_figures_between_tools_without_the_model_retyping_them`,
`a_plan_carries_no_more_than_an_agent_could_write_out`

</details>

## Other people's servers

**V1. Behind the proxy, an agent sees a tool only as an operator
approved it.** A definition that differs from its pin by a byte, or
has no pin, is not listed, and a call to it never reaches the vendor.

<details><summary>4 tests</summary>

`sim`: `the_agent_is_shown_what_was_approved_and_nothing_that_came_after`,
`a_schema_changed_by_one_character_is_a_different_tool`,
`a_call_is_checked_even_when_the_agent_never_asked_for_the_list` ·
`laicai`: `an_agent_reaches_another_server_through_pins_and_a_log`

</details>

**V2. A proxied answer is on the signed log before the agent has it,**
with a receipt over everything the vendor said.

<details><summary>1 test</summary>

`sim`: `an_answer_arrives_with_a_receipt_over_what_the_vendor_said`

</details>

**V3. Nothing marked sensitive passes the proxy,** in an answer or in an
error, and nothing but tools is passed at all. An error is on the record
like any answer.

<details><summary>4 tests</summary>

`sim`: `what_is_marked_sensitive_does_not_pass`,
`an_error_is_read_for_sensitive_strings_like_any_answer`,
`an_error_is_on_the_record_before_the_agent_has_it`,
`nothing_but_tools_is_passed_on`

</details>

**V4. Behind one server, an agent reaches another vendor's tool only if
its capability says `servers`, and then as the operator's rules have it.** The rules name the clients and agents a
server is for and the tools it may be used for; whatever is not named is
answered as if it did not exist, and is logged. A definition is held
against its pin when a server starts and every minute after.

<details><summary>6 tests</summary>

`sim`: `each_agent_reaches_the_servers_and_tools_its_rules_name`,
`a_definition_that_changed_is_out_of_reach_and_said_so_once`,
`a_capability_reaches_vendors_only_if_it_says_so`,
`a_call_let_go_before_the_tools_changed_can_be_told_from_one_after`,
`a_file_of_servers_that_leaves_something_open_is_refused` · `laicai`:
`several_servers_are_reached_through_one`

</details>

**V5. A call whose rule is `review` goes out only after a person of that
client let it go:** that call, word for word, from that agent, once, within
a day. If the server could not take it and nothing was sent, that once is
not used up.

<details><summary>5 tests</summary>

`sim`: `a_call_that_needs_a_person_goes_once_and_as_they_saw_it`,
`a_declined_call_is_not_sent_and_an_old_release_is_none`,
`a_call_that_was_not_sent_leaves_the_leave_for_it_standing`,
`one_agent_cannot_fill_the_queue_for_the_rest`,
`whatever_the_order_nothing_reaches_a_vendor_that_was_not_let_go`

</details>

**V6. What goes to a vendor is on the signed log before it goes, and what
comes back before the agent has it.** Nothing marked sensitive goes out or
comes in, and a capability taken back meanwhile gets no answer.

<details><summary>3 tests</summary>

`sim`: `the_question_is_on_the_record_before_it_is_sent_and_the_answer_before_it_is_given`,
`what_is_marked_sensitive_goes_neither_out_nor_in`,
`an_answer_for_a_capability_taken_back_meanwhile_is_not_given`

</details>

**V7. A vendor's words count as a stranger's.** Whatever an agent proposes
after hearing from one is marked as shaped by untrusted text, for any
client, under any token and after any restart that has the archive.

<details><summary>2 tests</summary>

`sim`: `a_booking_proposed_after_a_vendor_spoke_says_so`,
`a_restart_does_not_forget_who_heard_a_vendor`

</details>

**V8. A vendor's trouble is the vendor's.** One that is slow, silent or
dead delays nobody but those who called it, and none is handed laicai's
seeds.

<details><summary>5 tests</summary>

`laicai`: `several_servers_are_reached_through_one`,
`a_server_that_says_nothing_is_not_waited_for_for_ever`,
`a_server_that_stops_reading_is_not_waited_for_either`,
`what_a_wrapper_started_ends_with_it`,
`a_server_that_cannot_be_ended_is_not_started_for_ever`

</details>

**V9. A server with `bytes_a_day` is sent no more than that in a day for
one client without a person having read it.** What a person let go does not count. The
count is taken from the signed log and outlives a restart.

<details><summary>2 tests</summary>

`sim`: `a_client_s_words_reach_a_vendor_only_so_fast_before_a_person_reads_them`,
`whatever_the_order_no_day_sends_more_than_its_bytes_unread`

</details>
