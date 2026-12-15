# Working on this repository

Rules for anyone, human or automated, who commits, opens pull requests or files issues here.

## Attribution

- Never mention an AI assistant, coding agent or automation tool by name anywhere: not in commit messages, pull
  request titles or descriptions, issues, review comments, code, comments or docs.
- No "generated with" lines, no co-author trailers, no links to such tools.
- The only exception is a tool the repository owner has named themselves in that same context.

## Git and pull requests

- Conventional Commits (`feat:`, `fix:`, `perf:`, `docs:`, `chore:`), describing intent.
- One pull request per change. Related changes are stacked, each based on the one before.
- Merge in stack order once CI is green. Merge commits use a conventional title with the PR number, for example
  `feat: text shortcuts like ;email (#19)`, never a generic "Merge pull request" message.

## Building

- Build and test on GitHub Actions (the Windows build workflow), not on the owner's machine.
- Verify a change through its CI run, and say plainly what CI does not cover (how the app looks and behaves on a
  real desktop).
