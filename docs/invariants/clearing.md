# Clearing and payments

Debts around loops, and a payment house. [All areas](../INVARIANTS.md).

## Debts around loops

`laicai net` keeps who owes whom among the parties of a circle and
cancels debts that run in loops. The simulator does not drive it yet, so
none of these is starred; they are held by random circles, by a search
that tries every amount, and by a journal cut where a crash would cut it.

**C1. A clearing is fair.** Nobody's net position moves, except by the
cash they bring or are paid. No debt is cancelled beyond its amount, and
no cash is taken beyond what was offered.

<details><summary>4 tests</summary>

`gate`: `clearing_any_circle_moves_nobody`,
`an_answer_that_was_touched_is_not_believed`,
`cash_goes_in_at_one_end_and_out_at_the_other` ·
`laicai`: `cash_is_taken_up_to_what_was_offered`

</details>

**C2. A clearing cancels the most there is to cancel, with the least cash
that does it, and carries the proof.** The proof is a level for every
party. A checker reads it in one pass over the debts, sharing with the
search only the test that the question makes sense, once when a clearing is proposed and again when it is
approved, and refuses a clearing whose proof does not hold.

<details><summary>5 tests</summary>

`gate`: `nothing_better_can_be_found_by_trying_everything`,
`a_false_proof_is_not_believed`,
`no_proof_at_all_makes_a_worse_answer_believed`,
`an_answer_of_another_shape_or_to_no_question_is_refused`,
`a_proposal_that_was_tampered_with_is_not_approved`

</details>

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

<details><summary>7 tests</summary>

`gate`: `a_set_off_too_large_is_refused_and_a_missing_one_is_seen`,
`no_clearing_is_booked_twice`,
`the_longest_chain_fits_the_journal_and_a_longer_clearing_is_two`,
`a_debt_on_two_loops_is_cancelled_a_chain_at_a_time`,
`a_clearing_in_parts_is_the_clearing_and_every_part_is_fair`,
`a_part_is_as_full_as_whole_loops_make_it`,
`what_moves_somebody_is_not_split`

</details>

**C4. An open debt is one open reservation in the book, and nothing else is
asked what is owed.** A proposal in the archive says what was owed when it
was made. A file of debts is taken in whole or not at all, also if the
machine dies halfway. What a clearing leaves of a debt keeps its number and
its date. A debt's number is used once.

<details><summary>5 tests</summary>

`gate`: `a_clearing_is_booked_whole_and_the_rest_stays_owed`,
`a_debt_has_one_number_and_one_story`,
`a_reservation_that_is_no_debt_is_noticed` ·
`laicai`: `a_file_of_debts_is_taken_whole_and_once`,
`a_file_of_debts_cut_short_by_a_crash_is_not_taken`

</details>

**C5. A person approves a clearing, and not one they proposed.** They
approve it for the debts it was worked out from: if any debt has changed
since, it has to be proposed again.

<details><summary>5 tests</summary>

`gate`: `an_agent_proposes_and_a_person_approves`,
`a_proposal_is_for_the_debts_it_was_made_of` ·
`laicai`: `only_a_person_approves_and_only_with_a_good_token`,
`a_person_does_not_approve_their_own_proposal`,
`an_outdated_or_decided_proposal_is_not_booked`

</details>

**C6. An approval is on the signed log before its clearing is in the
journal, and is carried out after a crash.** If the journal has none or
only some of an approved clearing's chains, the next run books the others
before it does anything else. A journal with a clearing that the log has
no approval of is refused.

<details><summary>6 tests</summary>

`wire`: `a_record_is_of_one_circle_and_goes_with_one_book`,
`a_book_with_more_in_it_than_a_circle_is_not_taken` ·
`laicai`: `a_run_that_died_after_the_approval_is_finished_by_the_next`,
`a_clearing_too_long_for_one_chain_is_booked_in_several_and_finished_after_a_crash`,
`a_journal_and_an_archive_that_do_not_belong_together_are_refused`,
`an_edited_archive_is_refused`

</details>

**C7. Every party a clearing touches gets a statement of its own debts,
with a receipt.** The statement says which debts got smaller and what the
party is worth in the circle before and after. The notary's key is enough
to check the receipt, and it shows nothing of what others owe but how many
entries the log has.

<details><summary>3 tests</summary>

`wire`: `a_statement_has_the_receipt_of_its_own_entry_before_and_after_a_restart` ·
`laicai`: `a_statement_has_a_receipt_from_the_notary`,
`debts_from_a_file_are_cleared_when_a_person_says_so`

