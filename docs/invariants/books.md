# The books

Money, bookings, what is on the disk, and coming back from it. [All areas](../INVARIANTS.md).

## Money

**M1. Bookings never create or destroy value.** On every ledger, posted
debits equal posted credits, and pending debits equal pending credits.\*

<details><summary>3 tests</summary>

`book`: `moves_value_and_keeps_both_sides_equal`,
`invariants_hold_and_replay_is_exact` ·
`gate`: `checked_bookings_never_break_the_book`

</details>

**M2. Arithmetic is exact.** No floating point; every rounding is named;
allocation hands out exactly the total.

<details><summary>3 tests</summary>

`core`: `allocation_conserves_every_unit`, `parse_display_round_trips`, `half_even_matches_the_textbook` · workspace lint
`clippy::float_arithmetic = "deny"`

</details>

**M3. Guarded balances never go below zero,** counting open reservations.\*

<details><summary>2 tests</summary>

`book`: `refuses_to_overdraw_a_guarded_account`,
`a_reservation_counts_against_the_balance_until_resolved`

</details>

**M4. A chain is all or nothing.**

<details><summary>2 tests</summary>

`book`: `a_linked_chain_is_all_or_nothing`, `a_batch_cannot_end_mid_chain`

</details>

**M5. Within a small scope, M1 to M4 hold without exception.** Two
accounts, amounts of one to three, and every history of four commands
(payments, reservations with and without a deadline, full and partial
settlements, voids, chains, the passing of time): the book agrees with a
second, plainer telling of the rules after every command of every one of
them. This is a check of all cases in a small world, not a proof about
the large one; M6 is the proof, about a smaller piece of the code.

<details><summary>1 test</summary>

`book`: `every_history_of_four_commands_agrees_with_the_rules_told_plainly`

</details>

**M6. The arithmetic behind M1 to M3 is proven.** For any two accounts
and any amount in 128 bits, a movement or a settlement changes both
sides alike and leaves both accounts within their constraints, and an
open reservation can always be released. Rounding goes the way its name
says for every quotient and remainder. Checked by Kani on the code that
runs. A split between two or three parts gives each leftover unit to the
largest remainder. The gate's arithmetic is proven too: a dividend's legs
are its gross, a sale accounts for every cent, and what the gate finds free
the book can reserve. What is assumed and what is left out is in decisions
[0018](../decisions/0018-proofs-are-about-the-code-that-runs.md) and
[0068](../decisions/0068-what-a-stranger-can-check.md).

<details><summary>8 tests</summary>

`scripts/prove.sh`: `a_movement_creates_nothing_and_overdraws_nobody`,
`settling_moves_what_was_settled_and_frees_the_rest`,
`a_reservation_can_always_be_released`, `rounding_goes_where_it_says`,
`leftovers_between_three_all_go_out`, `a_dividends_legs_are_its_gross`,
`a_sale_accounts_for_every_cent`, `what_the_gate_finds_free_the_book_reserves`

</details>

## Bookings

**B1. A dividend carries its withholding.** Missing withholding is refused;
a rate other than the statutory one goes to review.\*

<details><summary>2 tests</summary>

`gate`: `a_dividend_without_withholding_is_refused`, `a_treaty_rate_goes_to_review`

</details>

**B2. Capital is returned only up to its basis,** including across open
reservations.\*

<details><summary>1 test</summary>

`gate`: `capital_cannot_be_returned_beyond_its_basis_even_across_reservations`

</details>

**B3. A split conserves value** to within half a minor unit, and pays cash
for exactly the fractional remainder.

<details><summary>2 tests</summary>

`gate`: `splits_conserve_value`, `a_three_for_two_split_pays_cash_for_the_half_share`

</details>

**B4. Nothing is owed on what is not held or not known,** nor by a bank
that does not keep it: a dividend is booked at the custodian that paid
it and moves cash nowhere else.\*

<details><summary>2 tests</summary>

`gate`: `nothing_is_owed_on_what_is_not_held_or_not_known` · `sim`:
`a_dividend_is_booked_at_the_bank_that_paid_it`

