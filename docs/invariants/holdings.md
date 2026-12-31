# What a client has

Banks' files, prices, valuations, funds inside funds. [All areas](../INVARIANTS.md).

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

<details><summary>8 tests</summary>

`sim`: `a_days_files_are_filed_with_the_client_whose_account_they_name`,
`a_file_about_two_accounts_is_filed_with_neither` · `wire`:
`a_file_that_cannot_be_read_whole_is_refused_with_the_reason`,
`a_statement_in_iso_20022_reads_as_the_same_one_in_swift`,
`a_statement_in_iso_20022_that_cannot_be_read_whole_is_refused`,
`a_day_that_does_not_exist_is_not_a_day` · `laicai`:
`a_days_files_are_taken_from_the_folder_and_a_restart_changes_nothing`,
`a_file_finished_later_under_the_same_name_is_read_then` · `sim`

</details>

**F2. The same file twice changes nothing.**\* Whatever it is called the
second time, it is not filed again and the signed log does not note it
again, in the same run or after a restart. The log audits at any moment,
also when a file was the last thing that happened.

<details><summary>3 tests</summary>

`sim`: `the_same_file_twice_changes_nothing`,
`a_restart_files_the_inbox_again_and_logs_nothing_twice` · `laicai`:
`a_log_that_ends_with_a_file_coming_in_still_audits` · `sim`

</details>

**F3. A statement speaks for what it states and nothing else.**\*
`reconcile` with a filed statement compares holdings with a statement of
holdings and cash with a statement of cash, and a statement of the euro
account says nothing of the dollars kept at the same bank. A file that
says what the book says is clean; one line changed is one break. A break
names the line and the book's side of it, and none of the file's own
figures (I4).

<details><summary>2 tests</summary>

`sim`: `a_file_is_held_against_the_book_and_only_for_what_it_covers`,
`a_statement_of_the_euro_account_says_nothing_of_the_dollars_kept_there` ·
`sim`

</details>

**F4. A booking that cites a bank's file as its evidence is a movement
that file reports, at the bank whose account it names.**\* It is refused
unless its reading is, whole, one of the file's movements, and it waits
for a person like anything read off a document. Only a receipt or a
delivery against payment is such a movement: a reversal, a corporate
action or a transfer free of payment is counted, said to be something
else, and left to a person. A file is one that came in as a file; a
notice or a memo worded like one is not.

<details><summary>5 tests</summary>

`sim`: `what_a_file_reports_is_proposed_without_its_figures_and_closes_the_difference`,
`a_reading_the_file_does_not_report_is_refused_whatever_it_cites`,
`a_movement_that_is_no_plain_trade_is_counted_and_left_to_a_person`,
`a_file_is_one_that_came_as_a_file` · `wire`:
`only_a_plain_trade_against_payment_is_read_as_one` · `sim`

</details>

