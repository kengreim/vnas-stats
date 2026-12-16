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
        facility: Some("OAK".into()),
        observer: false,
        atis: false,
        carry_in: false,
        start: origin + TimeDelta::seconds(start),
        stop: origin + TimeDelta::seconds(stop),
        source_micros: 0,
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
    let rows = vec![
        Session {
            observer: true,
            ..named(1, "ZOA", 0, 100, "OAK_CTR")
        },
        shift(2, "ZOA", 10, 90),
        named(3, "ZOA", 20, 50, "OAK_CTR"),
        named(4, "ZLA", 30, 60, "LAX_E_ctr"),
        named(5, "ZLA", 60, 70, "LAX_CTR"),
        named(6, "ZLA", 70, 80, "LAX_CTR_APP"),
        named(7, "ZLA", 80, 90, "LAX_XCTR"),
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

fn named(cid: i32, area: &str, start: i64, stop: i64, callsign: &str) -> Session {
    Session {
        callsign: callsign.into(),
        ..shift(cid, area, start, stop)
    }
}

#[test]
fn activity_uses_elapsed_utc_time_and_counts_active_dates_once() {
    let r = year_report(vec![
        named(1, "ZOA", 3590, 3615, "OAK_APP"),
        named(1, "ZOA", 3615, 3620, "OAK_DEP"),
        named(1, "ZOA", 86399, 86410, "OAK_RMP"),
        named(1, "ZOA", 3 * 86400, 3 * 86400 + 1, "OAK_TWR"),
        shift(2, "ZOA", 3 * 86400, 3 * 86400 + 1),
    ])
    .unwrap();
    let area = &r.network.stats;
    let person = &r.network.controllers[&1];
    let a = &person.activity;
    assert_eq!(a.longest_active_day_streak, 2);
    assert_eq!(a.active_days, 3);
    assert_eq!((a.busiest_month, a.busiest_month_percent), (1, 100.));
    assert_eq!(a.categories["TRACON"].seconds, 30.);
    assert_eq!(a.categories["RMP"].seconds, 11.);
    assert_eq!(a.hourly_seconds[..2], [21., 20.]);
    assert_eq!((a.busiest_weekday, a.busiest_hour), (4, 0));
    assert_eq!(
        (a.busiest_weekday_hour.weekday, a.busiest_weekday_hour.hour),
        (4, 1)
    );
    assert_eq!(person.longest_session_seconds, 25.);
    assert_eq!(person.last_callsign, "OAK_TWR");
    assert_eq!(area.most_controllers_in_day.controller_count, 2);
    assert_eq!(area.most_controllers_in_day.date.to_string(), "2026-01-04");
    assert_eq!(area.busiest_day_controller_count, 1);
    assert_eq!(area.records.most_staffed["tracon"].staffed_seconds, 30.);
    assert!(area.center_coverage.is_none());
    assert!(area.records.longest_center_callsign.is_none());
}

#[test]
fn colleagues_solo_time_and_openings_are_local_and_handle_reliefs() {
    let mut carry = shift(1, "ZOA", 0, 40);
    carry.carry_in = true;
    let r = year_report(vec![
        carry,
        shift(2, "ZOA", 10, 30),
        shift(3, "ZLA", 10, 20),
        shift(4, "ZOA", 40, 45),
        shift(1, "ZLA", 50, 70),
        shift(2, "ZLA", 50, 60),
        shift(3, "ZLA", 60, 70),
    ])
    .unwrap();
    let person = &r.network.controllers[&1];
    assert_eq!(person.coworker_count, 2);
    assert_eq!(person.solo_seconds, 20.);
    assert_eq!(person.artcc_openings, 1);
    assert_eq!(person.artcc_peaks_witnessed, 2);
    assert_eq!(r.network.controllers[&2].coworker_count, 1);
    assert_eq!(r.network.controllers[&2].artcc_openings, 1);
    assert_eq!(r.network.controllers[&4].artcc_openings, 0);
    assert_eq!(r.network.controllers[&4].coworker_count, 0);
    let local = &r.artccs["ZOA"].controllers[&1];
    assert_eq!(local.coworker_count, 1);
    assert_eq!(local.artcc_openings, 0);
    assert!(local.artcc_center_hours_percent.is_none());
    assert_eq!(local.artcc_hours_percent, Some(4000. / 65.));
    let json = serde_json::to_value(person).unwrap();
    assert!(json.get("peers").is_none());
    assert!(json.get("artccHoursPercent").is_none());
}

#[test]
fn count_artccs_once_even_with_simultaneous_sectors_and_unknown_locations() {
    let mut unknown = named(4, "ZOA", 10, 20, "X_CTR");
    unknown.artcc = None;
    let r = year_report(vec![
        named(1, "ZOA", 0, 70, "OAK_CTR"),
        unknown,
        named(2, "ZOA", 20, 50, "OAK_CTR"),
        shift(3, "ZLA", 30, 70),
        named(5, "ZLA", 40, 60, "LAX_CTR"),
        named(6, "ZLA", 70, 80, "LAX_CTR"),
    ])
    .unwrap();
    let area = &r.network.stats;
    let net = area.network.as_ref().unwrap();
    assert_eq!(net.staffing.peak_count, 2);
    assert_eq!(net.center_staffing.peak_artccs, ["ZLA", "ZOA"]);
    assert_eq!(net.center_staffing.seconds_by_count[1..], [60., 20.]);
    assert_eq!(net.center_staffing.seconds_at_least[1..], [80., 20.]);
    assert_eq!(net.staffing.seconds_by_count[1..], [40., 40.]);
    let oak = &r.artccs["ZOA"];
    let e = oak.stats.exclusive.as_ref().unwrap();
    assert_eq!(e.only_artcc_seconds, 20.);
    assert_eq!(e.only_center_artcc_seconds, 40.);
    assert_eq!(oak.controllers[&2].artcc_center_hours_percent, Some(30.));
    assert_eq!(oak.stats.comparisons["centerStaffedSeconds"].rank, 1);
    let run = &area.center_coverage.as_ref().unwrap().longest;
    assert_eq!(
        (run.seconds, run.controller_count, run.artcc_count),
        (80., 5, 2)
    );
    assert_eq!(area.records.most_staffed["center"].id, "ZOA");
    assert_eq!(area.records.most_staffed["center"].staffed_seconds, 70.);
    assert_eq!(area.records.longest_callsign.callsign, "OAK_CTR");
}

#[test]
fn continuous_records_include_contained_sessions_and_break_on_any_gap() {
    let day = 86400;
    let r = year_report(vec![
        shift(1, "ZOA", 1, day),
        shift(2, "ZOA", 10, 30),
        shift(1, "ZOA", day, day * 2),
        shift(3, "ZOA", day * 2 + 1, day * 4),
    ])
    .unwrap();
    let area = &r.network.stats;
    assert_eq!(area.coverage.fully_staffed_days, 2);
    assert_eq!(area.coverage.longest.start, shift(1, "ZOA", 1, day).start);
    assert_eq!(area.coverage.longest.controller_count, 2);
    assert_eq!(area.coverage.longest.seconds, 172799.);
    assert_eq!(area.records.longest_callsign.run.seconds, 172799.);
    assert_eq!(
        area.records.most_staffed["airport"].staffed_seconds,
        345598.
    );
    assert_eq!(area.activity.categories["TWR"].seconds, 345618.);
}

#[test]
fn partial_hour_profiles_and_peak_charts_are_clipped_and_include_a_baseline() {
    let rows = vec![shift(1, "ZOA", 10, 4000), shift(2, "ZOA", 3600, 4200)];
    let end = rows[1].stop;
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
    let area = &r.network.stats;
    let chart = &area.peak_timeline;
    assert_eq!(chart.end, end);
    assert_eq!(chart.points[0].at, window.start + TimeDelta::minutes(30));
    assert_eq!(
        chart.points.iter().map(|p| p.count).collect::<Vec<_>>(),
        [1, 2, 1]
    );
    let crew = r.network.controllers[&1].biggest_crew.as_ref().unwrap();
    assert_eq!(crew.session_start, chart.points[0].at);
    assert_eq!(crew.session_end, window.start + TimeDelta::seconds(4000));
    assert_eq!(area.hourly_profile[1].elapsed_seconds, 600.);
    assert_eq!(
        area.hourly_profile[1].average_controllers,
        Some(1000. / 600.)
    );
    assert!(area.hourly_profile[2].average_controllers.is_none());
    assert_eq!(
        area.network.as_ref().unwrap().staffing.seconds_by_count,
        [10., 4190.]
    );
}

#[test]
fn position_percentile_uses_distinct_positions_and_existing_thresholds() {
    let mut rows: Vec<_> = (1..=20).map(|cid| shift(cid, "ZOA", 0, 3600)).collect();
    rows.push(shift(21, "ZOA", 0, 3599));
    let mut extra = shift(1, "ZOA", 3600, 3601);
    extra.position = "second".into();
    rows.push(extra);
    let r = year_report(rows).unwrap();
    for area in [&r.network, &r.artccs["ZOA"]] {
        let cmp = &area.controllers[&1].comparisons["positionCount"];
        assert_eq!(
            (cmp.group_size, cmp.rank, cmp.percentile),
            (20, 1, Some(100))
        );
        assert!(area.controllers[&21].comparisons.is_empty());
    }
}

#[test]
fn overlapping_source_sessions_have_separate_lengths_but_shared_time_counts_once() {
    let r = year_report(vec![shift(1, "ZOA", 0, 30), shift(1, "ZOA", 10, 60)]).unwrap();
    let c = &r.network.controllers[&1];
    assert_eq!(c.longest_session_seconds, 50.);
    assert_eq!(c.activity.total_seconds, 60.);
    assert_eq!(c.solo_seconds, 60.);
    assert_eq!(c.artcc_openings, 1);
}