</details>

**B5. A private holding never draws more than it was promised.**\* What
was promised is what is drawn and what is not, always; a call beyond
what is left is refused, counting calls still waiting for a person; a
distribution marks recallable no more than it pays or than was ever
drawn.

<details><summary>5 tests</summary>

`gate`: `a_capital_call_uses_up_the_promise_it_draws_on`,
`a_call_beyond_the_promise_is_refused_even_across_calls_still_waiting`,
`nothing_is_called_by_a_fund_nothing_was_promised_to`,
`a_recallable_distribution_goes_back_onto_the_promise_and_no_further` ·
`sim`: `a_call_is_refused_beyond_the_promise_or_from_a_stranger` · `sim`

</details>

**B6. A purchase moves units, cost and cash together, or nothing
moves.**\* It is refused for more than the cash kept at that bank,
counting purchases still waiting for a person, and what it pays in
charges is part of what the units cost.

<details><summary>4 tests</summary>

`gate`: `a_purchase_moves_units_cost_and_cash_together_and_only_once_approved`,
`a_purchase_for_more_than_the_cash_there_is_refused_across_reservations`,
`a_first_purchase_opens_the_accounts_it_needs_and_no_cash` · `sim`:
`a_purchase_changes_nothing_until_a_person_approves_it` · `sim`

</details>

**B7. A sale takes its share of the cost and no cost outlives its
units.**\* No more is sold than that bank keeps. The cost released is
the average over everything the client holds of the security, at every
bank; the last unit takes the last cent, and what the sale fetched
beyond that, less charges, is gain or loss to the cent.

<details><summary>5 tests</summary>

`gate`: `a_sale_takes_its_share_of_the_cost_and_books_the_rest_as_gain_or_loss`,
`a_sale_of_more_than_is_kept_there_is_refused`,
`a_sale_at_one_bank_takes_the_average_over_what_every_bank_keeps`,
`trades_never_leave_cost_without_units_or_lose_a_cent` · `sim`:
`a_trade_is_the_same_after_a_restart_whether_decided_or_waiting` · `sim`

</details>

**B8. A security has one booking of its units or cost waiting at a
time.** A purchase, a sale and a split are worked out from the holding
as it is when they are proposed. While one of them, or a return of
capital, waits for a person, another is refused and says why; a
dividend is not held up, and neither is another security.

<details><summary>2 tests</summary>

`gate`: `a_security_has_one_booking_of_its_units_or_cost_waiting_at_a_time`,
`no_cost_is_left_behind_by_selling_out_while_a_return_of_capital_waits`

</details>

## Durability

**D1. Replaying the journal rebuilds the book exactly.**\*

<details><summary>2 tests</summary>

`book`: `the_journal_rebuilds_the_book_exactly`,
`invariants_hold_and_replay_is_exact`

</details>

**D2. Only a crash is taken for a crash.**\* What a crash leaves, some of
the sectors of the last write, is dropped, and a batch cut short is
dropped whole. A sector that is missing before a later batch is damage.
Anything else is refused wherever it is, the last record included: one
flipped bit, or a record taken out, moved or repeated. Recovery never
returns a command that was not written. A journal alone cannot tell a
lost end from a crash; D9 can.

<details><summary>14 tests</summary>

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

</details>

**D3. A failed `fsync` is final.**

<details><summary>1 test</summary>

`book`: `a_failed_sync_poisons_the_journal`

</details>

**D4. The server lets no reply go before its record is on disk,**
however many replies share the sync. The books go on during a sync, so an
answer may be worked out from what is not stored yet. It leaves after that
is, and after its own record. If the disk fails the process ends, and nobody has
heard. An answer that is not signed for and
stored cannot be read by the code that would send it: that does not compile.

<details><summary>4 tests</summary>

`laicai`: `answers_are_worked_out_during_a_sync_and_none_leaves_before_its_own`,
`everything_is_kept_once_in_its_sequence_and_one_flush_at_a_time`,
`every_answer_given_under_load_is_on_the_record` · `wire`: the examples in
`reply.rs` · `book`:
`a_batch_of_commands_is_made_durable_with_one_sync`