</details>

**C8. Closing out a party touches only what it owes and is owed.** Between
it and each other party the smaller of the two sums is set off, which leaves
each pair owing one way at most, and no debt between two others changes. It
is proposed, proved, approved and booked as any clearing is. In a party's
statement of a close-out, what it is worth before and after counts only the
debts between it and the party that is closed out.

<details><summary>3 tests</summary>

`gate`: `closing_out_a_party_sets_off_what_two_owe_each_other_and_touches_nobody_else`,
`after_a_close_out_each_pair_owes_one_way` ·
`laicai`: `a_party_that_fails_is_closed_out_against_each_of_the_others`

</details>

**C9. Asked for the oldest debts first, a clearing still cancels the most,**
and of all the clearings that do, no other cancels debts that are older on
the whole. The proof covers that too, is checked before anything is approved,
and is the same after a restart.

<details><summary>3 tests</summary>

`gate`: `no_other_way_to_cancel_the_most_cancels_older_debts`,
`the_older_of_two_loops_goes_and_a_worse_choice_is_not_believed` ·
`laicai`: `the_oldest_debts_go_first_when_that_is_asked_for_and_still_do_after_a_restart`

</details>

**C10. Settling everything that is open leaves everybody where their debts
would have,** in at most one payment fewer than there are parties. Up to a
number of parties the plan has the fewest payments there can be, and beyond
it the answer says how few there might be.

<details><summary>5 tests</summary>

`gate`: `nobody_settles_with_fewer_payments`,
`what_does_not_add_up_is_not_settled_and_many_have_a_bound`,
`the_largest_amounts_are_settled_and_larger_ones_refused` · `laicai`:
`what_is_open_is_settled_in_few_payments_and_a_failure_is_followed`,
`more_than_one_payment_can_be_of_is_not_called_settled`

</details>

**C11. Whoever is said to fail with somebody else does.** Given who cannot pay,
what everybody has on top of just enough to pay while all others do, each party named as failing
cannot pay in full whatever the others do. Where rounding hides whether more
do, the answer says that more may. It moves nothing in the book.

<details><summary>4 tests</summary>

`gate`: `whoever_is_said_to_fail_does_and_nobody_else`,
`a_failure_goes_as_far_as_the_money_was_only_passing_through`,
`what_rounding_hides_is_said` · `laicai`:
`what_is_open_is_settled_in_few_payments_and_a_failure_is_followed`

</details>

**C12. No other way to lend a sum to a circle cancels more, and the first cent
goes exactly as far as it is said to.** What is lent is all used. Asking moves
no money. Like every other `net`, it gives parties that are new their accounts in the journal.

<details><summary>5 tests</summary>

`gate`: `the_first_cent_goes_as_far_as_it_is_said_to`,
`a_cent_cancels_every_debt_it_passes`,
`no_other_way_to_lend_a_sum_cancels_more` ·
`laicai`: `it_says_whose_cash_would_cancel_how_much_and_books_nothing`,
`a_sum_is_lent_where_it_cancels_the_most`

</details>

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

<details><summary>4 tests</summary>

`gate`: `a_payment_there_is_money_for_settles_at_once_and_for_good`,
`a_payment_there_is_no_money_for_waits_and_settles_when_there_is`,
`a_day_that_closes_lets_go_of_what_waits_and_undoes_nothing`,
`a_suspended_party_neither_pays_nor_is_paid_and_what_settled_stays`

</details>

**H2. Nothing waits that could settle.** After every order, no set of the
waiting payments could settle together with the money there is, in the
sequence and within the limits their payers have set. Every release is
proved to be the greatest before it is booked, and an answer that could go
further is refused.\*

<details><summary>6 tests</summary>

`gate`: `whatever_happens_nothing_waits_that_could_settle`,
`nothing_that_works_goes_further_down_any_queue`,
`a_changed_proof_never_passes_a_wrong_answer`,
`an_answer_that_could_go_further_or_cannot_be_done_is_seen_for_it`,
`an_answer_that_goes_over_a_limit_is_seen_for_it`,
`payments_that_wait_for_each_other_settle_together_with_no_money`

</details>

**H3. Both halves of a trade settle in one instant, or neither does.**

<details><summary>2 tests</summary>

`gate`: `both_halves_of_a_trade_settle_in_one_instant_or_neither_does`,
`both_halves_of_a_trade_settle_or_neither`

