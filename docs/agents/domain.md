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

## Reference

When working in an unfamiliar subsystem, check:

- `GLOSSARY.md` at the root for established CX / Alloy terminology (avoid inventing conflicting terms in user-facing text or wiki pages).
- Relevant decision records in `docs/adr/`.

## Post-mortems

Post-mortems: docs/post-mortems/

One file per incident in `docs/post-mortems/`, named `YYYY-MM-DD-<slug>.md` after the incident's date. Post-mortems are dated engineering records of what broke, why, and what came of it — never GitHub wiki pages (the wiki is for players, server owners and contributors). Because this repository is public, keep internal or machine-specific details out of them.
