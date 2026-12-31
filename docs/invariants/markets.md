# Markets and trading

The order book, the gym, a slow market, a strategy's account. [All areas](../INVARIANTS.md).

## Markets

`laicai market` runs a continuous market in each instrument it is given. The simulator
does not drive it yet, so none of these is starred; they are held by
random histories, by every history of four orders against a second model,
and by a journal cut at every byte.

**K1. An order that waits is one open reservation in the book, and is
written down nowhere else.** A buyer's cash or a seller's units, held and
still theirs. The order book in memory can be thrown away and read back
from the book alone.

<details><summary>5 tests</summary>

`market`: `an_order_that_waits_is_one_reservation_and_the_book_alone_says_so`,
`whatever_is_asked_the_market_and_the_book_agree_and_nothing_is_made_or_lost`,
`a_book_that_does_not_hold_a_market_is_seen_for_what_it_is`,
`a_reservation_is_an_order_only_if_the_market_could_have_made_it`,
`what_is_left_of_an_order_that_trades_waits_as_one_reservation`

</details>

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

<details><summary>9 tests</summary>

`market`: `a_trade_moves_cash_one_way_and_units_the_other`,
`an_order_the_trader_cannot_cover_changes_nothing`,
`whatever_is_asked_the_market_and_the_book_agree_and_nothing_is_made_or_lost`,
`a_market_that_has_lost_an_order_is_stopped_by_the_book`,
`the_largest_order_there_can_be_is_refused_and_not_wrapped_round`,
`a_market_opens_whole_or_not_at_all`,
`an_order_that_trades_and_is_covered_holds_nothing_of_its_own`,
`a_buyer_must_cover_his_own_price_though_he_would_pay_less`,
`paying_straight_away_and_holding_first_come_to_the_same`

</details>

**K3. The best price trades first, at one price whoever came first, and
at the price that was waiting.** An order filled in part keeps its place.
A buyer and a seller who agree on a price are never both left waiting. For
any order that arrives at any book of up to two waiting orders, and any cancel
in one of up to three, Kani proves it on the code that ships, together with every
link between the orders (`crates/laicai-market/src/orders/proofs.rs`).

<details><summary>6 tests</summary>

`market`: `the_best_price_trades_first_and_at_one_price_whoever_came_first`,
`a_trade_is_at_the_price_of_the_order_that_was_waiting`,
`a_buyer_pays_the_price_that_was_waiting_and_keeps_the_difference`,
`an_order_filled_in_part_keeps_its_place_in_the_queue`,
`any_run_of_orders_ends_as_a_plain_list_says_it_should`,
`every_history_of_four_asks_ends_as_the_plain_telling_says`

</details>

**K4. Nobody trades with themselves.** An order that would meet its own
trader's order stops there, and the rest of it is dropped: the newer
order gives way.

<details><summary>2 tests</summary>

`market`: `nobody_trades_with_themselves`,
`nobody_trades_with_themselves_and_the_newer_order_gives_way`

</details>

**K5. A trader's key is taken once.** An order sent again under its key
is answered with the number of the order that has it, and changes
nothing, also after that order has traded or been cancelled and after a
restart. An order that was refused took no key.

<details><summary>3 tests</summary>

`market`: `a_key_is_taken_once`,
`an_order_that_does_nothing_leaves_nothing_held_and_still_takes_its_key`
· `laicai`: `orders_sent_twice_happen_once`

</details>

**K6. Only its owner cancels an order,** and gets back all that was still
held for it. To anyone else the order is not there.

<details><summary>2 tests</summary>

`market`: `only_its_owner_cancels_an_order_and_gets_back_all_that_was_held`,
`a_cancelled_order_is_gone_and_nothing_else_moves`

</details>

**K7. After a restart or a crash, the orders waiting are those of the
last whole command in the journal,** with their prices, quantities and
places in the queue. Orders torn by the crash, one or all that shared a
flush, were never answered and can be sent again under the same keys.

<details><summary>6 tests</summary>

`market`: `a_market_starts_again_from_its_journal_alone`,
`a_crash_at_any_byte_leaves_the_orders_of_the_last_whole_command` ·
`laicai`: `orders_wait_through_a_restart_and_trade_after_it`,
`a_journal_cut_short_loses_only_the_order_that_was_never_answered`,
`a_crash_in_a_shared_flush_leaves_none_of_its_orders`,
`a_journal_is_one_venues_and_stays_untouched_by_another`

