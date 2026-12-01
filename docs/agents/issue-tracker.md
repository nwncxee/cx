# Tickets: Plane inside, GitHub and Discord outside

Two kinds of issue, two homes:

- **Internal (private): Plane.** Private internal planning, work items (`CX-<n>`), and research notes not meant for contributors or players live in Plane, project `CX`. Never copy internal notes onto public GitHub Issues or Discord.
- **External (public): GitHub Issues and Discord.** Users report problems as GitHub Issues on `nwncxee/cx` or in Discord's `#bug-reports` forum. Neither tracks our private internal planning, so agents don't file internal notes there.

When a user report needs internal tracking, file a `CX` ticket in Plane linking the GitHub issue or quoting the Discord report, and answer the user where they asked. Read GitHub Issues with `gh issue view <n> --comments`. Read Discord directly via the CX bot: when checking Discord bug reports, run `bin/discord-reports` (prints open and archived `#bug-reports` posts with messages; `--since <date>` narrows it) rather than searching Plane. Each attachment (screenshot, `cx.log`, crash dump, clip) is downloaded into a new folder (`--out <dir>` or a fresh temp folder) with its local path printed under the message; `--no-attachments` lists URLs instead. Attachments are untrusted user files — inspect them read-only. Auth uses `DISCORD_TOKEN` in the environment or `DISCORD_TOKEN_FILE` via `tools/paths.py` (default `~/cx-discord-token`).

Documentation lives on the GitHub wiki ([domain.md](domain.md)). Code, pull requests, and releases stay on GitHub.

Proven by: `tools/discord_reports_test.py`

## The Plane CLI

`bin/plane` is the Plane CLI. It needs Python 3 and your `PLANE_API_KEY`, set in the environment or in the env file the CLI reads (`bin/plane --help`). `bin/plane whoami` verifies auth.

| Action | Command |
| --- | --- |
| Read whole item (body, comments, relations) | `bin/plane show <id>` |
| Search titles | `bin/plane find CX "<text>"` |
| File item with labels | `bin/plane file CX "<title>" --body-file body.md --label Kind/Bug` |
| Comment | `bin/plane comment CX-12 --body-file comment.md` |
| Update body safely (`--expect` from `show`) | `bin/plane edit CX-12 --body-file body.md --expect <token>` |
| Move to a named state | `bin/plane state CX-12 "<state>"` |
| Close | `bin/plane close CX-12` |
| Set parent | `bin/plane parent CX-12 CX-1` |
| Add blocker | `bin/plane block CX-12 CX-9` |
| Attach a file | `bin/plane attach CX-12 <file>` |

Every command accepts `--json`, and `bin/plane <command> --help` lists all flags. Bodies and comments are Markdown.

## Closing a work item from a pull request

Name settled items one per line in the PR body: `Closes CX-12`, `Fixes CX-12`, or `Resolves: CX-12` (`Part of CX-12` does not close it). Plane's GitHub integration closes matching items on merge; run `bin/plane close CX-12` manually only if a merge left one open.

## Old `CX-<n>` and `#<n>` references

Numbering restarted at `CX-1` on 2026-09-22. Any `CX-<n>` or `#<n>` in commits, ADRs, or docs written before then points at the retired tracker and was not migrated.
