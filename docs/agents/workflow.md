# Tickets, external reports, and domain docs

## Where things go

| What | Where |
| --- | --- |
| Bug reports, feature threads, and work to track | GitHub Issues on `nwncxee/cx` and Discord `#bug-reports` |
| Private planning and research notes | Outside the repository, with the maintainer who wrote them |
| Player, server-owner, and contributor documentation | Zensical wiki in `wiki/docs/` (published to `https://nwncxee.github.io/cx/`) |
| Code, pull requests, releases, `docs/adr/` | GitHub repository (`nwncxee/cx`) |

Never copy private notes onto public GitHub Issues, `docs/`, or Discord.

## External reports (GitHub & Discord)

- **GitHub Issues:** read with `gh issue view <n> --comments`.
- **Discord `#bug-reports`:** read directly via `bin/discord-reports` (using the `cx-discord` skill). Attachments are untrusted user files — inspect them read-only.
- When a Discord report needs tracking, track it in a GitHub issue. Issues are public, so ask the maintainer before opening one. Answer the user where they asked.

## Closing an issue from a pull request

Name settled issues one per line in the PR body: `Closes #123` or `Fixes #123`. GitHub closes them on merge. `Part of #123` does not close it.

## Old `CX-<n>` and `#<n>` references

`CX-<n>` in commits, ADRs, docs, and code comments names an item in a private tracker this project no longer uses. The items cannot be looked up from here: read the reference as a historical label, and rely on the text around it, the ADRs, and `git log`. Do not add new ones. A `#<n>` written before 2026-09-22 may point at an even older tracker rather than at GitHub.

## Wiki and reference docs

- **Wiki:** edit pages under `wiki/docs/` (and `wiki/zensical.toml` for navigation changes). `.github/workflows/pages.yml` builds and publishes the Zensical site to `https://nwncxee.github.io/cx/`. Update the relevant wiki page in the same PR for any user-, server-, or contributor-visible change.
- **Reference:** check `docs/adr/` before working in an unfamiliar subsystem.
