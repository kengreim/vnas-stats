import { createMemo, createSignal, For, Show } from "solid-js";
import { dayRange, hourEquivalents, instant, utc } from "./TimeZone";
import { day, hour, month, type Chart } from "./stories";
import { count, duration, positionTypes, type PositionType, type PeakBreakdown } from "./summary";

type ChartOf<K extends Chart["kind"]> = Extract<Chart, { kind: K }>;

const ratingLabels: Record<string, string> = {
  observer: "OBS",
  student1: "S1",
  student2: "S2",
  student3: "S3",
  controller1: "C1",
  controller2: "C2",
  controller3: "C3",
  instructor1: "I1",
  instructor2: "I2",
  instructor3: "I3",
  supervisor: "SUP",
  administrator: "ADM",
};

function Percentiles(props: { chart: ChartOf<"percentiles"> }) {
  const { scope, times } = props.chart;
  const ratings = Object.keys(ratingLabels).filter((key) => times.byRating[key]);
  const [rating, setRating] = createSignal("");
  const group = () => times.byRating[rating()] ?? times.overall;
  const measures = [
    ["p25", "25th"],
    ["p50", "50th · Median"],
    ["p75", "75th"],
    ["p90", "90th"],
  ] as const;
  return (
    <figure class="uw-chart uw-percentiles">
      <figcaption>
        Hours per controller
        <Show when={ratings.length > 0}>
          <select
            aria-label="Controller rating"
            value={rating()}
            onChange={(e) => setRating(e.currentTarget.value)}
          >
            <option value="">All ratings</option>
            <For each={ratings}>{(key) => <option value={key}>{ratingLabels[key]}</option>}</For>
          </select>
        </Show>
      </figcaption>
      <div aria-live="polite">
        <p>
          {count(group().groupSize)} controllers with at least one hour{" "}
          {rating() && `as ${ratingLabels[rating()]} `}
          {scope === "vNAS" ? "across vNAS" : `at ${scope}`}.
        </p>
        <dl aria-label="Hours controlled by percentile">
          <For each={measures}>
            {([key, label]) => (
              <div>
                <dt>
                  {label}
                  {key !== "p50" && " percentile"}
                </dt>
                <dd>
                  <span aria-hidden="true">
                    <i style={{ width: (group()[key] / group().p90) * 100 + "%" }} />
                  </span>
                  {duration(group()[key])}
                </dd>
              </div>
            )}
          </For>
        </dl>
      </div>
      <p>
        Each controller counts once overall. Rating groups count only time logged at that rating.
        Groups need at least 20 controllers.
      </p>
    </figure>
  );
}

const positionLabels: Record<string, string> = {
  CTR: "Center",
  TRACON: "APP/DEP",
  TWR: "Tower",
  GND: "Ground",
  DEL: "Delivery",
  RMP: "Ramp",
  TMU: "TMU",
  FSS: "FSS",
  OTHER: "Other",
};

function PeakCounts(props: { breakdown: PeakBreakdown; total: number }) {
  const [ratings, setRatings] = createSignal(false);
  const counts = () => (ratings() ? props.breakdown.byRating : props.breakdown.byPosition);
  const labels = () => (ratings() ? ratingLabels : positionLabels);
  return (
    <div class="uw-peak">
      <div class="uw-order">
        <h3>Controllers at peak</h3>
        <div class="uw-types" role="group" aria-label="Peak breakdown">
          <button aria-pressed={ratings() ? "false" : "true"} onClick={() => setRatings(false)}>
            Position
          </button>
          <button aria-pressed={ratings() ? "true" : "false"} onClick={() => setRatings(true)}>
            Rating
          </button>
        </div>
      </div>
      <dl aria-label={ratings() ? "Controllers by rating" : "Controllers by position"}>
        <For each={Object.keys(labels()).filter((key) => counts()[key])}>
          {(key) => (
            <div>
              <dt>{labels()[key]}</dt>
              <dd>
                <span aria-hidden="true">
                  <i style={{ width: (100 * counts()[key]) / props.total + "%" }} />
                </span>
                <b>{counts()[key]}</b>
                <small>{((100 * counts()[key]) / props.total).toFixed(1)}%</small>
              </dd>
            </div>
          )}
        </For>
      </dl>
    </div>
  );
}