**F5. A movement the bank reports once is booked once.**\* While a
proposal of it waits, and once it is booked, a second proposal of the
same movement is refused, from the same file or from another that
reports it again, before a restart or after. If the first was declined or
lapsed, it may be proposed again. A proposal is known to be of a movement by
its figures and a bank's file it cites, or that a plan took them from. If the file reports no
such trade, the reviewer is told. One
that names no file waits for its reviewer like any other. Two trades alike in every figure on one
day are one movement to laicai; the second is entered by hand. **Known to
fail** with `--history`: once the first booking has left the memory for the
disk, a second proposal is not refused
([#56](https://github.com/zauberstern/laicai/pull/56) mends it).

<details><summary>4 tests</summary>

`sim`: `a_movement_the_bank_reports_once_is_booked_once`,
`a_movement_is_known_by_its_figures_whatever_the_agent_says_it_read`,
`a_movement_whose_proposal_was_declined_can_be_proposed_again` · `laicai`:
`a_days_files_are_taken_from_the_folder_and_a_restart_changes_nothing` ·
`sim`

</details>

## Prices, and what a day was worth

What a security cost on each day a price was given for, from the office
file and from files of prices dropped into `serve --inbox`.

**W1. A day is valued with what was held that day, at prices of that day
or before.**\* `nav` with `on` reads the book for that day and values
each holding at the last price given for that day or an earlier one. A
price given for a later day changes no earlier day. Other currencies are
converted at the one rate on file, whatever the day. No day before the
books open is valued.

<details><summary>4 tests</summary>

`lens`: `a_day_without_a_price_takes_the_last_one_before_it`,
`a_later_price_never_stands_in_for_an_earlier_day` · `sim`:
`a_days_value_is_the_book_of_that_day_at_the_prices_of_that_day`,
`a_later_price_never_reaches_back` · `sim`

</details>

**W2. A holding with no price yet is not valued at nothing.** If a
security held on the day asked about has no price for that day or any
before it, the answer is a refusal that names it, and a return over a
period with such a day is not measured on the other days. The same
holds from the day of a split until the security has a price again: the
units a split made are not valued at the price from before it.

<details><summary>2 tests</summary>

`sim`: `a_holding_with_no_price_yet_is_not_valued_at_nothing_or_at_a_later_one`,
`units_a_split_made_are_not_valued_at_the_price_from_before`

</details>

**W3. The last of all days is worth what the office is worth now.**\*
`nav` for a day after every movement and every price is `nav`, position
for position, and `custody` adds up to it, to the cent, also where cash
in another currency lies at several banks.

<details><summary>2 tests</summary>

`sim`: `the_value_of_the_last_day_is_what_nav_says_now`,
`cash_at_two_banks_is_worth_on_the_last_day_what_it_is_worth_now` · `sim`

</details>

**W4. A file of prices books nothing, and is taken whole, once, or not at
all.**\* The book's clock does not move. One line that cannot be read,
a date that never was, two prices for one security and day, a price
finer than the currency's smallest unit or in a currency that is not the
security's: nothing of the file is taken. Lines for securities the
office does not have are counted and left. The same prices again, under
any name, in any order and however written, in the same run or after a
restart, change nothing, so a file read or sent again cannot undo a
correction that came after it.

<details><summary>7 tests</summary>

`wire`: `one_bad_line_and_nothing_of_the_file_is_read`,
`a_price_finer_than_a_cent_is_refused_and_not_rounded`,
`two_prices_for_one_security_and_day_are_one_too_many`,
`only_a_file_that_begins_as_one_is_one` · `sim`:
`a_file_of_prices_books_nothing_and_is_taken_whole_or_not_at_all`,
`the_same_file_twice_changes_nothing_and_an_old_file_cannot_undo_a_correction`,
`the_same_prices_written_another_way_are_the_same_file` · `sim`

</details>

**W5. A price that came is in the signed log, and outlasts its file.**\*
Each file's changes are logged with it, a correction with the price it
replaced, and the log is signed at once. A server that starts again has
the prices it had, whether or not the files are still in the folder. An
archived answer reproduces at the prices of its moment: the office
file's, and those that had come by its place in the log (D5a).

<details><summary>3 tests</summary>

`sim`: `prices_that_came_while_it_ran_are_there_after_a_restart`,
`a_correction_is_in_the_log_with_what_the_price_was` · `laicai`:
`prices_from_the_folder_value_the_office_and_outlast_the_file` · `sim`

</details>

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

<details><summary>9 tests</summary>

`sim`: `a_return_is_measured_on_the_days_the_book_and_the_prices_give`,
`a_capital_call_is_money_that_went_and_not_a_loss`,
`a_corrected_price_restates_the_days_the_client_was_told_of`,
`only_a_figure_that_changed_is_shown_as_restated`,
`a_booking_dated_before_the_books_open_does_not_move_where_a_return_begins`,
`how_a_clients_returns_are_measured_is_not_chosen_with_the_question`,
`the_office_file_gives_one_price_a_day_and_hands_in_no_values`,
`it_answers_as_the_fixture_does` · `wire`:
`performance_is_measured_and_a_restatement_is_explained` · `sim`

</details>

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

<details><summary>16 tests</summary>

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

</details>

## Analysis

**A1. A breakdown adds up.** By country, sector or currency, the parts
and what could not be classified sum to the total; a hedge moves
exposure between labels and changes no total. `exposure` gives the same
total as every breakdown of the client's own holdings, to the cent.\*

<details><summary>4 tests</summary>

`lens`: `slicing_and_hedging_conserve_the_total`, `a_hedge_moves_exposure_and_makes_none`
· `wire`: `a_breakdown_adds_up_and_shows_what_is_unclassified` · `sim`:
`every_tool_gives_the_same_total_after_a_fraction_of_a_fund_is_sold` · `sim`

</details>

**A2. A return comes with its rounding.** Time-weighted and modified
Dietz returns are exact rationals bounded above and below; the figure
shown says whether it is exact to the last digit.

<details><summary>2 tests</summary>

`lens`: `the_bounds_hold_the_exact_answer` · `wire`:
`performance_is_measured_and_a_restatement_is_explained`

</details>

**A3. A trade is checked against the mandate before it exists,** and the
check moves nothing.\*

<details><summary>2 tests</summary>

`lens`: `a_trade_is_judged_by_what_it_changes` · `wire`:
`a_trade_is_checked_against_the_mandate_before_it_exists` · `sim`

</details>

**A4. Net asset value counts cash in every currency,** converted at
the rate on file; with no rate on file the answer is a refusal and not
a smaller number.

<details><summary>2 tests</summary>

`sim`: `cash_in_another_currency_counts_toward_net_asset_value`,
`a_position_with_no_exchange_rate_is_not_worth_zero`

</details>

**A5. An office file is read strictly.** An amount written as a JSON
number, a key the format does not have, a reference to something not in
the file or a ring of funds that holds nothing else is refused, with the
place named;
and the example file is the fictional office, to the cent.

<details><summary>6 tests</summary>

`lens`: `a_fund_that_holds_itself_is_what_the_rest_of_it_is` ·
`wire`: `what_is_wrong_is_named_with_its_place`,
`a_day_the_calendar_lacks_and_a_rate_given_twice_are_refused`,
`an_office_opens_with_the_cash_and_holdings_it_states` · `sim`:
`the_example_file_is_the_fictional_office`, `it_answers_as_the_fixture_does`

</details>

**A6. What the banks keep adds up to what the client is worth,** as far
as banks keep it: listed holdings and cash. Private holdings are at no bank
and are shown beside them.\* A
holding is valued once, whole, and shared among its custodians by
units, so the parts of `custody` sum to `nav` to the cent however the
holding is split and whatever the price. The same share at two banks is
one holding and one exposure.

<details><summary>3 tests</summary>

`sim`: `splitting_a_holding_among_banks_loses_no_cent`,
`what_the_banks_keep_adds_up_to_what_the_family_is_worth`,
`a_share_kept_at_two_banks_is_one_holding_and_one_exposure` · `sim`

</details>

**A7. A statement is checked line by line, and checking changes
nothing.**\* Every position and cash balance on which a custodian's
statement and the book differ is reported with both figures, including
what only one side has; the book always agrees with its own figures.

<details><summary>2 tests</summary>

`sim`: `a_statement_that_agrees_is_clean_and_one_that_does_not_says_where`,
`a_statement_is_refused_when_it_cannot_be_read` · `sim`

</details>

**A8. A rate of return is two bounds, or nothing.** The internal rate
of return of a private holding lies between the two figures computed,
which are a few parts per billion apart; when the cash flows admit more
than one rate, or no valuation is on file, none is named. A valuation
is quoted with its date and carried forward only by money the book saw
move since.

<details><summary>7 tests</summary>

`lens`: `the_bounds_hold_the_rate_the_flows_were_built_from`,
`two_rates_that_both_fit_are_not_chosen_between`,
`a_fund_that_calls_again_after_distributing_still_has_one_rate`,
`a_rate_beyond_the_range_is_refused_and_not_clamped` · `sim`:
`a_fund_mid_life_shows_what_the_book_knows_and_what_the_manager_said`,
`when_two_rates_fit_neither_is_named`,
`a_capital_call_is_paid_from_one_bank_and_carries_the_valuation_forward`

</details>

**A9. A short answer leaves nothing out of the sum.** `nav` lists the
largest twenty-five positions and `custody` the largest five at each
custodian, and both count the rest: `holdings` and `held` are of
everything, and paging with `skip` shows every holding exactly once. A
client with two thousand holdings at three banks is answered in under
ten kilobytes. An answer in the log from before, which listed
everything, still reproduces.

<details><summary>3 tests</summary>

`sim`: `a_client_with_two_thousand_holdings_gets_a_short_answer_that_adds_up`,
`paging_shows_every_holding_once_and_the_largest_first`,
`an_answer_from_before_the_short_ones_still_reproduces`

</details>

**A10. How much of an account's money can have come from another has two
ends, and both are proved.** `laicai trace` gives the least and the most
over every way the payments could have been made up, in the order they were
made. The most comes with the payments it cannot get past, which add up to
it. Taking the money that came in first to go out first gives a figure
between the two.

<details><summary>8 tests</summary>

`lens`: `the_bounds_are_the_least_and_the_most_of_every_way`,
`a_way_is_as_short_as_any_and_goes_forward`,
`a_mixed_account_is_told_apart_no_further_than_it_can_be`,
`money_that_goes_round_is_counted_once`,
`what_nobody_can_have_done_is_refused` · `laicai`:
`what_came_from_an_account_has_two_ends_and_what_proves_the_upper_one`,
`a_long_chain_is_traced_and_money_that_came_twice_is_named_so`,
`a_euro_does_not_come_out_as_a_dollar`

</details>

**A11. A pattern somebody drew is found exactly as often as it is there,**
with its payments in the order and within the time the drawing asks for; and
a group or a go-between is what the definition says and nothing vaguer.

<details><summary>6 tests</summary>

`lens`: `a_figure_is_found_as_often_as_it_is_there`,
`a_group_is_what_is_left_when_the_lonely_go`,
`a_go_between_is_one_without_whom_others_are_apart`,
`a_pattern_that_cannot_be_looked_for_is_refused` · `laicai`:
`groups_and_go_betweens_are_named`,
`a_pattern_from_a_file_is_found_where_it_is_completed`

</details>

**A12. A statement is paired with a book as well as it can be, and a pair is
called sure only if it rests on no guess.** All lines are weighed
together, and no pairing costs less than the one given. A pair is sure if every
way to pair as many lines has it, whatever the days and words, or if the two
have words in common that no other line either could be has as many of. One line is given as
several only if one set of lines adds up to it.

<details><summary>10 tests</summary>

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

</details>

**A13. A plan of which account pays which bill costs the least there is, or
names the bills that nobody could pay.** Those need more together than all
that can reach them in time, and both sums are given.

<details><summary>6 tests</summary>

`lens`: `a_plan_is_the_cheapest_and_no_means_no`,
`money_is_moved_early_enough_and_no_more_than_needed`,
`who_is_short_is_named_and_nobody_else`,
`nothing_sends_more_or_for_less`, `what_passes_is_the_best` · `laicai`:
`bills_are_paid_for_the_least_or_it_is_said_which_cannot_be`

</details>

**A14. Who controls whom, and what a client leans on, go through every
holding between.** Somebody controls a company if they and those they
control hold more than half of it. What passes a fund on the way to its
issuers counts once, also in a ring of funds.

<details><summary>5 tests</summary>

`lens`: `control_is_the_least_set_that_holds_more_than_half`,
`a_small_share_can_be_control_and_a_large_one_none`,
`what_goes_through_a_fund_is_what_every_way_down_brings_there`,
`a_ring_is_passed_once` · `laicai`:
`an_office_is_told_who_is_behind_whom_and_what_it_leans_on`

</details>

**A15. Exchange rates that contradict each other are noticed.** If money
taken round a loop of an office's rates comes back as more than rounding
explains, `check-office` names the loop and by how much. It does not say
which of the rates is wrong.

<details><summary>6 tests</summary>

`lens`: `three_rates_that_do_not_meet_are_all_named`,
`a_rate_and_its_inverse_are_held_against_each_other`,
`a_wrong_loop_is_found_though_every_rate_has_a_shorter_one`,
`nothing_is_found_only_if_every_loop_closes`,
`rates_from_one_price_list_hold_and_a_wrong_one_is_noticed` · `laicai`:
`a_rate_that_contradicts_two_others_is_noticed`

</details>

## Look-through

**L1. Flattening is exact:** every instrument's weights sum to one
billion parts, the remainder in `UNMAPPED`.

<details><summary>1 test</summary>

`lens`: `flattening_is_exact_and_conserves_weight`

</details>

**L2. Incremental equals full,** to the unit, after any sequence of
trades, rebalancings and redefinitions.

<details><summary>1 test</summary>

`lens`: `incremental_equals_full_recompute`

</details>

**L3. Bad graphs are refused by name:** funds that hold nothing but each
other or themselves, overweight funds, missing constituents. Every fund
of such a ring is named, and none that merely holds one of them. A ring
any part of which is held elsewhere is not refused but solved (L4).

<details><summary>3 tests</summary>

`lens`: `cycles_are_named_not_looped`,
`a_ring_that_holds_nothing_else_is_refused_and_only_it`,
`overweight_and_dangling_funds_are_refused`

</details>

**L3a. Reading less changes nothing.** The kernel that reads only the
issuers a portfolio reaches yields what a from-scratch computation
does, each issuer once, through any run of portfolios over one working
space.

<details><summary>1 test</summary>

`lens`: `reading_only_what_was_touched_reads_everything_that_matters`

</details>

**L4. Funds that hold each other are solved exactly.** What each holds in
the end is the solution of the ring's equations in whole numbers, given
the finished lines of what the ring holds outside itself, rounded once
to parts per billion by the largest remainder, ties to the lower issuer.
It adds to one billion, and does not depend on the number of threads.

<details><summary>3 tests</summary>

`lens`: `every_line_solves_its_equation`,
`a_ring_that_leaks_a_billionth_is_still_looked_through`,
`two_funds_that_hold_each_other_are_looked_through`

</details>

**L5. A corrected graph is the one built afresh,** line for line, after
any run of corrections, whether they open rings or close them. One that
is refused leaves the graph as it was, and exposures kept forward follow.

<details><summary>2 tests</summary>

`lens`: `a_corrected_graph_is_the_one_built_afresh`,
`exposures_follow_a_correction_round_a_ring`

</details>

**L6. What a fund files is what is looked through,**\* from then on and
after a restart: the filing for the latest day, and of two for one day
the one that came last. A file is taken whole or not at all, and one
refused for closing a ring stays refused. An answer that went through
funds holding each other names them.

<details><summary>4 tests</summary>

`laicai`: `a_fund_that_files_anew_is_looked_through_anew_and_after_a_restart`,
`a_filing_that_was_refused_is_not_taken_at_the_next_start`,
`a_logged_filing_gives_way_to_a_newer_office_file_and_not_to_one_it_does_not_fit` ·
`wire`: `one_bad_line_and_nothing_of_the_file_is_read`

</details>