</details>

**D5. Two books that differ have different digests,** and replaying a
journal always arrives at the same one.

<details><summary>4 tests</summary>

`book`: `a_digest_tells_two_books_apart_and_nothing_else`,
`invariants_hold_and_replay_is_exact` · `laicai`:
`a_journal_is_replayed_checked_and_summed_up_in_one_digest`,
`a_torn_tail_is_reported_and_left_alone`

</details>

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

<details><summary>10 tests</summary>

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

</details>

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

<details><summary>12 tests</summary>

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
`a_log_begun_in_the_first_format_goes_on_in_the_second` ·
`laicai`: `what_the_version_before_left_on_disk_is_gone_on_with`

</details>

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

<details><summary>9 tests</summary>

`sim`: `a_trade_is_the_same_after_a_restart_whether_decided_or_waiting`,
`a_bought_holding_written_into_the_office_file_too_stops_the_restart`,
`a_client_added_to_the_office_is_opened_in_the_journal_it_has`,
`an_opening_a_crash_cut_short_is_finished`,
`an_office_that_has_changed_is_held_to_the_openings_in_its_history`,
`a_proposal_gives_way_to_a_line_that_needs_its_money`,
`a_proposal_gives_way_as_well_when_the_start_is_at_a_checkpoint`,
`a_line_may_spend_what_a_booking_brought` · `laicai`:
`a_proposal_that_gave_way_at_the_start_is_on_the_record_unasked`

</details>

**D6b. Nobody locks the others out by holding connections,** whether they
say nothing, never read their answers, wait with too many requests or have
used up the files the process may open. When every connection is taken, a
new one is given the place of the one that has waited longest among the
agent with the most of them or, if they are more, among all who showed no
valid token. An agent's call that is being answered is never cut off for it.

<details><summary>7 tests</summary>

`laicai`: `silent_connections_lock_nobody_out`,
`clients_that_never_read_lock_nobody_out`,
`an_agent_that_takes_every_seat_makes_room_itself`,
`an_agent_with_too_much_at_once_waits_and_does_not_fill_the_room`,
`a_full_room_shows_out_the_largest_crowd_and_nobody_at_work`,
`whoever_waits_outside_can_be_shown_out`,
`running_out_of_files_shuts_nobody_out`

</details>

**D6c. A stranger costs a signature check.** The token is checked before
the body is read, and nothing a stranger sends reaches the books' thread.

<details><summary>1 test</summary>

`laicai`: `what_will_be_refused_is_refused_before_the_body` · `wire`: the
examples in `reply.rs`

</details>

**D6d. An agent that asks a lot keeps itself waiting and nobody else.**
Agents take turns at the books, one request each. There is so much one agent
may have in the server at once, in requests, in bytes on their way and in
bytes being read, and so much for all of them.

<details><summary>8 tests</summary>

`laicai`: `an_agent_that_asks_a_lot_keeps_only_itself_waiting`,
`everybody_has_a_turn_and_nobody_overtakes_themselves`,
`there_is_room_for_so_much_altogether_and_the_large_are_not_overtaken`,
`large_requests_do_not_add_up_to_more_than_there_is_memory_for`,
`one_agent_has_so_much_space_for_what_it_has_begun_to_send`,
`a_client_that_takes_an_answer_by_drops_does_not_get_all_of_it`,
`a_large_request_counts_for_its_size`, `the_review_door_reads_nothing_long`

</details>

**D6e. Told to stop, the server answers what it was asked.** It takes no
new requests, lets the answers go once their record is on disk, and ends.
Nothing rests on it: a server that is killed has lost only questions.

<details><summary>1 test</summary>

`laicai`: `told_to_stop_it_answers_what_it_was_asked_and_ends_well`

</details>

**D7. A standby copy grows only by what was checked.** `laicai follow`
appends to its copy of a journal only what replays to a book that
holds, and to its copy of an archive only what audits under the
notary's key; a source that no longer begins with the copy is refused
and the copy left as it was. Copies of both files open together.

