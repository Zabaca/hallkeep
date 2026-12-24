# What must be refused

Each row has at least one test that fails if the refusal is removed. The builder who covers a row writes the test's name in it. A row without a name is not done. Where the rows come from: [docs/research/proving-it.md](research/proving-it.md).

Tests run against a fixture of two organizations with a person in both. Every API route is run as organization B on organization A's ids.

| # | Must be refused | Test |
|---|---|---|
| R1 | Redirect address that is not an exact match, including `user@host` and `//host` tricks | |
| R2 | Any redirect to an unregistered address, also on an error or `prompt=none` | |
| R3 | Code used twice (its tokens end too), expired, from another app | |
| R4 | Code sent with another redirect address | |
| R5 | `code_verifier` when no challenge was sent; a missing or wrong one when it was; PKCE `plain` | |
| R6 | A response without `iss` | |
| R7 | Refresh token replayed (its family ends), from another app, or after access ended | After access ended, the decision: `core` `access::nobody_goes_on_in_an_app_who_may_not`; in the store `access::a_sign_in_to_an_app_holds_until_something_ends_it`. The rest: ticket 11 |
| R8 | 307 after a password post; a sign-in page inside a frame | The frame: `hallkeep` `pages::no_page_is_framed_kept_or_sent_on`. No password is asked for yet; signing out answers 303 (`pages::a_session_cookie_is_new_with_each_sign_in_and_over_with_sign_out`). The password: with its ticket |
| R9 | Session id unchanged after sign-in; a session alive after offboarding | In the store: `sessions::each_sign_in_and_each_step_up_makes_another_session`, `sessions::a_cookie_is_never_used_for_two_sessions`, `roles::ending_a_membership_ends_all_that_rests_on_it`, `roles::two_organizations_parting_with_someone_at_once_sign_them_out`. The cookie: `hallkeep` `pages::a_session_cookie_is_new_with_each_sign_in_and_over_with_sign_out` |
| R10 | A pending second step moved to another person | |
| R11 | An outside login finished in another browser | |
| R12 | Linking by an unverified email; matching on anything but issuer and subject | |
| R13 | A different answer or time for people who do not exist | Passkeys: `hallkeep` `passkeys::nobody_can_tell_whether_a_passkey_is_known`. Other ways in: with their tickets |
| R14 | A link built from `Host` or `X-Forwarded-Host` | `hallkeep` `setup::no_header_of_a_visitor_changes_a_link` |
| R15 | Front check: original address or identity headers sent by the visitor, a malformed cookie, path tricks | |
| R16 | A front check's cookie used as a session, or at another app | |
| R17 | Any id from another organization, on every route, and creating with a chosen id | In the store: `walls::no_scope_reaches_the_rows_of_another`, `walls::the_walls_hold_for_a_login_that_owns_the_tables`, `walls::a_table_without_walls_is_noticed`, `walls::a_policy_that_forgets_the_organization_is_noticed`, `groups::a_query_refuses_another_organizations_id_without_the_walls`. The routes: `hallkeep` `api::no_route_reaches_another_organization`, `api::nobody_can_tell_whether_something_of_another_organization_exists`, `api::an_outside_login_opens_nothing_of_other_organizations`. A chosen id: `api::what_is_sent_wrong_is_refused_in_words_and_changes_nothing` |
| R18 | A one-time thing used by more than one of 50 parallel tries | Codes: `scope::of_50_uses_of_a_code_at_once_one_wins`. Step up: `sessions::of_50_step_ups_of_a_session_at_once_one_wins`. A passkey's step: `signin::a_step_is_taken_once_in_time_and_by_its_own_browser`. Setup, 20 at once: `signin::of_20_setups_at_once_one_wins`. A recovery link: `signin::an_owner_is_recovered_once_and_it_is_written_down` |
| R19 | Granting, changing or removing a role above one's own | `core`: `roles::nobody_changes_a_role_above_their_own_and_an_owner_stays`. In the store: `roles::nobody_changes_a_role_above_their_own`, `roles::someone_who_lost_their_role_meanwhile_changes_nothing`, `roles::an_organization_keeps_an_owner`, `roles::an_agent_does_what_its_key_allows_while_it_lasts`. A key's role: `hallkeep` `api::nobody_makes_or_ends_a_key_above_their_own_role`, and in the store `manage::no_change_is_made_by_someone_who_stands_there_no_more`. An invitation's: ticket 13 |
| R20 | Input that makes the program panic or hold unbounded memory | The API: `hallkeep` `api::what_is_sent_wrong_is_refused_in_words_and_changes_nothing`, `api::a_caller_who_asks_too_much_is_told_to_wait_and_others_are_not`. What apps and other login servers send: with their tickets |
| R21 | A person who is disabled, ended or without access, by every way in | The decision: `core` `access::nobody_opens_an_app_who_may_not`, `access::nobody_acts_in_an_organization_who_may_not`; in the store `access::each_reason_to_refuse_is_found`, `access::only_members_act_inside_an_organization_and_as_what_they_are`, `sessions::a_disabled_person_has_no_session`. Each way in: with its ticket |
| R22 | A sign-in that lacks a proof the organization requires, or has it only from another organization | `core`: `session::what_was_proven_is_held_against_the_rules`, `session::an_outside_login_proves_nothing_to_another_organization`. In the store: `access::a_proof_from_another_organizations_login_does_not_count`, `sessions::time_away_is_not_hidden_from_a_stricter_organization`, `access::rules_that_cannot_be_read_let_nobody_in` |
| R23 | A write to the API from another site, using the console's session | `hallkeep` `api::a_change_with_the_consoles_session_comes_from_our_own_page` |
| R24 | Passkey: replayed, wrong origin, another person's, missing user verification, bad signature | `hallkeep` `passkeys::a_passkey_that_lies_is_refused`, `passkeys::a_passkey_signs_in_nobody_but_its_own_person`, `passkeys::an_answer_counts_once_in_time_and_in_the_browser_that_was_asked`, `passkeys::a_new_passkey_that_lies_is_not_kept`, `passkeys::a_step_is_good_only_for_its_own_button` |
| R25 | Too many tries at a password or code, spread over connections and program copies | |
| R26 | An agent's risky change without approval; an agent approving, or turning approval off | |
| R27 | Applying a plan after what it read has changed; a plan from another organization | |
| R28 | Starting without the key ring, with the wrong one, or with a database role that skips row security | The role: `setup::a_role_that_skips_the_walls_is_refused_before_anything_is_changed`, `setup::a_superuser_works_as_the_role_without_its_powers`, `setup::a_role_that_skips_the_walls_is_told_how_to_stop`. The key ring: `hallkeep` `keys::a_database_opens_only_with_every_ring_key_it_was_used_with`, `keys::two_copies_with_different_new_key_rings_do_not_both_start`, `serve_starts_with_its_key_ring_and_stops_when_told` |
| R29 | A value encrypted for one row or purpose, opened as another | `keys`: `a_sealed_value_moved_elsewhere_does_not_open`, `a_sealed_value_with_any_bit_flipped_does_not_open`, `another_ring_does_not_open_a_sealed_value`, `a_private_key_opens_only_in_its_own_row` |
