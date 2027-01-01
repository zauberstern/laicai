# Evidence

Receipts, the signed log, claims, and rechecking a figure without us. [All areas](../INVARIANTS.md).

## Evidence

**E1. Every answer has a receipt that verifies against the notary's key,
and only for the exact bytes served.**\* Answers given together may share
one signature. Each still has a receipt of its own, and the same question
asked twice among them has the later one's.

<details><summary>3 tests</summary>

`seal`: `a_receipt_proves_the_payload_and_nothing_else` · `wire`:
`every_answer_carries_a_receipt_that_checks_out`,
`answers_given_together_share_a_signature_and_each_has_its_own_receipt` ·
`site/test`: a second
verifier, in JavaScript, accepts every answer of the real server and
refuses one changed digit

</details>

**E2. A receipt proves freshness:** a superseded answer gets no receipt,
and splicing an old answer onto a new head fails.

<details><summary>2 tests</summary>

`seal`: `a_stale_entry_gets_no_receipt`,
`a_receipt_from_an_old_head_fails_the_freshness_check`

</details>

**E2a. A question costs what it costs, however many came before it.**
Signing an answer hashes one path of the freshness map, whose length is
the logarithm of the number of distinct questions, so an agent that never
repeats itself does not slow the others.

<details><summary>3 tests</summary>

`seal`: `a_new_question_costs_no_more_after_many_others`,
`the_freshness_map_is_the_one_told_plainly`,
`a_freshness_proof_answers_for_one_key_and_one_entry`

</details>

**E2b. What the log forgets changes nothing it says.** Once a head is
signed and the receipts under it are made, the log keeps of the entries
before it only what later heads and receipts need. Those are the ones it
would have given with everything in memory.

<details><summary>2 tests</summary>

`seal`: `a_tree_that_forgets_says_the_same_about_what_it_kept`,
`a_log_that_forgets_signs_and_proves_the_same`

</details>

**E3. History cannot be rewritten unnoticed.** Every consistency proof
between two heads verifies, and none does for an edited history; the
archive audit catches one flipped bit.\*

<details><summary>2 tests</summary>

`seal`: `every_consistency_proof_verifies`, `the_archive_catches_a_single_flipped_bit`

</details>

**E3a. In a log of up to eight entries, no forged proof is accepted,**
whatever hashes it is made of, provided the hash function has no
collisions. This is proven of the verifiers themselves and not sampled;
beyond eight, E1 and E3 rest on the property tests.

<details><summary>2 tests</summary>

`scripts/prove.sh`: `inclusion_is_sound_for_8`,
`consistency_is_sound_for_8` and the sizes below

</details>

**E4. Numbers in prose are checked against numbers served,** in both
German and English notation, at the precision shown, and by kind: a
percentage is backed only by a ratio, an amount only by money in that
currency. A round amount in a letter, `985,000 EUR`, is read as rounded to
its zeros, with two digits always meant. The digits in a name the session
was given are not a figure. The calculator and the reader of documents
round nothing.\*

<details><summary>9 tests</summary>

`seal`: `claims_are_read_in_both_number_cultures`,
`a_figure_is_backed_only_by_a_fact_of_its_kind`, `brackets_may_mean_minus`,
`a_round_amount_in_a_letter_is_read_as_rounded`,
`the_digits_in_a_name_are_not_a_figure`,
`a_zero_in_front_hides_no_figure`,
`a_share_may_be_rounded_from_the_share_that_was_shown`,
`spaces_may_set_thousands_apart_in_a_letter_and_never_in_a_document`,
`one_million_is_written_without_its_plural` · `sim`

</details>

**E4a. The gateway does arithmetic only on figures it served.**\*

<details><summary>1 test</summary>

`wire`: `the_gateway_does_the_arithmetic_and_only_on_what_it_served` · `sim`

</details>

**E4b. Every figure an answer shows is one a letter may quote,** the limits
and the shares over them included.

<details><summary>1 test</summary>

`wire`: `every_figure_an_answer_shows_is_one_a_letter_may_quote`

</details>