<details><summary>4 tests</summary>

`laicai`: `a_journal_is_copied_as_it_grows_and_never_past_what_is_whole`,
`a_rewritten_or_damaged_journal_is_refused_and_the_copy_kept`,
`an_archive_is_copied_only_under_the_notary_that_signed_it`,
`a_standby_copy_of_both_files_can_be_served_from`

</details>

**D8. An account's totals are the sum of its recorded movements.** The
book's self-check walks each account's history and compares, and holds
every movement to the one it names as the account's last before it, which is
the way a statement goes.

<details><summary>2 tests</summary>

`book`: `invariants_hold_and_replay_is_exact`,
`every_history_of_four_commands_agrees_with_the_rules_told_plainly` · `sim`: every tick

</details>

**D9. The books and the log tell one story.**\* The signed log records the
journal's position after every flush that changed the book. A restart
holds the journal to it: what was acknowledged is there, a booking whose
approval never reached the log is taken back and the log says so, and two
files that are not of one history do not start. After a crash at any byte
of either file the book is the one before the flush or the one after it.

<details><summary>6 tests</summary>

`sim`: `a_crash_at_any_byte_of_a_flush_comes_back_to_one_story`,
`a_flipped_bit_in_either_file_stops_the_restart`,
`files_that_do_not_belong_together_do_not_start`,
`an_operator_can_take_the_journal_as_it_is_and_the_log_says_so` ·
`laicai`: `one_flipped_bit_in_the_last_booking_is_not_shrugged_off`,
`a_journal_that_lost_its_end_is_caught_by_the_log` · `sim`

</details>

**D10. History on disk answers as history in memory does.**\* With
`serve --history`, the same commands get the same replies, reads and
digest whether the past is in memory or in pages. Whenever the machine
dies while pages are written, merged or removed, the restart comes back to
the same book. A page is held to a digest that leads up to the
checkpoint's, so a damaged one is an error and never an answer. What a
restart reads to have the accounts is in proportion to the accounts, and
not to how often they changed.

<details><summary>13 tests</summary>

`book`: `it_answers_as_the_book_in_memory_does`,
`every_batch_waits_for_its_share_of_a_run`,
`every_field_of_a_transfer_comes_back`,
`a_crash_at_any_step_leaves_the_same_book`,
`no_flipped_bit_is_answered_from`,
`a_restart_reads_the_accounts_and_not_their_history`,
`however_many_read_the_accounts_they_read_the_same`,
`plain_rows_come_back`, `threaded_rows_come_back`,
`no_bytes_are_too_strange_to_look_at`,
`history_being_cleared_when_the_machine_dies_still_opens` · `laicai`:
`a_running_server_moves_its_history_to_the_disk`,
`the_books_move_their_history_to_the_disk_between_two_flushes` · `sim`

</details>

**D11. History counts only if the signed log names it.** A checkpoint is
written down, named in the log, and only when the log is on the disk does
it take effect. A restart that finds one the log does not name builds
history again from the journal, and a journal cut short is refused whatever
history lies beside it, also if zeros take the place of its end. An adopted
journal starts afresh: what the log named before it counts no more. What the journal holds *before* the checkpoint is
not read at a restart, so damage there does not stop one;
`laicai check-journal` reads all of it. The first start after an upgrade
that changes the format of history does read it, and stops at such damage.

<details><summary>11 tests</summary>

`book`: `a_checkpoint_counts_from_when_it_is_published`,
`no_stretch_ends_before_the_journal_is_known_to_hold_it`,
`zeros_where_the_journal_was_are_not_where_a_checkpoint_left_it` · `sim`:
`what_the_log_named_before_a_journal_was_adopted_no_longer_counts`,
`a_restart_begins_at_the_last_checkpoint_the_log_names`,
`a_checkpoint_the_log_has_not_named_does_not_count`,
`history_nobody_vouched_for_is_built_again_from_the_journal`,
`history_that_is_gone_is_built_again_and_the_log_names_it`,
`a_journal_taken_as_it_is_brings_its_own_history`,
`a_journal_cut_short_does_not_start_for_having_a_history` · `laicai`:
`history_is_kept_beside_a_journal_and_not_without_one` · `sim`