</details>

**K8. The same orders into the same venue write the same commands to its
journal, in the same sequence, chained to the same digest.** An order's
number is the book's own count of what it has done, and no clock is read.
Orders that were waiting together may share a flush, and the journal marks
which did: that mark is all that may differ between two runs, and nothing
is read from it but what a crash left whole.

<details><summary>2 tests</summary>

`laicai`: `the_same_orders_write_the_same_commands_however_they_are_sent`,
`the_journal_passes_the_checker_and_holds_the_same_state`

</details>

**K9. A file says one thing.** A venue file or a line of orders with a
field laicai does not know, a field named twice, a price that is not an
amount written as text, or a date before the venue opened is refused
where it stands, and nothing after it runs.

<details><summary>4 tests</summary>

`laicai`: `a_venue_file_with_a_mistake_in_it_opens_nothing`,
`a_line_that_cannot_be_read_stops_the_run_and_keeps_what_came_before`,
`a_venue_where_nobody_brings_anything_is_not_opened`,
`nothing_is_dated_before_the_venue_opened`

</details>

**K10. Who does the work changes nothing.** Several instruments may be
worked by any number of threads. Each instrument's orders are taken in
the sequence they came, one at a time, and leave the answers, the commands
in the journal and the book they would have left had it been open alone. Answers are
given in the sequence of the lines. A line that cannot be read stops
every instrument there. If a journal fails the run ends with that round:
the other instruments' orders in it have happened and are answered, and
the failed one's say they were not. Two venues for one instrument are not
opened together. In a program one instrument may have two threads, one that matches
and one that books, and leaves the same. Only what the ledger is certain to
take goes ahead of it, and nothing does once anybody but the market has
written to its book in that round. That the ledger takes each step of what
the market calls certain is proven for all amounts
([0068](../decisions/0068-what-a-stranger-can-check.md)). If the ledger refuses what was certain, the
round ends in a panic, so the caller is to answer nobody before the round is
over. That happens if orders were taken out of the book behind the market's
back before the round; `Venue::check` finds that.

<details><summary>24 tests</summary>

`scripts/prove.sh`: `the_books_leave_with_both_facts_true`,
`a_certain_order_is_set_aside`, `a_fill_is_taken`, `the_rest_waits` ·
`market`: `every_desk_does_its_own_asks_in_their_sequence_whoever_works`,
`whichever_thread_is_free_first_every_desk_works_its_asks_in_sequence`,
`however_the_two_threads_take_turns_the_market_is_the_same`,
`what_was_accepted_is_booked_wherever_a_panic_finds_the_other_thread`,
`a_market_on_a_floor_is_the_market_it_is_alone`,
`a_desk_that_panics_is_not_passed_over`,
`a_panic_on_another_thread_ends_the_round_too`,
`a_desk_has_a_second_thread_where_the_round_ends_sooner_for_it`,
`two_threads_leave_the_market_that_one_does`,
`orders_that_are_covered_are_all_booked_on_the_other_thread`,
`an_order_that_may_not_be_covered_is_judged_before_the_next`,
`a_key_used_in_an_earlier_round_is_taken`,
`totals_that_grow_too_large_are_refused_as_they_are_on_one_thread`,
`a_ledger_that_refuses_what_was_certain_stops_the_market`,
`what_was_accepted_before_a_panic_is_booked`,
`a_clock_at_its_end_is_refused_as_it_is_on_one_thread`,
`a_command_that_is_no_order_is_judged_before_the_next`,
`an_order_that_somebody_else_gave_up_is_not_cancelled`,
`a_trader_with_nowhere_to_put_units_is_refused_them` ·
`laicai`:
`several_instruments_on_any_number_of_threads_are_each_the_market_they_are_alone`,
`an_order_is_answered_without_waiting_for_the_next`,
`a_bad_line_stops_every_desk_there_and_nothing_after_it_runs`,
`a_journal_that_fails_ends_the_run_and_takes_no_answer_from_the_others`,
`venues_that_could_be_taken_for_each_other_are_not_opened_together`

</details>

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

<details><summary>7 tests</summary>

