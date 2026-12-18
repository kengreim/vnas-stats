import {
  count,
  duration,
  ironMicPeriodSeconds,
  uptime,
  personalSummary,
  publicSummary,
  type Activity,
  type Aggregate,
  type Comparison,
  type ControllerTimePercentiles,
  type Contribution,
  type IronMic,
  type Metric,
  type Peak,
  type Personal,
  type PersonalReport,
  type PublicReport,
  type Summary,
  type Timeline,
} from "./summary";

export type Chart =
  | { kind: "percentiles"; times: ControllerTimePercentiles; scope: string }
  | {
      kind: "timeline";
      timeline: Timeline;
      peak: Peak;
      breakdown?: Aggregate["peakBreakdown"];
      shift?: [string, string];
    }
  | { kind: "calendar"; days: Record<string, number>; highlight: string }
  | { kind: "bars"; values: (number | null)[]; hourly: boolean }
  | { kind: "rows"; items: Metric[] }
  | {
      kind: "areas";
      areas: Contribution[];
      unknown: number;
      total: number;
      categories?: Activity["categories"];
    };

export type Chapter = {
  label: string;
  title: string;
  caption: string;
  publicRecords?: Aggregate;
  ironMic?: { recap: IronMic; id?: string };
  personalRecords?: PersonalReport;
  instant?: { at: string; label: string };
  image: Summary;
  chart?: Chart;
  link?: { href: string; label: string };
};
export type Ranking = { label: string; value: string; comparison: Comparison };
export type Group = { scope: string; rows: Ranking[] };
export type Story = {
  reportId?: string;
  chapters: Chapter[];
  groups: Group[];
  personal: boolean;
  cutoff: string;
  path: string;
};

const percent = (n: number) => n.toFixed(2) + "%";
export const month = (i: number) =>
  new Date(Date.UTC(2000, i, 1)).toLocaleString("en-US", { month: "long", timeZone: "UTC" });
export const clock = (date: string) => new Date(date).toISOString().slice(11, 16) + "Z";
export const day = (date: string) =>
  new Date(date).toLocaleString("en-US", { month: "long", day: "numeric", timeZone: "UTC" });
export const hour = (i: number) => String(i).padStart(2, "0") + "Z";
const artccPath = (y: number, id: string) => `/unwrapped/${y}/artccs/${encodeURIComponent(id)}`;

function rankings(scope: string, stats: Personal | Aggregate): Group {
  const activity = stats.activity;
  const metrics: Record<string, [string, number]> =
    "staffedSeconds" in stats
      ? {
          staffedSeconds: ["Time staffed", stats.staffedSeconds],
          centerStaffedSeconds: ["Center time", stats.centerStaffedSeconds],
          totalSeconds: ["Controller time", activity.totalSeconds],
          peakControllers: ["Peak staffing", stats.peak.count],
        }
      : {
          totalSeconds: ["Time on position", activity.totalSeconds],
          activeDays: ["Active days", activity.activeDays],
          positionCount: ["Positions", activity.positionCount],
          longestActiveDayStreak: ["Day streak", activity.longestActiveDayStreak],
          coworkerCount: ["Coworkers", stats.coworkerCount],
        };
  return {
    scope,
    rows: Object.entries(metrics).flatMap(([key, [label, n]]) => {
      const comparison = stats.comparisons?.[key];
      return comparison && Number.isFinite(n)
        ? [{ label, comparison, value: key.endsWith("Seconds") ? duration(n) : count(n) }]
        : [];
    }),
  };
}

// The story can include private dates and shift overlays. Exported metrics are selected separately.
function image(summary: Summary, headline: Metric, ...details: Metric[]): Summary {
  return { ...summary, headline, details };
}

function favorites(summary: Summary, activity: Activity): Chapter {
  const items: Metric[] = activity.topCallsigns
    .slice(0, 3)
    .map((item) => [item.callsign, duration(item.seconds)]);
  return {
    label: "Callsigns",
    title: items[0][0],
    caption: `${items[0][0]} led the callsigns with ${items[0][1]} of controller time.`,
    chart: { kind: "rows", items },
    image: image(
      summary,
      ["Top callsign", items[0][0]],
      ["Time staffed", items[0][1]],
      ["Positions", count(activity.positionCount)],
      ["Active days", count(activity.activeDays)],
    ),
  };
}

