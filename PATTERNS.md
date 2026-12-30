# A pattern language for a fast, careful pilot

After Christopher Alexander. Each pattern names a conflict that keeps coming back
when a model drives a desktop, and the arrangement that settles it. They run from
the largest to the smallest. Each one is completed by the smaller ones it points to.

Stars say how far to trust a pattern:

- ★★ measured here, and it held
- ★ built, and it seems right
- (none) a conjecture

A pattern that fails its measurement is rewritten or removed. The log at the end
says what changed and why.

The conflict above all the others: **a model is slow and forgetful but
understands; a program is fast and exact but does not.** Every pattern below
decides which of the two should carry some piece of the work.

---

## 1. Pilot and autopilot ★★

**If the model touches every movement, each one costs a second. If the program
decides, it does the wrong thing quickly.**

Therefore: the model says what should be true, and the program makes it true,
checks it, and speaks up only when it cannot.

Completed by 4 One breath, 5 Hand over the form, 7 Wait in the dark, 9 Proof of touch.

## 2. A fresh desk for each job ★★

**A long run needs to remember, but every remembered screen makes the next turn
slower and dearer, and old screens mislead.**

Therefore: start each item of a loop with an empty conversation. Carry forward
only two small things on disk: what the user prefers, and what has been finished.

Completed by 2a A running start, 2b The trodden path, 2c Think ahead, 2d Show it once,
3 The ledger, 11 House rules.

## 2a. A running start ★★

**The model is asked first and the page is opened second, so the first turn is
spent on saying "open it".**

Therefore: when an item names its own page, open and read that page while the model
is still waking, and hand it the task and the page together.

## 2b. The trodden path ★★

**A fresh desk forgets the way as well as the clutter. But a way that is followed
blindly walks into whatever has changed.**

Therefore: when an item is done, keep the names of the steps that got there, and
what the drop-downs offered. Never the answers: those are the user's, and belong to
the next item, not the last. Give the path to the model as advice. Let it take the
whole route in one breath, and let 4, 9 and 12a stop it where the page has changed.

Completed by 4 One breath, 9 Proof of touch, 12a No surprises at the threshold.

## 2c. Think ahead ★★

**While the model thinks, the hands are idle; while the hands work, the model is.
But two pilots must never both have the wheel, and a plan made early must not act
early.**

Therefore: open the next page and let its round think while this one acts. Give each
round a window of its own, set a little apart, because a browser stops telling what
is in a window that is wholly covered. Let the round behind read and never touch.
Hold its finished plan at the door until the hands are free, and let each round put
input into its own window only.

Completed by 3 The ledger, 13 One hand on the wheel.

## 2d. Show it once ★★

**Some things are easier done than described, but a recording repeats the example
along with the rule.**

Therefore: watch the user do it by hand and write down what was pressed and filled,
by name and not by position. Give that to the model as an example, and let it tell
what belonged to the example from what stays the same. Never read a password, and
do not log keys: note what a field held before and after.

## 3. The ledger ★★

**Loops get interrupted. Starting again must neither skip an item nor do one twice.**

Therefore: write down each item's outcome before going to the next. On restart,
read the ledger first. An item that was under way when the run died is marked
uncertain and left to the user, never repeated blindly.

## 4. One breath ★★

**The model can see several moves ahead, but is made to stop after each one.**

Therefore: take a list of steps in one call, run them without returning, and stop
at the first that does not do what it should. If nothing needs reading back, the
closing word travels with the last step.

Completed by 9 Proof of touch.

## 5. Hand over the form ★★

**A form is one thought ("these are my details") but twenty clicks.**

Therefore: accept the whole form as labels and values. Find each field by its
label, set it directly, read it back, and report only the ones that did not take.
When a choice does not exist, report all that do, for half a list misleads.

Reading back proves what the screen shows, not what the page knows. Rich text boxes
can show words that their page never heard of, so whatever holds several lines is
typed by key.

Completed by 9 Proof of touch.

## 6. Tell me what changed ★★

