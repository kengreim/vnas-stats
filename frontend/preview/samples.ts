import type {
  Area,
  Comparison,
  Edition,
  Personal,
  PersonalReport,
  PersonalRecords,
} from "../src/unwrapped/summary";

const facilities = [
  { id: "ZOA", name: "Oakland", positions: ["OAK_GND", "SFO_TWR", "NCT_APP", "OAK_CTR"] },
  { id: "ZSE", name: "Seattle", positions: ["SEA_TWR", "PDX_GND", "SEA_APP", "SEA_CTR"] },
  { id: "ZLA", name: "Los Angeles", positions: ["LAX_GND", "SAN_TWR", "SCT_APP", "LAX_CTR"] },
];

export const samples = [
  { id: "occasional", label: "Occasional · 15h", minutes: 900, days: 11, percentile: 28 },
  { id: "regular", label: "Regular · 150h", minutes: 9000, days: 83, percentile: 81 },
  { id: "active", label: "Highly active · 640h", minutes: 38400, days: 208, percentile: 99 },
  { id: "visiting", label: "Visiting · 225h", minutes: 13500, days: 114, percentile: 89 },
  { id: "new", label: "New · 35m", minutes: 35, days: 1, percentile: 0 },
];

type Sample = (typeof samples)[number];
type Shift = { date: string; area: Area; callsign: string; seconds: number };

// The examples are entirely fictional, including their ranks and staffing timelines.
function shifts(sample: Sample, report: Edition): Shift[] {
  const start = Date.UTC(report.year, 0, 1);
  const day = 86400000;
  const available = Math.floor((Date.parse(report.cutoff) - start) / day);
  // A seeded shuffle makes dates reproducible, including when following a deep link.
  let seed = sample.minutes;
  const random = () => (seed = (seed * 16807) % 2147483647) / 2147483647;
  const days = Array.from({ length: available }, (_, i) => ({ i, order: random() }))
    .sort((a, b) => a.order - b.order)
    .slice(0, sample.days)
    .sort((a, b) => a.i - b.i);
  const weights = days.map(() => 0.5 + random());
  const sum = weights.reduce((a, b) => a + b, 0);
  let cumulative = 0;
  let assigned = 0;
  return days.map(({ i }, index) => {
    const area = facilities[sample.id === "visiting" ? index % facilities.length : 0];
    const callsign = area.positions[index === 0 ? 0 : Math.floor(random() * 4)];
    cumulative += weights[index];
    const total = Math.round((sample.minutes * cumulative) / sum);
    const seconds = (total - assigned) * 60;
    assigned = total;
    return { date: new Date(start + i * day).toISOString().slice(0, 10), area, callsign, seconds };
  });
}

function stats(shifts: Shift[], percentile: number, groupSize: number): Personal {
  const dailySeconds: Record<string, number> = {};
  const monthlySeconds = Array<number>(12).fill(0);
  const positions = new Map<string, number>();
  let streak = 0,
    longest = 0,
    previous = 0,
    totalSeconds = 0;
  let busiest = shifts[0];
  for (const shift of shifts) {
    const { date, callsign, seconds } = shift;
    const time = Date.parse(date);
    streak = time - previous === 86400000 ? streak + 1 : 1;
    longest = Math.max(longest, streak);
    previous = time;
    totalSeconds += seconds;
    monthlySeconds[new Date(time).getUTCMonth()] += seconds;
    dailySeconds[date] = seconds;
    positions.set(callsign, (positions.get(callsign) ?? 0) + seconds);
    if (seconds > busiest.seconds) busiest = shift;
  }
  const rank = (p: number): Comparison => {
    const below = Math.round((Math.min(p, 100) * (groupSize - 1)) / 100);
    return {
      groupSize,
      rank: groupSize - below,
      tieCount: 1,
      percentile: Math.floor((100 * below) / (groupSize - 1)),
    };
  };
  const topCallsigns = Array.from(positions, ([callsign, seconds]) => ({ callsign, seconds }))
    .sort((a, b) => b.seconds - a.seconds)
    .slice(0, 3);
  const time = (minutes: number) =>
    new Date(Date.parse(busiest.date + "T16:00:00Z") + minutes * 60000).toISOString();
  const span = busiest.seconds / 60;
  const count = Math.min(34, 7 + Math.floor(shifts.length / 6));
  return {
    activity: {
      activeDays: shifts.length,
      longestActiveDayStreak: longest,
      totalSeconds,
      sessionCount: shifts.length,
      positionCount: positions.size,
      topCallsigns,
      dailySeconds,
      monthlySeconds,
      busiestDay: busiest.date,
      busiestMonth: 1 + monthlySeconds.indexOf(Math.max(...monthlySeconds)),
    },
    firstAt: shifts[0].date + "T16:00:00Z",
    firstCallsign: shifts[0].callsign,
    alreadyOnline: false,
    presentAtNetworkPeak: false,
    artccPeaksWitnessed: 0,
    longestSessionSeconds: busiest.seconds,
    coworkerCount: Math.min(95, shifts.length * 2 + 3),
    comparisons:
      totalSeconds < 3600
        ? {}
        : {
            totalSeconds: rank(percentile),
            activeDays: rank(percentile - 4),
            positionCount: rank(positions.size * 7),
            longestActiveDayStreak: rank(longest * 8),
            coworkerCount: rank(percentile - 9),
          },
    biggestCrew:
      shifts.length === 1
        ? null
        : {
            artccId: busiest.area.id,
            matchedArtccPeak: false,
            at: time(span / 2),
            count,
            sessionStart: time(0),
            sessionEnd: time(span),
            timeline: {
              end: time(span + 15),
              points: [0.25, 0.4, 0.52, 0.45, 0.7, 0.84, 1, 0.83, 0.94, 0.68, 0.54, 0.42].map(
                (fraction, i) => ({
                  at: time(-15 + ((span + 30) * i) / 12),
                  count: Math.round(fraction * count),
                }),
              ),
            },
          },
  };
}

