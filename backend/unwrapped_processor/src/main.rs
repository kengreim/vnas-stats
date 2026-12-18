use anyhow::{Context, Result, bail, ensure};
use chrono::{DateTime, Datelike, TimeZone, Utc};
use sqlx::PgPool;
use std::time::Instant;

mod db;
mod edition;

const USAGE: &str = "unwrapped_processor --year YYYY [--cutoff RFC3339]";

#[derive(Debug)]
struct Options {
    year: i32,
    cutoff: Option<DateTime<Utc>>,
}

impl Options {
    fn parse(mut args: impl Iterator<Item = String>) -> Result<Self> {
        let (mut year, mut cutoff) = (None, None);
        while let Some(flag) = args.next() {
            let value = args
                .next()
                .with_context(|| format!("Missing value for {flag}. {USAGE}"))?;
            match flag.as_str() {
                "--year" if year.is_none() => {
                    year = Some(value.parse().context("Expected a year")?)
                }
                "--cutoff" if cutoff.is_none() => {
                    cutoff = Some(
                        value
                            .parse()
                            .context("Expected an RFC 3339 cutoff with a time zone")?,
                    )
                }
                _ => bail!("Unknown or duplicate option {flag}. {USAGE}"),
            }
        }
        let year = year.context(USAGE)?;
        ensure!(
            (2026..=9998).contains(&year),
            "Expected a year from 2026 to 9998"
        );
        Ok(Self { year, cutoff })
    }
}

struct Window {
    start: DateTime<Utc>,
    cutoff: DateTime<Utc>,
    latest: DateTime<Utc>,
    complete: bool,
}

impl Window {
    fn new(options: Options, latest: DateTime<Utc>, now: DateTime<Utc>) -> Result<Self> {
        let jan1 = |year| Utc.with_ymd_and_hms(year, 1, 1, 0, 0, 0).unwrap();
        let start = jan1(options.year);
        let end = jan1(options.year + 1);
        let cutoff = end.min(latest).min(now).min(options.cutoff.unwrap_or(end));
        // The database stores timestamps with microsecond precision.
        let cutoff = DateTime::from_timestamp_micros(cutoff.timestamp_micros()).unwrap();
        ensure!(
            cutoff > start,
            "No reporting window after {start} (cutoff {cutoff})"
        );
        Ok(Self {
            start,
            cutoff,
            latest,
            complete: cutoff == end,
        })
    }
}

#[tokio::main]
async fn main() -> Result<()> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    if args.iter().any(|arg| arg == "--help" || arg == "-h") {
        println!("{USAGE}");
        return Ok(());
    }
    let options = Options::parse(args.into_iter())?;
    let config = shared::load_config()?;
    let pool = shared::initialize_db(&config.postgres, true).await?;
    generate(&pool, options).await?;
    Ok(())
}

async fn generate(pool: &PgPool, options: Options) -> Result<uuid::Uuid> {
    let began = Instant::now();
    let mut tx = pool.begin().await?;
    sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ")
        .execute(&mut *tx)
        .await?;
    let (latest, now): (Option<DateTime<Utc>>, DateTime<Utc>) = sqlx::query_as(
        "SELECT max(observed_at), transaction_timestamp() FROM session_activity_stats",
    )
    .fetch_one(&mut *tx)
    .await?;
    let window = Window::new(
        options,
        latest.context("No processed feed observations")?,
        now,
    )?;
    let sessions = db::load(&mut tx, &window).await?;
    let report = db::build(&mut tx, &window, sessions).await?;
    let id = db::save(&mut tx, &window, &report).await?;
    tx.commit().await?;
    let network = &report.network.stats;
    println!(
        "{} {} report {id} (unpublished)",
        window.start.year(),
        if window.complete {
            "full-year"
        } else {
            "preview"
        }
    );
    println!("{} to {} (exclusive)", window.start, window.cutoff);
    println!(
        "{} sessions, {} controllers, {} ARTCCs, {:.2} controller-hours",
        network.activity.session_count,
        network.controller_count,
        report.artccs.len(),
        network.activity.total_seconds / 3600.0
    );
    println!("Peak of {} at {}", network.peak.count, network.peak.at);
    println!(
        "Any position staffed {:.2}% of the time, Center staffed {:.2}% ({:.2} hours)",
        network.staffing_coverage_percent,
        network.center_coverage_percent,
        network.center_staffed_seconds / 3600.0
    );
    println!(
        "Quality checks: {}",
        serde_json::to_string(&report.quality)?
    );
    println!("Completed in {:.2?}", began.elapsed());
    Ok(id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_missing_invalid_and_duplicate_options() {
        for line in [
            "",
            "--year",
            "--year 2025",
            "--year 2026 --year 2027",
            "--year 2026 --cutoff tomorrow",
            "--unknown 2026",
        ] {
            assert!(Options::parse(line.split_whitespace().map(String::from)).is_err());
        }
    }

    #[test]
    fn earliest_bound_wins_and_end_is_exclusive() {
        let time = |s: &str| s.parse::<DateTime<Utc>>().unwrap();
        let feb = time("2028-02-01T00:00:00Z");
        let mar = time("2028-03-01T00:00:00Z");
        let later = time("2029-01-02T00:00:00Z");
        let opts = || Options {
            year: 2028,
            cutoff: None,
        };
        let args = Options::parse(
            ["--year", "2028", "--cutoff", "2028-01-31T16:00:00-08:00"]
                .into_iter()
                .map(String::from),
        )
        .unwrap();
        let preview = Window::new(args, mar, later).unwrap();
        assert_eq!(preview.cutoff, feb);
        assert!(!preview.complete);
        assert_eq!(Window::new(opts(), mar, later).unwrap().cutoff, mar);
        assert_eq!(Window::new(opts(), later, mar).unwrap().cutoff, mar);
        let full = Window::new(opts(), later, later).unwrap();
        assert_eq!((full.cutoff - full.start).num_days(), 366);
        assert!(full.complete);
        assert!(Window::new(opts(), full.start, later).is_err());
    }
}

#[cfg(test)]
mod database_test;