</details>

**H4. A payer's word is kept.** Payments of one priority go in the sequence
they were given. Money kept back is used for urgent ones only. No more goes
to another party, or to all, than the limit allows over what came back;
trades are not counted, because each brings its own price back. A payment
does not settle before its time and does not wait past it, and when the clock
jumps, whatever was to happen on the way happens in its turn.

<details><summary>7 tests</summary>

`gate`: `nobody_overtakes_unless_the_payer_says_so`,
`a_small_payment_does_not_pass_a_large_one_before_it`,
`money_kept_back_is_there_for_what_is_urgent`,
`a_limit_holds_payments_until_enough_comes_back_or_a_day_begins`,
`a_payment_settles_from_its_time_and_is_let_go_at_its_time`,
`time_goes_through_what_was_to_happen_on_the_way`,
`days_that_pass_at_once_each_have_their_limit`

</details>

**H5. If everybody brings what the house asks for, everything settles** but
what it said is held for another reason, such as a time that has not come.

<details><summary>4 tests</summary>

`gate`: `if_everybody_brings_what_the_house_asks_for_everything_settles`,
`what_the_house_asks_for_is_enough`,
`what_is_needed_leaves_out_nothing_that_waits_for_its_time`,
`what_is_needed_may_be_more_than_one_payment_could_bring`

</details>

**H6. The journal is the house.** A run that died at any byte goes on where
it stopped. The same lines write the same journal. The file of orders that was
done last does nothing when it is given again: the house goes on after the
last line it wrote down as done. If other orders came since, and one of the
lines may do more a second time because it has no key or was refused, it asks
instead. Where orders are signed, only a line that was refused without being
heard, for its signature or its number, may do something the next time. A
payment given again under its key is one payment, whatever file it is in. A book that does not hold this house is
refused untouched.\*

<details><summary>18 tests</summary>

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

</details>

**H7. Everybody can check that the total has their balance in it.** The
notary signs one total for each asset. Each party's proof leads from its
balance to it, and a proof with anything changed fails. A total names its
moment, down to how much was done within the second, so there is never more
than one for a moment. Two parties cannot
be shown one amount as if it were each of theirs. That the money is there is
not in the proof.\*

<details><summary>5 tests</summary>

`seal`: `everybody_in_a_total_can_check_that_they_are`,
`a_node_does_not_let_two_parties_share_one_amount`,
`a_proof_with_anything_changed_is_not_believed`,
`another_notary_or_another_hour_is_not_believed` ·
`laicai`: `everybody_can_check_that_their_balance_is_in_the_total`

</details>

**H8. The day's figures are read from the book,** and a plan is what the
same payments do in a house that brings less or more: with the least money
all of them settle, with the most none waits. A plan is about money only. A
payment is given when its time comes and is not let go, and both halves of a
trade are given when the second is. A half without the other is refused, and
so is a time that goes back. Beside what had settled by each hour stands
a ceiling for any house, also one that splits payments: every payment due by then
counts, also one that was let go later, and so does money that was taken out later.
No hour of any house is above it, nothing that happens afterwards makes it less, and
that the netting behind it cannot be beaten is proved each time it is said.

<details><summary>10 tests</summary>

`gate`: `what_settled_is_not_counted_as_money_that_was_there_too`,
`what_could_have_settled_counts_payments_that_could_have_been_split`,
`what_could_never_have_settled_is_not_counted`,
`no_house_settles_more_than_could_have_settled`,
`what_could_have_settled_is_still_told_when_the_day_is_over`,
`what_could_have_settled_never_shrinks`,
`a_days_figures_say_what_it_took_and_what_it_could_have_taken`,
`a_day_goes_through_on_the_least_money_and_waits_for_none_on_the_most` ·
`laicai`: `a_plan_says_how_much_money_a_day_takes`,
`a_plan_is_of_money_and_not_of_time`

</details>

**H9. Where orders are signed, nothing is done that its giver did not sign,
and nothing twice in one journal.** An order names its house, the day the house
opened, its signer and the signer's number, and is signed as the text it is.
Changed anywhere, meant for another house, given by somebody whose it is not to
give, or with a number that is past or absurdly far ahead, it leaves nothing in
the journal. If it still reads as a signed order the day goes on; if not, the
run stops there. An order that a crash broke off can be given once more, until
another comes.\*

<details><summary>15 tests</summary>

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

</details>
