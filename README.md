# Slack Intro Bot

A command-line tool that reads new introductions from a Slack `#intros` channel, finds each author's LinkedIn link, drafts a welcome message and writes a daily Markdown report. It never posts to Slack.

## Build

Requires Rust 1.88 or newer and a C compiler (for the TLS library).

```bash
cargo build --release
# binary: target/release/slack-intro-bot
```

The build does not put the binary on `PATH`. In the examples below, `slack-intro-bot` stands for `./target/release/slack-intro-bot`.

## Two ways to run

### Direct (Slack Web API)

Set `SLACK_USER_TOKEN` in the environment to a Slack **user** token (`xoxp-...`) with the scopes `search:read`, `users:read` and `users.profile:read`. Message search does not work with bot tokens. Load the token from a secret store; there is deliberately no command-line flag for it. The binary does not read `.env` files.

```bash
slack-intro-bot                  # report for today
slack-intro-bot 2025-10-31       # choose the date in the file name
slack-intro-bot --dry-run        # print the report, write nothing
slack-intro-bot run --start 2025-10-01 --end 2025-10-09
slack-intro-bot auto             # resume from the newest timestamp already reported
```

By default the search covers two days ago up to tomorrow. Slack's `after:` and `before:` exclude the dates given.

If Slack cannot be searched, the report records the error and the exit status is 1.

### Through an agent (Slack MCP tools)

Without a token, an agent such as Claude Code can fetch the data and hand it to the binary.

```bash
slack-intro-bot request 2025-10-01 2025-10-09   # prints the prompt to give the agent
slack-intro-bot run --input intro_results.json --profiles intro_profiles.json
```

`auto` prints the same prompt when `SLACK_USER_TOKEN` is not set. The report command in the prompt uses the full path of the binary that printed it, so the binary does not need to be on `PATH`.

`--input` takes the search response:

```json
{"results": [{"user": {"id": "U1", "real_name": "Jane Doe", "name": "jane"},
              "raw_text": "Hi all...", "ts_time": "2025-10-02T10:00:00.000Z",
              "permalink": "https://..."}]}
```

`--profiles` is optional and maps user IDs to profile responses: `{"U1": {"profile": {...}}}`.

## Configuration

All settings are environment variables.

| Variable | Default | Meaning |
| --- | --- | --- |
| `SLACK_USER_TOKEN` | none | Slack user token for direct mode |
| `SLACK_CHANNEL` | `intros` | Channel to search |
| `SLACK_SEARCH_LIMIT` | `100` | Most messages to fetch (1-1000) |
| `WELCOME_MESSAGE_TEMPLATE` | built-in | Must contain `{first_name}`; use real line breaks |
| `OUTPUT_DIRECTORY` | `welcome_messages` | Report directory, inside the current directory |
| `SLACK_PROFILE_TIMEOUT` | `30` | Seconds per Slack request (1-300) |
| `SLACK_SAFE_TIMEOUT` | `60` | Seconds per profile lookup (1-600) |
| `SLACK_API_RATE_LIMIT` | `20` | Slack calls per minute |
| `SLACK_API_BURST_LIMIT` | `5` | Slack calls per second |
| `LOG_LEVEL` | `info` | Logs go to stderr |

## Output

Reports are written to `welcome_messages/daily_intros_YYYY-MM-DD.md`, readable by the owner only. Running again for the same date overwrites the file. Each entry has the author's name and username, LinkedIn link, message link, a draft welcome and the original introduction.

Message text and names are stripped of HTML, shell metacharacters and control characters before they reach the report.

## Development

```bash
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
```

`tests/fixtures/` holds output captured from the earlier Python version; `tests/parity.rs` compares against it.

The files under `docs/` and the root `*_GUIDE.md` / `*_SUMMARY.md` notes describe the Python version and are kept as history.
