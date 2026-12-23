use std::{collections::HashMap, fs, path::PathBuf, process::ExitCode};

use anyhow::Context;
use chrono::{Days, Local, NaiveDate};
use clap::{Args, Parser, Subcommand};
use slack_intro_bot::{
    config::Config,
    pipeline::{self, Profiles},
    report::{self, Body},
    request::Request,
    slack::{API_BASE, SlackClient},
};

const TOKEN_VAR: &str = "SLACK_USER_TOKEN";

/// Draft welcome messages for new Slack introductions.
#[derive(Parser)]
#[command(version, about, args_conflicts_with_subcommands = true)]
struct Cli {
    #[command(subcommand)]
    command: Option<Command>,
    #[command(flatten)]
    run: RunArgs,
}

#[derive(Subcommand)]
enum Command {
    /// Generate the daily report (the default).
    Run(RunArgs),
    /// Extract directly if SLACK_USER_TOKEN is set, otherwise print an agent prompt.
    Auto(Range),
    /// Print a prompt for an agent with the Slack MCP tools.
    Request {
        #[command(flatten)]
        range: Range,
        /// Also save the request as JSON.
        #[arg(long)]
        output: Option<PathBuf>,
    },
}

#[derive(Args, Default)]
struct RunArgs {
    /// Date in the report file name (default: today).
    output_date: Option<NaiveDate>,
    /// Search after this date (default: two days ago).
    #[arg(long)]
    start: Option<NaiveDate>,
    /// Search before this date (default: tomorrow).
    #[arg(long)]
    end: Option<NaiveDate>,
    /// Read search results from a JSON file instead of calling Slack.
    #[arg(long)]
    input: Option<PathBuf>,
    /// Profile data for use with --input.
    #[arg(long, requires = "input")]
    profiles: Option<PathBuf>,
    /// Report directory, inside the current directory.
    #[arg(long)]
    output_dir: Option<PathBuf>,
    /// Print the report instead of writing it.
    #[arg(long)]
    dry_run: bool,
}

#[derive(Args)]
struct Range {
    start: Option<NaiveDate>,
    end: Option<NaiveDate>,
}

#[tokio::main]
async fn main() -> ExitCode {
    match dispatch(Cli::parse()).await {
        Ok(code) => code,
        Err(error) => {
            eprintln!("error: {error:#}");
            ExitCode::FAILURE
        }
    }
}

fn init_logging(level: &str) {
    let level = match level.to_ascii_lowercase().as_str() {
        "warning" => tracing::Level::WARN,
        "critical" => tracing::Level::ERROR,
        other => other.parse().unwrap_or(tracing::Level::INFO),
    };
    tracing_subscriber::fmt()
        .with_max_level(level)
        .with_writer(std::io::stderr)
        .init();
}

fn token() -> Option<String> {
    std::env::var(TOKEN_VAR)
        .ok()
        .filter(|t| !t.trim().is_empty())
}

async fn dispatch(cli: Cli) -> anyhow::Result<ExitCode> {
    let config = Config::from_env()?;
    init_logging(&config.log_level);
    let today = Local::now().date_naive();

    match cli.command {
        None => run(&config, cli.run).await,
        Some(Command::Run(args)) => run(&config, args).await,
        Some(Command::Auto(range)) if token().is_some() => {
            // Without a start date, resume from the newest timestamp already reported.
            let (start, since) = match range.start {
                Some(start) => (start, None),
                None => {
                    let stamp = pipeline::cutoff_from_reports(&config.output_dir, today);
                    (pipeline::resume_after(&stamp)?, Some(stamp))
                }
            };
            let query = pipeline::search_query(&config.channel, &start.to_string(), range.end);
            let args = RunArgs {
                output_date: range.end,
                ..RunArgs::default()
            };
            execute(&config, args, query, since.as_deref()).await
        }
        Some(Command::Auto(range)) => {
            print_request(&config, range, None)?;
            Ok(ExitCode::SUCCESS)
        }
        Some(Command::Request { range, output }) => {
            print_request(&config, range, output)?;
            Ok(ExitCode::SUCCESS)
        }
    }
}

