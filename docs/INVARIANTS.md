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

**P5. A lapsed reservation never posts.**\*
`book`: `an_unresolved_reservation_lapses_on_time` · `sim`

**P6. A figure the source document contradicts is never reserved.** Where
a proposal cites its place in the document, that place must state the
figure exactly; a field left uncited, or read without confidence, goes to
a person.
`wire`: `a_reading_is_held_against_the_document_it_came_from` · `gate`:
`doubt_sends_a_proposal_to_a_person`

**P7. A page shows nothing its parts would not.** `overview`
asks `nav`, `custody`, `exposure` and `private_assets` as the session
would, each with the grant and the policy deciding; refused one, it is
refused.
`sim`: `the_first_screen_is_its_parts_side_by_side_and_no_more_than_them`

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
`a_consolidated_breakdown_takes_the_owned_share_and_no_more`

**I3. Memo text never reaches an agent; client identifiers leave only as
pseudonyms.**\*
`flow`: `sealed_memos_open_only_for_their_cell` · `wire`:
`memos_arrive_sealed_and_counterparties_pseudonymised`

**I4. What the gateway reads from a sealed document stays in the
gateway.**\* The agent learns what kind of document it was. The figures
go to the accounting gate by reference, inside a plan, and to no tool
whose answer the agent sees.
`wire`: `a_document_is_read_for_the_agent_and_not_to_it`,
`a_plan_books_a_notice_the_model_never_saw`,
`what_cannot_be_read_one_way_is_not_read` · `sim`

**I5. A plan is refused whole or runs whole,** and each of its steps is
granted, permitted and logged as if it had been called alone.
`wire`: `a_plan_is_checked_whole_before_any_of_it_runs`,
`a_plan_passes_figures_between_tools_without_the_model_retyping_them`

## Evidence

**E1. Every answer has a receipt that verifies against the notary's key,
and only for the exact bytes served.**\*
`seal`: `a_receipt_proves_the_payload_and_nothing_else` · `wire`:
`every_answer_carries_a_receipt_that_checks_out` · `site/test`: a second
verifier, in JavaScript, accepts every answer of the real server and
refuses one changed digit

**E2. A receipt proves freshness:** a superseded answer gets no receipt,
and splicing an old answer onto a new head fails.
`seal`: `a_stale_entry_gets_no_receipt`,
`a_receipt_from_an_old_head_fails_the_freshness_check`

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
currency.\*
`seal`: `claims_are_read_in_both_number_cultures`,
`a_figure_is_backed_only_by_a_fact_of_its_kind`, `brackets_may_mean_minus`
· `sim`

**E4a. The gateway does arithmetic only on figures it served.**\*
`wire`: `the_gateway_does_the_arithmetic_and_only_on_what_it_served` · `sim`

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

**E7. Refusals are on the record.** A refused call is logged and signed
like an answer, under a key no other refusal shares.
`wire`: `a_refusal_is_on_the_record_and_a_restart_keeps_it`

**E8. Every attack in the threat model is mounted, and stopped.**
`laicai attacks` runs the board; a gate proves the board can fail.
`sim`: `every_attack_on_the_board_is_stopped`,
`arbitrary_bytes_are_answered_or_ignored`,
`arbitrary_requests_are_answered_in_protocol`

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
pack, and to the cent on portfolios made up at random.
`site/test/recheck.test.mjs`

## Analysis

**A1. A breakdown adds up.** By country, sector or currency, the parts
and what could not be classified sum to the total; a hedge moves
exposure between labels and changes no total.
`lens`: `slicing_and_hedging_conserve_the_total`, `a_hedge_moves_exposure_and_makes_none`
· `wire`: `a_breakdown_adds_up_and_shows_what_is_unclassified`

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
the file or a fund that holds itself is refused, with the place named;
and the example file is the fictional office, to the cent.
`wire`: `what_is_wrong_is_named_with_its_place`,
`a_fund_that_holds_itself_is_refused`,
`a_day_the_calendar_lacks_and_a_rate_given_twice_are_refused`,
`an_office_opens_with_the_cash_and_holdings_it_states` · `sim`:
`the_example_file_is_the_fictional_office`, `it_answers_as_the_fixture_does`

**A6. What the banks keep adds up to what the client is worth.**\* A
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

## Durability

**D1. Replaying the journal rebuilds the book exactly.**\*
`book`: `the_journal_rebuilds_the_book_exactly`,
`invariants_hold_and_replay_is_exact`