**The model needs to know the screen, but most of the screen is what it was a
moment ago.**

Therefore: give every control a number that it keeps for life. Show a window in
full once, and after that only what appeared, vanished or changed.

Completed by 8 Quiet water, 10 Words before pictures.

## 7. Wait in the dark ★★

**Waiting is most of the time in real work, and a model that polls pays for every
look.**

Therefore: let the model name what it is waiting for, then let the program watch
for it locally, and wake the model once.

Completed by 8 Quiet water.

## 8. Quiet water ★★

**Act too soon and the click lands on a page that is still moving. Wait too long
and speed is lost. Carets, spinners and adverts never stop moving at all.**

Therefore: listen to the words, not the water. A window is ready when what is
written in sight has stopped changing and nothing in it says it is busy. An
advert changes pixels, not words, so it drops out by itself.

Only a window with next to no words is judged by its pixels. There a small
trained network tells loading from finished, and a picture that has not moved for
three seconds is finished whatever the network thinks.

## 8a. What is in sight comes first ★★

**A long page has thousands of things on it. Reading them all is slow, and
listing them all crowds out the few that matter.**

Therefore: while waiting, read only what is on screen. When telling the model, give
what is on screen first claim on the room, then what lies just below it.

## 9. Proof of touch ★★

**Input is fired blind. Speed multiplies whatever error there is.**

Therefore: just before acting, find the control again and check that it is what
lies under the pointer, three times running, because the first answer can be a
guess. Check too that the same program is still in front. Just after, check that the effect happened. Fail loudly.

## 10. Words before pictures ★★

**A picture shows everything and costs the most. The list of controls is cheap,
but some programs barely fill it in.**

Therefore: send words by default. Send pixels when the words are thin or the model
asks, and never the same picture twice.

## 11. House rules ★★

**The user should not have to say things twice, but a screen full of strangers'
text must not be able to teach the pilot new habits.**

Therefore: keep preferences in a plain file the user can read and edit. A
preference may guide. It can never grant a permission.

## 12. Ask once, at the threshold ★★

**Asking every time makes the user stop reading. Never asking is how harm is done.**

Therefore: ask at the moment before something leaves the machine or is lost. Let
the answer be "once", "always, here" or "no". Remember "always" by place and by
act, and let only the user's own hand give it. If nobody answers, that is a no.
Never ask about, or send, a form that still has a hole in it.

Completed by 12a No surprises at the threshold, 13 One hand on the wheel.

## 12a. No surprises at the threshold ★★

**Going fast means pressing Submit on a page the model has not read. An answer can
bring up a new question, and the site may not insist on it.**

Therefore: just before the final press, look for any question the model has neither
been told of nor answered. If there is one, do not press: show it. In the same way,
proof that something was sent must be new since the press.

## 13. One hand on the wheel ★

**The user and the pilot share one mouse.**

Therefore: the user's hand always wins, at once, and the pilot says why it stopped.
Only one pilot may drive at a time.

Completed by 13a Talk over it.

## 13a. Talk over it ★

**People start explaining before they have finished thinking, and correct
themselves as they go. Waiting for the end is slow, and acting on the middle is
rash.**

Therefore: begin at the first pause, with what is safe. Take whatever is added as
part of the same task. Do nothing final while they are still talking, nor on a plan
made before the last thing they said. "Stop" is an order to the program, never
something for the model to consider.

## 13b. The show beside the work ★

Somebody who watches a machine race through a form sees a flicker, and has to take its
word for the rest.

*Conflict:* people follow a hand that moves from place to place; the fastest way to fill a
field has no hand in it at all. Moving one for show would make the work wait for its own
picture, and give it new ways to go wrong.

**Therefore:** let the work say in passing where it is, and let something else show it: a
pointer, a frame, a caption, and a list of what was done and what comes next. The show has
its own thread and windows that no click can hit. It is never asked anything, so nothing
it does or fails to do can reach the work.

## 13c. The speed is in the user's hand ★

*Conflict:* the same run should be over in seconds, and be slow enough to follow. Which of
the two depends on the moment, not on the task.

