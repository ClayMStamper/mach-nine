# What can go wrong

Every way this program is known to be able to fail, what it does about it, and the
test that brings it about on purpose. A failure may end in the right result or in a
plain refusal. It may never end in silence, or in input landing in the wrong place.

**Found** marks those that a test, a log or a reading of the code showed to be real
in version 0.4, and that 0.5 fixes. Tests are in `src/` unless a file is named.

## The wrong place

| What happens | What it does | Test |
| --- | --- | --- |
| Another program comes to the front between two steps | Stops; nothing is typed | `ground`: nothing_is_typed_into_a_window_that_jumps_in_front, a_program_that_arrives_between_two_turns |
| Another window **of the same program** does. **Found** | The same. It used to look only at the program | `roam`: another_window_of_the_same_program |
| A window arrives in the middle of a long text. **Found** | Typing stops within 16 characters, and says how far it got | `faults`: a_window_that_arrives_in_the_middle_of_a_text |
| The window being filled in closes, and the one behind has a field of the same name. **Found** when a test wrote a note into a real program | A step reads only the window it is meant for, and only a press can lead to another. The plan stops, and says that the window is gone. Before, all 200 steps of the test went on into the wrong one. The window is checked again before every single key | `faults`: what_was_meant_for_a_closed_window |
| A window never says what tabs it has. **Found** when a search hung for nine minutes | Every window gets 1.2 seconds. One that has not answered is left out, and not asked again until it does | `roam`: a_frozen_window_holds_nothing_up |
| Calculator, Settings and other Store apps all look like one program. **Found** | Each is told by the app inside the frame, for guards and permissions alike | `roam`: any_tab_of_any_window |
| A window that was just minimized still counts as in front. **Found** | It is restored before it is used | `roam`: a_window_put_away |
| Windows refuses to bring a window to the front, most often when a program run as administrator is there. **Found** | A new process puts a speck of its own in front, which Windows allows once, and hands the front on | `faults`: a_window_comes_forward_even_if, and a_window_run_as_administrator if one is open |
| "[7]" or "1" is taken for part of some title. **Found** | Too vague: only a whole title or a whole word will do | the_window_that_is_meant |
| "page 1" also fits "page 10" | Whole titles and whole words come first | the_window_that_is_meant, a_title_always_finds_itself |
| The page moves, redraws, or is covered as it is clicked | Aims again; refuses if covered | `ground`: a_button_that_moves, a_banner_in_the_way, a_control_from_a_page_that_is_gone |
| A browser draws its own alert over the page, and answers "the page" when asked what is there. **Found** | The alert can be read and pressed, and stops what was planned for the page | `faults`: an_alert_in_the_way |
| Ctrl, Shift or Alt is held down. **Found** | Let go of first, or words become commands | `faults`: a_key_that_is_held_down |
| A place outside the picture is clicked. **Found** | Refused | numbers_are_whole_and_places_are_in_the_picture |
| A program runs as administrator, or the PC is locked. **Found** | Says so. Windows drops such input without a word | not brought about: it takes an administrator |

## The wrong answer

| What happens | What it does | Test |
| --- | --- | --- |
| "No" picks "Not applicable", or nothing picks the only option. **Found** | A beginning only counts if it is whole words; nothing means nothing | an_option_is_chosen_only_when_it_is_the_one_meant, the_order_of_a_list_never_decides |
| A search offers "United States Minor Outlying Islands" a moment before "United States". **Found** | Something merely close has to hold still first | `faults`: every_odd_field |
| Two options with the same name. **Found** | Neither, if they are in two places | not brought about |
| A field changes, forgets, or refuses what it is given | Read back, and reported as it reads | `faults`: every_odd_field |
| A tab in an answer moves to the next field, which gets the rest. **Found** | Becomes spaces in a form | `faults`: every_odd_field |
| Line ends from an old Mac are lost, or rich text swaps spaces. **Found** | Taken for what they are | a_page_may_format_a_phone_number, what_a_field_holds |
| 31 April. **Found** | Refused | dates_are_year_first_and_possible |
| Notepad loses characters that are typed fast, now and then the end of a burst. **Found** | Real keys where there are any; it watches each burst land, and types a lost end again. Anything else that is wrong is reported | only_a_lost_end_is_typed_again, `roam`: a_text_editor_is_a_field |
| A text editor's page looks like a web page, so its text was never told. **Found** | It is a field | `roam`: a_text_editor_is_a_field |
| A new page is waited for, and something else comes to the front. **Found** | Only a window of the browser counts | `ground`: a_page_is_opened_and_read |
| A list's options, or a question's name, contain the marks that a kept path is written with. **Found** | Replaced or passed over, and still found | a_way_tells_what_every_list_offers |
| A field takes at most 5 characters, and is set to 7 | **Not caught.** Windows does not say what the limit is, and the page shows all 7 | none |
| A browser can be read a moment before the page in it, and its own buttons pass for the page. **Found** | Waits for the page | `roam`: claude_gathers shows it as an extra turn. the_first_look checks it without Claude, but does not bring it about: the old version passes too |