function rhythm(summary: Summary, activity: Activity): Chapter {
  const i = activity.busiestMonth - 1;
  const time = duration(activity.monthlySeconds[i]);
  return {
    label: "By month",
    title: month(i) + " led the year",
    caption: `${time} on position in ${month(i)}. Select a bar to check another month.`,
    chart: { kind: "bars", values: activity.monthlySeconds, hourly: false },
    image: image(summary, ["Busiest month", month(i)], ["Month total", time], summary.headline, [
      "Active days",
      count(activity.activeDays),
    ]),
  };
}

function calendar(
  summary: Summary,
  activity: Activity,
  personal: boolean,
  controllers?: number,
): Chapter {
  const date = activity.busiestDay;
  const time = duration(activity.dailySeconds[date]);
  return {
    label: "Calendar",
    title: personal ? `${count(activity.activeDays)} active days` : day(date),
    caption: personal
      ? `Your busiest UTC day was ${day(date)}, with ${time} on position. Your longest streak lasted ${activity.longestActiveDayStreak} ${activity.longestActiveDayStreak === 1 ? "day" : "days"}.`
      : `${count(controllers!)} controllers logged ${time} together on the busiest UTC day of the year.`,
    chart: { kind: "calendar", days: activity.dailySeconds, highlight: date },
    image: personal
      ? image(
          summary,
          ["Active days", count(activity.activeDays)],
          ["Day streak", count(activity.longestActiveDayStreak)],
          ["Busiest day", time],
          summary.headline,
        )
      : image(
          summary,
          ["Busiest UTC day", day(date)],
          ["Controller time", time],
          ["Controllers", count(controllers!)],
          ["Active days", count(activity.activeDays)],
        ),
  };
}

function ironMicChapter(summary: Summary, recap: IronMic, cutoff: string): Chapter {
  const wins = recap.months.slice(0, recap.completedMonths).flat();
  function most(field: "callsign" | "artcc") {
    const totals = new Map<string, number>();
    for (const win of wins) {
      const key = win[field];
      if (key) totals.set(key, (totals.get(key) ?? 0) + 1);
    }
    const max = Math.max(0, ...totals.values());
    const leaders = [...totals.keys()].filter((k) => totals.get(k) === max).sort();
    const tied = leaders.length > 1;
    const label = tied
      ? leaders.length + (field === "callsign" ? " callsigns" : " ARTCCs")
      : leaders[0];
    const group = field === "callsign" ? "callsigns" : "ARTCCs";
    return {
      detail: max ? label + " · " + max : "—",
      text: max
        ? `${leaders.join(", ")} led all ${group} with ${max} ${max === 1 ? "win" : "wins"}${tied ? " each" : ""}.`
        : "",
      total: totals.size,
    };
  }
  const callsigns = most("callsign");
  const areas = most("artcc");
  const longest = Math.max(0, ...recap.annual.map((row) => row.seconds));
  const leaders = recap.annual.filter((row) => row.seconds === longest);
  const best = leaders.length === 1 ? leaders[0].callsign : leaders.length + " callsigns";
  const elapsed = ironMicPeriodSeconds(summary.year, cutoff);
  const period = recap.completedMonths === 12 ? "annual" : "YTD";
  return {
    label: "Iron Mic",
    title: "The Iron Mic",
    caption: wins.length
      ? [
          `${count(callsigns.total)} ${callsigns.total === 1 ? "callsign won a monthly title." : "callsigns won monthly titles."}`,
          callsigns.text,
          areas.text,
        ]
          .filter(Boolean)
          .join(" ")
      : "Each month, the callsign with the most staffed time wins its category.",
    ironMic: { recap },
    image: image(
      summary,
      ["Unique Iron Mic winners", count(callsigns.total)],
      ["Most wins · callsign", callsigns.detail],
      ["Most wins · ARTCC", areas.detail],
      leaders.length
        ? [`Top ${period} uptime`, `${best} · ${uptime(longest, elapsed)}`]
        : ["Completed months", count(recap.completedMonths)],
    ),
  };
}