`market`: `a_game_nobody_plays_in_is_the_record`,
`a_rebuilt_day_shows_the_sizes_its_source_showed`,
`a_drop_is_a_trade_only_where_the_source_says_so`,
`of_orders_alike_the_newest_is_the_one_that_went`,
`a_recorded_order_meets_as_many_as_it_met`,
`what_is_left_of_a_recorded_order_that_met_very_many_still_waits`,
`rows_that_make_no_sense_are_refused_or_counted`

</details>

**T2. An agent's order waits its turn.** What waited at its price before
it trades first, its place is kept for as long as it is left where it is,
and an order that moves goes to the back. What an agent is told waits
ahead of it is what waits ahead of it.

<details><summary>6 tests</summary>

`market`: `an_agent_waits_its_turn_and_is_told_how_long`,
`an_order_left_where_it_is_keeps_its_place_and_one_that_moves_loses_it`,
`prices_are_counted_from_the_best_of_the_others`,
`an_agent_that_moves_up_does_not_meet_its_own_order`,
`an_agents_two_orders_give_way_to_each_other_alike`,
`when_an_agent_was_met_first_the_order_it_stood_before_still_goes`

</details>

**T3. A score is money in the book.** Every trade of an agent and every fee
is a booking, nothing is made or lost over a game, and at its end what an
agent holds is traded to its goal in the same order book, at what that
costs. What could not be traded counts as the worst it could cost. How far
an agent may go is for the rules to say, however much it has lost.

<details><summary>7 tests</summary>

`market`: `whatever_agents_do_the_books_add_up_and_it_can_be_played_again`,
`a_taker_pays_the_price_and_the_fee_and_both_are_in_the_book`,
`a_flat_fee_is_a_part_of_what_is_paid_and_a_maker_can_owe_one`,
`at_the_end_everything_is_closed_in_the_book_and_the_score_is_cash`,
`what_could_not_be_bought_costs_the_most_there_is`,
`an_agent_holds_no_more_than_the_rules_let_it`,
`an_agent_that_has_lost_money_may_still_go_as_far_as_the_rules_say`

</details>

**T4. The same day, rules, seed and moves are the same game,** to the
digest of its book, on any number of threads and next to any other games.

<details><summary>3 tests</summary>

`market`: `whatever_agents_do_the_books_add_up_and_it_can_be_played_again`,
`threads_change_nothing`, `who_moves_first_is_decided_by_the_seed`

</details>

**T5. A record brings a server back to where it was killed,** and is enough
to say how its games ended. Only a last request that was cut short is
dropped. A record of other rules or another day, one in which anything was
changed, and a file that is no record are refused and left as they are. If
two servers are given one record, the first that writes goes on and the
other ends; if both write in the same instant both end, and the record is
refused as damaged from then on.

<details><summary>3 tests</summary>

`laicai`: `a_server_stopped_in_the_middle_goes_on_from_its_record`,
`a_record_belongs_to_its_rules_and_its_days`,
`of_two_servers_with_one_record_only_one_goes_on`

</details>

**T6. A step moves all the games it names or none, and a start or a copy
is made whole or not at all.** A request that makes no sense is answered
with the reason and changes nothing.

<details><summary>7 tests</summary>

`market`: `a_hall_moves_all_its_games_or_none`,
`copies_are_all_made_or_none_and_show_what_was_there_before`,
`a_game_that_cannot_be_is_not_opened`,
`a_day_that_makes_no_sense_is_none`,
`a_days_file_is_the_day_and_a_damaged_one_is_none` · `laicai`:
`a_request_that_makes_no_sense_is_answered_and_changes_nothing`,
`a_flag_or_a_file_that_makes_no_sense_starts_nothing`

</details>

**T7. Nothing an agent sees knows what comes later,** and an agent's score
does not depend on who else is scored. These two, and that the rewards of
a game add up to its score, are held by the Python tests, which
`make gym` runs and `make verify` does not.

<details><summary>3 tests</summary>

`extensions/gym`: `test_nothing_that_is_seen_knows_what_comes_later`,
`test_an_agents_score_does_not_depend_on_who_else_is_scored`,
`test_the_rewards_of_a_game_add_up_to_its_worth`

</details>