**E4c. A figure beside a date is held to that date.** If a sentence of a draft
names a day, and its figure was served only for others, the draft is told which
ones, the last five if there are more. What the client is worth now counts as another
day once the day itself was asked for, unless the sentence says "now", "today",
"heute" or the like. A return belongs to its whole period, but may stand
beside its last day alone, or its first, unless that says "by" or "until". A payment, or a sum of
payments, belongs to its days and any
period around them, "since April" with a date and "until" one too, and a figure worked out from others to the time they share. It is pointed out and not refused, because the
date in a sentence may be about something else. Figures that belong to no day,
such as limits and shares of an issuer, are left alone, and so is a sentence
that says only `in June` or `last quarter`. In a letter a date may have its month
in words, in German or English, and leave its year to the date it leads to, `31.05. bis
30.06.2026`: that is the year before if it leads from December to June, and the same if the
two are only listed, with "and" or a stroke. `05/06/2026` is read as no date, since it is one day in London and
another in New York.

It is a reader of plain sentences and can be led astray. A line is a sentence, so a
date in the heading above a figure does not count, nor one before a line break.
`30 June 2026 futures` is read as a date though it may be thirty of them, and
`30.06.25` and `30-Jun-2025` as none. Two dates with no figure between them count as
a period, also in `in our report of 15 October we wrote that by 30 September it had
returned 4 %`, which is marked though it is right. "Now"
anywhere in a sentence lets today's worth stand. In `from the tenth it returned
4 % until the twentieth` only the end is held, because of the figure between.

<details><summary>6 tests</summary>

`seal`: `a_figure_beside_a_date_is_held_to_that_date`,
`a_month_in_words_makes_a_date_and_no_figure` · `sim`:
`a_figure_is_held_to_the_day_it_was_served_for`,
`a_figure_served_for_many_days_names_the_last_few`,
`a_figure_once_served_for_no_day_fits_any`,
`a_return_is_held_to_its_period_and_a_sum_to_the_days_of_its_parts`

</details>

**E5. A notary cannot show two histories to a witness.** A witness
countersigns a head only when it extends the last one it accepted; a fork
yields two signed heads that convict the notary, and neither a rollback
nor a stranger's log is countersigned.

<details><summary>4 tests</summary>

`seal`: `a_witness_countersigns_a_log_that_only_grows`,
`a_notary_with_two_histories_is_convicted_by_its_own_signatures`,
`a_witness_refuses_rollbacks_and_strangers`,
`honest_growth_is_always_countersigned`

</details>

**E6. A log is one history across restarts.** A restarted gateway audits
its archive and extends it; what a crash left after the last signed head
is dropped, and nothing before it is forgiven. What was
written in the last flush is dropped too if whole sectors of it never
reached the disk, because nobody was answered before all of it had. Where a flush
needs a signed head in its middle, an entry on each side says so. A hole
in an earlier flush stops the restart if the head that signs it is still there, and so does one flipped bit anywhere in the file, its last entry included.

<details><summary>15 tests</summary>

`seal`: `a_restarted_log_carries_on_where_the_archive_ends`,
`a_log_does_not_resume_someone_elses_archive_or_a_damaged_one`,
`a_torn_tail_is_cut_back_to_the_last_promise`,
`no_flipped_bit_in_an_archive_is_taken_for_a_crash`,
`any_sectors_of_the_last_flush_may_be_missing_after_a_crash`,
`a_hole_with_more_written_after_the_head_is_no_crash`,
`a_few_bytes_in_a_sector_of_their_own_may_be_missing_and_one_may_be_damage`,
`a_flipped_bit_is_no_missing_sector_wherever_sectors_begin`,
`an_answer_that_is_all_zeros_is_an_answer`,
`a_flush_with_several_heads_may_miss_any_sectors_after_a_crash`,
`a_flush_with_several_heads_is_damaged_like_any_other_once_it_was_stored`,
`one_missing_sector_stops_no_restart_wherever_sectors_begin`,
`the_very_first_flush_may_have_holes_too` ·
`wire`: `answers_given_together_share_a_signature_and_each_has_its_own_receipt` ·
`laicai`: `a_power_cut_while_a_booking_is_approved_stops_no_restart`

</details>

**E6a. A signature need not be checked twice, a byte is always checked.**
The log records its own digest now and then. A restart that finds the
bytes up to there unchanged does not go over their signatures again; it
still hashes every one of them, and audits what follows in full. When
anything does not add up, everything is audited. `verify-log`, a witness
and `follow` take nobody's word and check every signature.

<details><summary>5 tests</summary>

`seal`: `a_vouched_archive_gives_the_log_a_full_audit_gives`,
`no_flipped_bit_in_a_vouched_archive_is_missed`,
`what_counts_is_that_the_bytes_are_the_ones_vouched_for`,
`an_auditor_does_not_take_the_notarys_word` · `sim`:
`a_long_log_records_its_own_digest_and_still_shows_any_damage`

</details>

**E7. Refusals are on the record.** A refused call is logged and signed
like an answer, under a key no other refusal shares.

<details><summary>1 test</summary>

`wire`: `a_refusal_is_on_the_record_and_a_restart_keeps_it`

</details>

**E7a. The record says who was told what.** Before each answer stands an
entry naming the agent, the client, the tool, the question in full and
the time, under the same signed head; a refusal names the same.
`laicai read-log` prints them side by side once the log has audited.

<details><summary>2 tests</summary>

`laicai`: `the_archive_says_who_asked_what_and_what_they_were_told` ·
`sim`: `the_record_says_who_asked_a_vendor_what`

</details>

**E7b. Whatever happened leads back to what it began with.**\* Each entry
of the log that belongs to an earlier one names the first of them: an answer the
proposal made for it, a person's decision the proposal it decides, also when
a restart lies between, and the answer of another vendor's server the call that a
person let go. `laicai read-log --flow` prints the whole of it from any of its
entries, and `laicai verify-log` refuses a log whose entries contradict each other
about it ([what it compares](../decisions/0076-an-entry-names-what-came-before.md)).
If a crash leaves only part of a plan, an overview or a proposal in the log, the next
start writes that down, unless that part could have been a call of its own.

<details><summary>15 tests</summary>

`sim`: `a_released_call_leads_back_to_where_it_was_held`,
`a_log_that_is_silent_about_a_link_is_refused_like_one_that_lies`,
`a_booking_or_a_plan_cannot_keep_silent_about_what_led_to_it`,
`an_overview_and_a_plan_with_one_in_it_agree`,
`a_call_that_a_crash_cut_short_is_said_to_be_so`,
`what_nobody_can_explain_after_a_restart_still_leads_back`,
`a_booking_is_posted_once_and_not_without_a_proposal`,
`what_a_crash_took_off_the_books_can_be_decided_again`,
`a_call_that_is_not_the_one_let_go_is_found_in_the_log`,
`a_part_of_a_call_cannot_be_passed_off_as_another_question`,
`a_plan_that_named_one_source_is_not_said_to_have_named_another`,
`a_log_does_not_end_with_a_question`,
`what_an_older_version_left_half_done_is_not_held_against_it`,
`a_decision_names_what_led_to_the_booking_across_a_restart` · `laicai`:
`a_booking_and_a_history_can_be_read_out_of_the_log` · every simulator run ·
`scripts/stranger_gates.py`

</details>

**E8. Every attack in the threat model is mounted, and stopped.**
`laicai attacks` runs the board; a gate proves the board can fail.

<details><summary>3 tests</summary>

`sim`: `every_attack_on_the_board_is_stopped`,
`arbitrary_bytes_are_answered_or_ignored`,
`arbitrary_requests_are_answered_in_protocol`

</details>

**E8a. Bytes from outside are refused and never fatal.** Whatever reads
what a stranger, a bank, a vendor or a disk hands over takes any bytes at
all without a panic, and in a time that grows with their length and not its
square.

<details><summary>2 tests</summary>

`sim`: `every_reader_takes_its_own_samples_and_everybody_elses`,
`no_reader_is_slowed_down_by_repetition` · `scripts/fuzz.sh`

</details>

**E9. A history with an answer left out is not confirmed.**\* `laicai history`
writes every answer to one question into a file, and `laicai check-history` needs
that file and the notary's key to see that the notary signed for each, that none
between the first and the last is missing, and that the last was the latest when
the head was signed. It says if there were earlier ones, also before an update from
a version that did not write this down. A server that hides an answer from the next one's entry
has signed a log that `verify-log` refuses, and one with another secret for its
questions does not go on with the log.

<details><summary>15 tests</summary>

`sim`: `a_history_somebody_kept_is_still_confirmed`,
`a_history_has_every_answer_and_shows_that_none_is_missing`,
`a_history_with_something_left_out_or_changed_is_not_confirmed`,
`a_history_is_of_one_question`,
`no_two_clients_questions_are_filed_under_one_secret`,
`a_server_that_hides_an_answer_from_the_next_is_found_in_its_log`,
`a_log_that_is_silent_about_a_link_is_refused_like_one_that_lies`,
`an_answer_cannot_be_filed_where_nobody_looks_for_it`,
`a_part_of_a_call_cannot_be_passed_off_as_another_question`,
`the_words_of_another_server_do_not_keep_the_log_from_going_on`,
`what_was_answered_before_an_update_is_not_missing_from_a_history`,
`a_log_is_not_gone_on_with_under_another_secret`,
`a_log_of_a_version_that_did_not_link_its_answers_is_not_said_to_be_whole` ·
`seal`: `one_proof_holds_for_any_leaves_of_a_tree_and_for_those_only` · `laicai`:
`a_booking_and_a_history_can_be_read_out_of_the_log` · every simulator run ·
`scripts/stranger_gates.py`

</details>

## Rechecking

These hold for anyone's figure, laicai's or not, and are kept by a crate
that reads none of laicai's own records.

**R1. A net asset value is confirmed only if it is what the signed
documents come to,** to the minor unit, and so is every other figure the
claim makes. A holding without a price or a balance without a rate is a
refusal, never a smaller sum.

<details><summary>5 tests</summary>

`proof`: `a_true_claim_is_confirmed_with_the_names_it_rests_on`,
`a_claim_off_by_a_cent_is_shown_beside_the_right_figure`,
`a_position_claimed_or_left_out_is_a_difference`,
`a_holding_without_a_price_or_a_rate_is_never_left_out` · `laicai`:
`what_the_gateway_says_a_family_is_worth_is_what_its_banks_signed`

</details>

**R2. An account left out is noticed.** The client signs the list of their
accounts; one without a statement, or a statement without one, is a
refusal even when the claimed figure agrees with the rest.

<details><summary>3 tests</summary>

`proof`: `a_bank_left_out_is_missed_even_when_the_claim_agrees_with_the_rest`,
`a_statement_nobody_registered_or_given_twice_is_refused`,
`without_one_register_of_this_client_nothing_is_confirmed`

</details>

**R3. A document counts only from whom the auditor accepts it.** Its key
must be in the auditor's own file, for that kind of document and, for a
register or a statement, under the name it speaks for; and it must be for
the claim's day.

<details><summary>3 tests</summary>

`proof`: `a_good_signature_by_the_wrong_party_is_refused`,
`a_document_altered_after_signing_is_refused`,
`a_document_for_another_day_is_refused`

</details>

**R4. Two programs give one verdict.** The Rust and the JavaScript recheck
agree on every single-field change, omission and repetition in the example
pack, and to the cent on portfolios made up at random. A text that could
be read two ways is read by neither.

<details><summary>1 test</summary>

`proof`: `what_could_be_read_two_ways_is_not_read` ·
`site/test/recheck.test.mjs`

</details>

**R5. A verdict is on everything that was asked, and looks like one only
if it is.** An argument the command does not use is an error, and text out
of a pack is cut short and cannot move the cursor, or be padded to the
start of a line.

<details><summary>4 tests</summary>

`laicai`: `a_verdict_is_never_on_less_than_was_asked` · `proof`:
`a_refusal_cannot_draw_on_the_auditors_terminal`,
`padding_cannot_put_words_at_the_start_of_a_line`,
`a_claim_full_of_inventions_does_not_scroll_the_refusal_away`

</details>