**D2. Only a crash is taken for a crash.**\* What a crash leaves, the
beginning of a write, is dropped, and a batch cut short is dropped whole.
Anything else is refused wherever it is, the last record included: one
flipped bit, or a record taken out, moved or repeated. Recovery never
returns a command that was not written. A journal alone cannot tell a
lost end from a crash; D9 can.
`book`: `no_flipped_bit_anywhere_is_taken_for_a_crash` (every bit of two
journals), `a_crash_at_any_byte_keeps_what_was_whole_and_opens`,
`blocks_reserved_and_never_written_are_a_crash`,
`a_batch_survives_whole_or_not_at_all`,
`a_frame_taken_out_moved_or_repeated_is_refused`,
`a_torn_tail_is_a_crash_and_is_dropped`,
`damage_before_good_frames_is_corruption_and_refuses_to_open`

**D3. A failed `fsync` is final.**
`book`: `a_failed_sync_poisons_the_journal`

**D4. The server lets no reply go before its record is on disk,**
however many replies share the sync.
`laicai`: `no_answer_leaves_before_its_record_is_on_disk_and_waiting_answers_share_a_sync`,
`every_answer_given_under_load_is_on_the_record` · `book`:
`a_batch_of_commands_is_made_durable_with_one_sync`

**D5. Two books that differ have different digests,** and replaying a
journal always arrives at the same one.
`book`: `a_digest_tells_two_books_apart_and_nothing_else`,
`invariants_hold_and_replay_is_exact` · `laicai`:
`a_journal_is_replayed_checked_and_summed_up_in_one_digest`,
`a_torn_tail_is_reported_and_left_alone`

**D5a. The past can be asked again.**\* A statement for any day, as known
at any reading of the book's clock, reads the same whatever was booked
since; and
an archived answer that came from the books alone is what the journal,
replayed to that moment, still gives. An answer that depended on its
session (`verify_claims`, `calculate`, documents, plans, proposals) is
said to be so and not reproduced. Prices, rates and names are not in the
journal: they are taken from the office file, and if that has changed the
answer does not reproduce.
`sim`: `a_statement_reads_the_same_after_the_day_it_is_for_was_restated`,
`an_answer_is_reproduced_from_the_journal_after_the_books_have_moved_on`,
`a_changed_answer_or_another_price_does_not_reproduce` · `laicai`:
`an_archived_answer_is_reproduced_or_the_difference_is_shown`,
`a_report_reads_the_journal_at_a_day_and_a_moment` · `sim`: end of every
run

**D6. What a release wrote, every later one reads.** Journals in both
formats and an archive are kept in the repository. The journals must
replay to the same book digest and stand at the same position, the
archive must audit to the same signed head, and today's writer must still
produce the newer journal and the archive byte for byte.
`book`: `a_journal_from_the_first_release_opens_to_the_same_book`,
`both_formats_of_one_history_are_at_one_position`,
`todays_writer_still_writes_the_same_bytes`,
`a_journal_of_the_first_release_is_carried_on_in_todays_format` · `seal`:
`an_archive_from_the_first_release_still_audits`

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
book's self-check walks each account's history and compares.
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

## Look-through

**L1. Flattening is exact:** every instrument's weights sum to one
billion parts, the remainder in `UNMAPPED`.
`lens`: `flattening_is_exact_and_conserves_weight`

**L2. Incremental equals full,** to the unit, after any sequence of
trades, rebalancings and redefinitions.
`lens`: `incremental_equals_full_recompute`

**L3. Bad graphs are refused by name:** cycles, overweight funds, missing
constituents. A cycle names the funds in the ring and not the funds
that merely hold one of them.
`lens`: `cycles_are_named_not_looped`, `overweight_and_dangling_funds_are_refused`

**L3a. Reading less changes nothing.** The kernel that reads only the
issuers a portfolio reaches yields what a from-scratch computation
does, each issuer once, through any run of portfolios over one working
space.
`lens`: `reading_only_what_was_touched_reads_everything_that_matters`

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

**V3. Nothing marked sensitive passes the proxy,** and nothing but
tools is passed at all.
`sim`: `what_is_marked_sensitive_does_not_pass`,
`nothing_but_tools_is_passed_on`

## Determinism

**X1. A seed is a complete description of a run.**
`sim`: `a_seed_replays_exactly`
