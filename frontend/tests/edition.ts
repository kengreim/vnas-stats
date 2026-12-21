// Small synthetic edition for browser tests and the disposable SQL fixture.
export const report = { year: 2026, schemaVersion: 3, cutoff: "2027-01-01T00:00:00Z" };
const activity = {
  totalSeconds: 90000,
  activeDays: 4,
  positionCount: 3,
  sessionCount: 6,
  topCallsigns: [
    { callsign: "OAK_TWR", seconds: 52200 },
    { callsign: "OAK_GND", seconds: 37800 },
  ],
  dailySeconds: {
    "2026-01-02": 3600,
    "2026-01-03": 14400,
    "2026-01-04": 28800,
    "2026-05-02": 43200,
  },
  monthlySeconds: [46800, 0, 0, 0, 43200, 0, 0, 0, 0, 0, 0, 0],
  busiestDay: "2026-05-02",
  busiestMonth: 1,
  longestActiveDayStreak: 3,
};
const peak = { at: "2026-05-02T16:20:00Z", count: 7 };
const timeline = {
  end: "2026-05-02T16:50:00Z",
  points: [
    { at: "2026-05-02T15:50:00Z", count: 4 },
    peak,
    { at: "2026-05-02T16:34:00Z", count: 1 },
  ],
};
const rank = { rank: 2, groupSize: 26, tieCount: 2, percentile: 88 };
const network = {
  activity,
  controllerCount: 10,
  staffedSeconds: 50400,
  staffingCoveragePercent: 0.16,
  centerCoveragePercent: 0.05,
  centerStaffedSeconds: 14400,
  peak,
  peakTimeline: timeline,
  busiestDayControllerCount: 8,
  controllersAtNetworkPeak: 7,
  hourlyProfile: Array.from({ length: 24 }, (_, i) => ({
    averageControllers: i === 23 ? 0.2 : 0.1,
  })),
  comparisons: {},
};
const area = {
  ...network,
  comparisons: {
    staffedSeconds: rank,
    centerStaffedSeconds: { rank: 1, groupSize: 3, tieCount: 3, percentile: null },
  },
};
const controller = {
  activity,
  firstAt: "2026-01-02T02:43:00Z",
  firstCallsign: "OAK_GND",
  alreadyOnline: false,
  presentAtNetworkPeak: true,
  longestSessionSeconds: 20000,
  coworkerCount: 9,
  artccPeaksWitnessed: 1,
  biggestCrew: {
    ...peak,
    timeline,
    matchedArtccPeak: true,
    artccId: "ZOA",
    sessionStart: "2026-05-02T16:05:00Z",
    sessionEnd: "2026-05-02T16:34:00Z",
  },
  comparisons: {
    totalSeconds: rank,
    activeDays: { ...rank, rank: 1, tieCount: 1, percentile: 100 },
  },
};
const local = {
  ...controller,
  comparisons: { totalSeconds: { ...rank, rank: 4, tieCount: 1, percentile: 80 } },
};
export const payload = { network, area, controller, local };
