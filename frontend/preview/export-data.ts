import assert from "node:assert/strict";
import { positionTypes } from "../src/unwrapped/summary.ts";
import { mkdir, rename, writeFile } from "node:fs/promises";
import type {
  Area,
  Aggregate,
  Edition,
  IronMicWinner,
  Peak,
  PublicReport,
  TimePercentiles,
  Run,
} from "../src/unwrapped/summary.ts";

const year = Number(process.argv[2] ?? 2026);
assert(Number.isInteger(year) && year >= 2026);
const base = `http://127.0.0.1:8080/v1/unwrapped/preview/${year}`;
type Source = Edition & { reportId: string };
type Directory = { report: Source; artccs: Area[] };

async function read<T>(path: string): Promise<T> {
  const response = await fetch(`${base}/${path}`, { redirect: "error", credentials: "omit" });
  if (!response.ok) throw new Error(`${path} returned HTTP ${response.status}`);
  return response.json();
}

// Project only fields used by the viewer, including inside nested aggregates.
// A new field in the API response must never be published automatically.
function point({ at, count }: Peak) {
  return { at, count };
}

function percentiles({ groupSize, p25, p50, p75, p90 }: TimePercentiles) {
  assert(groupSize >= 20, "Unexpected small comparison group");
  return { groupSize, p25, p50, p75, p90 };
}

function run({ seconds, controllerCount }: Run) {
  return { seconds, controllerCount };
}

function recordFields(s: Aggregate): Partial<Aggregate> {
  const h = s.highlights,
    records = s.records;
  if (!h || !records) return {};
  const relay = (item: typeof records.longestCallsign) => ({
    callsign: item.callsign,
    run: run(item.run),
  });
  const mostStaffed: typeof records.mostStaffed = {};
  for (const key of ["airport", "tracon", "center"]) {
    const item = records.mostStaffed[key];
    if (item) mostStaffed[key] = { id: item.id, staffedSeconds: item.staffedSeconds };
  }
  const sessions: typeof h.sessions = {};
  for (const key of ["DEL", "GND", "TWR", "TRACON", "CTR"]) {
    if (h.sessions[key])
      sessions[key] = h.sessions[key].map(({ rank, callsign, seconds }) => ({
        rank,
        callsign,
        seconds,
      }));
  }
  return {
    highlights: {
      leaders: h.leaders.map(({ rank, seconds, activeDays, favorite }) => ({
        rank,
        seconds,
        activeDays,
        favorite,
      })),
      topTenPercent: h.topTenPercent,
      sessions,
      peakPositions: h.peakPositions,
      mostContributors: run(h.mostContributors),
    },
    records: {
      longestCallsign: relay(records.longestCallsign),
      longestCenterCallsign: records.longestCenterCallsign && relay(records.longestCenterCallsign),
      mostStaffed,
    },
    coverage: s.coverage && { longest: run(s.coverage.longest) },
    centerCoverage: s.centerCoverage && { longest: run(s.centerCoverage.longest) },
    mostControllersInDay: s.mostControllersInDay && {
      date: s.mostControllersInDay.date,
      controllerCount: s.mostControllersInDay.controllerCount,
    },
    network: s.network && {
      staffing: { peakCount: s.network.staffing.peakCount },
      centerStaffing: { peakCount: s.network.centerStaffing.peakCount },
    },
    exclusive: s.exclusive && {
      onlyArtccSeconds: s.exclusive.onlyArtccSeconds,
      onlyCenterArtccSeconds: s.exclusive.onlyCenterArtccSeconds,
    },
  };
}

function standing({ callsign, seconds, artcc, category }: IronMicWinner) {
  return {
    callsign,
    seconds,
    artcc,
    category,
  };
}

const ratingKey =
  /^(observer|student[123]|controller[123]|instructor[123]|supervisor|administrator)$/;

function peakCounts(values: Record<string, number>, allowed: RegExp, total: number) {
  const counts = Object.entries(values);
  for (const [key, n] of counts) assert(allowed.test(key) && Number.isInteger(n) && n > 0);
  assert.equal(
    counts.reduce((sum, [, n]) => sum + n, 0),
    total,
  );
  return Object.fromEntries(counts);
}

