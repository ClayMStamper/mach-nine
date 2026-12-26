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
mach9 --fast                            # Claude Haiku 5.5, for simple things
```

| Option | Effect |
| --- | --- |
| `--fast` | Claude Haiku 5.5 instead of the default, Claude Sonnet 5.6 |
| `--model <id>` | Any model the CLI accepts |
| `--mouse-ms <n>` | Cursor glide time. `0` jumps, `500` is easy to follow. Default 60 |
| `--voice` | The hotkey also starts Windows voice typing (Win+H) |
| `--stay` | Do not minimize the terminal while working |

Set `MACH9_CLAUDE` if `claude.exe` is not on your `PATH`.

## Controls

- **Ctrl+Alt+9** brings Mach Nine up from any app.
- While it works, **move or click the mouse**, press **Esc twice**, or press
  **Ctrl+Alt+9** to stop it. Your input always wins.
- The conversation carries on after a stop, so type the correction.
- To be shown rather than have it done, ask "where is...?" and it circles the spot.

## Why it is quick

- **A bare CLI.** No built-in tools, settings, plugins, other MCP servers, memory
  or saved session. Each turn carries two tools and a short prompt.
- **One warm process** for the whole conversation.
- **Batched actions.** `act` takes a list of steps, so one model turn can open an
  app, click and type.
- **Text before pixels.** Controls come from Windows UI Automation as a short
  list. A screenshot is sent when Claude asks, or when an app exposes too little.
- **No fixed sleeps.** It watches the screen locally and moves on once it settles.

## Safety and privacy

Claude is driving your real desktop, as you. These guards reduce mistakes; they
are not a sandbox.

- A dialog asks first when Claude flags a step as sending, deleting or buying,
  when a button says as much, and before Shift+Delete or opening a shell, a
  script or a program by file path.
- It will not type into password fields.
- Screen text is treated as data, not as instructions.
- Screenshots are held in memory and the CLI runs with session saving off. What
  Claude looks at (window titles, on-screen text, screenshots) is still sent to
  Anthropic, so close anything you would not show it.

## Compared with Skydive

| | Skydive | Mach Nine |
| --- | --- | --- |
| Operate any app by mouse and keyboard | Yes | Yes |
| Type or talk | Built-in voice | Typing, or Windows voice typing |
| Summon and stop by hotkey | Yes | Yes |
| Your input overrides it | Yes | Yes |
| Pauses before risky actions | Yes | Yes, waits for your OK |
| Draws on screen to show you | Shapes and text | A circle with a caption |
| Cursor speed, faster tier | Yes | `--mouse-ms`, `--fast` |
| Sees the screen | Live video | Snapshots between steps |
| Starts while you are still talking | Yes | No |
| Reaction time | Near real time | Seconds per model turn |
| Platforms | macOS, Windows | Windows |

## Limits

- It cannot control windows running as administrator.
- It looks at one monitor at a time: the one with the active window.

## How it fits together

`mach9` starts `claude` in streaming mode. `claude` starts `mach9 mcp`, a small
MCP server with two tools, `see` and `act`.

| File | Holds |
| --- | --- |
| `src/front.rs` | The prompt, the CLI process, hotkey and stop controls |
| `src/mcp.rs` | `see`, `act` and the confirmations |
| `src/desktop.rs` | Capture, UI Automation, input, windows |
| `src/overlay.rs` | The banner and the circle |

Not affiliated with Anthropic or OpenAI.

## License

[MIT](LICENSE).
