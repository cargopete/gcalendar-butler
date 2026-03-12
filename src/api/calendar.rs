use anyhow::{Context, Result};
use chrono::{DateTime, NaiveDate, Utc};
use serde::Deserialize;

use crate::auth;
use crate::db::Database;

const CALENDAR_API_BASE: &str = "https://www.googleapis.com/calendar/v3";

#[derive(Debug, Deserialize)]
struct EventsResponse {
    items: Option<Vec<GoogleEvent>>,
    #[serde(rename = "nextPageToken")]
    next_page_token: Option<String>,
}

#[derive(Debug, Deserialize)]
struct GoogleEvent {
    id: String,
    summary: Option<String>,
    description: Option<String>,
    location: Option<String>,
    start: EventTime,
    end: EventTime,
}

#[derive(Debug, Deserialize)]
struct EventTime {
    #[serde(rename = "dateTime")]
    date_time: Option<String>,
    date: Option<String>,
}

pub struct CalendarClient {
    client: reqwest::Client,
}

impl CalendarClient {
    pub fn new() -> Self {
        Self {
            client: reqwest::Client::new(),
        }
    }

    pub async fn sync_account(&self, db: &Database, account: &str) -> Result<usize> {
        let token = auth::get_valid_token(account).await?;
        let calendar_id = "primary";

        let time_min = Utc::now();
        let time_max = time_min + chrono::Duration::days(90);

        let mut count = 0;
        let mut page_token: Option<String> = None;

        loop {
            let url = format!("{}/calendars/{}/events", CALENDAR_API_BASE, calendar_id);

            let mut query = vec![
                ("timeMin", time_min.to_rfc3339()),
                ("timeMax", time_max.to_rfc3339()),
                ("singleEvents", "true".to_string()),
                ("orderBy", "startTime".to_string()),
                ("maxResults", "250".to_string()),
            ];

            if let Some(ref pt) = page_token {
                query.push(("pageToken", pt.clone()));
            }

            let resp = self
                .client
                .get(&url)
                .query(&query)
                .bearer_auth(&token)
                .send()
                .await
                .context("Failed to fetch events")?;

            if !resp.status().is_success() {
                let status = resp.status();
                let body = resp.text().await.unwrap_or_default();
                anyhow::bail!("Google Calendar API error ({}): {}", status, body);
            }

            let response: EventsResponse = resp
                .json()
                .await
                .context("Failed to parse events response")?;

            if let Some(events) = response.items {
                for event in events {
                    let (start_time, all_day) = parse_event_time(&event.start)?;
                    let (end_time, _) = parse_event_time(&event.end)?;

                    db.upsert_event(
                        &event.id,
                        account,
                        event.summary.as_deref().unwrap_or("(No title)"),
                        event.description.as_deref(),
                        event.location.as_deref(),
                        start_time,
                        end_time,
                        all_day,
                        calendar_id,
                    )?;
                    count += 1;
                }
            }

            match response.next_page_token {
                Some(t) => page_token = Some(t),
                None => break,
            }
        }

        Ok(count)
    }
}

fn parse_event_time(time: &EventTime) -> Result<(DateTime<Utc>, bool)> {
    if let Some(ref dt) = time.date_time {
        let parsed = DateTime::parse_from_rfc3339(dt)
            .context("Failed to parse dateTime")?
            .with_timezone(&Utc);
        Ok((parsed, false))
    } else if let Some(ref d) = time.date {
        let naive = NaiveDate::parse_from_str(d, "%Y-%m-%d")
            .context("Failed to parse date")?;
        let dt = naive
            .and_hms_opt(0, 0, 0)
            .unwrap()
            .and_utc();
        Ok((dt, true))
    } else {
        anyhow::bail!("Event has no start time")
    }
}
