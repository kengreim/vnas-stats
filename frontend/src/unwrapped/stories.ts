import {
  count,
  duration,
  personalSummary,
  publicSummary,
  type Activity,
  type Aggregate,
  type Comparison,
  type Contribution,
  type Metric,
  type Peak,
  type Personal,
  type PersonalReport,
  type PublicReport,
  type Summary,
  type Timeline,
} from "./summary";

export type Chart =
  | { kind: "timeline"; timeline: Timeline; peak: Peak; shift?: [string, string] }
  | { kind: "calendar"; days: Record<string, number>; highlight: string }
  | { kind: "bars"; values: (number | null)[]; hourly: boolean }
  | { kind: "rows"; items: Metric[] }
  | { kind: "areas"; areas: Contribution[]; unknown: number; unknownPeak: number };

export type Chapter = {
  label: string;
  title: string;
  caption: string;
  image: Summary;
  chart?: Chart;
  link?: { href: string; label: string };
};
export type Ranking = { label: string; value: string; comparison: Comparison };
export type Group = { scope: string; rows: Ranking[] };
export type Story = {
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
          peakControllers: ["Peak crew", stats.peak.count],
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

function calendar(summary: Summary, activity: Activity, personal: boolean, crew?: number): Chapter {
  const date = activity.busiestDay;
  const time = duration(activity.dailySeconds[date]);
  return {
    label: "Calendar",
    title: personal ? `${count(activity.activeDays)} active days` : day(date),
    caption: personal
      ? `Your busiest UTC day was ${day(date)}, with ${time} on position. Your longest streak lasted ${activity.longestActiveDayStreak} ${activity.longestActiveDayStreak === 1 ? "day" : "days"}.`
      : `${count(crew!)} controllers logged ${time} together on the busiest UTC day of the year.`,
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
          ["Controllers", count(crew!)],
          ["Active days", count(activity.activeDays)],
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
  const activeAreas = data.artccs?.every((area) => area.controllersAtNetworkPeak != null)
    ? data.artccs.filter((area) => area.controllersAtNetworkPeak! > 0).length
    : undefined;
  const root = `/unwrapped/${report.year}`;
  const groups = id ? [rankings("vNAS", s)] : [];
  const totals = (): Chapter => ({
    label: "Staffing",
    title: `${count(s.controllerCount)} controllers`,
    caption: id
      ? `${data.name ?? id} logged ${duration(a.totalSeconds)} of controller time. Counting overlapping shifts once gives ${duration(s.staffedSeconds)} of staffed time.`
      : `Someone was on position for ${percent(s.staffingCoveragePercent)} of the reporting period. A Center position was staffed for ${percent(s.centerCoveragePercent)}.`,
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
    label: "Peak crew",
    title: `${count(peak.count)} on position`,
    caption: peak.at
      ? `At ${clock(peak.at)} on ${day(peak.at)}, ${scope} recorded its largest crew of the year.${id ? ` At the vNAS peak, ${s.controllersAtNetworkPeak} were working at ${id}.` : activeAreas ? ` Controllers were working in ${activeAreas} ${activeAreas === 1 ? "ARTCC" : "ARTCCs"}.` : ""}`
      : "",
    chart: { kind: "timeline", timeline: s.peakTimeline, peak },
    image: image(
      summary,
      ["Peak crew", count(peak.count)],
      ["Controllers", count(s.controllerCount)],
      summary.headline,
      id
        ? ["At vNAS peak", count(s.controllersAtNetworkPeak)]
        : ["Center coverage", percent(s.centerCoveragePercent)],
    ),
  });
  if (!id && s.peakTimeline) chapters.push(peakCard());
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
          ["Avg. crew", top.toFixed(1)],
          ["Peak crew", count(peak.count)],
          summary.headline,
        ),
      });
  }
  if (a.busiestDay) chapters.push(calendar(summary, a, false, s.busiestDayControllerCount));
  if (id && s.peakTimeline) chapters.push(peakCard());
  if (!id && data.artccs?.length) {
    const areas = data.artccs;
    chapters.push({
      label: "ARTCCs",
      title: `${areas.length} ARTCCs`,
      caption:
        "Explore each ARTCC’s share of controller time and how many people it had on position at the vNAS peak.",
      chart: {
        kind: "areas",
        areas,
        unknown: data.unattributedSeconds ?? 0,
        unknownPeak: data.unattributedAtNetworkPeak ?? 0,
      },
      image: image(
        summary,
        ["ARTCCs", count(areas.length)],
        summary.headline,
        summary.details[0],
        summary.details[1],
      ),
    });
  }
  chapters.push({
    label: "Summary",
    title: id ? `A year at ${id}` : "A year across vNAS",
    caption: id
      ? "Controller time adds everyone’s shifts together. Time staffed counts overlapping shifts once."
      : "Peak crew is the most controllers online at once. Center coverage is the share of time with at least one Center staffed.",
    image: summary,
    link: { label: "See my year", href: root + "/me" },
  });
  return {
    chapters,
    groups,
    personal: false,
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
          label: "Biggest crew",
          title: crew.matchedArtccPeak ? "You were there" : `${crew.count} on position`,
          caption: `At ${clock(crew.at)} on ${day(crew.at)}, you and ${crew.count === 2 ? "one other controller" : count(crew.count - 1) + " others"} staffed ${crew.artccId} together.${crew.matchedArtccPeak ? " That matched its annual peak." : ""} The gold line shows your shift.`,
          chart: {
            kind: "timeline",
            timeline: crew.timeline,
            peak: crew,
            shift: [crew.sessionStart, crew.sessionEnd],
          },
          image: image(
            summary,
            ["Biggest crew", count(crew.count)],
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