## Done twice, or not at all

| What happens | What it does | Test |
| --- | --- | --- |
| A list item has a tab in it. **Found** | Recognized next time. It used to be done again on every run | an_item_with_tabs_in_it |
| A crash leaves half a line in the ledger. **Found** | The next line starts on its own | a_line_cut_short_by_a_crash |
| The ledger cannot be read. **Found** | Everything is left for the user to check. It used to start from nothing | a_ledger_that_cannot_be_read |
| A list saved by an old PowerShell, in UTF-16. **Found** | Read | lists_are_read_however, `front`: a_list_saved_by_an_old_powershell |
| Claude dies after Submit was pressed | "Uncertain", and never tried again by itself | `front`: a_claude_that_dies_costs_one_item |

## Without a yes

| What happens | What it does | Test |
| --- | --- | --- |
| Enter in a terminal, the Run box or the Start menu runs what was typed. **Found** | Asks, and shows the line. It used to ask only before opening a shell | `faults`: nothing_runs_in_a_terminal |
| Enter hides in a row of keys, or goes by another name (`ctrl+m`, `alt+s`). **Found** | Asks all the same | enter_and_space_can_send, `faults`: nothing_runs_in_a_terminal |
| Nobody answers | That is a no | `ground`: nothing_is_submitted_without_a_yes |

## Falling silent

| What happens | What it does | Test |
| --- | --- | --- |
| The front end is killed in the middle of a step. **Found** | The tool server goes too, at once, and the next run tidies up. It used to work on alone, for up to half an hour | `front`: nothing_outlives_the_front_end |
| Claude says nothing for three minutes. **Found** | A list gives up that item; a single task says so | `front`: a_silent_claude_is_given_up |
| Claude dies in a conversation. **Found** | Another takes its place | `front`: another_claude_takes_over |
| One bad byte, or noise between the lines. **Found** | Passed over. It used to be taken for the end | `front`: noise_between_the_lines, `faults`: no_call_however_mangled |
| Something in the tool server breaks. **Found** | That call fails, and the next one gets its chance | `faults`: no_call_however_mangled |
| A call comes as text, as one step, or half nonsense | Taken if it is clear, refused whole if not | steps_are_taken_however_they_come |
| `watch` cannot have its hotkey. **Found** | Refuses to start. It used to run with no way to stop it | none: seen by hand |
| No monitor is on. **Found** | No picture, rather than an empty one that ends the conversation | no_monitor_means_no_picture |

## The show gets in the way

| What goes wrong | What it does | Test |
| --- | --- | --- |
| The pointer or frame catches a click, or hides what is under it from Mach Nine | Its windows let every click through, and never take the front | `show`: the_show_is_in_nobodys_way |
| It makes the browser slow, and unsure of what is under the pointer. **Found**: a frame in one window across the field, though see-through and hollow, cost half as much time again, and presses failed as "covered" | The frame is four strips, the pointer stands beside its target, and the show asks other programs nothing | `show`: at_full_speed_the_show_is_free, the_show_is_not_under_the_pointer |
| It ends up in the pictures that Claude gets | Windows leaves them out; if it cannot, there is no show | `show`: the_show_is_in_nobodys_way |
| The show fails or hangs | It has its own thread, and is never waited for | by design |
| It stays on screen after the work | It goes when the round is over or stopped | `show`: stopping_does_not_wait_for_the_show |
| At a low speed, stopping or speeding up has to wait for the step to end | Every wait looks for both, about ten times a second | `show`: stopping_does_not_wait_for_the_show, the_speed_changes_in_the_middle_of_a_step |
| Slowing down leaves time between aiming and pressing | The waits are before the aim and after the press; 80 ms for the hand to rest is the only one between | by design |
| "The pay is 100, not so fast" is taken for an order about speed, or the other way round | Only words that are about nothing else count | `pace`: orders_about_speed_are_understood, what_is_about_the_task_is_left_alone |
| Ctrl is still down from the hotkey when it clicks | It lets go of held keys before each click | by design |

## A notification has the keyboard

