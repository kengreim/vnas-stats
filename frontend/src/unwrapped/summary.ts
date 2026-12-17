export type Edition = {
  year: number;
  schemaVersion: number;
  cutoff: string;
  preview?: boolean;
};

export type Area = { id: string; name: string };

type Activity = {
  totalSeconds: number;
  activeDays: number;
  positionCount: number;
  sessionCount: number;
  topCallsigns: { callsign: string }[];
};

type Aggregate = {
  suppressed?: false;
  controllerCount: number;
  activity: Activity;
  peak: { count: number };
  staffedSeconds: number;
  centerCoveragePercent: number;
};

type Personal = {
  activity: Activity;
  biggestCrew: { count: number } | null;
};

export type PublicReport = {
  report: Edition;
  stats: Aggregate | { suppressed: true; controllerCount: number };
  id?: string;
};
export type PersonalReport = { report: Edition; stats: Personal };

type Metric = [label: string, value: string];

// Only this projection crosses the boundary to the PNG, its filename and the text equivalent.
export type Summary = {
  year: number;
  subject: string;
  preview: boolean;
  headline: Metric;
  details: Metric[];
};

const count = (n: number) => n.toLocaleString("en-US");

function duration(seconds: number) {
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