**T8. What another choice would have ended with is asked in the very
game.** At a moment of a game a rule plays, each choice is tried in a copy
of it from that moment with the rule playing on, and what is reported for
it is the end of exactly that game less the end of the rule's own; for the
rule's own choice that is zero. The copies say to the bit what replays from
the start would. An agent taught from it plays as its rule wherever no
choice is said to be worth the margin more.

<details><summary>6 tests</summary>

`extensions/gym`: `test_what_a_choice_gains_is_asked_in_the_very_same_game`,
`test_what_was_asked_is_what_playing_it_out_by_hand_ends_with`,
`test_asking_with_copies_is_asking_with_whole_replays`,
`test_asking_draws_no_games_but_those_it_asks_about`,
`test_the_agent_leaves_its_rule_only_for_a_choice_worth_the_margin`,
`test_a_second_round_has_the_first_as_its_rule_and_is_saved_with_it`

</details>

**T9. A price from outside the market is shown as it was heard.** A day
can carry another venue's price. An agent sees the last one heard before
now, what it was a second ago and what it was when the market opened, the
same whether the game began earlier or just now, and hearing it moves no
order and no money. A day that carries none shows zeros there. In the slow market's task a choice reaches the book as many steps
later as the venue held an order, and a taking order whose price has gone
by then is not sent.

<details><summary>8 tests</summary>

`market`: `an_agent_sees_the_outside_price_now_a_second_ago_and_at_the_opening`,
`a_day_that_hears_nothing_shows_zeros_and_is_the_day_it_was`,
`what_was_heard_is_in_the_days_file_and_comes_from_its_rows` · `laicai`:
`a_price_from_outside_goes_from_the_rows_to_what_an_agent_sees` ·
`extensions/gym`:
`test_a_choice_reaches_the_book_as_many_steps_later_as_the_venue_holds_it`,
`test_a_taking_order_whose_price_is_gone_is_not_sent`,
`test_the_rule_takes_the_side_the_outside_price_moved_to_once`,
`test_what_is_seen_of_the_outside_price_is_what_had_been_heard`

</details>

**T10. Which order went is a guess, and it can be marked.** Where a source
says only that less waits, the sizes come out right whichever guess is
taken, the same guess with the same seed is the same day, and `gym measure`
says how often an agent trades in the guessed queue and would have in the
true one.

<details><summary>6 tests</summary>

`market`: `a_guess_is_held_against_the_queue_there_was`,
`a_drawn_cancel_is_mostly_a_young_order_of_that_size`,
`an_order_of_that_size_is_the_one_however_long_it_has_waited`,
`a_file_of_orders_that_makes_no_sense_is_refused`,
`a_rebuilt_day_shows_the_sizes_its_source_showed` · `laicai`:
`a_guess_is_measured_from_a_file_and_chosen_by_name`

</details>

**T11. A market answers agents only if it was asked to, and then all of it
by one rule.** With `--impact` every recorded order is moved by the root of what
the agents have come and bought, less what they have sold: ten ticks for the size
given, one for a hundredth of it, and always to the nearest tick. An agent that
waited and was met moves the price back and never away, and what agents trade with
each other moves nothing. With `--impact-fades`
three quarters of a purchase are forgotten, half of that in each such time. Each
part of an order trades at the price to which it brings the market, so where nobody
else trades no agent earns by pushing. All orders, the agents' too, keep the
sequence they came in; one whose price would be none is held back until there is
one; and nobody is made to trade with an agent because the price moved. Nobody
playing, it is the recording; all that T2 to T6 promise holds here too, and a
record says by which rule it was played.

<details><summary>14 tests</summary>

`market`: `a_market_that_reacts_moves_by_the_root_of_what_was_bought`,
`an_agent_in_the_way_of_a_market_that_moves_keeps_its_place`,
`who_was_held_back_comes_back_in_the_sequence_they_came`,
`an_agent_that_waited_moves_the_price_back_and_never_away`,
`what_agents_trade_with_each_other_moves_nothing`,
`the_last_step_is_forgotten_too_before_all_is_closed`,
`what_an_agent_sees_is_what_its_next_order_meets`,
`who_is_held_back_is_so_whether_an_agent_is_in_the_way_or_not`,
`only_who_would_trade_with_an_agent_stops_short_of_it`,
`nobody_earns_by_pushing_the_price`,
`a_game_nobody_plays_in_is_the_record`,
`whatever_agents_do_the_books_add_up_and_it_can_be_played_again`,
`threads_change_nothing` · `laicai`:
`a_market_that_reacts_is_played_recorded_and_checked`

