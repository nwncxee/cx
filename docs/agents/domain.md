# Domain docs

## Where things go

| What | Where |
| --- | --- |
| Documentation, for players, server owners and contributors | The GitHub wiki, `https://github.com/nwncxee/cx/wiki` |
| Our own work: tickets, star charts, research | Plane, project `CX` ([issue-tracker.md](issue-tracker.md)) |
| Reports from users | GitHub Issues on `nwncxee/cx`, and Discord's `#bug-reports` ([issue-tracker.md](issue-tracker.md)) |
| Code, pull requests, releases, decision records, post-mortems | GitHub, `nwncxee/cx` |

The GitHub wiki is a git repository, `git@github.com:nwncxee/cx.wiki.git`. Clone it, edit its Markdown pages, then commit and push to `master`. Its pages are flat, so a group of pages shares a name prefix and an index page that links each one. This repo's wiki is never the `westgate-wiki` MCP server: that wiki belongs to another project.

When a change is one a player, server owner or contributor could notice, update its wiki page in the same effort, and name the page in the pull request body.

## Read first

Read these before exploring the code, when they exist:

- `GLOSSARY.md` at the root.
- Each decision record in `docs/adr/` that touches the area.

Use the glossary's words in tickets, tests, names and wiki pages. A word the glossary lacks is either invented (pick the glossary's word) or a gap (raise it with the user, and write the settled word into the glossary). When your work contradicts a decision record, say so and name it before you go on.

## Post-mortems

Post-mortems: docs/post-mortems/

One file per incident in `docs/post-mortems/`, named `YYYY-MM-DD-<slug>.md` after the incident's date. Post-mortems are dated engineering records of what broke, why, and what came of it — never GitHub wiki pages (the wiki is for players, server owners and contributors). Because this repository is public, keep internal or machine-specific details out of them.