function Timeline(props: { chart: ChartOf<"timeline"> }) {
  const { timeline, peak, shift, breakdown } = props.chart;
  const { points, end } = timeline;
  const start = Date.parse(points[0].at);
  const x = (t: string) =>
    Math.max(
      0,
      Math.min(400, (400 * (Date.parse(t) - start)) / Math.max(1, Date.parse(end) - start)),
    );
  // Staffing just outside a personal shift may exceed the count during that shift.
  const max = points.reduce((highest, p) => Math.max(highest, p.count), Math.max(1, peak.count));
  const y = (n: number) => 110 - (96 * n) / max;
  const path =
    points.map((p, i) => (i === 0 ? `M0 ${y(p.count)}` : `H${x(p.at)} V${y(p.count)}`)).join(" ") +
    " H400";
  const [selected, select] = createSignal(peak);
  return (
    <figure class="uw-chart">
      <figcaption class="uw-timeline-label">
        Staffing{utc() ? " · UTC" : ""}{" "}
        <strong>
          {instant(selected().at, !utc())} · {selected().count} online
        </strong>
      </figcaption>
      <svg
        viewBox="-4 0 408 128"
        role="img"
        aria-label={`Staffing from ${instant(points[0].at, false)} to ${instant(end, false)}, peak of ${peak.count} at ${instant(peak.at, false)}`}
        onPointerMove={(e) => {
          const b = e.currentTarget.getBoundingClientRect();
          const pos = ((e.clientX - b.left) * 408) / b.width - 4;
          let i = 0;
          while (i + 1 < points.length && x(points[i + 1].at) <= pos) i++;
          select(points[i]);
        }}
        onPointerLeave={() => select(peak)}
      >
        <path d="M0 14H400 M0 62H400 M0 110H400" stroke="#ccdfde" stroke-dasharray="4 4" />
        <path d={path + " V110 H0 Z"} fill="#11b78125" />
        <path d={path} stroke="#0b785f" stroke-width="2.5" fill="none" />
        <path d={`M${x(peak.at)} ${y(peak.count)} V110`} stroke="#0b785f" stroke-dasharray="3 3" />
        <circle
          cx={x(peak.at)}
          cy={y(peak.count)}
          r="5"
          fill="#0b785f"
          stroke="white"
          stroke-width="2"
        />
        <circle cx={x(selected().at)} cy={y(selected().count)} r="3" fill="#063d39" />
        <Show when={shift}>
          {(range) => (
            <path
              d={`M${x(range()[0])} 120 H${x(range()[1])}`}
              stroke="#c68117"
              stroke-width="5"
              stroke-linecap="round"
            />
          )}
        </Show>
      </svg>
      <div class="uw-labels">
        <span>{instant(points[0].at, false)}</span>
        <span>{instant(end, false)}</span>
      </div>
      <Show keyed when={breakdown}>
        {(data) => <PeakCounts breakdown={data} total={peak.count} />}
      </Show>
    </figure>
  );
}

function Bars(props: { chart: ChartOf<"bars">; year: number; cutoff: string }) {
  const { values, hourly } = props.chart;
  const max = Math.max(...values.map((v) => v ?? 0));
  const [selected, select] = createSignal(Math.max(0, values.indexOf(max)));
  const label = (i: number) => (hourly ? hour(i) : month(i));
  const ticks = createMemo(() =>
    !hourly
      ? ["Jan", "Apr", "Jul", "Oct", "Dec"]
      : [0, 6, 12, 18, 23].map((i) =>
          utc() ? hour(i) : hourEquivalents(i, props.year, props.cutoff, true),
        ),
  );
  const value = (i: number) => {
    const n = values[i];
    return n === null ? "No observations" : hourly ? n.toFixed(1) + " online" : duration(n);
  };
  return (
    <figure class="uw-chart">
      <figcaption>
        {hourly ? "Avg. controllers" : "Time on position"}
        <strong>
          {label(selected())} · {value(selected())}
        </strong>
      </figcaption>
      <Show when={hourly && !utc()}>
        <p class="uw-zone-note">
          {label(selected())} starts at {hourEquivalents(selected(), props.year, props.cutoff)}.
          Hours stay grouped in UTC.
        </p>
      </Show>
      <div class="uw-bars">
        <For each={values}>
          {(n, index) => (
            <button
              type="button"
              aria-label={label(index()) + " · " + value(index())}
              aria-pressed={selected() === index() ? "true" : "false"}
              onClick={() => select(index())}
              onFocus={() => select(index())}
            >
              <span style={{ height: Math.max(2, (100 * (n ?? 0)) / Math.max(max, 1)) + "%" }} />
            </button>
          )}
        </For>
      </div>
      <div class="uw-labels uw-ticks">
        <For each={ticks()}>{(l) => <span>{l}</span>}</For>
      </div>
    </figure>
  );
}

