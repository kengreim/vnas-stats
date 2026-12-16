use super::*;
use chrono::TimeDelta;

fn shift(cid: i32, artcc: &str, start: i64, stop: i64) -> Session {
    let origin: Timestamp = "2026-01-01T00:00:00Z".parse().unwrap();
    Session {
        cid,
        artcc: Some(artcc.into()),
        artcc_name: Some(artcc.into()),
        callsign: "OAK_TWR".into(),
        position: format!("{artcc}-1"),
        observer: false,
        atis: false,
        carry_in: false,
        start: origin + TimeDelta::seconds(start),
        stop: origin + TimeDelta::seconds(stop),
    }
}

#[test]
fn handoff_has_no_phantom_peak_and_coverage_is_a_union() {
    let r = year_report(vec![
        shift(1, "ZOA", 0, 120),
        shift(2, "ZOA", 60, 180),
        shift(3, "ZOA", 120, 180),
    ])
    .unwrap();
    let area = &r.artccs["ZOA"].stats;
    assert_eq!(area.activity.total_seconds, 300.);
    assert_eq!(area.staffed_seconds, 180.);
    assert_eq!(area.activity.top_callsigns[0].seconds, 180.);
    assert_eq!(area.peak.count, 2);
    assert_eq!(area.peak.at, shift(2, "ZOA", 60, 180).start);
    let relief = &r.network.controllers[&3];
    assert!(!relief.present_at_network_peak);
    assert!(relief.biggest_crew.as_ref().unwrap().matched_artcc_peak);
}

#[test]
fn calendar_splits_at_utc_midnight_and_handles_leap_year() {
    let mut s = shift(1, "ZOA", 0, 1);
    s.start = "2028-02-29T23:59:58Z".parse().unwrap();
    s.stop = "2028-03-01T00:00:03Z".parse().unwrap();
    let r = year_report(vec![s]).unwrap();
    let activity = &r.network.stats.activity;
    assert_eq!(activity.active_days, 2);
    assert_eq!(activity.monthly_seconds[1..3], [2., 3.]);
    assert_eq!(activity.busiest_day.to_string(), "2028-03-01");
    let r = year_report(vec![shift(1, "ZOA", 0, 86400)]).unwrap();
    assert_eq!(r.network.stats.activity.active_days, 1);
}

#[test]
fn reconnects_and_overlaps_preserve_actual_time() {
    let r = year_report(vec![
        shift(1, "ZOA", 0, 30),
        shift(1, "ZOA", 20, 40),
        shift(1, "ZOA", 45, 60),
    ])
    .unwrap();
    assert_eq!(r.quality.overlap_rows, 1);
    assert_eq!(r.network.stats.activity.total_seconds, 55.);
    assert_eq!(r.network.stats.activity.session_count, 3);
    assert_eq!(r.network.stats.peak.count, 1);
    assert!(year_report(vec![shift(1, "ZOA", 0, 30), shift(1, "ZLA", 20, 40)]).is_err());
}

#[test]
fn unmapped_time_still_counts_and_non_controlling_time_does_not() {
    let mut missing = shift(1, "ZOA", 0, 60);
    missing.artcc = None;
    missing.artcc_name = None;
    let mut observer = shift(2, "ZOA", 0, 60);
    observer.observer = true;
    let mut atis = shift(3, "ZOA", 0, 60);
    atis.atis = true;
    let r = year_report(vec![missing, observer, atis, shift(4, "ZOA", 50, 50)]).unwrap();
    assert!(r.artccs.is_empty());
    assert_eq!(r.network.stats.controller_count, 1);
    assert_eq!(r.quality.unmapped_at_network_peak, 1);
    assert_eq!(r.quality.unmapped_seconds, 60.);
    assert_eq!(
        (
            r.quality.observer_rows,
            r.quality.atis_rows,
            r.quality.empty_rows
        ),
        (1, 1, 1)
    );
    assert!(year_report(vec![]).is_err());
}

