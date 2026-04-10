# tembo

A multi-language project workspace generated from this Copier template.

## Layout

This project was generated from a Copier template and is organized as a small workspace.


- `src/`: Python package source.
- `tests/`: Python test suite.
- `pyproject.toml`: Python project metadata.



- `docs/`: Project documentation, decisions, onboarding, and reference notes.

- `scripts/`: Helper scripts for local automation.

- `.agents/`: Shared repository guidance referenced by multiple coding agents.
- `.agents/plans/`: Agent-authored implementation plans and triage notes.
- `.agents/learnings/`: Agent-authored reusable lessons and follow-up notes.
- `.codex/`: Project-local Codex CLI configuration.
- `.gemini/`: Project-local Gemini CLI settings.
- `.opencode/`: Project-local OpenCode agents and extensions.
- `AGENTS.md`, `GEMINI.md`, `opencode.json`: Agent entrypoints loaded by their respective CLIs.

## Getting Started

- Review `.copier-answers.yml` to see the template inputs used for this project.

- Set up the Python environment in the project root.



- Review `.agents/`, especially `.agents/plans/`, `.agents/learnings/`, and `.agents/rules/`, before doing non-trivial agent work.
- Review the docs structure in `docs/` for human-facing documentation.
- Review the agent config files before using Codex, Gemini CLI, or OpenCode in this repository.
- Extend the folders you need and remove the ones you do not.

## Regenerating

This template uses Copier tasks, so use `--trust` when generating or updating projects.

To create a new project from this template:

```bash
copier copy --trust /path/to/this/template my-new-project
```

To update an existing generated project later:

```bash
copier update --trust
```
