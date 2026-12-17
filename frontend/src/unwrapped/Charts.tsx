import { createSignal, For, Show } from "solid-js";
import { clock, day, hour, month, type Chart } from "./stories";
import { duration } from "./summary";

type ChartOf<K extends Chart["kind"]> = Extract<Chart, { kind: K }>;

function Timeline(props: { chart: ChartOf<"timeline"> }) {
  const { timeline, peak, shift } = props.chart;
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
      <figcaption>
        Staffing · UTC{" "}
        <strong>
          {clock(selected().at)} · {selected().count} online
        </strong>
      </figcaption>
      <svg
        viewBox="-4 0 408 128"
        role="img"
        aria-label={`Staffing from ${clock(points[0].at)} to ${clock(end)}, peak of ${peak.count} at ${clock(peak.at)}`}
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
        <span>{clock(points[0].at)}</span>
        <span>{clock(end)}</span>
      </div>
    </figure>
  );
}

function Bars(props: { chart: ChartOf<"bars"> }) {
  const { values, hourly } = props.chart;
  const max = Math.max(...values.map((v) => v ?? 0));
  const [selected, select] = createSignal(Math.max(0, values.indexOf(max)));
  const label = (i: number) => (hourly ? hour(i) : month(i));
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
      <div class="uw-labels">
        <For
          each={hourly ? ["00Z", "06Z", "12Z", "18Z", "23Z"] : ["Jan", "Apr", "Jul", "Oct", "Dec"]}
        >
          {(l) => <span>{l}</span>}
        </For>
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
      <div
        class="uw-days"
        style={{ "grid-template-columns": `22px repeat(${columns},1fr)` }}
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
                outline: date === selected() ? "2px solid #dd7800" : "none",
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
  const { areas, unknown, total } = props.chart;
  const unassigned = total > 0 ? (unknown / total) * 100 : null;
  const scale = Math.max(...areas.map((a) => a.hoursPercent ?? 0), unassigned ?? 0, 0.01);
  function share(percent: number | null) {
    return (
      <td class="uw-share">
        {percent == null ? (
          "—"
        ) : (
          <>
            <span style={{ width: (100 * percent) / scale + "%" }} />
            {percent.toFixed(2)}%
          </>
        )}
      </td>
    );
  }
  return (
    <div class="uw-areas" role="region" aria-label="ARTCC contributions" tabindex={0}>
      <table>
        <thead>
          <tr>
            <th>ARTCC</th>
            <th>Controller time</th>
            <th>vNAS share</th>
          </tr>
        </thead>
        <tbody>
          <For each={props.chart.areas}>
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
                <td>{a.totalSeconds == null ? "—" : duration(a.totalSeconds)}</td>
                {share(a.hoursPercent)}
              </tr>
            )}
          </For>
          <Show when={unknown > 0}>
            <tr>
              <td>Unassigned</td>
              <td>{duration(props.chart.unknown)}</td>
              {share(unassigned)}
            </tr>
          </Show>
        </tbody>
      </table>
    </div>
  );
}

export function Visual(props: { chart: Chart; year: number; cutoff: string }) {
  const c = props.chart;
  switch (c.kind) {
    case "calendar":
      return <Calendar chart={c} year={props.year} cutoff={props.cutoff} />;
    case "timeline":
      return <Timeline chart={c} />;
    case "areas":
      return <Areas chart={c} year={props.year} />;
    case "bars":
      return <Bars chart={c} />;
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