| What goes wrong | What it does | Test |
| --- | --- | --- |
| A notification of Windows takes the front and refuses to give it up, so no window can be reached. **Found** when it failed 32 test runs in a row | After the polite ways, it clicks an empty part of the title bar of the window it wants: no tab, no button, nothing on top | `roam`: a_notification_that_keeps_the_keyboard_is_got_past, with a real one |
| A page that opened meanwhile never had the keyboard, and never says what is in it: fields in plain sight, and none to be found | Going to a browser window that says nothing takes the front from it for a moment and gives it back | the same |

## The app

| What goes wrong | What it does | Test |
| --- | --- | --- |
| The box takes the front in the middle of a step, and the rest is typed into it | It waits for the step to end first, and the step waits before the next one | `bar`: the_user_can_change_their_mind_on_the_way |
| Work goes on behind the box while the user is typing | Every step, field and wait stops for it | `bar`: the_user_can_change_their_mind_on_the_way |
| The status line covers what is to be pressed, or is read as part of the screen | It lets clicks through, is left out of pictures and lists of windows | `bar`: from_the_box_to_the_answer |
| Left open all day, it keeps other runs from the mouse | Idle, it lets go when another one asks | `bar`: an_idle_app_makes_way_for_another_run |
| A prompt of several lines arrives as its first line | Line breaks are carried along | `bar`: from_the_box_to_the_answer |
| Claude is not installed, or its process dies | The reason is under the box, and the next prompt starts afresh | `bar`: it_says_why_nothing_happens |
| "Slower" is taken for a task | Orders about speed never reach Claude | `bar`: the_slider_goes_from_mach_1_to_mach_9 |

## The first real applications

Five were sent on a hosted job site. What went wrong there:

| What happens | What it does | Test |
| --- | --- | --- |
| The user changes their mind in the middle of a list. **Found** | `mach9 say` reaches the round at work, the one ahead and all to come. The run had to be killed before | `front`: a_list_takes_directions, `bench`: a_list_is_directed_on_the_way |
| They say it after the end was planned | Held back until it has been read | `front`: what_was_planned_before_the_last_word |
| They say it as Claude is closing. **Found** | It is asked once more, with the words | `front`: a_list_takes_directions |
| Claude also tries to keep the change for good, and nobody answers. **Found** | It took silence for a no, and stopped that item. In a list nothing is asked, and the change holds for the rest of it. An unanswered dialog is never called a refusal | `faults`: a_preference_in_the_middle_of_a_list, `bench`: a_list_is_directed_on_the_way |
| It waits for one wording and the site has another: 90 s lost. **Found** | A wait takes several wordings | `bench` |
| It waits for a button that is there but out of sight: 20 s lost, twice. **Found** | After 4 s, anywhere on the page will do | `bench` |
| The file field is one pixel wide, for accessibility only, and its button is beside it: "covered", on two forms of five. **Found** | The button is pressed instead, never one that takes a file away | `ground`: a_form_built_like_the_real_one |
| The star of a required question is a text of its own, so the question was taken to be "*". It could not be answered by name, and a new one could pass unnoticed at Submit. **Found** | The question is what stands before the star | a_star_of_its_own_is_not_the_question, `ground`: a_form_built_like_the_real_one |
| It gives up after pressing Submit and the reason is lost. **Found** | The reason is in the ledger | `front`: a_list_takes_directions |

## The second batch of real applications

All in 1.0.0, on Greenhouse and Ashby. The practice form `?hosted` copies how those two build
their forms.

| What goes wrong | What it does | Test |
| --- | --- | --- |
| A required list shows its answer beside an input that stays empty. It counted as unanswered, and Submit was refused for good | The answer is read where it is shown, also when scrolled out of sight. "Select..." is no answer | `hosted`: a_hosted_form_goes_through |
| The same for a list that shows its answer in some way not thought of yet | Where it is a matter of opinion, the first press is refused and says why, and the second one counts. An empty text field is no matter of opinion | `hosted`: a_list_without_an_answer_is_still_missed, an_empty_field_never_goes_out |
| **A press lands where the button was before the page scrolled.** Edge tells of new places up to 525 ms late, and until then all its answers agree with each other. The practice page, asked what was hit, named another field | A picture from before each scroll shows whether anything moved. If so, nothing is believed until 620 ms after the last movement; if not, there is no wait | `hosted`: every_press_lands_where_it_was_meant_to |
| Asked about a spot while its page moves, Edge goes on giving the old answer for that very spot, for good. Yes, No and the entries of lists were "covered" by nothing, mostly below full speed | It asks only once the page is at rest, and then about other spots on the same button, with more proof | the same |
| Trying other spots could press what lies on top | It never did in 12 tries at each speed | `hosted`: what_is_under_a_veil_is_not_pressed |