**Therefore:** one number, from Mach 1 to Mach 9, that can be changed from anywhere, at any time, and that is looked
at in the middle of every wait. Full speed adds nothing. At half, each step gets twice its
time: a part before it, for the page to scroll and the eye to arrive, and the rest after it,
to see what it did. Never between aiming and pressing (9). An order about speed is for the
program, not for Claude, and holds nothing up (13a).

## 13d. A word in the doorway ★

*Conflict:* to say something the user needs a box with the keyboard in it; the work needs
the front window, and the keyboard with it. Whoever has the one takes it from the other.

**Therefore:** let them take turns, and say whose it is. While it works, the box is one thin
line that no click or key can reach. Ctrl+Alt+9, or a hand on the mouse, first lets the step
under way end, then holds everything, and only then opens the box. Enter gives the front back
to the window it came from. Nothing is lost by asking for a word, so nobody has to hesitate
before doing it; stopping for good is a separate thing (Esc).

The box itself knows nothing. It is a face for the same program (1), which runs behind it
unseen, so that there is one way of working and not two.

## 14. The stopwatch in the wall ★★

**What is not measured drifts, and a speed-up that breaks something is worthless.**

Therefore: time every run as a matter of course. Keep a practice ground where the
right answer is known, and accept no change that is slower or less exact there.

---

## 14a. The black box ★★

**What goes wrong once in twenty runs has always just gone wrong when nobody was
looking.**

So every process writes down what it does before it does it, one line at a time, on a
clock they all share. A run that hangs or dies has then still told how far it got, and
the report puts first what was begun and never ended. By default it holds no words
that were typed or read. A test keeps those too, but never of a window that was there
before the test.

*In (14). The log finds the fault, and (15) keeps it found.*

## 15. Bring it about ★★

**A guard that has never been needed is only a hope. But the days when it is needed
cannot be waited for.**

So each way of failing is brought about on purpose, by something that does nothing
else: a page whose fields all misbehave, a stand-in for Claude that dies on cue, a
window that arrives in the middle of a sentence. What cannot be brought about is
written down as such.

*[FAILURES.md](FAILURES.md) is the list. Random input finds what nobody thought of.*

## 16. Go by name ★★

**People have dozens of windows and tabs. Looking for one costs a turn for every
look, and pressing Ctrl+Tab until it comes up is worse.**

So the model says where, and the program finds it: windows first, then the tabs of
all windows at once, whole names before parts of names. What was found is remembered.
Reading is a step like any other, so one breath (4) can go through ten places and come
back with all ten.

*If nothing has that name, say what there is (6), and touch nothing.*

## 17. Instructions that travel with the tool ★

**Whoever drives this may be another model, in a session that knows nothing of it. What is
written elsewhere goes stale; what is not found is not read.**

So the guide is part of the program and prints itself, and a skill does no more than find
it. It says first what is not the driver's to decide (12), and there is a dry run to check
against, because being told to be careful is not the same as being able to look.

*Words that a newcomer tries first, like `help`, must not be taken for a task.*

## Log

**v1.** Written before the second round of code. Patterns 1, 4, 10 and 13 exist in
the first version in part. The rest are conjectures.

**v2.** Rewritten from measurements on the practice ground: a two-page job
application with a masked phone field, a searching drop-down, a native
drop-down, a file upload, a date and slow pages. Same model throughout.

| | Time | Turns | Acting |
| --- | --- | --- | --- |
| v1 code | 34 s to reach Submit | 9 | |
| 5 Hand over the form, 7 Wait in the dark | 11.1 to 14.3 s, submitted | about 5 | 2.8 to 4.2 s |
| v2, 58 runs, all exact | median 11.6 s | 4 | 4.4 s |

What the measurements changed:

- **8 Quiet water was asked the wrong way.** "Which motion matters?" is hard.
  "Have the words settled?" is easy, and answers it for almost every window. The
  contradiction went away instead of being balanced.