function sampleRecords(shifts: Shift[], sample: Sample): PersonalRecords {
  const longest = [...shifts].sort((a, b) => b.seconds - a.seconds).slice(0, 10);
  const sessions = longest.map((shift, i) => {
    const suffix = shift.callsign.split("_").pop()!;
    const category = suffix === "APP" ? "TRACON" : suffix;
    const place = (groupSize: number, rank: number) => ({
      rank,
      groupSize,
      tieCount: 1,
      percentile: Math.floor((100 * (groupSize - rank)) / (groupSize - 1)),
    });
    return {
      callsign: shift.callsign,
      start: shift.date + "T16:00:00Z",
      seconds: shift.seconds,
      artcc: shift.area.id,
      category,
      network: place(18000, (sample.id === "active" ? 4 : 100 * (100 - sample.percentile)) + i * 7),
      local: place(860, (sample.id === "active" ? 1 : 5 * (100 - sample.percentile)) + i),
    };
  });
  const week = 6 * 86400000;
  let best = 0,
    start = 0;
  for (const shift of shifts) {
    const from = Math.max(
      Date.parse(shift.date) - week,
      Date.UTC(Number(shift.date.slice(0, 4)), 0, 1),
    );
    const total = shifts
      .filter((s) => Date.parse(s.date) >= from && Date.parse(s.date) <= from + week)
      .reduce((sum, s) => sum + s.seconds, 0);
    if (total > best) {
      best = total;
      start = from;
    }
  }
  const facilityCount = new Set(shifts.map((s) => s.area.id)).size;
  return {
    sessions,
    topFiveCount: sessions.filter((s) => s.network.rank <= 5).length,
    weekStart: new Date(start).toISOString().slice(0, 10),
    weekEnd: new Date(start + week).toISOString().slice(0, 10),
    weekSeconds: best,
    versatileDay: shifts[0].date,
    versatilePositions: 1,
    facilityCount,
    airportCount: facilityCount,
    frequentCollaborators: Math.floor(shifts.length / 7),
  };
}

export function sampleReport(sample: Sample, report: Edition): PersonalReport {
  const sessions = shifts(sample, report);
  return {
    report,
    stats: {
      ...stats(sessions, sample.percentile, 1600),
      personalRecords: sampleRecords(sessions, sample),
      soloSeconds: sample.minutes * 6,
      artccOpenings: Math.floor(sessions.length / 8),
    },
    artccs: facilities.flatMap(({ id, name }, i) => {
      const local = sessions.filter((s) => s.area.id === id);
      return local.length
        ? [
            {
              id,
              name,
              stats: {
                ...stats(local, sample.percentile + 1 - i * 6, 100 + i * 15),
                artccHoursPercent: local.reduce((t, s) => t + s.seconds, 0) / 250000,
                artccCenterHoursPercent:
                  local
                    .filter((s) => s.callsign.endsWith("_CTR"))
                    .reduce((t, s) => t + s.seconds, 0) / 35000,
              },
            },
          ]
        : [];
    }),
  };
}
