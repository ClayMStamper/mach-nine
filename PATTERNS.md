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

## 1. Pilot and autopilot

**If the model touches every movement, each one costs a second. If the program
decides, it does the wrong thing quickly.**

Therefore: the model says what should be true, and the program makes it true,
checks it, and speaks up only when it cannot.

Completed by 4 One breath, 5 Hand over the form, 7 Wait in the dark, 9 Proof of touch.

## 2. A fresh desk for each job

**A long run needs to remember, but every remembered screen makes the next turn
slower and dearer, and old screens mislead.**

Therefore: start each item of a loop with an empty conversation. Carry forward
only two small things on disk: what the user prefers, and what has been finished.

Completed by 3 The ledger, 11 House rules.

## 3. The ledger

**Loops get interrupted. Starting again must neither skip an item nor do one twice.**

Therefore: write down each item's outcome before going to the next. On restart,
read the ledger first. An item that was under way when the run died is marked
uncertain and left to the user, never repeated blindly.

## 4. One breath

**The model can see several moves ahead, but is made to stop after each one.**

Therefore: take a list of steps in one call, run them without returning, and stop
at the first that does not do what it should.

Completed by 9 Proof of touch.

## 5. Hand over the form

**A form is one thought ("these are my details") but twenty clicks.**

Therefore: accept the whole form as labels and values. Find each field by its
label, set it directly, read it back, and report only the ones that did not take.

Completed by 9 Proof of touch.

## 6. Tell me what changed

**The model needs to know the screen, but most of the screen is what it was a
moment ago.**

Therefore: give every control a number that it keeps for life. Show a window in
full once, and after that only what appeared, vanished or changed.

Completed by 8 Quiet water, 10 Words before pictures.

## 7. Wait in the dark

**Waiting is most of the time in real work, and a model that polls pays for every
look.**

Therefore: let the model name what it is waiting for, then let the program watch
for it locally, and wake the model once.

Completed by 8 Quiet water.

## 8. Quiet water

**Act too soon and the click lands on a page that is still moving. Wait too long
and speed is lost. Carets, spinners and adverts never stop moving at all.**

Therefore: watch cheaply and often, tell meaningless motion from meaningful, and
go the moment the meaningful kind stops.

Open question: is a rule enough to tell them apart, or does it take a trained
network? Decide by measuring.

## 9. Proof of touch

**Input is fired blind. Speed multiplies whatever error there is.**

Therefore: just before acting, find the control again and check that it is what
lies under the pointer. Just after, check that the effect happened. Fail loudly.

## 10. Words before pictures

**A picture shows everything and costs the most. The list of controls is cheap,
but some programs barely fill it in.**

Therefore: send words by default. Send pixels when the words are thin or the model
asks, and then only the part that changed.

## 11. House rules

**The user should not have to say things twice, but a screen full of strangers'
text must not be able to teach the pilot new habits.**

Therefore: keep preferences in a plain file the user can read and edit. A
preference may guide. It can never grant a permission.

## 12. Ask once, at the threshold

**Asking every time makes the user stop reading. Never asking is how harm is done.**

Therefore: ask at the moment before something leaves the machine or is lost. Let
the answer be "once", "always, here" or "no". Remember "always" by place and by
act, and let only the user's own hand give it.

Completed by 13 The hand on the wheel.

## 13. The hand on the wheel

**The user and the pilot share one mouse.**

Therefore: the user's hand always wins, at once, and the pilot says why it stopped.

## 14. The stopwatch in the wall

**What is not measured drifts, and a speed-up that breaks something is worthless.**

Therefore: time every run as a matter of course. Keep a practice ground where the
right answer is known, and accept no change that is slower or less exact there.

---

## Log

**v1.** Written before the second round of code. Patterns 1, 4, 10 and 13 exist in
the first version in part. The rest are conjectures.