- **The network earned a small place, not a large one.** On made-up screens the
  best hand-written rule was right 79% of the time and the network 99.6%; on
  kinds of spinner neither had been tuned on, 80% against 97.5%. On a real
  window that is only pixels the simple rule moved on too early every time
  there was no advert, and the network 0 times in 36. But when it was asked about an ordinary small page
  it was wrong for ten seconds at a time. So it is used only where there are
  no words, and never trusted against three seconds of stillness.
- **8a is new.** A long chat had 3,427 controls. Reading them took 0.9 s a time,
  and the reply on screen was cut from the view to make room for buttons
  scrolled out of sight. The same question went from 20 s to 5.7 s.
- **9 Proof of touch needed asking three times.** The browser's first answer to
  "what is under this point?" can be wrong while a banner is arriving.
- **13 grew.** Two pilots once ran at the same moment and pushed each other's
  windows about. Nothing wrong was sent, but only because of 9 and 12.
- **A faster model was slower.** Haiku took 17 to 29 s on the same form, because it
  needed more turns. Fewer turns beat quicker ones.

- **9 grew again.** During a test another program put its window in front between
  two turns. Input now goes only to the program the model last saw.
- **8 kept a rule beside the network.** If the still parts of a window lost most of
  their detail, it is empty, not finished, whatever the network says. Together
  they were early 0 times in 120.

Not settled: now and then a new Edge window draws nothing until it has lost the
front and got it back. It comes in bursts, and 108 openings made to provoke it
did not. The pilot now gives the front away and takes it back once, which cured
it by hand. That has not yet been seen to work by itself.

Still conjecture: reading only the changed part of a picture (from 10), and
acting while the user is still talking.

**v3.** Measured first, on the form above, 11.3 s:

| Where the time went | |
| --- | --- |
| Each turn, before the model says anything | about 1.0 s, four times |
| The model writing a page of answers | 0.5 to 0.7 s, twice |
| Acting, of which the page's own delays are 1.8 s | 4.3 s |

Turns were the cost, not words. So 2a, 2b and the closing word of 4 were built to
remove turns, and 12a to make that safe. A second practice site was built the way
hosted forms are: in a frame, with searching drop-downs, yes and no as plain
buttons, rich text boxes, a question that appears because of an answer, and a box
ticked in advance. Lists of ten addresses, all twenty submitted exactly and once:

| | First on a site | Once the path is known |
| --- | --- | --- |
| Two-page form | 12.3 s, 3 turns, 9.7k tokens | median 9.0 s, 1 turn, 2.9k tokens |
| Hosted form, 15 questions | 14.3 s, 4 turns, 14.8k tokens | median 8.3 s, 1 turn, 3.1k tokens |

The last column leaves out each site's second item, which on the hosted form still
took 2 turns. One application by itself, with no list, is as quick as before.

What the measurements changed:

- **The second site found what the first could not.** v2 could not fill it at all,
  and failed silently in one place: a rich text box showed the answer, read back
  correctly, and submitted nothing. Hence the new end of 5.
- **Half a list was worse than none.** Told that a drop-down offered only "Male",
  because the rest was scrolled out of its sight, the model once left the question
  blank. Lists are now read whole, and what they offer is kept with the path.
- **12a earned its place at once.** In trials the model twice forgot a question that
  only appears after another is answered. Both times it was stopped and shown.
- **What replaced the form was out of sight**, above where the page had been scrolled
  to. If next to nothing is in view, the pilot now looks beyond it.

Measured and left out: **acting while the model is still writing.** It would save
half a second a page, and two parties would have to agree on which steps were
already done. That is a bad trade next to "never press Submit twice".

**v4.** Three conflicts from v3, and what became of them.

- *While the model thinks, the hands are idle* → 2c. Two rounds abreast: lists of 15
  went from 8 to 9 s an item to a median of 4.3 s on the hosted form and 5.4 s on the
  two-page one, all 30 exact.
- *Showing is easier than telling* → 2d. Shown once by hand, the form was filled in for
  somebody else in 11.8 s.