## The third batch of real applications

Ten forms on five hosts. All of these were **found** there, and are fixed in 1.2.1. The practice
page `tests/ground/host.html` has the hosts' own markup, and is also shown in a frame of another
site, and in a browser that tells all it can, as it does for a screen reader.

| What happens | What it does | Test |
|---|---|---|
| **A choice is reported as made, and was not.** What was typed to search a list reads like the answer in the field, whether it was chosen or not | The last letter is left out of the search, so the whole answer can only come from the choice. If none is made, the search is taken back out | `hosted`: a_choice_that_is_not_taken_is_no_success |
| A drop-down lands on the answer after the right one. The page is laid out with lists, and their items were counted as options, but only in a browser that names them | Only what can be selected is an option | `hosted`: items_of_the_page_are_no_options |
| In a frame of another site, a browser goes on saying "the page" for a spot once the page around it has scrolled, and "covered" was the end of it | If it is the frame's own page twice, the control itself is told to act, which can reach nothing else | `hosted`: a_form_in_another_sites_frame, a_talkative_frame |
| An open list lies over a button, and the browser names the button | If the right answer is the first that the search found and the field has the keyboard, Enter chooses it | the same |
| A file field is hidden behind a button before it, a label or a drawing, or its group has three buttons | The field itself is told to open the file window | the same |
| A list of countries shows only a flag and "+1", so it counted as empty and Submit was refused | The number to dial stands for its country | a_number_to_dial_stands_for_its_country |
| Once "Yes" is on, the browser still says that "No" is required and invalid | A set of round buttons is answered when one of them is on, and not before | `hosted`: round_buttons_without_an_answer |
| A list that asks a server says "Loading" for longer than the wait | It is given six seconds more | `hosted`: the_hosts_own_markup |
| A field has no name, only a question above it | It goes by that question, if there is only one such | a_field_without_a_name_goes_by_the_question |
| The file window counts as a stranger in a list with several windows | A window's own dialogs belong to it | not brought about: files are now attached without pressing twice |

The tests had a fault of their own. The app is found by the class of its window, so with the
user's own app open they typed into that one, and it asked the real Claude. They now refuse to run.

## A question nobody could see

In 1.0.1 a task froze on a heading called "Pay, resume and odds".

| What goes wrong | What it does | Test |
| --- | --- | --- |
| **The question whether something may be pressed is hidden.** Claude starts its tools hidden, and Windows applies that to the first dialog they open. A single task has no time limit for an answer, so it waited for ever | A guard outside of the dialog brings it into sight within a third of a second, however it came to be hidden | `ground`: a_real_payment_is_asked_about_in_sight_and_given_up_in_time; `bar`: a_question_never_waits_unseen |
| The question opens on another screen than the work | It opens over the window it is about | the same |
| It gets lost behind something | The app says "Needs your answer", and Ctrl+Alt+9 brings it to the front | `bar`: a_question_never_waits_unseen |
| Esc twice does nothing while a question is open | It stops everything, the question too | `ground`: stopping_everything_closes_the_question |
| A heading that only unfolds something counts as a payment, because it begins with "Pay" | "Pay", "post", "format" and "transfer" are let off if all the press does is unfold. "Submit" and the like never are | `ground`: a_heading_that_only_unfolds_is_no_payment |
| The tests answered a question that could not be seen, and passed | They start the tools hidden, as Claude does, and answer only what is in sight | all of them |
| A tool server stays behind at the end and keeps a processor core busy, caught in the clean-up of the accessibility library | It leaves without that clean-up | `faults`: a_tool_server_is_gone_when_nobody_asks_any_more |

## What costs too much

Ten real applications read 4.7 million tokens, 2.8 million of them on one that was never sent.