#[test]
fn network_peak_and_the_biggest_local_crew_can_differ() {
    let r = year_report(vec![
        shift(1, "ZOA", 0, 120),
        shift(2, "ZLA", 0, 60),
        shift(3, "ZLA", 0, 60),
        shift(4, "ZOA", 60, 180),
    ])
    .unwrap();
    let oak = &r.artccs["ZOA"].stats;
    assert_eq!(r.network.stats.peak.count, 3);
    assert_eq!(oak.controllers_at_network_peak, 1);
    assert_eq!(oak.peak.count, 2);
    let best = r.network.controllers[&1].biggest_crew.as_ref().unwrap();
    assert_eq!(best.at, oak.peak.at);
    assert_eq!(best.count, 2);
}

#[test]
fn thresholds_apply_per_scope_and_short_visits_still_count() {
    let mut rows: Vec<_> = (1..=19).map(|cid| shift(cid, "ZOA", 0, 3600)).collect();
    rows.extend([
        shift(20, "ZOA", 0, 2400),
        shift(21, "ZOA", 0, 3599),
        shift(20, "ZLA", 2400, 3600),
    ]);
    let r = year_report(rows).unwrap();
    assert_eq!(r.network.stats.controller_count, 21);
    assert_eq!(r.quality.eligible_for_network_percentiles, 20);
    assert!(r.network.controllers[&21].comparisons.is_empty());
    assert!(r.artccs["ZOA"].controllers[&1].comparisons.is_empty());
    assert!(r.artccs["ZOA"].controllers[&20].comparisons.is_empty());
    let tied = &r.network.controllers[&20].comparisons["totalSeconds"];
    assert_eq!(
        (tied.tie_count, tied.group_size, tied.percentile),
        (20, 20, None)
    );
    assert_eq!(r.artccs["ZLA"].stats.comparisons["totalSeconds"].rank, 2);
    assert_eq!(
        r.artccs["ZLA"].stats.comparisons["totalSeconds"].percentile,
        None
    );
}

#[test]
fn rank_counts_strictly_lower_peers_and_ties() {
    let mut groups: Vec<_> = (1..=21).map(|_| Comparisons::new()).collect();
    compare(
        "hours",
        groups
            .iter_mut()
            .enumerate()
            .map(|(i, group)| (if i == 17 { 18 } else { i as i64 }, group)),
        false,
    );
    let tied = &groups[17]["hours"];
    assert_eq!(tied, &groups[18]["hours"]);
    assert_eq!(
        (tied.rank, tied.tie_count, tied.percentile),
        (3, 2, Some(85))
    );
    assert_eq!(groups[20]["hours"].percentile, Some(100));
}

fn year_report(rows: Vec<Session>) -> Result<Report> {
    let year = rows
        .first()
        .map_or(2026, |s| chrono::Datelike::year(&s.start));
    let end = format!("{}-01-01T00:00:00Z", year + 1).parse()?;
    let window = crate::Window::new(crate::Options { year, cutoff: None }, end, end)?;
    calculate(rows, &window)
}

#[test]
fn center_coverage_counts_elapsed_time_across_artccs_including_quiet_edges() {
    let center = |cid, area, start, stop, callsign: &str| Session {
        callsign: callsign.into(),
        ..shift(cid, area, start, stop)
    };
    let rows = vec![
        Session {
            observer: true,
            ..center(1, "ZOA", 0, 100, "OAK_CTR")
        },
        shift(2, "ZOA", 10, 90),
        center(3, "ZOA", 20, 50, "OAK_CTR"),
        center(4, "ZLA", 30, 60, "LAX_E_ctr"),
        center(5, "ZLA", 60, 70, "LAX_CTR"),
        center(6, "ZLA", 70, 80, "LAX_CTR_APP"),
        center(7, "ZLA", 80, 90, "LAX_XCTR"),
    ];
    let end = shift(1, "ZOA", 0, 100).stop;
    let window = crate::Window::new(
        crate::Options {
            year: 2026,
            cutoff: None,
        },
        end,
        end,
    )
    .unwrap();
    let r = calculate(rows, &window).unwrap();
    let n = &r.network.stats;
    assert_eq!(n.staffed_seconds, 80.);
    assert_eq!(n.staffing_coverage_percent, 80.);
    assert_eq!(n.center_staffed_seconds, 50.);
    assert_eq!(n.center_coverage_percent, 50.);
    assert_eq!(r.artccs["ZOA"].stats.center_coverage_percent, 30.);
    assert_eq!(r.artccs["ZLA"].stats.center_coverage_percent, 40.);
}
