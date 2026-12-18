export type Edition = {
  reportId?: string;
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
export const positionTypes = ["CTR", "TRACON", "TWR", "GND", "DEL"] as const;
export type PositionType = (typeof positionTypes)[number];
export type Contribution = Area & {
  categorySeconds?: Partial<Record<PositionType, number>> | null;
  totalSeconds: number | null;
  hoursPercent: number | null;
};
export type Activity = {
  categories?: Partial<Record<PositionType, { seconds: number }>>;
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

export type TimePercentiles = {
  groupSize: number;
  p25: number;
  p50: number;
  p75: number;
  p90: number;
};
export type ControllerTimePercentiles = {
  overall: TimePercentiles;
  byRating: Record<string, TimePercentiles>;
};

export type IronMicWinner = {
  category: "GND" | "TWR" | "TRACON" | "CTR";
  callsign: string;
  seconds: number;
  artcc: string | null;
};
export type IronMic = {
  completedMonths: number;
  months: IronMicWinner[][];
  annual: IronMicWinner[];
  runnersUp?: (IronMicWinner & { rank: number })[];
};

// A missing month means the entire edition. UTC month boundaries keep
// leap days and partial periods independent of the viewer's clock and zone.
export function ironMicPeriodSeconds(year: number, cutoff: string, monthIndex?: number) {
  const start = Date.UTC(year, monthIndex ?? 0, 1);
  const end = Date.UTC(year, (monthIndex ?? 11) + 1, 1);
  return Math.max(0, Math.min(Date.parse(cutoff), end) - start) / 1000;
}

export function uptime(seconds: number, elapsed: number) {
  // The tracker rounds callsign time to whole seconds before ranking.
  return elapsed > 0 ? ((100 * Math.min(seconds, elapsed)) / elapsed).toFixed(1) + "%" : "—";
}

export type PeakBreakdown = {
  byPosition: Record<string, number>;
  byRating: Record<string, number>;
};

export type Aggregate = {
  peakBreakdown?: PeakBreakdown;
  ironMic?: IronMic;
  highlights?: Highlights;
  records?: Records;
  coverage?: { longest: Run };
  centerCoverage?: { longest: Run } | null;
  mostControllersInDay?: { date: string; controllerCount: number };
  network?: { staffing: { peakCount: number }; centerStaffing: { peakCount: number } };
  exclusive?: { onlyArtccSeconds: number; onlyCenterArtccSeconds: number };
  controllerTimePercentiles?: ControllerTimePercentiles;
  staffingCoveragePercent: number;
  centerStaffedSeconds: number;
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
  personalRecords?: PersonalRecords;
  leaderIndex?: number;
  artccHoursPercent?: number;
  artccCenterHoursPercent?: number;
  soloSeconds?: number;
  artccOpenings?: number;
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
  asOf?: string;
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

// Only the report cutoff is public. Never derive this label from a shift.
export function yearToDate(year: number, cutoff?: string) {
  if (!cutoff || Date.parse(cutoff) >= Date.UTC(year + 1, 0, 1)) return;
  const date = new Date(cutoff);
  const day = date.toLocaleDateString("en-US", { month: "short", day: "numeric", timeZone: "UTC" });
  return `${day}, ${date.toISOString().slice(11, 16)} UTC`;
}

function edition(report: Edition) {
  return {
    year: report.year,
    preview: !!report.preview,
    asOf: report.preview ? undefined : yearToDate(report.year, report.cutoff),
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
      ["Peak staffing", count(stats.peak.count)],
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
        ? ["Peak on my shift", count(stats.biggestCrew.count)]
        : ["Positions worked", count(activity.positionCount)],
    ],
  };
}

export function summaryText(card: Summary) {
  return [
    `${card.subject} · vNAS Unwrapped ${card.year}${card.preview ? " (preview)" : ""}`,
    ...(card.asOf ? [`Year to date · Through ${card.asOf}`] : []),
    ...[card.headline, ...card.details].map(([label, value]) => `${label} — ${value}`),
  ].join("\n");
}

export type Run = {
  seconds: number;
  controllerCount: number;
};
type Relay = { callsign: string; run: Run };
export type Records = {
  longestCallsign: Relay;
  longestCenterCallsign: Relay | null;
  mostStaffed: Record<string, { id: string; staffedSeconds: number }>;
};
export type Highlights = {
  leaders: { rank: number; seconds: number; activeDays: number; favorite: string }[];
  topTenPercent: number | null;
  sessions: Record<string, { rank: number; callsign: string; seconds: number }[]>;
  peakPositions: number;
  mostContributors: Run;
};
export type PersonalSession = {
  start: string;
  callsign: string;
  artcc: string | null;
  category: string;
  seconds: number;
  network: Comparison;
  local: Comparison | null;
};
export type PersonalRecords = {
  sessions: PersonalSession[];
  topFiveCount: number;
  weekStart: string;
  weekEnd: string;
  weekSeconds: number;
  versatileDay: string;
  versatilePositions: number;
  facilityCount: number;
  airportCount: number;
  frequentCollaborators: number;
};