- *People talk before they have finished thinking* → 13a. The first step came 1.2 s
  after the first pause, and "do not send it" at the end was obeyed.

**v5.** Nothing new for the user but 16. The rest was looking for trouble.

- **The black box paid for itself on the first evening.** A test had failed 17 times in
  20 for reasons that were guessed at twice, wrongly. The log showed the answers
  alternating, true and false: the pilot and the watcher were asking the browser what
  was under a point at the same moment, and each got the other's answer.
- **Time is not proof.** Notepad lost characters at 8 ms, at 16 ms, and even at 30 when
  it was still busy with the ones before. Watching each one land was right, and no
  slower. This is (8) and (9) again, for typing.
- **Reading the code found the worst ones.** A tab in a list item meant that it was
  applied for again on every run. No test had ever had a tab in it.
- **Random input is worth its patience.** A question whose name held a quote mark was
  read back wrong from a kept path. It took a million cases to come up, and about a minute
  to get there.
- **An installer waiting for an answer** stopped 17 tests at once: it ran as
  administrator, stood in front, and Windows would not let anything past it. No list of
  failures had it. Clicking the title bar worked when the refusal was simulated and
  never when it was real: input was being dropped as well. Counting six ways against the
  real thing gave the answer: a new process may put its own window in front, once, and
  whoever is in front may hand it on.
- **Going to a tab** took 1.6 s, one window after another; asked all at once, with what
  was found remembered, 0.07 s.
- **One breath got longer.** Six codes from six places: the model now asks for all
  seven windows in its first call, and is done in three turns.
- **A tool server was lost once in 28 runs**, without a word. It has not happened again
  since each process says how it ends. That is still open.
- **An extra turn is a clue.** Four rounds in six took one more than they needed. The log
  showed the browser read before the page in it was there.

**v6.** For the first trial on real sites, driven by somebody else's session. Three fresh
sessions were given the skill and a stand-in for the program. One lacked answers, and
asked for them. One had them for one country and not another, and held that job back. One
found an application that might have been sent, and did not send it again. Watching them
still changed the guide: one had made a second list for its trial, and with it a second
ledger, which is how a job gets sent twice.

The first real attempt never began. It was made in a session whose commands run in a
sandbox: it could read the files, look at the screen, and prepare everything, but not start
a program on the PC, and said so only at the end. The first line of the guide is now a
question: can you start it at all?

**v7. The user is in the room.** The first five real applications went in, and the user
watched. In ten minutes they changed two things about how it was done, and each time the
only way was to stop. Talking to a single task had worked since v4; a list had been taken
for something nobody watches. Conflict: a loop is fast because each round is alone and
planned early, and a correction has to reach rounds that are planned already. So a word is
said once and goes to three places: the round at work, the one ahead, and the tasks not yet
given. Nothing final passes a round that has not read it.

Half of the time went on waiting for what would never come: 150 of 308 seconds, in four
waits. Thinking was not the cost, and neither was the hand. **A wait is a guess about
somebody else's words**, so it now takes several, and looks beyond what is in sight.

The practice form had been built from what hosted forms are said to be like. Looking at one
took two minutes and explained both refusals: a field of one pixel, and a star that is a
text of its own. The practice form has both now. A mock is worth what was looked at to make it.

**v8, 1.0. To be watched, and to be talked to.** The user liked how fast it was and could not
follow it, so the request was for the opposite of all that had been built. It turned out not to
be a contradiction: the show costs the work nothing at full speed because it is only told, and
slowing down is a wait in two places.

- **Half has to be half.** The first version took three times as long at half speed: each step
  got at least 200 ms before it was stretched, and most steps are shorter than that. With 85,
  half speed takes 2.1 times as long and a quarter 4.0 times.
- **"It is only a picture" was a belief.** The show had its own thread, and its windows let clicks
  through; three tests failed all the same. It asked the browser where each field was, thirty
  times a second, and its frame was a window that lay across the field. Neither was in the way of
  a click, and both were in the way of the *question* what a click would hit (9). Switching the
  parts on one by one took two minutes and named the frame. It is four strips now, asks nobody
  anything, and a form takes 2.35 s with it and without.