function Calendar(props: { chart: ChartOf<"calendar">; year: number; cutoff: string }) {
  const { days, highlight } = props.chart;
  const year = props.year;
  const first = Date.UTC(year, 0, 1);
  const offset = (new Date(first).getUTCDay() + 6) % 7;
  const daysInYear = (Date.UTC(year + 1, 0, 1) - first) / 86400000;
  const observed = Math.min(daysInYear, Math.ceil((Date.parse(props.cutoff) - first) / 86400000));
  const dates = Array.from({ length: observed }, (_, i) =>
    new Date(first + 86400000 * i).toISOString().slice(0, 10),
  );
  // Rank active days by duration, keeping ties together and zero days separate.
  const palette = ["#c7edf3", "#79cbd1", "#279ca7", "#12628a", "#22275d"];
  const active = Object.values(days)
    .filter((n) => n > 0)
    .sort((a, b) => a - b);
  const levels = new Map<number, number>();
  for (const [i, n] of active.entries()) {
    if (!levels.has(n)) levels.set(n, Math.floor((i * palette.length) / active.length));
  }
  const bins = [...new Set(levels.values())];
  const ranges = bins.map((level) => {
    const values = active.filter((n) => levels.get(n) === level);
    return {
      color: palette[level],
      label: duration(values[0]) + " – " + duration(values[values.length - 1]),
    };
  });
  const [selected, select] = createSignal(highlight);
  const columns = Math.ceil((daysInYear + offset) / 7);
  return (
    <figure class="uw-chart">
      <figcaption>
        UTC calendar{" "}
        <strong>
          {day(selected())} · {duration(days[selected()] ?? 0)}
        </strong>
      </figcaption>
      <Show when={!utc()}>
        <p class="uw-zone-note">{dayRange(selected(), props.cutoff)}</p>
      </Show>
      <div
        class="uw-days"
        style={{ "grid-template-columns": `var(--weekday-width) repeat(${columns},1fr)` }}
        role="img"
        aria-label={`${active.length} active days. Busiest on ${day(highlight)}. Darker days have more controller time relative to other active days.`}
      >
        <For each={["Mon", "", "Wed", "", "Fri", "", "Sun"]}>
          {(label, i) => (
            <small style={{ "grid-row": String(i() + 1), "grid-column": "1" }}>{label}</small>
          )}
        </For>
        <For each={dates}>
          {(date, i) => (
            <span
              style={{
                "grid-row": String(1 + ((i() + offset) % 7)),
                "grid-column": String(2 + Math.floor((i() + offset) / 7)),
                background: palette[levels.get(days[date]) ?? -1] ?? "#e6ecee",
                outline: date === selected() ? "0.125rem solid #dd7800" : "none",
              }}
              onPointerEnter={() => select(date)}
              onClick={() => select(date)}
            />
          )}
        </For>
      </div>
      <div class="uw-months">
        <For each={[0, 3, 6, 9, 11]}>
          {(m) => (
            <span
              style={{
                left:
                  (100 * Math.floor(((Date.UTC(year, m, 1) - first) / 86400000 + offset) / 7)) /
                    columns +
                  "%",
              }}
            >
              {month(m).slice(0, 3)}
            </span>
          )}
        </For>
      </div>
      <div
        class="uw-key"
        title="Active days are grouped by time on position. Darker shades indicate more hours."
      >
        <span>
          <i style={{ background: "#e6ecee" }} />
          No activity
        </span>
        <span>
          Less{" "}
          <For each={ranges}>
            {(bin) => (
              <i style={{ background: bin.color }} title={bin.label} aria-label={bin.label} />
            )}
          </For>{" "}
          More
        </span>
      </div>
      <label class="uw-date">
        Inspect a day{" "}
        <input
          type="date"
          min={dates[0]}
          max={dates[dates.length - 1]}
          value={selected()}
          onChange={(e) => {
            if (dates.includes(e.currentTarget.value)) select(e.currentTarget.value);
          }}
        />
      </label>
    </figure>
  );
}