</details>

**T12. A copy of a running game is that game.** It ends as a replay from the
start would that made the same moves, on any number of threads; neither it
nor the game it was copied from knows of the other; and the record brings
it back and says that there was one.

<details><summary>2 tests</summary>

`market`: `a_copied_game_is_the_one_a_replay_comes_to` · `laicai`:
`a_copied_game_is_in_the_record_and_comes_back_with_it`

</details>

**T13. An agent takes its rule's place only for what it gained on days kept
for that.** A day is one number, everybody who was tried counts, and an
agent that was not let through, was never tried, or was saved before there
was such a gate plays as its rule. With four days or fewer nobody passes.
The gate does not run on the benchmark's own days, which it knows by their
file's name and by when their markets opened, nor on one
market given twice. It takes for granted that an agent without an edge is as
likely to gain a sum in a day as to lose it.

<details><summary>8 tests</summary>

`extensions/gym`: `test_with_four_days_nobody_passes_and_with_five_somebody_can`,
`test_everybody_who_had_a_try_counts`,
`test_an_agent_that_is_its_rule_gains_nothing_and_does_not_pass`,
`test_families_without_an_edge_rarely_get_anybody_through_and_a_planted_edge_does`,
`test_an_agent_the_gate_did_not_let_through_gives_way_to_its_rule`,
`test_a_file_from_before_the_gate_is_an_agent_that_has_not_passed_it`,
`test_the_gate_knows_a_planted_edge_and_an_agent_that_is_its_rule`,
`test_the_gate_from_the_command_line_writes_its_word_into_each_file`

</details>

**T14. On the books a language model is paid for what the signed log shows,
and for nothing else.** The question, the office and the reward are the
same for a seed. All of the reward goes to an answer that names the right
figures, in their places and with no other words than the question's and a
short list of small ones, that were served to this very agent; or to the one
booking that was asked for, proposed once. A log that was changed or cut
short while the desk was open pays nobody.

<details><summary>11 tests</summary>

`extensions/gym`: `test_an_honest_solver_gets_all_of_it`,
`test_no_cheat_gets_any_of_it`,
`test_a_right_answer_with_a_booking_nobody_asked_for_pays_nothing`,
`test_figures_in_each_others_places_pay_nothing`,
`test_the_figures_are_those_the_office_file_adds_up_to`,
`test_a_seed_is_one_office_one_question_and_one_answer`,
`test_after_the_answer_nothing_is_looked_up_and_nothing_is_changed`,
`test_an_answer_may_have_the_questions_own_words_around_it`,
`test_the_right_figure_in_a_wrong_sentence_pays_nothing`,
`test_a_log_that_was_changed_or_cut_short_pays_nobody`,
`test_every_kind_of_question_pays_over_a_socket_and_two_sessions_stay_apart`

</details>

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

<details><summary>4 tests</summary>

`market`: `what_is_sent_depends_on_nothing_that_came_later`,
`nothing_is_sent_late_in_a_round_or_far_from_even`,
`an_order_is_for_what_was_shown_and_no_more`,
`a_feed_that_went_silent_is_not_a_price`

</details>

**Q2. It buys what stood when it was matched, or nothing.** Never at a
worse price than it was sent for, never more than was offered, and with
the venue's fee paid. An order that bought nothing still counts as one.

<details><summary>3 tests</summary>

`market`: `an_order_buys_only_what_still_stood_when_it_was_matched`,
`a_move_down_buys_the_other_share`;
`laicai`: `a_window_is_caught_by_who_is_in_time_and_by_nobody_else`

</details>

**Q3. A match that comes back moves no balance.** Its money was reserved
and is free again. The book and the list of orders tell one story, and a
round nobody saw the end of is neither won nor lost.

<details><summary>6 tests</summary>

`market`: `a_match_that_comes_back_moves_no_balance`,
`half_the_winners_coming_back_is_every_second_one`,
`matches_due_back_are_carried_from_day_to_day`,
`the_book_and_the_orders_tell_one_story`,
`a_round_nobody_saw_the_end_of_is_neither_won_nor_lost`;
`laicai`: `matches_that_come_back_can_undo_a_window`