| What goes wrong | What it does | Test |
| --- | --- | --- |
| **One item goes on and on.** Every turn reads all before it again | At 100,000 tokens it is set aside for the user, between two steps, with its window open. After a final press it is `uncertain` | `thrift`: an_item_that_costs_too_much_is_set_aside |
| The same step fails again and again | Three times is the end. Numbers do not count, so "Button 1" and "Button 2" are the same | `thrift`: what_keeps_going_wrong_is_given_up |
| Each failure is followed by a picture of the whole screen, which every later turn reads again | The field in question with its label, a seventh of that. The whole screen if asked once more | `thrift`: a_picture_shows_what_failed_and_no_more |
| A place in an old picture is taken for one in the latest | Each picture says that x and y refer to it alone, and a place outside of it is refused | the same |
| **A saved answer goes to the wrong question** | The whole name has to fit. What fits two fields, or has two answers, is left to Claude. Nothing is put in on a page with a password field, in another window, or after the final press | `thrift`: an_answer_to_something_else_is_not_used; answers_go_by_the_whole_name |
| It overrules what the user wants for this one item | What Claude fills in goes first, before and after | `thrift`: what_claude_fills_in_goes_before_what_is_saved |
| It does not go in | The step stops and says so, once. Claude sees to it | `thrift`: a_saved_answer_that_does_not_fit_is_said_once |
| A page that Claude has not seen has a question of round buttons that the page draws itself. They are a pixel in size, and were left out of what is new | Then the question around them is what is new, and Submit is held back | `thrift`: an_answer_to_something_else_is_not_used |
| Claude names several confirmations and one is part of the opposite: "not successfully submitted" | Words after "not", "unable", "once" and the like are no proof. Nor are any without a final press before them | words_that_say_the_opposite_are_no_proof |
| The confirmation is worded in yet another way, and 15 seconds go by | Once the form is gone and the page is at rest, it says so after 3 | `thrift`: other_words_than_expected_are_said_soon |

## Seen on twenty real forms

All in 1.3.0, over eight application hosts. `tests/ground/host.html` copies the first four.

| What went wrong | What happens now | Test |
| --- | --- | --- |
| The host puts in an old file by itself. The only button there removes it, and "did not open a file dialog" | A button that takes a file away is pressed for that, and the new file goes in after it | `hosted`: a_file_the_host_kept_is_replaced |
| The number to dial, shown as "+" and "1" in two pieces, was no answer | Pieces are read together | the same |
| A page that kept its form and complained was watched for 30 seconds | New complaints end the wait, and are passed on | `hosted`: a_complaint_after_submit_is_heard_at_once |
| A link to a PDF in the text of the page counted as an attached file | Addresses are left out | unit: documents_and_complaints_are_found |
| A list with the focus on its option, "covered" for the browser, was given up | Enter counts there too, and a list that stays open is closed | by hand, on two real forms that were not sent |
| The hand that had just allowed something moved the mouse, and stopped the list | The pointer has to rest for 0.7 seconds first, 6 at most | none: it takes a hand |

## From twenty more real forms (1.3.2)

| What went wrong | What happens now | Test |
| --- | --- | --- |
| The page stood still for more than 0.4 seconds while a long answer arrived. The first letters were called a failure, and the next field was begun with the rest still on its way | As long as the field holds the beginning of the text, or what it held before, it gets 2.5 seconds of standstill | `hosted`: a_long_answer_may_take_its_time; unit |
| "Texas" fitted "Texas, USA" and "Texas City, TX, USA", so neither was chosen | Where all that begin alike are places, the one with nothing before its first comma is meant. "Paris, TX" and "Paris, France" are still two | `hosted`: a_state_is_found_among_towns; unit |
| "Nothing was offered", though the search had found something: it had been cleared by then | What the search found is told | the same |
| "Phone" was the heading and the field, so it was neither | The one field inside a heading of its name is meant | `hosted`: a_field_goes_before_the_heading_around_it |
| A saved "Website" was to go into a box to tick | Only yes and no go into those | `thrift`: a_saved_address_is_nothing_to_tick |
| Waiting for a button further down the page took 4 seconds each time | At once, unless something was done in the last 4 seconds that may bring up another page | seen in the times of the tests above |

## Known and left

- One application showed no confirmation after Submit, and its form was still there two
  minutes later. It was marked `uncertain`, rightly. Why the site did not take it is not
  known; the resume had been attached half a second before.
- One tool server in 28 such runs ended without a word during a task. Claude started
  another and finished correctly. It has not happened again since every process
  began to record how it ends, so the cause is not known.
- One key can still go astray when a window closes by itself while it is being typed into,
  and the next window of the same program has the keyboard in a field already. The key was on
  its way, and Windows hands it on. Typing stops there, and Claude is told to look and put
  it right. Fields that are set directly, which is most of them, are not affected.
- A field's length limit, as above.
- Notepad on a busy PC lost a few characters of what was typed, twice in some 15 runs. Once
  that was noticed and the step failed; once half of an emoji was missing and it was not.
- In a window that is only pixels, waiting ended too early once in some 250 tries, with a
  blinking caret in it. Claude then gets a picture of the page before and has to look again.
- The first press on the app's slider went unnoticed once in some 30 runs of its test. It
  could not be brought about again; the test now says more when it is.
- Two programs that ask a browser what is under a point at the same moment get each
  other's answers. The pilot then refuses to click rather than guess, so a screen
  reader running beside it may slow it down.
