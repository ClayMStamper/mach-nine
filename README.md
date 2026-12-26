# Mach Nine

Fast desktop control for Claude on Windows, sitting directly on top of the
[Claude CLI](https://code.claude.com/docs). Say what you want; it drives your
mouse and keyboard.

It is a small take on what OpenAI's Skydive does, built from one Rust binary and
the `claude` you already have signed in. No API key, no service, no extra
runtime.

## Install

You need Windows 10 (2004 or later) or Windows 11, [Rust](https://rustup.rs),
and the Claude CLI installed natively (`claude.exe`) and signed in.

```powershell
cargo install --git https://github.com/ClayMStamper/mach-nine
```

## Use

```powershell
mach9                                   # prompt
mach9 "open calc and work out 47 * 89"  # one task, then exit
mach9 --each jobs.txt "Apply for {}"    # once per line, each with a fresh start
mach9 --repeat 20 "Do the next job in the list"
mach9 --listen                          # press Ctrl+Alt+9 and talk
mach9 watch "weekly report"             # show it something, once, by hand
mach9 --like "weekly report" "for March, 1240 units"
mach9 remember "My resume is D:\me\resume.pdf"
```

| Option | Effect |
| --- | --- |
| `--each <file>` | Do the task once per line of a file. `{}` stands for the line |
| `--one-by-one` | In a list of addresses, do not open and plan the next page early |
| `--listen` | Talk to it. See below |
| `--like <name>` | Go by what you showed it under that name. Works with lists too |
| `--repeat <n>` | Do the task again and again, until nothing is left or `n` times |
| `--fast` | Claude Haiku 5.5 instead of Claude Sonnet 5.6. Quicker turns, but it needs more of them: slower on forms |
| `--model <id>` | Any model the CLI accepts |
| `--mouse-ms <n>` | Cursor glide time. `500` is easy to follow. Default 0, which jumps |
| `--voice` | The hotkey also starts Windows voice typing (Win+H) |
| `--stay` | Do not minimize the terminal while working |

Run it from an ordinary terminal, not one opened as administrator.

Set `MACH9_CLAUDE` if `claude.exe` is not on your `PATH`.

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
failures in a row.

**Lists of addresses go fastest.** If a line is just a web address, the page is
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

## What it remembers

Plain text in `~/.mach9`, yours to read and edit:

| File | Holds |
| --- | --- |
| `*.md` | What you want it to know: `rules.md` from `remember`, and any file you add, such as your details |
| `allowed.txt` | What you chose "Always allow this" for: one act, on one site or in one app |
| `paths/` | The way through each site that worked: names of fields and buttons, and what drop-downs offer. Never your answers. Delete a file to forget it |
| `shown/` | What you showed it with `watch`, values included |
| `browser.txt` | Optional: which browser to open pages with |
| `runs.tsv` | Time, turns and tokens of every run |

Do not keep passwords there. It never types them, and what is in the `.md` files
is sent to Claude with every task.

## Controls

- **Ctrl+Alt+9** brings Mach Nine up from any app, or with `--listen` opens the
  microphone.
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
that appear as you answer). Two lists of ten: all twenty filled in exactly and
submitted once. The first on a site took 12 to 14 s. Once the path was known, the
rest took 8 to 9 s each, one model turn and 3k tokens. A single application on its
own takes about 12 s. No real job site has been measured.

[PATTERNS.md](PATTERNS.md) has the reasoning, as a pattern language, and what each
measurement changed.

## Safety and privacy

Claude is driving your real desktop, as you. These guards reduce mistakes; they
are not a sandbox.

- A dialog asks first when Claude flags a step as sending, deleting or buying,
  when a button says as much, and before Shift+Delete or opening a shell, a
  script or a program by file path.
- That question can be answered once, always for that act in that place, or no. If
  nobody answers, it is a no.
- A form with an empty or invalid required field is not submitted.
- Nor is one holding a question Claude has neither seen nor answered, such as one
  that only appeared because of another answer.
- Just before a click it checks that the right control is under the pointer, and
  it stops if another program jumps in front.
- It will not type into password fields.
- Screen text is treated as data, not as instructions.
- Screenshots are held in memory and the CLI runs with session saving off. What
  Claude looks at (window titles, on-screen text, screenshots) is still sent to
  Anthropic, so close anything you would not show it.

## Compared with Skydive

| | Skydive | Mach Nine |
| --- | --- | --- |
| Operate any app by mouse and keyboard | Yes | Yes |
| Type or talk | Built-in voice | Both. Its hearing is weaker; it does not talk back |
| Summon and stop by hotkey | Yes | Yes |
| Your input overrides it | Yes | Yes |
| Pauses before risky actions | Yes | Yes, waits for your OK |
| Draws on screen to show you | Shapes and text | A circle with a caption |
| Cursor speed, faster tier | Yes | `--mouse-ms`, `--fast` |
| Sees the screen | Live video | Snapshots between steps |
| Starts while you are still talking | Yes | Yes, at your first pause |
| Learns by watching you | Not compared | `watch`, then `--like` |
| Works through a list | Not compared | Yes, planning the next while doing this one |
| Reaction time | Near real time | Seconds per model turn |
| Platforms | macOS, Windows | Windows |

## Limits

- It cannot control windows running as administrator.
- `--listen` has been tested with synthetic speech and scripted timing, not yet with a
  real microphone.
- Thinking ahead needs Edge, Chrome, Brave, Vivaldi or Firefox; it has been tested in
  Edge. With any other browser, lists go one item at a time.
- It looks at one monitor at a time: the one with the active window.

## How it fits together

`mach9` starts `claude` in streaming mode. `claude` starts `mach9 mcp`, a small
MCP server with two tools, `see` and `act`.

| File | Holds |
| --- | --- |
| `src/front.rs` | The prompt, the CLI process, hotkey, talking and stopping |
| `src/front/rounds.rs` | Lists and repeats, two rounds abreast |
| `src/ears.rs` | Speech, recognized on this PC |
| `src/watch.rs` | Writing down what you show it |
| `src/mcp.rs` | `see`, `act` and the confirmations |
| `src/ui.rs` | Reading a window, telling what changed, aiming |
| `src/form.rs` | Filling each kind of field and reading it back |
| `src/busy.rs` | Loading or finished, for windows that are only pixels |
| `src/home.rs` | Preferences, permissions and the ledger |
| `src/desktop.rs` | Capture, input, windows |
| `src/overlay.rs` | The banner, the question and the circle |

## Testing

These take over the mouse, and use only pages served from your own machine.

```powershell
cargo test --release
cargo test --release --test ground -- --ignored --test-threads 1
cargo test --release --test bench -- --ignored --test-threads 1 --nocapture
```

The second is the regression suite, without a model. The third has the model fill in
the practice application and appends each run to `tests/bench.tsv`. Set `MACH9_RUNS=3`
or more and it fails if the median is a fifth slower than the best on record (5 for
the list of addresses, which goes to `tests/bench-list.tsv`; `MACH9_KIND` is
`careers` or `apply`).
`MACH9_TRACE=<file>` writes how long every step took. `train/contest.py` retrains the
network on made-up screens.

Not affiliated with Anthropic or OpenAI.

## License

[MIT](LICENSE).