- **A frozen window** held up a search for tabs for nine minutes, by never answering. It had
  been there in every version. The test that was then written for it left its own frozen window
  behind, which held up the next test: the same fault, one level up.
- **Moving the mouse meant stop**, and a slider can only be reached with the mouse. So in the
  app it means pause. The rule behind it stays: a hand on the mouse always wins.
- **A test waited for words to be gone** that were on the screen all along, in the window where
  the test was being written.
- **The wrong window, again.** The check was made before each field, and once in some twenty runs
  the window closed between the check and the keys. It belongs where the harm is done: before every
  key. That still leaves the one that is already on its way, which can only be owned up to.
- **A notification stopped everything.** It held the keyboard, and 32 runs in a row could not reach
  their window. Four polite ways to ask were refused, and a click on the title bar was not. Two
  imitations of it were too weak to show the fault; the test now raises a real one.

**v9, 1.0.1. A witness.** Five real sites refused to be submitted. The cause that was reported
was right: a list that keeps its input empty looked unanswered. The logs of that run had thirty
more failures of another kind, all of them after the speed had been turned down.

- **Slower was less safe.** At full speed the next press came before the browser had said
  anything new. With pauses in between it had said something old. A speed is not only how it
  looks (13c); every speed is another program and has to be tested as one.
- **All the proofs came from one witness.** Three answers in a row, a place that keeps still:
  all of it was the browser, repeating itself. The screen is a second witness, and it is never
  late. Asked together they tell when the first one can be believed.
- **"It worked" was judged by the one who did it.** The presses that went astray were reported
  as done. Only when the practice page itself said what had been hit did they come to light.
- **Two guesses at a waiting time were wrong** (60 ms, then 200). Measuring took two minutes:
  up to 525.

**v10, 1.1.0. Asking is only half of it.** It froze on a heading. The live process was read before
it was closed, and it was not stuck at all: it was waiting, politely and for ever, for an answer to
a question that Windows had hidden.

- **A question is a promise to be seen.** Everything after "ask when in doubt" had been thought
  of: what to say, the default, the record of who answered. Not that it might not be there. Now
  something else than the question itself looks after it.
- **The understudy was kinder than the real one.** It started the tools in plain sight and
  answered by message, which works in the dark. A stand-in has to have the faults of what it
  stands in for.
- **The alarm was false as well.** Two mistakes met: a word taken for a deed, and a dialog
  nobody saw. Either alone would have been a nuisance.
- **The first explanation was wrong.** "Its timer stands still while hidden" fitted all that had
  been seen, and the first run of a test refuted it: there was no time limit at all.
- **One choice, one place** (model and effort). Two menus would have been two things to learn.
  The session behind takes both without starting over, so the choice may come late, also in the
  middle of a task.

**v11, 1.2.0. Level of detail.** The request was to spend tokens where they are needed: a large
model to direct, a small one to do. The aim was right and the shape was not.

- **The hand-over is the cost.** One who directs has to be told, to tell, and to be told again.
  On twelve practice jobs that took 1.3 to 2.2 times the tokens of one model with a fresh start for
  each, and nearly twice the time. Its mistakes were of a new kind, made in between: one job sent
  twice, two left unsent.
- **Detail follows trouble, not rank.** What needs a strong mind is not known beforehand, and shows
  by itself: a call fails, and another. So the small one begins and the strong one takes over in
  the same conversation, having seen what went wrong.
- **The large cost was elsewhere.** A real evening in the app read 45 million tokens in 210 turns,
  up to 380,000 a turn, because all of it was one conversation. Lists had had a fresh start for
  each item since v2. The app had not, and nobody had looked.
- **The larger model was the one that made things up.** Asked why the applicant wanted the job,
  Opus wrote a fine answer in their name, four times out of four. The rule had only spoken of facts.
  With one more sentence it asked, eight times out of eight.