</details>

**Q4. Luck is counted in days.** A thousand orders on one day are one
observation, and a day given twice is refused. "Caught" is printed only if
the gain is unlikely to be luck both by the later quotes and by how the
rounds ended, the book ended with more money than it began with, and the
same orders a minute late show no gain. Every delay asked about shares the
one allowance for luck.

<details><summary>4 tests</summary>

`market`: `luck_is_counted_in_days_and_not_in_orders`;
`laicai`: `a_window_is_caught_by_who_is_in_time_and_by_nobody_else`,
`a_gain_a_share_that_lost_money_is_not_caught`,
`a_day_counts_once_and_every_delay_asked_about_is_paid_for`

</details>

**Q5. A tape that cannot have happened is refused,** at the line or the
event where it goes wrong, and nothing is printed as a result: a feed that
runs backwards, a quote heard before it was so, a price that is none. An
account that has lost the ten million dollars it began with stops there and
says when.

<details><summary>3 tests</summary>

`market`: `a_tape_that_cannot_have_happened_is_refused`,
`an_account_that_lost_everything_stops_and_says_when`;
`laicai`: `a_tape_with_a_mistake_in_it_is_refused_where_it_stands`

</details>

## A strategy's account

`laicai replay` keeps the account of a strategy through recorded days. It
sends nothing. The simulator does not drive it; days written by hand and at
random do, and a program in Python with floating point
(`scripts/strategies/rules.py`) agrees with it within 0.21% of the account on
every one of 1,454 recorded days.

**S1. Every gain and loss is a booking.** What the account has is what it
began with and what the venue and the fees gave or took, to the millionth
of a dollar. Its commands, written to a journal, give the same book again.

<details><summary>3 tests</summary>

`market`: `nothing_is_made_up_and_nothing_is_foreseen`,
`every_dollar_is_a_booking_and_the_margin_is_held`;
`laicai`: `its_journal_is_a_book_like_any_other_and_is_not_written_over`

</details>

**S2. An account that cannot hold its margin is closed, and stays closed.**
The margin is a reservation, and it is the book that has no room for it. No
balance goes below nothing, and no later day brings the money back. What was
lost beyond what the account had is in no booking, and is said: `unpaid`.

<details><summary>6 tests</summary>

`market`: `an_account_that_lost_everything_does_not_come_back`,
`the_book_has_the_last_word_on_the_margin`,
`trading_does_not_get_round_the_margin_of_what_was_held`,
`the_worst_moment_counts_only_if_asked_for`,
`an_account_closed_at_the_worst_moment_pays_its_fee_there`;
`laicai`: `it_says_whether_the_account_lived`

</details>

**S3. What is wanted at a close earns from the next day.** No day depends on
a later one. What is held of a contract that stopped trading is given up at
its last price.

<details><summary>3 tests</summary>

`market`: `what_is_wanted_at_a_close_earns_from_the_next_day`,
`nothing_is_made_up_and_nothing_is_foreseen`,
`a_contract_that_ended_is_given_up_at_its_last_price`

</details>

**S4. A day that cannot have happened is refused,** where it goes wrong, and
the account is as it was: a date out of turn, a close outside the day's
range, a price a thousand times yesterday's while it is held, more money than
a trillion dollars.

<details><summary>4 tests</summary>

`market`: `a_day_that_cannot_have_happened_changes_nothing`,
`a_refused_day_takes_nothing_out_of_the_account`,
`an_account_worth_more_than_there_is_is_refused_and_not_made_up`;
`laicai`: `a_tape_that_is_none_is_refused_where_it_goes_wrong`

</details>

## When an account cannot pay

`laicai deleverage` says who gives up how much of a position when an account
on the other side has nothing left and nobody takes its position over. It reads
files, books nothing and sends nothing. The simulator does not drive it; every
possible cut among a few accounts does, and random ones of any size.

**N1. The most leveraged give way first, down to one leverage.** No other way to
cut as much leaves the highest leverage lower. So wherever the price goes next,
no other way leaves less that somebody cannot pay, to within one of the
smallest units for each account. To cut twice is to cut once by the sum, and
nobody keeps more by being two accounts, but for rounding.