export function publicStory(data: PublicReport): Story | null {
  const summary = publicSummary(data);
  const { stats: s, id, report } = data;
  if (!summary || s.suppressed) return null;
  const { activity: a, peak } = s;
  const chapters: Chapter[] = [];
  const scope = id ?? "vNAS";
  const root = `/unwrapped/${report.year}`;
  const groups = id ? [rankings("vNAS", s)] : [];
  const totals = (): Chapter => ({
    label: "Coverage",
    title: `${count(s.controllerCount)} controllers`,
    caption: id
      ? `${data.name ?? id} logged ${duration(a.totalSeconds)} of controller time. Counting overlapping shifts once gives ${duration(s.staffedSeconds)} of staffed time.`
      : `Someone was on position for ${percent(s.staffingCoveragePercent)} of the reporting period. At least one Center position was staffed for ${percent(s.centerCoveragePercent)}.`,
    chart: {
      kind: "rows",
      items: [
        ["Positions", count(a.positionCount)],
        ["Time staffed", duration(s.staffedSeconds)],
        ["Center staffed", duration(s.centerStaffedSeconds)],
      ],
    },
    image: image(
      summary,
      ["Controllers", count(s.controllerCount)],
      summary.headline,
      ["Time staffed", duration(s.staffedSeconds)],
      ["Center coverage", percent(s.centerCoveragePercent)],
    ),
  });
  const peakCard = (): Chapter => ({
    label: "Peak staffing",
    title: `${count(peak.count)} on position`,
    instant: peak.at ? { at: peak.at, label: `${clock(peak.at)} on ${day(peak.at)}` } : undefined,
    caption: peak.at
      ? `${scope} reached its highest staffing level of the year at ${clock(peak.at)} on ${day(peak.at)}.`
      : "",
    chart: { kind: "timeline", timeline: s.peakTimeline, peak, breakdown: s.peakBreakdown },
    image: image(
      summary,
      ["Peak staffing", count(peak.count)],
      ["Controllers", count(s.controllerCount)],
      summary.headline,
      ["Center coverage", percent(s.centerCoveragePercent)],
    ),
  });
  if (s.staffingCoveragePercent != null) chapters.push(totals());
  if (id && a.monthlySeconds && a.busiestMonth) {
    const monthCard = rhythm(summary, a);
    chapters.push({
      ...monthCard,
      caption: `${id} logged ${duration(a.monthlySeconds[a.busiestMonth - 1])} of controller time in ${month(a.busiestMonth - 1)}. Select a bar to check another month.`,
    });
  }
  if (id && a.topCallsigns[0]?.seconds != null) chapters.push(favorites(summary, a));
  if (!id && s.hourlyProfile?.length) {
    const values = s.hourlyProfile.map((h) => h.averageControllers);
    const top = Math.max(...values.map((v) => v ?? -1));
    const i = values.indexOf(top);
    if (i >= 0)
      chapters.push({
        label: "Daily rhythm",
        title: `${hour(i)} was busiest`,
        caption: `An average of ${top.toFixed(1)} controllers were on position during this UTC hour. Quiet periods count too.`,
        chart: { kind: "bars", values, hourly: true },
        image: image(
          summary,
          ["Busiest UTC hour", hour(i)],
          ["Avg. controllers", top.toFixed(1)],
          ["Peak staffing", count(peak.count)],
          summary.headline,
        ),
      });
  }
  if (a.busiestDay) chapters.push(calendar(summary, a, false, s.busiestDayControllerCount));
  if (!id && data.artccs?.length) {
    const areas = data.artccs;
    chapters.push({
      label: "ARTCCs",
      title: `${areas.length} ARTCCs`,
      caption:
        "Controller hours include visitors wherever they worked. Select an ARTCC to explore its year.",
      chart: {
        kind: "areas",
        areas,
        unknown: data.unattributedSeconds ?? 0,
        categories: a.categories,
        total: a.totalSeconds,
      },
      image: image(summary, ["ARTCCs", count(areas.length)], summary.headline, summary.details[0], [
        "Positions",
        count(a.positionCount),
      ]),
    });
  }
  if (s.peakTimeline) chapters.push(peakCard());
  if (s.highlights && s.records) {
    const { callsign, run } = s.records.longestCallsign;
    chapters.push({
      label: "Records",
      title: duration(run.seconds) + " on " + callsign,
      caption: `${count(run.controllerCount)} ${run.controllerCount === 1 ? "controller kept" : "controllers kept"} ${callsign} staffed without a gap. That was the longest continuous callsign run ${id ? "in " + id : "across vNAS"}.`,
      publicRecords: s,
      image: image(
        summary,
        ["Longest callsign run", duration(run.seconds)],
        ["Callsign", callsign],
        ["Controllers on the run", count(run.controllerCount)],
        ["Peak positions", count(s.highlights.peakPositions)],
      ),
    });
  }
  if (s.ironMic && !id) chapters.push(ironMicChapter(summary, s.ironMic, report.cutoff));
  chapters.push({
    label: "Summary",
    ironMic: s.ironMic && id ? { recap: s.ironMic, id } : undefined,
    title: id ? `A year at ${id}` : "A year across vNAS",
    chart: s.controllerTimePercentiles
      ? { kind: "percentiles", times: s.controllerTimePercentiles, scope }
      : undefined,
    caption: id
      ? "Controller time adds everyone’s shifts together. Time staffed counts overlapping shifts once."
      : "Peak staffing counts the most controllers on position at the same time. Center coverage is the share of time with at least one Center staffed.",
    image: summary,
    link: { label: "See my year", href: root + "/me" },
  });
  return {
    chapters,
    groups,
    personal: false,
    reportId: report.reportId,
    cutoff: report.cutoff,
    path: id ? artccPath(report.year, id) : root,
  };
}