function aggregate(s: PublicReport["stats"]): PublicReport["stats"] {
  if (s.suppressed) return { suppressed: true, controllerCount: s.controllerCount };
  const a = s.activity;
  const times = s.controllerTimePercentiles;
  const comparisons: Aggregate["comparisons"] = {};
  for (const key of ["centerStaffedSeconds", "peakControllers", "staffedSeconds", "totalSeconds"]) {
    const c = s.comparisons[key];
    if (c)
      comparisons[key] = {
        groupSize: c.groupSize,
        rank: c.rank,
        tieCount: c.tieCount,
        percentile: c.percentile,
      };
  }
  for (const [day, seconds] of Object.entries(a.dailySeconds)) {
    assert(/^\d{4}-\d{2}-\d{2}$/.test(day) && Number.isFinite(seconds));
  }
  assert(a.monthlySeconds.every(Number.isFinite));
  return {
    activity: {
      // Local category totals already travel in the vNAS ARTCC table.
      categories:
        s.network &&
        a.categories &&
        Object.fromEntries(
          positionTypes.flatMap((key) => {
            const value = a.categories?.[key];
            return value ? [[key, { seconds: value.seconds }]] : [];
          }),
        ),
      totalSeconds: a.totalSeconds,
      activeDays: a.activeDays,
      sessionCount: a.sessionCount,
      positionCount: a.positionCount,
      longestActiveDayStreak: a.longestActiveDayStreak,
      dailySeconds: a.dailySeconds,
      monthlySeconds: a.monthlySeconds,
      busiestDay: a.busiestDay,
      busiestMonth: a.busiestMonth,
      topCallsigns: a.topCallsigns.map(({ callsign, seconds }) => ({ callsign, seconds })),
    },
    ...recordFields(s),
    ironMic: s.ironMic && {
      completedMonths: s.ironMic.completedMonths,
      months: s.ironMic.months.map((rows) => rows.map(standing)),
      annual: s.ironMic.annual.map(standing),
      runnersUp: s.ironMic.runnersUp?.map((row) => ({ ...standing(row), rank: row.rank })),
    },
    controllerCount: s.controllerCount,
    staffedSeconds: s.staffedSeconds,
    centerStaffedSeconds: s.centerStaffedSeconds,
    centerCoveragePercent: s.centerCoveragePercent,
    staffingCoveragePercent: s.staffingCoveragePercent,
    busiestDayControllerCount: s.busiestDayControllerCount,
    hourlyProfile: s.exclusive
      ? []
      : s.hourlyProfile.map(({ averageControllers }) => ({ averageControllers })),
    peak: point(s.peak),
    peakBreakdown: s.peakBreakdown && {
      byPosition: peakCounts(
        s.peakBreakdown.byPosition,
        /^(CTR|TRACON|TWR|GND|DEL|RMP|TMU|FSS|OTHER)$/,
        s.peak.count,
      ),
      byRating: peakCounts(s.peakBreakdown.byRating, ratingKey, s.peak.count),
    },
    peakTimeline: { end: s.peakTimeline.end, points: s.peakTimeline.points.map(point) },
    comparisons,
    controllerTimePercentiles: times
      ? {
          overall: percentiles(times.overall),
          byRating: Object.fromEntries(
            Object.entries(times.byRating).map(([rating, group]) => {
              assert(ratingKey.test(rating));
              return [rating, percentiles(group)];
            }),
          ),
        }
      : undefined,
  };
}

const { report: source, artccs } = await read<Directory>("artccs");
assert(source.year === year && source.schemaVersion === 3 && source.preview && source.reportId);
const report: Edition = { year, schemaVersion: 3, cutoff: source.cutoff, preview: true };
const ids = new Set(artccs.map((a) => a.id));
assert(ids.size && ids.size === artccs.length);
async function load(path: string) {
  const data = await read<PublicReport & { report: Source }>(path);
  assert(
    data.report.reportId === source.reportId && data.report.cutoff === report.cutoff,
    "Mixed report versions",
  );
  return data;
}

const network = await load("vnas");
assert(network.artccs && !network.stats.suppressed);
assert.deepEqual(new Set(network.artccs.map((a) => a.id)), ids);
const vnas: PublicReport = {
  report,
  stats: aggregate(network.stats),
  unattributedSeconds: network.unattributedSeconds,
  artccs: network.artccs.map(({ id, name, totalSeconds, hoursPercent, categorySeconds }) => ({
    categorySeconds:
      totalSeconds != null && categorySeconds
        ? Object.fromEntries(positionTypes.map((key) => [key, categorySeconds[key] ?? 0]))
        : null,
    id,
    name,
    totalSeconds,
    hoursPercent,
  })),
};
const areas: PublicReport[] = [];
for (const { id, name } of artccs) {
  assert(/^[A-Z0-9_-]+$/.test(id));
  const data = await load(`artccs/${id}`);
  assert(data.id === id);
  areas.push({ report, id, name, stats: aggregate(data.stats) });
}

// Only replace the previous snapshot after every report has passed validation.
const dir = new URL("./data/", import.meta.url);
await mkdir(dir, { recursive: true });
await writeFile(new URL("reports.tmp", dir), JSON.stringify({ vnas, areas }));
await rename(new URL("reports.tmp", dir), new URL("reports.json", dir));
console.log(`Exported vNAS and ${areas.length} ARTCCs through ${report.cutoff}`);
