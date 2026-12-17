export type Edition = {
  year: number;
  schemaVersion: number;
  cutoff: string;
  preview?: boolean;
};

export type Area = { id: string; name: string };

export type Comparison = {
  groupSize: number;
  rank: number;
  tieCount: number;
  percentile: number | null;
};
export type Comparisons = Record<string, Comparison>;
export type Peak = { at: string; count: number };
export type Timeline = { end: string; points: Peak[] };
export type Contribution = Area & {
  totalSeconds: number | null;
  hoursPercent: number | null;
  controllersAtNetworkPeak: number | null;
};
export type Activity = {
  longestActiveDayStreak: number;
  busiestDay: string;
  busiestMonth: number;
  monthlySeconds: number[];
  dailySeconds: Record<string, number>;
  totalSeconds: number;
  activeDays: number;
  positionCount: number;
  sessionCount: number;
  topCallsigns: { callsign: string; seconds: number }[];
};

export type Aggregate = {
  staffingCoveragePercent: number;
  centerStaffedSeconds: number;
  controllersAtNetworkPeak: number;
  busiestDayControllerCount: number;
  comparisons: Comparisons;
  peakTimeline: Timeline;
  hourlyProfile: { averageControllers: number | null }[];
  suppressed?: false;
  controllerCount: number;
  activity: Activity;
  peak: Peak;
  staffedSeconds: number;
  centerCoveragePercent: number;
};

export type Personal = {
  comparisons: Comparisons;
  firstCallsign: string;
  firstAt: string;
  alreadyOnline: boolean;
  presentAtNetworkPeak: boolean;
  coworkerCount: number;
  longestSessionSeconds: number;
  artccPeaksWitnessed: number;
  activity: Activity;
  biggestCrew:
    | (Peak & {
        artccId: string;
        matchedArtccPeak: boolean;
        sessionStart: string;
        sessionEnd: string;
        timeline: Timeline;
      })
    | null;
};

export type PublicReport = {
  report: Edition;
  stats: Aggregate | { suppressed: true; controllerCount: number };
  id?: string;
  name?: string;
  artccs?: Contribution[];
  unattributedSeconds?: number;
  unattributedAtNetworkPeak?: number;
};
export type PersonalReport = {
  report: Edition;
  stats: Personal;
  artccs: (Area & { stats: Personal })[];
};

export type Metric = [label: string, value: string];

// Only this projection crosses the boundary to the PNG, its filename and the text equivalent.
export type Summary = {
  year: number;
  subject: string;
  preview: boolean;
  headline: Metric;
  details: Metric[];
};

export const count = (n: number) => n.toLocaleString("en-US");

export function duration(seconds: number) {
  const minutes = Math.floor(seconds / 60);
  if (minutes === 0 && seconds > 0) return "<1m";
  const hours = Math.floor(minutes / 60);
  return hours ? `${count(hours)}h ${minutes % 60}m` : `${minutes}m`;
}

function edition(report: Edition) {
  return {
    year: report.year,
    preview: !!report.preview || Date.parse(report.cutoff) < Date.UTC(report.year + 1, 0, 1),
  };
}

export function publicSummary({ report, stats, id }: PublicReport): Summary | null {
  if (stats.suppressed) return null;
  return {
    ...edition(report),
    subject: id ?? "vNAS",
    headline: ["Controller time", duration(stats.activity.totalSeconds)],
    details: [
      ["Controllers", count(stats.controllerCount)],
      ["Peak crew", count(stats.peak.count)],
      id
        ? ["Time staffed", duration(stats.staffedSeconds)]
        : ["Center coverage", `${stats.centerCoveragePercent.toFixed(2)}%`],
    ],
  };
}

export function personalSummary({ report, stats }: PersonalReport): Summary {
  const activity = stats.activity;
  const top = activity.topCallsigns[0]?.callsign;
  return {
    ...edition(report),
    subject: "My year",
    headline: ["Time on position", duration(activity.totalSeconds)],
    details: [
      ["Active days", count(activity.activeDays)],
      top ? ["Top callsign", top] : ["Sessions", count(activity.sessionCount)],
      stats.biggestCrew
        ? ["Biggest crew", count(stats.biggestCrew.count)]
        : ["Positions worked", count(activity.positionCount)],
    ],
  };
}

export function summaryText(card: Summary) {
  return [
    `${card.subject} · vNAS Unwrapped ${card.year}${card.preview ? " (preview)" : ""}`,
    ...[card.headline, ...card.details].map(([label, value]) => `${label} — ${value}`),
  ].join("\n");
}
