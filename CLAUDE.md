# Payments Resilience Lab

A portfolio project: a small Rust (`axum`) payments API on local Kubernetes (k3d), wrapped in the controls a regulated EU fintech expects (monitoring, encryption, patching, DR drills, incident response), each mapped to DORA / PCI-DSS with evidence. Plus an AWS production design in Terraform that is validated but not deployed.

## Start of every session

Read `docs/claude/HANDOFF.md` first. It holds the goal, decisions, architecture, build plan and current state. Deeper detail is in `docs/claude/project-plan.md` and `docs/claude/compliance-guide.md`. If HANDOFF and those docs disagree, the docs are newer.

`docs/claude/` is local only (gitignored). Never copy its employer-specific content into committed files.

## Ground rules

- **Free and local only.** No paid tools, no cloud account. Nothing is deployed to AWS.
- **No company names or branding** in committed files. It reads as fintech infrastructure work.
- **Never claim compliance.** Write "mapped to DORA / PCI-DSS", never "compliant".
- **No real card data.** Test card numbers only (e.g. `4111111111111111`). Never log card numbers; keep a test that checks this.
- **Rust stays small** (~500–800 lines for the API, plus ~200 for the mock acquirer; going a bit over is accepted). The infrastructure is the point.
- **Only include what the builder can defend in an interview.** Cut a component rather than bluff.
- **Honest load testing:** k6 results on a laptop are relative, never capacity claims.
- The builder is new to Kubernetes: plain YAML first, then Helm/Terraform. Explain k8s concepts when introducing them.

## Docs and notes

- `docs/notes/` holds the builder's phase notes, decisions and work log: plain Markdown with `[[wikilinks]]` between notes. Obsidian isn't used for now, because it can't open a vault inside WSL.
- Don't restructure or rewrite `docs/notes/`. Write there only when asked (e.g. append a Log entry, tick a phase task, record a decision using `docs/notes/Templates/`).
- `docs/notes/_private/` is gitignored.
- When a phase finishes or a decision is made, update §10 "Current state" in `docs/claude/HANDOFF.md`.