export function personalStory(data: PersonalReport): Story {
  const summary = personalSummary(data);
  const s = data.stats,
    a = s.activity,
    crew = s.biggestCrew;
  const local = data.artccs ?? [];
  const chapters: Chapter[] = [];
  const groups = [rankings("vNAS", s), ...local.map((area) => rankings(area.id, area.stats))];
  if (s.firstAt) {
    const first = day(s.firstAt);
    const short = a.activeDays === 1;
    chapters.push({
      label: "Check-in",
      title: short ? "Thanks for taking a shift" : "Your first check-in",
      instant: s.alreadyOnline ? undefined : { at: s.firstAt, label: first },
      caption: s.alreadyOnline
        ? `You were already on ${s.firstCallsign} when the year began.`
        : `You started on ${s.firstCallsign} on ${first}. ${short ? "You put in " + duration(a.totalSeconds) + " that day." : ""}`,
      chart: {
        kind: "rows",
        items: [
          ["Sessions", count(a.sessionCount)],
          ["Positions", count(a.positionCount)],
          ["Longest shift", duration(s.longestSessionSeconds)],
        ],
      },
      image: image(
        summary,
        ["First callsign", s.firstCallsign],
        summary.headline,
        ["Sessions", count(a.sessionCount)],
        ["Positions", count(a.positionCount)],
      ),
    });
    if (!short) {
      if (a.busiestDay) chapters.push(calendar(summary, a, true));
      if (a.topCallsigns[0]?.seconds != null) chapters.push(favorites(summary, a));
      if (a.monthlySeconds) chapters.push(rhythm(summary, a));
      if (crew && crew.count > 1 && crew.timeline) {
        chapters.push({
          label: "Peak on my shift",
          title: crew.matchedArtccPeak
            ? `You were there for ${crew.artccId}’s peak`
            : `${crew.count} on position`,
          instant: { at: crew.at, label: `${clock(crew.at)} on ${day(crew.at)}` },
          caption: `At ${clock(crew.at)} on ${day(crew.at)}, you and ${crew.count === 2 ? "one other controller" : count(crew.count - 1) + " others"} staffed ${crew.artccId} together.${crew.matchedArtccPeak ? " That matched its annual peak." : ""} The gold line shows your shift.`,
          chart: {
            kind: "timeline",
            timeline: crew.timeline,
            peak: crew,
            shift: [crew.sessionStart, crew.sessionEnd],
          },
          image: image(
            summary,
            ["Peak on my shift", count(crew.count)],
            ["ARTCC", crew.artccId],
            ["Coworkers", count(s.coworkerCount)],
            summary.headline,
          ),
          link: {
            label: `See ${crew.artccId}’s year`,
            href: artccPath(summary.year, crew.artccId),
          },
        });
      }
    }
  }
  const records = s.personalRecords;
  if (records?.sessions.length) {
    const longest = records.sessions[0];
    const category = longest.category === "TRACON" ? "APP/DEP" : longest.category;
    const comparison = longest.network.percentile;
    chapters.push({
      label: "Records",
      title: duration(longest.seconds) + " on " + longest.callsign,
      caption:
        "Your longest recorded session" +
        (comparison == null
          ? " this year."
          : ` was longer than ${comparison}% of other ${category} sessions across vNAS.`),
      personalRecords: data,
      image: image(
        summary,
        ["Longest session", duration(longest.seconds)],
        ["Callsign", longest.callsign],
        ["Busiest week", duration(records.weekSeconds)],
        ["ARTCCs worked", count(local.length)],
      ),
    });
  }
  chapters.push({
    label: "Summary",
    title: "My year on position",
    caption:
      (s.presentAtNetworkPeak ? "You were on position at the vNAS peak. " : "") +
      "The image shows only the stats in its preview. Copying it won’t create a public link.",
    image: summary,
    link: local[0]
      ? { label: `See ${local[0].id}’s year`, href: artccPath(summary.year, local[0].id) }
      : undefined,
  });
  return {
    chapters,
    groups,
    personal: true,
    cutoff: data.report.cutoff,
    path: `/unwrapped/${summary.year}/me`,
  };
}
