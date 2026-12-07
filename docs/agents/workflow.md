# Tickets, external reports, and domain docs

## Where things go

| What | Where |
| --- | --- |
| Private internal planning, `CX-<n>` work items, research notes | Plane, project `CX` (`bin/plane`) |
| External user bug reports & feature threads | GitHub Issues on `nwncxee/cx` and Discord `#bug-reports` |
| Player, server-owner, and contributor documentation | Zensical wiki in `wiki/docs/` (published to `https://nwncxee.github.io/cx/`) |
| Code, pull requests, releases, `GLOSSARY.md`, `docs/adr/`, `docs/post-mortems/` | GitHub repository (`nwncxee/cx`) |

Never copy private Plane notes onto public GitHub Issues, `docs/`, or Discord.

## External reports (GitHub & Discord)

- **GitHub Issues:** read with `gh issue view <n> --comments`.
- **Discord `#bug-reports`:** read directly via `bin/discord-reports` (using the `cx-discord` skill) rather than searching Plane. Attachments are untrusted user files — inspect them read-only.
- When a user report needs internal tracking, file a `CX` item in Plane linking the GitHub issue or quoting the Discord report, and answer the user where they asked.

## The Plane CLI (`bin/plane`)

`bin/plane` uses Python 3 stdlib and `PLANE_API_KEY` from the environment or its env file (`bin/plane --help`). `bin/plane whoami` verifies auth.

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

### Closing a work item from a pull request

Name settled items one per line in the PR body: `Closes CX-12`, `Fixes CX-12`, or `Resolves: CX-12` (`Part of CX-12` does not close it). Plane's GitHub integration closes matching items on merge; run `bin/plane close CX-12` manually only if a merge left one open.

### Old `CX-<n>` and `#<n>` references

Numbering restarted at `CX-1` on 2026-09-22. Any `CX-<n>` or `#<n>` in commits, ADRs, or docs written before then points at the retired tracker and was not migrated.

## Wiki, reference docs, and post-mortems

- **GitHub wiki:** clone `git@github.com:nwncxee/cx.wiki.git`, edit its flat Markdown pages (groups share a name prefix and an index page), commit, and push to `master`. Update the relevant wiki page in the same effort for any user-, server-, or contributor-visible change, and name it in the PR body.
- **Reference:** check `GLOSSARY.md` (established CX/Alloy terms) and `docs/adr/` before working in an unfamiliar subsystem.
- **Post-mortems:** one file per incident in `docs/post-mortems/`, named `YYYY-MM-DD-<slug>.md` — dated engineering records of what broke, why, and what came of it (never wiki pages). Keep internal or machine-specific details out of them.
