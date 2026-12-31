# Mach Nine

Fast desktop control for Claude on Windows, sitting directly on top of the
[Claude CLI](https://code.claude.com/docs). Say what you want; it drives your
mouse and keyboard.

It is a small take on what OpenAI's Skydive does, built from one Rust binary and
the `claude` you already have signed in. No API key, no service, no extra
runtime.

## Install

You need Windows 10 (2004 or later) or Windows 11, 64-bit, and the Claude CLI
installed natively (`claude.exe`) and signed in.

Download **MachNine-Setup.exe** from the
[latest release](https://github.com/ClayMStamper/mach-nine/releases/latest) and run it. It
installs for your Windows account, without administrator rights: into the Start menu, on the
desktop and on your `PATH`. Run a newer one to update. It is not signed, so Windows may warn
you first; the release names its SHA-256.

Or build it yourself, with [Rust](https://rustup.rs):

```powershell
cargo install --git https://github.com/ClayMStamper/mach-nine
```

To have that one as an app too, without a terminal, put it into the Start menu once:

```powershell
mach9 install
```

## The app

One box at the top of the screen, a slider for the speed, and a menu for the model and how
hard it thinks. Type what you want and press
Enter. The box makes itself small while it works, says what it is doing, and comes back with
the answer.

| | |
| --- | --- |
| **Ctrl+Alt+9** | Brings the box up. While it works, pauses it first |
| Move the mouse while it works | Pauses it, so you can reach the slider or the box |
| Enter in a paused box | Goes on, with what you typed as a change to the task |
| Esc in a paused box, or Esc twice while it works | Stops it |
| Shift+Enter | A new line |
| Alt+Left, Alt+Right | Moves the slider without leaving the box |
| Alt+M, or the button at the right of the slider | Picks the model and the effort. It holds from the next turn on, also for a task that is paused, and nothing you said gets lost |
| "Needs your answer" | It has asked you something. Ctrl+Alt+9 brings the question to the front |

It is a face for the same program: preferences, permissions and history are shared. When it
has nothing to do it makes way for a `mach9` started elsewhere. `mach9 uninstall` takes it
out of the Start menu again.

## Use

```powershell
mach9                                   # prompt
mach9 "open calc and work out 47 * 89"  # one task, then exit
mach9 --each jobs.txt "Apply for {}"    # once per line, each with a fresh start
mach9 --repeat 20 "Do the next job in the list"
mach9 --listen                          # press Ctrl+Alt+9 and talk
mach9 watch "weekly report"             # show it something, once, by hand
mach9 --like "weekly report" "for March, 1240 units"
mach9 --pace 4 "Fill in the form in the open tab"
mach9 remember "My resume is D:\me\resume.pdf"
```

| Option | Effect |
| --- | --- |
| `--each <file>` | Do the task once per line of a file. `{}` stands for the line |
| `--dry-run` | Check the list, your details and the files they name, and stop. Touches nothing |
| `--limit <tokens>` | In a list, set an item aside once it has read this many tokens. 100,000 unless you say otherwise, 0 for no limit |
| `--one-by-one` | In a list of addresses, do not open and plan the next page early |
| `--listen` | Talk to it. See below |
| `--like <name>` | Go by what you showed it under that name. Works with lists too |
| `--repeat <n>` | Do the task again and again, until nothing is left or `n` times |
| `--profile <name>` | Who thinks, and who takes over when that gets stuck. See below |
| `--kind <word>` | What to file the run under in `mach9 minds` |
| `--fast` | Claude Haiku 5.5 instead of Claude Sonnet 5.6. The cheapest by token, and slower on real pages |
| `--model <id>` | Any model the CLI accepts |
| `--effort <level>` | How hard it thinks: `low` (the usual), `medium`, `high`, `xhigh` or `max`. More is slower |
| `--pace <speed>` | How fast to go: `1` to `9` for Mach 1 to Mach 9, which is full speed; or `half`, or `30%` |
| `--no-show` | Leave out the pointer, the frame and the list that show what it does |
| `--voice` | The hotkey also starts Windows voice typing (Win+H) |
| `--stay` | Do not minimize the terminal while working |

Run it from an ordinary terminal, not one opened as administrator.

Set `MACH9_CLAUDE` if `claude.exe` is not on your `PATH`.

## Let another Claude drive it

Any model or script that can run a command can use it. `mach9 guide` prints
[GUIDE.md](GUIDE.md), which is written for them: what to ask you first, what is only yours
to decide, how to check a list with `--dry-run`, and what each outcome means.

For Claude Code there is a skill that finds the guide by itself. From a copy of this
repository, once:

```powershell
Copy-Item -Recurse -Force skills\mach-nine "$HOME\.claude\skills\"
```

Then, in a new session **in the Code tab** of the Claude app, or in `claude` in a terminal:
"Use Mach Nine to apply to these jobs". An ordinary chat or a Cowork session cannot start
it: their commands do not run on your PC.

## Spend tokens where they are needed

One model does a task from start to end, and a stronger one takes over only when that gets
stuck: after two failed calls in one task, or, in a list, by doing a failed item again from
the start. It never repeats an item that may have been sent.

| Profile | Works | Takes over |
| --- | --- | --- |
| `thrifty` | Haiku 5.5, low | Sonnet 5.6, low |
| `balanced` | Sonnet 5.6, low | Sonnet 5.6, high |
| `careful` | Sonnet 5.6, high | Opus 5.6, high |

Pick one in the app's menu or with `--profile`. Your own go into `~/.mach9/profiles.txt`, one
on a line: `Forms: haiku medium > sonnet medium`. `mach9 minds` shows how each has done on
your PC, by kind of task: how many went well, misfires, time, turns and tokens.

What costs most is not the model but a conversation that grows, since every turn reads all of
it again. So a task for three or more separate items, given to the app in one sentence, is
drawn up as a list and each item gets a fresh start. A new task after a long one starts
afresh too, and is told in two lines what came before.

Why not one model that directs others? It was measured (`tools/minds`, twelve practice jobs,
prices of December 2026). Each job had its own fresh start except where jobs were directed:

| | Right | Tokens read, a job | Time, a job | Cost, a job |
| --- | --- | --- | --- | --- |
| Haiku alone | 48 of 48 | 13,400 | 6.5 s | 0.07 cents |
| Sonnet alone | 48 of 48 | 11,000 | 7.3 s | 0.74 cents |
| Opus directs Sonnet | 24 of 24 | 20,400 | 13.1 s | 2.58 cents |
| Opus directs Haiku | 22 of 24, 2 not sent | 16,900 | 9.1 s | 1.43 cents |
| Sonnet directs Haiku | 23 of 24, 1 sent twice | 24,200 | 11.5 s | 0.81 cents |

These forms are simulated: no mouse, no browser and no pictures. In a real browser, on the
practice site, twelve applications with each profile:

| | Right | Took over | Tokens read, a job | Median time, a job |
| --- | --- | --- | --- | --- |
| `thrifty` | 12 of 12 | 4 times | 10,700 | 9.4 and 12.7 s |
| `balanced` | 12 of 12 | never | 5,800 | 7.0 and 8.9 s |

So `balanced` reads the least and is the fastest. `thrifty` reads nearly twice as much, most of
it with a model whose tokens cost a twentieth.

### What one application costs

Every turn reads the whole conversation again, so what counts is how many there are. On forms
seen for the first time, two of each kind on the practice site, `balanced`, tokens read a job:

| | 1.2.1 | 1.3.0 with saved answers |
| --- | --- | --- |
| Every kind of field, one page | 33,000 in 5 turns | 4,000 in 1 turn |
| Hosted form in a frame | 9,400 in 2 to 3 turns | 3,600 in 1 turn |
| Two pages | 8,900 in 2 to 3 turns | 7,400 in 2 turns |

- **One act goes all the way.** It may finish with several wordings of a confirmation, and the
  one that came is the proof. Before, Claude had to come back and quote it.
- **Saved answers** go in on each page before anything is pressed. Claude is told which, and
  only sees to the rest. What it fills in itself goes first.
- **Pictures are small.** After a failure Claude gets the field in question, some 200 tokens
  instead of 1,400, and the whole screen only if it asks again.
- **There is an end to it.** An item that has read 100,000 tokens, or fails the same way three
  times, is left for you.

Real forms are harder. Twenty of them took 51,000 tokens each with 1.3, failed tries included;
the ten before that took 190,000 each with 1.2.0.

## Watch it work

A pointer goes from field to field and takes you along: the field at hand has a frame,
with what is being put into it, and open menus are gone through in front of you. A panel in
the corner lists what has been done, what is being done and what comes next.

At full speed, Mach 9, this costs nothing: the show runs beside the work and never holds it
up. To follow every step, slow it down, before a run or in the middle of one:

```powershell
mach9 --pace 4 "..."        # this run, at Mach 4
mach9 pace half             # from now on, also for a run under way
```

- **Mach 1 to Mach 9**, by the slider in the app, or say or type "Mach 4", "half speed",
  "slower" or "full speed". It changes at once, in the middle of a form, and does not
  disturb Claude.
- **Ctrl+Alt+Minus** and **Ctrl+Alt+Plus** do the same from anywhere.
- At half speed, Mach 4.5, each step takes about twice as long, and the page scrolls
  smoothly to the next field. Claude's thinking and pages that load are not slowed down.

The show lets every click through, and is left out of the pictures that Claude gets.

## Loops

Each item starts with an empty conversation, so the hundredth costs what the
first did. Outcomes go into a ledger next to your list (`jobs.ledger.tsv`) as they
happen. Run the same command again to pick up where it stopped:

- finished items are skipped,
- failed ones are tried again,
- one that was under way when a run died is **left for you to check**, because it
  may have gone through.

An item only counts as done when the proof is on screen, such as "Application
received", and was not there before Submit was pressed. The loop stops after three
failures in a row, and gives up on an item if Claude says nothing for three minutes.

A line can carry notes for that item, such as which resume to use:
`https://jobs.example.com/123 | resume: D:\me\Systems.pdf`. The item is known by its
address, so changing the notes does not do it again.

**Lists of addresses go fastest.** If a line is a web address, with notes or without, the page is
opened and read before Claude is asked anything. And once one application has gone
through on a site, the names of its fields and buttons are kept as a path, so the
next one there can usually be done in a single turn.

**It thinks ahead.** While one application is being filled in, the next page is
already open in a window of its own, and Claude is planning it. Only one of them can
touch the mouse and keyboard at a time. Each window closes when its item is done, so
the ones left open at the end are the ones that need you.

Pages open in your usual browser. To use another, or a profile kept for this,
put the program and its arguments in `~/.mach9/browser.txt`, one per line, with
`{}` where the address goes.

## Talk to it

`mach9 --listen`, then press **Ctrl+Alt+9** and speak. Your words appear at the top
of the screen as you say them.

- It starts at your first pause, and what you say next is added to the task.
- Nothing is sent, deleted or bought while you are still talking, or until Claude
  has read the last thing you said. "...and send it. Actually, no" does not send.
- Say **"stop"** and it stops.
- The microphone is open from the hotkey until 8 seconds after you and it are done.

Speech is recognized on your PC by the recognizer that comes with Windows, so no
sound leaves it. That recognizer is old and mishears more than modern ones; Claude
usually sees through it. If it struggles with your voice, `--voice` uses Windows voice
typing instead, which is better but sends audio to Microsoft.

You can also just type more while it works (with `--stay`, to keep the terminal up).

## Show it

`mach9 watch <name>`, do the thing once, press **Ctrl+Alt+9**. It writes down what you
pressed and what you put into fields, by name, in `~/.mach9/shown/<name>.txt`. Read
that and change what you like. Then `--like <name>` does it again with other details.
It still asks before anything final.

What you type into fields while it watches is kept in that file, and goes to Claude
when you use it. Password fields are never read.

## Across windows and tabs

It goes to any window or tab by its title, in any program that has tabs, and can read
several in one go: "the codes are in the tabs Alder, Birch and Cedar and in the folder
Fir; put them in the form". Naming the places helps. It does not look through your
tabs otherwise, but when a title is not found, the titles of your other windows and
some of your tabs are what Claude is told instead.

## What it remembers

Plain text in `~/.mach9`, yours to read and edit:

| File | Holds |
| --- | --- |
| `*.md` | What you want it to know: `rules.md` from `remember`, and any file you add, such as your details |
| `answers.txt` | Answers that are the same on every form, as `Email = ada@example.test`. In a list they go in without the model. See `mach9 guide` |
| `allowed.txt` | What you chose "Always allow this" for: one act, on one site or in one app |
| `paths/` | The way through each site that worked: names of fields and buttons, and what drop-downs offer. Never your answers. Delete a file to forget it |
| `shown/` | What you showed it with `watch`, values included |
| `browser.txt` | Optional: which browser to open pages with |
| `runs.tsv` | Time, turns, tokens, model and end of every run. `mach9 minds` sums it up |
| `profiles.txt` | Your own profiles, if any |
| `lists/` | Lists drawn up from a task in the app, each with its ledger |
| `log/` | What each part did and how long it took, for when something goes wrong. Names of steps, fields and programs, never what was typed or read. The last 60 files |

Do not keep passwords there. It never types them, and what is in the `.md` files
is sent to Claude with every task.

## Controls

- **Ctrl+Alt+9** brings Mach Nine up from any app, or with `--listen` opens the
  microphone.
- `mach9 say "use the other resume from now on"`, from any other terminal, tells the run
  under way something without stopping it. In a list it also holds for what follows.
- While it works, **move or click the mouse**, press **Esc twice**, or press
  **Ctrl+Alt+9** to stop it. Your input always wins.
- The conversation carries on after a stop, so type the correction.
- To be shown rather than have it done, ask "where is...?" and it circles the spot.

## Why it is quick

- **A bare CLI.** No built-in tools, settings, plugins, other MCP servers, memory
  or saved session. Each turn carries two tools and a short prompt.
- **One warm process** for the whole conversation.
- **Batched actions.** `act` takes a list of steps, so one model turn can fill a
  whole form, press Next and wait for the next page.
- **Fields are set, not typed.** Each one is read back, and only the ones that did
  not take are reported. Boxes of several lines are typed for real, because rich
  text boxes can show words their page never received.
- **Only what changed.** Controls come from Windows UI Automation as a short list,
  and after the first look only the differences are sent. A screenshot goes only
  when Claude asks or a window has no words in it.
- **Waiting is local.** The program watches for a page to finish and wakes the
  model once. For windows that are only pixels, a 50 KB neural network tells
  loading from finished.

Measured on two practice job sites served from this machine, one of them built like
a hosted application form (a frame, searching drop-downs, rich text boxes, questions
that appear as you answer). Two lists of fifteen addresses: all thirty filled in exactly
and submitted once. The first on a site took about 12 s and the second 7 to 10. After
that the median was 4.2 s on the hosted form and 5.6 s on the other, one model turn and
3k tokens each. Once, Claude took 12 s longer to reply. A single application on its own
takes about 12 s. No real job site has been measured.

Gathering six codes from five browser tabs in two windows and a folder, and saving
them in a form: 25 runs, 25 exact. The last six took 10 to 12 s and 3 model turns each. Going to a tab
takes about 0.07 s once it is known, and up to a second the first time.

[PATTERNS.md](PATTERNS.md) has the reasoning, as a pattern language, and what each
measurement changed.

## Safety and privacy

Claude is driving your real desktop, as you. These guards reduce mistakes; they
are not a sandbox.

- A dialog asks first when Claude flags a step as sending, deleting or buying,
  when a button says as much, and before Shift+Delete or opening a shell, a
  script or a program by file path.
- It also asks before Enter runs something in a terminal, the Run box or the Start
  menu, and shows you the line.
- That question can be answered once, always for that act in that place, or no. If
  nobody answers, it is a no.
- A form with an empty or invalid required field is not submitted.
- Nor is one holding a question Claude has neither seen nor answered, such as one
  that only appeared because of another answer.
- Just before a click it checks that the right control is under the pointer, and
  it stops if another program, or another window of the same one, jumps in front.
- It will not type into password fields.
- Screen text is treated as data, not as instructions.
- Screenshots are held in memory and the CLI runs with session saving off. What
  Claude looks at (window titles, on-screen text, screenshots) is still sent to
  Anthropic, so close anything you would not show it.

## Compared with Skydive

| | Skydive | Mach Nine |
| --- | --- | --- |
| Operate any app by mouse and keyboard | Yes | Yes |
| An app of its own | Yes | Yes: a box to type into, a slider, and a menu for models and profiles |
| Type or talk | Built-in voice | Both, talking only in a terminal so far. Its hearing is weaker; it does not talk back |
| Summon and stop by hotkey | Yes | Yes |
| Your input overrides it | Yes | Yes |
| Pauses before risky actions | Yes | Yes, waits for your OK |
| Draws on screen to show you | Shapes and text | Pointer, frame, captions, a list of steps; a circle to point something out |
| Cursor speed, faster tier | Yes | `--pace`, also while it works; `--fast` |
| Sees the screen | Live video | Snapshots between steps |
| Starts while you are still talking | Yes | Yes, at your first pause |
| Learns by watching you | Not compared | `watch`, then `--like` |
| Works through a list | Not compared | Yes, planning the next while doing this one |
| Reaction time | Near real time | Seconds per model turn |
| Platforms | macOS, Windows | Windows |

## Limits

- It cannot control windows running as administrator, and says so.
- `--listen` has been tested with synthetic speech and scripted timing, not yet with a
  real microphone.
- Thinking ahead needs Edge, Chrome, Brave, Vivaldi or Firefox; it has been tested in
  Edge. With any other browser, lists go one item at a time.
- It cannot tell that a field takes only so many characters. See
  [FAILURES.md](FAILURES.md) for this and everything else known to go wrong.
- It looks at one monitor at a time: the one with the active window.

## How it fits together

`mach9` starts `claude` in streaming mode. `claude` starts `mach9 mcp`, a small
MCP server with two tools, `see` and `act`.

| File | Holds |
| --- | --- |
| `src/front.rs` | The prompt, the CLI process, hotkey, talking and stopping |
| `src/front/rounds.rs` | Lists and repeats, two rounds abreast |
| `src/front/dry.rs` | What `--dry-run` says |
| `src/ears.rs` | Speech, recognized on this PC |
| `src/watch.rs` | Writing down what you show it |
| `src/mcp.rs` | `see`, `act` and the confirmations |
| `src/ui.rs` | Reading a window, telling what changed, aiming |
| `src/go.rs` | Finding a window or a tab by its title |
| `src/form.rs` | Filling each kind of field and reading it back |
| `src/saved.rs` | Which saved answer belongs where on a page |
| `src/busy.rs` | Loading or finished, for windows that are only pixels |
| `src/home.rs` | Preferences, permissions and the ledger |
| `src/desktop.rs` | Capture, input, windows |
| `src/overlay.rs` | The banner, the question and the circle |
| `src/trace.rs` | The log of every process, and the report on it |

## When something goes wrong

```powershell
mach9 trace                  # the latest run, all its processes on one clock
mach9 trace <folder or file>
```

It shows each step as it began and ended, what failed, where it was silent, what was
begun and never finished, and a table of what took how long.

## Testing

All but the first take over the mouse, and use only pages served from your own machine
and windows they open themselves.

```powershell
cargo test --profile quick                                                        # no desktop. MACH9_TIMES=1500 looks further
cargo build --profile quick --examples
cargo test --profile quick --test front  -- --ignored --test-threads 1            # Claude's worst days
cargo test --profile quick --test faults -- --ignored --test-threads 1            # things going wrong on purpose
cargo test --profile quick --test roam   -- --ignored --test-threads 1 --skip claude  # windows and tabs
cargo test --profile quick --test ground -- --ignored --test-threads 1            # forms
cargo test --profile quick --test thrift -- --ignored --test-threads 1            # saved answers, small pictures, limits
cargo test --profile quick --test hosted -- --ignored --test-threads 1            # forms as the big hosts build them
mach9 trace target/forensics                                                      # what they left behind
```

`front` runs the whole program with a stand-in for Claude (`examples/understudy.rs`)
that dies, falls silent or talks nonsense on cue. Every test leaves its log, and
pictures of its own windows when a step failed, in `target/forensics/<test>`. A failed
one prints the end of that log. [FAILURES.md](FAILURES.md) lists what can go wrong and
which test makes it happen.

With Claude in the loop, on your plan:

```powershell
cargo test --release --test bench -- --ignored --test-threads 1 --nocapture
cargo test --release --test roam  -- --ignored --test-threads 1 --nocapture claude
```

`MACH9_RUNS=3` or more fails `bench` if the median is a fifth slower than the best on
record (5 for the list of addresses; `MACH9_KIND` is `careers` or `apply`).
`MACH9_SEED` and `MACH9_MOVES` pick another walk for `roam`. `train/contest.py`
retrains the network on made-up screens.

Not affiliated with Anthropic or OpenAI.

## Make a release

Raise the version in `Cargo.toml`, commit, and push a tag of the same number:

```powershell
git tag v1.4.0
git push origin v1.4.0
```

[The workflow](.github/workflows/release.yml) tests it, builds the installer, installs and
removes it once on a clean Windows, and only then publishes the release. Started by hand from
the Actions page it does all but publish, and leaves the installer there to download.
`installer\build.ps1` builds the same installer on your own PC. The tests that drive a real
desktop do not run there: run them yourself first.

## License

[MIT](LICENSE).