function Areas(props: { chart: ChartOf<"areas">; year: number }) {
  const { areas, unknown, total, categories } = props.chart;
  // Older API versions omit the per-ARTCC breakdown. Never infer a
  // suppressed ARTCC's time from the difference with the network total.
  const complete = areas.every((a) => a.totalSeconds == null || a.categorySeconds);
  const types = complete ? positionTypes.filter((key) => categories?.[key]?.seconds) : [];
  const [type, setType] = createSignal<PositionType | "All">("All");
  const [byLocal, setByLocal] = createSignal(false);
  const local = () => type() !== "All" && byLocal();
  const view = createMemo(() => {
    const key = type();
    const network = key === "All" ? total : categories![key]!.seconds;
    const rows = areas.map((a) => {
      const seconds =
        key === "All" || a.totalSeconds == null ? a.totalSeconds : (a.categorySeconds?.[key] ?? 0);
      const share =
        key === "All" ? a.hoursPercent : seconds == null ? null : (100 * seconds) / network;
      const mix = seconds != null && a.totalSeconds ? (100 * seconds) / a.totalSeconds : null;
      return { id: a.id, name: a.name, seconds, share, mix };
    });
    const remainder =
      key === "All"
        ? unknown
        : unknown > 0 && rows.every((r) => r.seconds != null)
          ? network - rows.reduce((sum, r) => sum + (r.seconds ?? 0), 0)
          : 0;
    const unassigned = network ? (100 * remainder) / network : 0;
    const scale = Math.max(...rows.map((r) => r.share ?? 0), unassigned, 0.01);
    return { rows, scale, network, remainder, unassigned };
  });
  const sorted = createMemo(() => {
    const rows = [...view().rows];
    const score = (r: (typeof rows)[number]) => (local() ? r.mix : r.seconds) ?? -1;
    rows.sort((a, b) => score(b) - score(a) || a.id.localeCompare(b.id));
    return rows;
  });
  function share(percent: number | null, isLocal = false) {
    return (
      <td class="uw-share">
        <Show when={percent != null} fallback="—">
          <Show when={local() === isLocal}>
            <span style={{ width: (isLocal ? percent! : (100 * percent!) / view().scale) + "%" }} />
          </Show>
          {percent?.toFixed(2)}%
        </Show>
      </td>
    );
  }
  return (
    <>
      <Show when={types.length}>
        <div class="uw-breakdown">
          <div class="uw-types" role="group" aria-label="ARTCC position type">
            <For each={["All" as const, ...types]}>
              {(key) => (
                <button
                  aria-pressed={type() === key ? "true" : "false"}
                  onClick={() => setType(key)}
                >
                  {key}
                </button>
              )}
            </For>
          </div>
          <Show when={type() !== "All"}>
            <div class="uw-order">
              <strong>
                {duration(view().network)} · {type()} across vNAS
              </strong>
              <label>
                Rank by
                <select
                  value={byLocal() ? "mix" : "hours"}
                  onChange={(e) => setByLocal(e.currentTarget.value === "mix")}
                >
                  <option value="hours">Hours</option>
                  <option value="mix">Local share</option>
                </select>
              </label>
            </div>
            <p>
              vNAS share shows how much of all {type()} time came from each ARTCC. Local share shows
              how much of that ARTCC’s time was {type()}.
              {type() === "TRACON" && " TRACON combines APP and DEP."}
            </p>
          </Show>
        </div>
      </Show>
      <div class="uw-areas" role="region" aria-label="ARTCC contributions" tabindex={0}>
        <table>
          <thead>
            <tr>
              <th>ARTCC</th>
              <th>{type() === "All" ? "Controller time" : "Hours"}</th>
              <th>vNAS share</th>
              <Show when={type() !== "All"}>
                <th>Local share</th>
              </Show>
            </tr>
          </thead>
          <tbody>
            <For each={sorted()}>
              {(a) => (
                <tr>
                  <td>
                    <a
                      href={`/unwrapped/${props.year}/artccs/${encodeURIComponent(a.id)}`}
                      title={a.name}
                    >
                      {a.id} <span class="uw-area-name">{a.name.replace(/ ARTCC$/, "")}</span> →
                    </a>
                  </td>
                  <td>{a.seconds == null ? "—" : duration(a.seconds)}</td>
                  {share(a.share)}
                  <Show when={type() !== "All"}>{share(a.mix, true)}</Show>
                </tr>
              )}
            </For>
            <Show when={view().remainder >= 0.000001}>
              <tr>
                <td>Unassigned</td>
                <td>{duration(view().remainder)}</td>
                {share(view().unassigned)}
                <Show when={type() !== "All"}>
                  <td>—</td>
                </Show>
              </tr>
            </Show>
          </tbody>
        </table>
      </div>
    </>
  );
}

export function Visual(props: { chart: Chart; year: number; cutoff: string }) {
  const c = props.chart;
  switch (c.kind) {
    case "percentiles":
      return <Percentiles chart={c} />;
    case "calendar":
      return <Calendar chart={c} year={props.year} cutoff={props.cutoff} />;
    case "timeline":
      return <Timeline chart={c} />;
    case "areas":
      return <Areas chart={c} year={props.year} />;
    case "bars":
      return <Bars chart={c} year={props.year} cutoff={props.cutoff} />;
    case "rows":
      return (
        <dl class="uw-rows">
          <For each={c.items}>
            {(item) => (
              <div>
                <dt>{item[0]}</dt>
                <dd>{item[1]}</dd>
              </div>
            )}
          </For>
        </dl>
      );
  }
}
