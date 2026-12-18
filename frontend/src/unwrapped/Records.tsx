import { createContext, createSignal, For, Show, useContext } from "solid-js";
import {
  count,
  duration,
  type Aggregate,
  type Comparison,
  type Metric,
  type PersonalReport,
  type PersonalSession,
} from "./summary";
import { day } from "./stories";
import { instant } from "./TimeZone";

// The public preview has no account provider. Only the production app can
// match the signed-in viewer to an anonymous row.
export const LeaderContext = createContext<{
  open: () => void;
  index: () => number | undefined;
} | null>(null);

const categoryName = (name: string) => (name === "TRACON" ? "APP/DEP" : name);
const percent = (value: number) => value.toFixed(1) + "%";
const place = (value: Comparison) =>
  (value.tieCount > 1 ? "Tied " : "") + "#" + count(value.rank) + " of " + count(value.groupSize);

function Facts(props: { rows: Metric[] }) {
  return (
    <dl class="uw-rows">
      <For each={props.rows}>
        {([label, value]) => (
          <div>
            <dt>{label}</dt>
            <dd>{value}</dd>
          </div>
        )}
      </For>
    </dl>
  );
}

export function PublicRecords(props: { stats: Aggregate }) {
  const s = props.stats;
  const h = s.highlights!;
  const records = s.records!;
  const viewer = useContext(LeaderContext);
  const categories = ["DEL", "GND", "TWR", "TRACON", "CTR"].filter(
    (key) => h.sessions[key]?.length,
  );
  // Each eligible type includes five results, enough to select the overall
  // top five without exposing additional sessions or suppressed categories.
  const overall = categories
    .flatMap((key) => h.sessions[key])
    .sort((a, b) => b.seconds - a.seconds)
    .slice(0, 5);
  const sessions: typeof h.sessions = {
    ...h.sessions,
    All: overall.map((row) => ({
      ...row,
      rank: overall.findIndex((other) => other.seconds === row.seconds) + 1,
    })),
  };
  const [category, setCategory] = createSignal("All");
  const facts: Metric[] = [["Most positions at once", count(h.peakPositions)]];
  if (s.network)
    facts.push(
      ["Most ARTCCs at once", count(s.network.staffing.peakCount)],
      ["Most with Center online", count(s.network.centerStaffing.peakCount)],
    );
  if (s.mostControllersInDay)
    facts.push([
      "Most controllers in a day",
      count(s.mostControllersInDay.controllerCount) +
        " · " +
        day(s.mostControllersInDay.date) +
        " UTC",
    ]);
  const runs: Metric[] = [];
  if (s.coverage) {
    const { seconds, controllerCount } = s.coverage.longest;
    runs.push([
      "Continuous staffing",
      `${duration(seconds)} · ${count(controllerCount)} ${controllerCount === 1 ? "contributor" : "contributors"}`,
    ]);
  }
  if (
    s.centerCoverage &&
    (s.network || s.centerCoverage.longest.seconds !== records.longestCenterCallsign?.run.seconds)
  )
    runs.push(["Continuous Center staffing", duration(s.centerCoverage.longest.seconds)]);
  if (
    records.longestCenterCallsign &&
    (s.network || records.longestCenterCallsign.callsign !== records.longestCallsign.callsign)
  ) {
    const center = records.longestCenterCallsign;
    runs.push(["Longest Center run", center.callsign + " · " + duration(center.run.seconds)]);
  }
  const facilities: Metric[] = [];
  for (const [type, label] of [
    ["airport", "Airport"],
    ["tracon", "TRACON"],
    ["center", "Center"],
  ]) {
    if (type === "center" && !s.network) continue;
    const facility = records.mostStaffed[type];
    if (facility) facilities.push([label, facility.id + " · " + duration(facility.staffedSeconds)]);
  }
  if (s.exclusive)
    runs.push(
      ["Only ARTCC staffed", duration(s.exclusive.onlyArtccSeconds)],
      ["Only ARTCC with Center online", duration(s.exclusive.onlyCenterArtccSeconds)],
    );
  return (
    <div class="uw-records">
      <Facts rows={facts} />
      <details>
        <summary>Staffing records</summary>
        <Facts rows={runs} />
        <p>
          A run continues through handoffs until the first gap. Each controller counts once during
          the longest run.
        </p>
        <Show when={facilities.length}>
          <h3>Most staffed facilities</h3>
          <Facts rows={facilities} />
          <Show when={records.mostStaffed.airport}>
            <p>
              Airport time includes Tower, Ground, Clearance Delivery and Ramp. Overlapping time
              counts once.
            </p>
          </Show>
        </Show>
      </details>
      <Show when={h.leaders.length}>
        <details
          onToggle={(e) => {
            if (e.currentTarget.open) viewer?.open();
          }}
        >
          <summary>Top 10 controllers by hours</summary>
          <p>
            The top ten contributed <b>{percent(h.topTenPercent!)}</b> of all controller hours.
          </p>
          <table aria-label="Top controllers">
            <thead>
              <tr>
                <th>Rank</th>
                <th>Hours</th>
                <th>Days</th>
                <th>Favorite</th>
              </tr>
            </thead>
            <tbody>
              <For each={h.leaders}>
                {(row, i) => (
                  <tr class={viewer?.index() === i() ? "uw-you" : ""}>
                    <th scope="row">
                      #{row.rank}
                      <Show when={viewer?.index() === i()}> · You</Show>
                    </th>
                    <td>{duration(row.seconds)}</td>
                    <td>{row.activeDays}</td>
                    <td>{row.favorite}</td>
                  </tr>
                )}
              </For>
            </tbody>
          </table>
        </details>
      </Show>
      <Show when={categories.length}>
        <details>
          <summary>Longest sessions</summary>
          <div class="uw-types" role="group" aria-label="Position type">
            <For each={["All", ...categories]}>
              {(key) => (
                <button
                  aria-pressed={category() === key ? "true" : "false"}
                  onClick={() => setCategory(key)}
                >
                  {categoryName(key)}
                </button>
              )}
            </For>
          </div>
          <table aria-label="Longest recorded sessions">
            <thead>
              <tr>
                <th>Rank</th>
                <th>Callsign</th>
                <th>Duration</th>
              </tr>
            </thead>
            <tbody>
              <For each={sessions[category()]}>
                {(row) => (
                  <tr>
                    <th scope="row">#{row.rank}</th>
                    <td>{row.callsign}</td>
                    <td>{duration(row.seconds)}</td>
                  </tr>
                )}
              </For>
            </tbody>
          </table>
          <p>
            Only types with at least five controllers qualify. A reconnect or primary position
            change starts a new session. Ties use exact durations.
          </p>
        </details>
      </Show>
    </div>
  );
}

