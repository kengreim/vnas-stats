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
  // Staffing just outside a personal shift may exceed the crew during that shift.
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
        {hourly ? "Average crew" : "Time on position"}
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

function Calendar(props: { chart: ChartOf<"calendar">; year: number }) {
  const { days, highlight } = props.chart;
  const year = props.year;
  const first = Date.UTC(year, 0, 1);
  const offset = (new Date(first).getUTCDay() + 6) % 7;
  const dates = Array.from({ length: (Date.UTC(year + 1, 0, 1) - first) / 86400000 }, (_, i) =>
    new Date(first + 86400000 * i).toISOString().slice(0, 10),
  );
  const max = Math.max(...Object.values(days), 1);
  const [selected, select] = createSignal(highlight);
  const columns = Math.ceil((dates.length + offset) / 7);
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
        style={{ "grid-template-columns": `repeat(${columns},1fr)` }}
        role="img"
        aria-label={`${Object.keys(days).length} active days. Busiest on ${day(highlight)}.`}
      >
        <For each={dates}>
          {(date, i) => (
            <span
              style={{
                "grid-row": String(1 + ((i() + offset) % 7)),
                "grid-column": String(1 + Math.floor((i() + offset) / 7)),
                background: days[date]
                  ? `rgba(0,115,87,${0.24 + 0.76 * Math.sqrt(days[date] / max)})`
                  : "#e2ebed",
                outline: date === selected() ? "2px solid #bc760a" : "none",
              }}
              onPointerEnter={() => select(date)}
              onClick={() => select(date)}
            />
          )}
        </For>
      </div>
      <div class="uw-labels">
        <span>Jan</span>
        <span>Apr</span>
        <span>Jul</span>
        <span>Oct</span>
        <span>Dec</span>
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
  return (
    <div class="uw-areas" role="region" aria-label="ARTCC contributions" tabindex={0}>
      <table>
        <thead>
          <tr>
            <th>ARTCC</th>
            <th>Time</th>
            <th>Share</th>
            <th>At peak</th>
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
                    {a.id} ↗
                  </a>
                </td>
                <td>{a.totalSeconds == null ? "—" : duration(a.totalSeconds)}</td>
                <td>{a.hoursPercent == null ? "—" : a.hoursPercent.toFixed(2) + "%"}</td>
                <td>{a.controllersAtNetworkPeak ?? "—"}</td>
              </tr>
            )}
          </For>
          <Show when={props.chart.unknown > 0 || props.chart.unknownPeak > 0}>
            <tr>
              <td>Unassigned</td>
              <td>{duration(props.chart.unknown)}</td>
              <td>—</td>
              <td>{props.chart.unknownPeak}</td>
            </tr>
          </Show>
        </tbody>
      </table>
    </div>
  );
}

export function Visual(props: { chart: Chart; year: number }) {
  const c = props.chart;
  switch (c.kind) {
    case "calendar":
      return <Calendar chart={c} year={props.year} />;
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
