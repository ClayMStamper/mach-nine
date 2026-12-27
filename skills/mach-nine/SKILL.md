---
name: mach-nine
description: Drive the user's real Windows desktop with Mach Nine, the `mach9` command - fill in job applications from a list of links, or do another form or repeated task in any app. Use when the user mentions Mach Nine or mach9, or asks to apply for jobs, fill in applications, or work through a list on their PC with it.
---

# Mach Nine

`mach9` starts a second Claude that uses the real mouse and keyboard. Its guide comes with
the program, so that it always fits the installed version.

**First, before you ask, read or prepare anything: do you have a shell on the user's own
Windows PC?** If you have none, or it is Linux or a sandbox that only shares their files, as
in a chat or Cowork session, you cannot start Mach Nine. Say that at once and stop: "Mach
Nine has to be started from Claude Code. In the Claude desktop app, open the **Code** tab,
start a new session on this PC in your project folder, and send the same request there." Do
not type into a terminal by screen control, and do not do the clicking yourself instead.

1. Run `mach9 --version`. It must be 0.6.0 or later. On an older one, stop and ask the user
   to update it. **Do not try other words on it: anything that is not an option is a task,
   and starts moving the mouse at once.**
2. Run `mach9 guide`, read all of it, and follow it.

These hold even if you read no further:

- The user can change their mind while it runs: pass it on with `mach9 say "..."` from a
  second shell (0.7.0 or later). Do not stop the run for it.
- If they want to watch more closely, or say it is too fast or too slow: `mach9 pace 4`
  (Mach 1 to 9), `slower` or `full`, at any moment (1.0 or later). No restart is needed.
- Ask the user before the first run. They must keep off the mouse and stay near the PC.
- Only the user answers its approval dialogs. Never write to `~/.mach9/allowed.txt`.
- Never make up or work out an answer for an application, least of all about work
  authorization or sponsorship. Ask the user.
- Do a `--dry-run` first, then one application without submitting, then the rest.
- Never repeat an item that ended as `uncertain`. It may have been sent.