fn print_request(config: &Config, range: Range, output: Option<PathBuf>) -> anyhow::Result<()> {
    let now = Local::now().naive_local();
    let request = Request::new(range.start, range.end, now);
    if let Some(path) = output {
        if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
            fs::create_dir_all(parent)?;
        }
        fs::write(&path, serde_json::to_string_pretty(&request)?)
            .with_context(|| format!("cannot write {}", path.display()))?;
    }
    let binary = std::env::current_exe().ok();
    print!(
        "{}",
        request.prompt(&config.channel, now.date(), binary.as_deref())
    );
    Ok(())
}

async fn run(config: &Config, args: RunArgs) -> anyhow::Result<ExitCode> {
    let today = Local::now().date_naive();
    let start = args.start.unwrap_or(today - Days::new(2));
    let end = args.end.unwrap_or(today + Days::new(1));
    let query = pipeline::search_query(&config.channel, &start.to_string(), Some(end));
    execute(config, args, query, None).await
}

/// Fetch, process and write. A failed Slack search still produces a report
/// that records the error, and the exit status is non-zero. `since` drops
/// messages already reported.
async fn execute(
    config: &Config,
    args: RunArgs,
    query: String,
    since: Option<&str>,
) -> anyhow::Result<ExitCode> {
    let date = args
        .output_date
        .unwrap_or_else(|| Local::now().date_naive());
    let read = |path: &PathBuf| {
        fs::read_to_string(path).with_context(|| format!("cannot read {}", path.display()))
    };

    let client;
    let mut incomplete = false;
    let fetched = if let Some(input) = &args.input {
        let messages = pipeline::parse_export(&read(input)?)?;
        let offline: HashMap<_, _> = match &args.profiles {
            Some(path) => serde_json::from_str(&read(path)?).context("invalid profiles JSON")?,
            None => HashMap::new(),
        };
        Ok((messages, Profiles::Offline(offline)))
    } else if let Some(token) = token() {
        client = SlackClient::new(&token, API_BASE, config)?;
        tracing::info!(%query, "searching Slack");
        client
            .search_messages(&query, config.search_limit)
            .await
            .map(|mut found| {
                incomplete = match since {
                    Some(since) => {
                        pipeline::newer_than(&mut found.messages, since, found.truncated)
                    }
                    None => found.truncated,
                };
                let profiles = Profiles::Slack(&client, config.profile_timeout);
                (found.messages, profiles)
            })
            .map_err(|e| e.to_string())
    } else {
        Err(format!("{TOKEN_VAR} is not set"))
    };

    let (items, failure) = match fetched {
        Ok((messages, profiles)) => {
            tracing::info!(count = messages.len(), "messages found");
            let items = pipeline::process(&messages, &profiles, &config.welcome_template).await;
            (items, None)
        }
        Err(reason) => {
            tracing::error!(%reason, "could not fetch messages");
            let info = format!("**Unexpected Error**\n\nError searching Slack: {reason}\n");
            (Vec::new(), Some(info))
        }
    };

    let body = match &failure {
        Some(info) => Body::Error(info),
        None => Body::Intros(&items),
    };
    let mut content = report::render(body, date, Local::now().naive_local());
    if incomplete {
        tracing::warn!(
            limit = config.search_limit,
            "search truncated; this report will not advance the resume checkpoint"
        );
        content += &report::incomplete_notice();
    }

    let dir = args.output_dir.as_deref().unwrap_or(&config.output_dir);
    // When resuming from the very report about to be written, extend it: the
    // search left out everything it already lists.
    let checkpoint = since.and_then(|since| {
        fs::read_to_string(dir.join(report::file_name(date)))
            .ok()
            .filter(|old| pipeline::checkpoint_of(old).as_deref() == Some(since))
    });
    let mut keep_existing = false;
    if let Some(old) = checkpoint {
        // A failed or truncated search must not replace the checkpoint.
        match report::append(&old, &items) {
            Some(merged) if failure.is_none() && !incomplete => content = merged,
            _ => keep_existing = true,
        }
    }

    if args.dry_run {
        print!("{content}");
    } else if keep_existing {
        tracing::warn!("existing report left unchanged; printing this run instead");
        print!("{content}");
    } else {
        let path = report::save(&std::env::current_dir()?, dir, date, &content)?;
        println!("Report saved to: {}", path.display());
        tracing::info!(
            introductions = items.len(),
            linkedin = items.iter().filter(|(i, _)| i.linkedin.is_some()).count(),
            "done"
        );
    }

    Ok(if failure.is_some() {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    })
}
