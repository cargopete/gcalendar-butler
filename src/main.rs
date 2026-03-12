use anyhow::Result;
use chrono::{Local, NaiveDate};
use clap::{Parser, Subcommand};

use butler::api::CalendarClient;
use butler::auth;
use butler::config;
use butler::db::Database;

#[derive(Parser)]
#[command(name = "butler")]
#[command(about = "A CLI tool to fetch and store Google Calendar events locally")]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    /// Initiate OAuth2 flow for an account
    Auth {
        /// Account email to authenticate
        account: String,
    },
    /// Fetch events from Google Calendar for all accounts
    Sync,
    /// List stored events from all accounts
    List {
        /// Start date (YYYY-MM-DD)
        #[arg(long)]
        from: Option<String>,
        /// End date (YYYY-MM-DD)
        #[arg(long)]
        to: Option<String>,
    },
    /// Show full details of an event
    Show {
        /// Event ID
        id: i64,
    },
}

#[tokio::main]
async fn main() -> Result<()> {
    let cli = Cli::parse();

    match cli.command {
        Commands::Auth { account } => cmd_auth(&account).await,
        Commands::Sync => cmd_sync().await,
        Commands::List { from, to } => cmd_list(from, to),
        Commands::Show { id } => cmd_show(id),
    }
}

async fn cmd_auth(account: &str) -> Result<()> {
    auth::authenticate(account).await
}

async fn cmd_sync() -> Result<()> {
    let config = config::load_config()?;
    let db = Database::open()?;
    let client = CalendarClient::new();

    let mut total = 0;
    for account in &config.google.accounts {
        println!("Syncing {}...", account);
        match client.sync_account(&db, account).await {
            Ok(count) => {
                println!("  {} events synced", count);
                total += count;
            }
            Err(e) => {
                eprintln!("  Error: {}", e);
            }
        }
    }

    println!("Total: {} events synced across {} accounts.", total, config.google.accounts.len());
    Ok(())
}

fn cmd_list(from: Option<String>, to: Option<String>) -> Result<()> {
    let db = Database::open()?;

    let from_dt = from
        .map(|s| {
            NaiveDate::parse_from_str(&s, "%Y-%m-%d")
                .map(|d| d.and_hms_opt(0, 0, 0).unwrap().and_utc())
        })
        .transpose()?;

    let to_dt = to
        .map(|s| {
            NaiveDate::parse_from_str(&s, "%Y-%m-%d")
                .map(|d| d.and_hms_opt(23, 59, 59).unwrap().and_utc())
        })
        .transpose()?;

    let events = db.list_events(from_dt, to_dt)?;

    if events.is_empty() {
        println!("No events found.");
        return Ok(());
    }

    let mut current_date: Option<NaiveDate> = None;

    for event in events {
        let local_start = event.start_time.with_timezone(&Local);
        let event_date = local_start.date_naive();

        // Print date header when date changes
        if current_date != Some(event_date) {
            if current_date.is_some() {
                println!();
            }
            println!("{}", local_start.format("%A, %B %-d"));
            current_date = Some(event_date);
        }

        let time_str = if event.all_day {
            "all day".to_string()
        } else {
            local_start.format("%H:%M").to_string()
        };

        let account_short = event.account.split('@').next().unwrap_or(&event.account);
        println!("  [{}] {} - {} ({})", event.id, time_str, event.title, account_short);
    }

    Ok(())
}

fn cmd_show(id: i64) -> Result<()> {
    let db = Database::open()?;

    match db.get_event(id)? {
        Some(event) => {
            let local_start = event.start_time.with_timezone(&Local);
            let local_end = event.end_time.with_timezone(&Local);

            println!("Title:       {}", event.title);
            println!("Account:     {}", event.account);
            if event.all_day {
                println!("Start:       {} (all day)", local_start.format("%Y-%m-%d"));
                println!("End:         {}", local_end.format("%Y-%m-%d"));
            } else {
                println!("Start:       {}", local_start.format("%Y-%m-%d %H:%M"));
                println!("End:         {}", local_end.format("%Y-%m-%d %H:%M"));
            }
            if let Some(loc) = event.location {
                println!("Location:    {}", loc);
            }
            if let Some(desc) = event.description {
                println!("Description: {}", desc);
            }
            println!("Calendar:    {}", event.calendar_id);
            println!("Google ID:   {}", event.google_id);
        }
        None => {
            println!("Event not found.");
        }
    }

    Ok(())
}
