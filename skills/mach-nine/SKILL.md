---
name: mach-nine
description: Drive the user's real Windows desktop with Mach Nine, the `mach9` command - fill in job applications from a list of links, or do another form or repeated task in any app. Use when the user mentions Mach Nine or mach9, or asks to apply for jobs, fill in applications, or work through a list on their PC with it.
---

# Mach Nine

`mach9` starts a second Claude that uses the real mouse and keyboard. Its guide comes with
the program, so that it always fits the installed version.

1. Run `mach9 --version`. It must be 0.6.0 or later. On an older one, stop and ask the user
   to update it. **Do not try other words on it: anything that is not an option is a task,
   and starts moving the mouse at once.**
2. Run `mach9 guide`, read all of it, and follow it.

These hold even if you read no further:

- Ask the user before the first run. They must keep off the mouse and stay near the PC.
- Only the user answers its approval dialogs. Never write to `~/.mach9/allowed.txt`.
- Never make up or work out an answer for an application, least of all about work
  authorization or sponsorship. Ask the user.
- Do a `--dry-run` first, then one application without submitting, then the rest.
- Never repeat an item that ended as `uncertain`. It may have been sent.