- **The first marks were unjust.** Four runs were marked wrong for saying they had applied to a
  company before. All jobs were at one company, and by then they had.
- **A simulation flatters the small one.** Without a browser Haiku was as fast as Sonnet. On real
  pages it fell over names that were not there yet and answers that fit two questions, and needed
  help in four jobs of twelve. The help worked: all twelve were right.
- **Asking looked like failing.** Haiku left four forms unsent, over a declaration that its
  instructions did not cover. It had done what it was told, and the test had not said.

**v12, 1.2.1. A check must not be able to pass by itself.** Ten real forms went through, with much
help from the model. The faults behind that were put on a practice page and taken away.

- **The proof was made of our own typing.** A list is searched by typing the answer, and was then
  asked whether it showed the answer. It did, chosen or not. No log had ever shown this: it was
  found only because the page tells what it was sent. Leaving out one letter makes the check mean
  something.
- **What the page is made of is not what it offers.** Items that lay out a page were counted as
  answers. The first practice page had such items and passed: the browser names them only when it
  takes someone for a screen reader. So each test now runs in both kinds of browser.
- **When where is in doubt, go by what.** A browser can be wrong for good about what is at a spot,
  in a frame or under an open list. The control itself, or the keyboard that is already in the
  field, needs no spot.
- **The hidden thing is often the real one.** Pages hide the file field and draw a button for it,
  each in its own way. The field is always the same, and opens the same window.

**v13, 1.3.0. Turns, not tokens.** The aim was a tenth of the cost. Three savings were built, and
the largest was a fourth that nobody had asked for.

- **What is known need not be thought.** A name and an address are the same on every form, so the
  program puts them in. By itself this saved little: a turn that says less is still a turn.
- **The last turn was for reading aloud.** Every new site cost one just to quote the confirmation.
  Now the plan names the ways it may be put, and the page decides which. A job on an unknown form
  went from five turns to one.
- **A guess needs a stricter judge.** Words that Claude has seen can prove what it says. Words it
  expects can also be found in "not successfully submitted". So these count only after a final
  press, only if new, and not after a word that turns them round.
- **Leaving out is a promise too.** Told that some answers go in by themselves, Claude no longer
  looks at each question. The first test of that sent a form past a question nobody had seen,
  whose buttons were a pixel in size, and only the page itself held it back.
- **Look where it hurts.** Nearly all pictures were asked for right after a failure, and showed a
  whole screen for the sake of one field.
- **Giving up is a feature.** Three fifths of all that ten applications cost went into an
  eleventh that was never sent.

**v13.1, 1.3.1. Twenty real forms.** 51,000 tokens for each application that went out, with its
failed tries, against 190,000 before; the plainest took 5,000 and one turn. What cost the rest were
faults, and each was found by stopping the list and trying that one field by hand:

- A list that says the focus is on its *option*, not on its input, was never answered with Enter,
  and the point where the option is was reported as covered. Both are now read as the same list.
- A host put in an old file by itself. The only button there takes it away, and was pressed as if
  it asked for a new one. Now it is pressed for what it is, and then the new file goes in.
- A page that keeps its form and complains was watched for 30 seconds. Now 3 or 4.
- Before Submit it also asks after pairs of Yes and No with neither on, and after files on the
  page that this item did not bring.
- A hand that had just allowed something was still on the mouse, and that stopped the list. Now
  the pointer has to come to rest first.

**v13.2, 1.3.2. Twenty more.** 31,600 tokens each, half of them near 20,000 or less, all sent on
the first run. The gain came from the list: every form read beforehand with all its choices, and a
note of what goes in by itself. The five dearest had one thing in common, a field that was called
wrong while it was right or nearly so:

- **Half of an answer is not a wrong answer.** What a field holds is now compared with where it
  was and where it is going. Only something else, or a long standstill, is a failure.
- **Say what you saw, not what is left.** A search was cleared before its results were reported, so
  the model was told that there were none, and had to look for itself.
- **A name may stand on the house and on the door.** One field inside a heading of the same name is
  no riddle.