</details>

**D12. With `--replicas`, nothing is answered that too few machines
hold.** A flush goes to the machines named while the server's own disk
is at it, and counts there only once the server's disk has it. The
answer leaves when those that hold it are enough by `--agree`: more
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

<details><summary>22 tests</summary>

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
`a_replica_reached_under_two_addresses_counts_once`,
`a_flush_goes_out_before_this_disk_has_it_and_counts_only_after`,
`a_replica_that_is_behind_and_a_flush_too_large_wait_for_the_files`

</details>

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

<details><summary>3 tests</summary>

`wire`: `whoever_may_take_over_has_all_that_was_acknowledged`,
`what_is_agreed_is_the_longest_copy_that_enough_machines_hold`,
`enough_is_what_the_setting_says`

</details>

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

<details><summary>4 tests</summary>

`extensions/duckdb`: `the_tables_say_what_the_book_says`,
`settled_history_is_read_where_it_lies_and_says_the_same`,
`a_torn_tail_is_counted_and_left_alone`, `every_column_gets_its_type`

</details>

**D15. An early answer is the final one.** While a book comes back it can
be asked for one account. It then says what the whole book will say, or
that it cannot tell yet. It rests on the checkpoint, on pages that the
checkpoint's digests cover and on the whole of the journal after it, and
all of that is checked first. It cannot tell if a reservation, a linked
chain, a limit on the other account, an identifier used twice or an enormous
amount could have a say, or if the journal does not end cleanly. Damage that
the answer does not depend on is found when the rest is read, and then the
book does not open. `laicai serve` does not answer early.

<details><summary>8 tests</summary>

`book`: `an_early_answer_is_the_one_the_whole_book_gives`,
`an_identifier_that_comes_back_much_later_is_noticed`,
`an_open_reservation_is_not_forgotten`,
`the_remains_of_a_batch_are_not_passed_over`,
`a_damaged_journal_is_not_answered_from`,
`a_frame_that_cannot_be_found_is_missed`,
`a_damaged_page_is_not_answered_from`,
`a_long_journal_with_one_flipped_bit_does_not_open`

</details>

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

<details><summary>6 tests</summary>

`laicai`: `one_process_writes_a_file_and_any_number_read_it`,
`a_file_that_is_no_archive_is_left_as_it_is`,
`a_first_write_that_was_cut_off_is_dropped_and_begun_again`,
`a_directory_is_one_process_s_at_a_time`,
`a_standby_copy_is_kept_by_one`,
`of_two_runs_at_once_the_second_does_not_begin`

</details>

**D17. A command does what it was told, or nothing.** A flag it does not
know, one without its value, one given twice, one that says nothing beside
the others and a word too many are errors before any file is opened.
`--polcy` would otherwise serve by the shipped rules and never say so.

<details><summary>3 tests</summary>

`laicai`: `what_a_command_would_pass_over_is_refused`,
`the_usage_says_what_is_taken`,
`what_is_not_understood_is_refused_before_anything_is_done`

</details>

**D18. Whatever many people are told at once, one order of one book explains it.**
An answer never contradicts one that somebody else already had, two people
never both decide a proposal, and nothing that was confirmed is gone after the server
is killed, also when it takes over from a machine that is lost.

<details><summary>5 tests</summary>

`laicai`: `one_book_explains_what_a_crowd_was_told_across_every_death`,
`it_does_with_settled_transfers_in_files_of_their_own`,
`it_does_when_each_death_takes_the_machine_with_it`,
`a_server_that_forgets_is_found_out`,
`the_search_takes_what_can_be_and_nothing_else` · `scripts/crowd_gates.py`

</details>

## Determinism

**X1. A seed is a complete description of a run.**

<details><summary>1 test</summary>

`sim`: `a_seed_replays_exactly`

</details>