export function PersonalRecords(props: {
  data: PersonalReport;
  share: (row: PersonalSession) => void;
}) {
  const { stats: s, artccs } = props.data;
  const r = s.personalRecords!;
  const facts: Metric[] = [
    [
      "Longest day · " + day(s.activity.busiestDay),
      duration(s.activity.dailySeconds[s.activity.busiestDay]),
    ],
    ["Busiest week", duration(r.weekSeconds)],
    ["Most positions · " + day(r.versatileDay), count(r.versatilePositions)],
  ];
  const more: Metric[] = [
    ["ARTCCs worked", count(artccs.length)],
    ["Facilities", count(r.facilityCount)],
    ["Airports", count(r.airportCount)],
    ["ARTCC openings", count(s.artccOpenings ?? 0)],
    ["Time alone in an ARTCC", duration(s.soloSeconds ?? 0)],
    ["Frequent collaborators", count(r.frequentCollaborators)],
    ["Top-five sessions across vNAS", count(r.topFiveCount)],
  ];
  return (
    <div class="uw-records">
      <Facts rows={facts} />
      <p>
        Your busiest seven-day stretch ran from {day(r.weekStart)} to {day(r.weekEnd)}. Days use
        UTC.
      </p>
      <details>
        <summary>Your longest sessions</summary>
        <p>
          Up to ten sessions, ranked against all sessions of the same type. APP and DEP are
          combined. Reconnects and position changes count separately.
        </p>
        <For each={r.sessions}>
          {(row) => (
            <div class="uw-session">
              <div>
                <b>
                  {row.callsign} · {duration(row.seconds)}
                </b>
                <small>{instant(row.start)}</small>
              </div>
              <div>
                vNAS · {place(row.network)}
                <Show when={row.local}>
                  {(local) => (
                    <small>
                      {row.artcc} · {place(local())}
                    </small>
                  )}
                </Show>
              </div>
              <div>
                <Show when={row.network.percentile != null}>
                  <span>
                    Longer than {row.network.percentile}% of other {categoryName(row.category)}{" "}
                    sessions
                  </span>
                </Show>
                <button
                  class="uw-link"
                  aria-label={"Preview image for " + row.callsign + " on " + row.start}
                  onClick={() => props.share(row)}
                >
                  Preview image
                </button>
              </div>
            </div>
          )}
        </For>
        <p>Images omit the session date and time.</p>
      </details>
      <details>
        <summary>Across the NAS</summary>
        <Facts rows={more} />
        <p>
          An opening brings an unstaffed ARTCC online. Frequent collaborators worked alongside you
          in the same ARTCC on at least ten distinct UTC dates.
        </p>
      </details>
      <Show when={artccs.length}>
        <details>
          <summary>Your contribution by ARTCC</summary>
          <table aria-label="Contribution by ARTCC">
            <thead>
              <tr>
                <th>ARTCC</th>
                <th>Hours</th>
                <th>All time</th>
                <th>Center</th>
              </tr>
            </thead>
            <tbody>
              <For each={artccs}>
                {(a) => (
                  <tr>
                    <th scope="row">{a.id}</th>
                    <td>{duration(a.stats.activity.totalSeconds)}</td>
                    <td>
                      {a.stats.artccHoursPercent == null ? "—" : percent(a.stats.artccHoursPercent)}
                    </td>
                    <td>
                      {a.stats.artccCenterHoursPercent == null
                        ? "—"
                        : percent(a.stats.artccCenterHoursPercent)}
                    </td>
                  </tr>
                )}
              </For>
            </tbody>
          </table>
          <p>
            Your share of all controller hours and of Center hours at each ARTCC, including visits.
          </p>
        </details>
      </Show>
    </div>
  );
}
