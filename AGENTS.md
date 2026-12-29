# AGENTS.md: slack-intro-bot

Instructions for any coding agent (Claude Code, Codex, Cursor, Gemini, Perplexity) working in this repo.

## Purpose

Rust CLI that reads new introductions from a Slack `#intros` channel, finds each author's LinkedIn link, drafts a welcome message and writes a daily Markdown report. It never posts to Slack. It can run directly against the Slack Web API or be driven by an agent through Slack MCP tools. The repo is public.

## Layout

- `src/`: `main.rs`, `cli` pipeline in `pipeline.rs`, `slack.rs`, `intro.rs`, `linkedin.rs`, `report.rs`, `request.rs`, `rate_limit.rs`, `sanitize.rs`, `config.rs`, `lib.rs`.
- `tests/`: `cli.rs`, `slack_api.rs`, `parity.rs`, `fixtures/`.
- `docs/`: usage, MCP setup, security notes; `docs/archive/` is history.
- `.pre-commit-config.yaml`, `.github/workflows/ci.yml` (fmt, clippy, test).

## Commands and gates

```bash
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo build --release
```

All must pass before merge, together with a clean `codex review --base origin/main`.

## Guardrails

- `SLACK_USER_TOKEN` comes from the environment only. There is deliberately no command-line flag for it, and the binary does not read `.env` files. Never log or print the token.
- Message search needs a Slack user token (`xoxp-`), not a bot token.
- Never add a code path that posts, edits or deletes Slack messages.
- Keep sanitising of Slack and LinkedIn text; it is untrusted input.

## Standing rules

- Rust is the default language for new tools, CLIs and backends whenever it makes sense. Write efficient, well-tested code.
- Security and performance are very important in every plan, change and review.
- Coding loop: Gemini 4 Neon plans, Claude Code builds, Codex reviews read-only with `codex review --base origin/main`. Squash-merge through a pull request only after the Codex review is clean and the local gates pass. GitHub Actions is currently blocked by billing, so local gates plus the Codex review are the merge gate.
- Dependabot pull requests are merged only with Gary's explicit yes.
- Never force-push, and never push directly to `main`. Work on a branch and open a pull request.
- No secrets (keys, tokens, passwords, credentials) in code, commits, command lines or logs.
- Never use the em dash character (U+2014) in anything written. Use commas, colons or hyphens.

## Keeping this file current

Any pull request that changes commands, structure, dependencies, workflow or rules must update `AGENTS.md` in the same pull request.
