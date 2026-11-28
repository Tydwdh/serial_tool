# Issue tracker: Local Markdown

Issues and specs for this repo live as markdown files in `.scratch/`.

## Conventions

- One feature per directory: `.scratch/<feature-slug>/`
- The spec is `.scratch/<feature-slug>/spec.md`
- Implementation issues are one file per ticket at `.scratch/<feature-slug>/issues/<NN>-<slug>.md`, numbered from `01`, never a single combined tickets file
- Triage state is recorded as a `Status:` line near the top of each issue file
- Comments and conversation history append to the bottom of the file under a `## Comments` heading

## Wayfinding operations

Wayfinder maps use the local markdown tracker as follows:

- Map: `.scratch/<feature-slug>/map.md`, labelled `Labels: wayfinder:map`.
- Tickets: `.scratch/<feature-slug>/issues/<NN>-<slug>.md`, one per decision, labelled `Labels: wayfinder:<type>`.
- Claim: set `Assignee:` before starting work; an open, unassigned ticket is unclaimed.
- Status: `Status: open | claimed | closed`.
- Blocking: `Blocked by:` holds relative links to blocker tickets; `Blocks:` is the reverse index.
- Frontier: open, unassigned tickets whose `Blocked by:` entries are all closed.
- Research output: `.scratch/<feature-slug>/research/<name>.md`; do not create or push remote branches unless the user authorizes it.

## When a skill says "publish to the issue tracker"

Create a new file under `.scratch/<feature-slug>/` (creating the directory if needed).

## When a skill says "fetch the relevant ticket"

Read the file at the referenced path. The user will normally pass the path or the issue number directly.