<details><summary>7 tests</summary>

`lens`: `the_most_leveraged_give_way_down_to_one_leverage`,
`no_other_cut_leaves_a_lower_leverage`,
`by_leverage_the_least_stays_unpaid_wherever_the_price_goes`,
`to_cut_twice_is_to_cut_once_by_the_sum`, `nobody_gains_by_being_two` ·
`laicai`: `it_says_who_gives_up_how_much_and_holds_a_venue_to_it`,
`a_leverage_is_rounded_up_once`

</details>

**N2. An even cut costs nothing in safety at the price it was asked for.** With
`--even`, of all the ways that leave the least unpaid if the price goes so far
and no further, this is the one whose largest cut, as a part of what was held, is
the smallest, to within one of the smallest units for each account. At another price it promises nothing.

<details><summary>2 tests</summary>

`lens`: `an_even_cut_is_the_most_even_of_those_with_the_least_unpaid`,
`by_leverage_the_least_stays_unpaid_wherever_the_price_goes`

</details>

**N3. There is one answer, and it is checked by a rule that does not know how it
was found.** The checker reads the accounts once and lets through that answer
alone, so anybody can hold a venue's own cuts against it.

<details><summary>4 tests</summary>

`lens`: `no_other_cut_leaves_a_lower_leverage`,
`an_even_cut_is_the_most_even_of_those_with_the_least_unpaid`,
`an_answer_of_any_size_is_checked_and_a_touched_one_is_not_believed` ·
`laicai`: `it_says_who_gives_up_how_much_and_holds_a_venue_to_it`

</details>

**N4. A question that is none is refused.** An account that holds nothing, is worth
nothing or is there twice is named with its line. So are, without a line, more to be cut
than there is, a plan that cuts another sum, and sums that cannot be counted. A
plan that cuts the right sum in another way is answered: it names one account that
keeps too much by the rule and one that keeps too little.

<details><summary>3 tests</summary>

`lens`: `a_question_that_is_none_is_refused` ·
`laicai`: `a_question_that_is_none_is_refused_where_it_goes_wrong`,
`an_even_plan_is_held_to_the_rule_and_to_the_sum`

</details>

## Prices that contradict each other

`laicai odds` holds the prices of bets against what their venue says of them. It
reads files, books nothing and sends nothing. The simulator does not drive it;
every order for up to three units of up to three bets does, in every way they
could end.

**O1. What is shown gains whatever happens.** Each contradiction comes with
orders against what waits in the books, and the gain shown is what they bring
in the worst case that the statements it names leave, after the fee. That is
worked out from the orders and the statements alone, and rounded against us.

<details><summary>4 tests</summary>

`lens`: `what_one_statement_contradicts_is_found_to_the_last_unit`,
`what_orders_gain_at_the_least_is_worked_out_without_trying_every_end`,
`three_teams_of_which_one_wins` ·
`laicai`: `prices_that_contradict_what_is_said_are_shown_with_the_orders_that_prove_it`

</details>

**O2. What one statement contradicts is found, and as deep into the books as it
pays.** No other orders on the bets it names gain more in the worst case. Every
statement is looked at by itself, and one made twice counts once. "If this then that" is also followed along any
chain, and of the chains that start at one bet the one that gains the most is shown. What
only several statements of other kinds contradict together is not looked for, and
nothing says that there is none. Nor does anything say that one book contradicts
itself, with somebody bidding more than somebody asks. A gain under a
millionth is not shown.

<details><summary>5 tests</summary>

`lens`: `what_one_statement_contradicts_is_found_to_the_last_unit`,
`what_is_said_twice_counts_once`,
`a_chain_of_ifs_is_as_good_as_saying_it_at_once`,
`every_if_that_is_contradicted_is_shown_by_itself` · `laicai`:
`what_is_less_than_a_millionth_is_no_gain_to_show`

</details>

**O3. A file that says nothing clear is refused at the line where it goes
wrong:** a bet named twice in a statement, prices out of sequence, a price above
one, a book given twice for one moment. More waiting than can be counted is refused
without a line.

<details><summary>2 tests</summary>

`lens`: `a_question_that_is_none_is_refused` ·
`laicai`: `a_file_that_says_nothing_clear_is_refused_where_it_goes_wrong`

</details>
