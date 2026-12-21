import { createMemo, createSignal, For, Show } from "solid-js";
import dayjs from "dayjs";
import utc from "dayjs/plugin/utc";
import { Layout } from "~/components/layout/Layout";
import { Methodology } from "./Methodology";
import "./about.css";
import {
  useCollectionHistory,
  useCollectionStatus,
  type Day,
  type History,
  type Status,
} from "~/queries/collection";

dayjs.extend(utc);

const number = (n: number) => n.toLocaleString("en-US");
const stamp = (time: string | null, format = "MMM D, YYYY · HH:mm:ss") =>
  time ? dayjs.utc(time).format(format) : "—";

function duration(seconds: number | null) {
  if (seconds == null) return "—";
  if (seconds < 60) return `${Number(seconds.toFixed(2))}s`;
  const minutes = Math.floor(seconds / 60);
  return `${minutes >= 60 ? Math.floor(minutes / 60) + "h " : ""}${minutes % 60}m ${Math.floor(seconds % 60)}s`;
}

const stateLabel = {
  current: "Feed up to date",
  empty: "Waiting for first poll",
  reconciling: "Reconciling polls",
  pollDelayed: "Polling delayed",
  processingDelayed: "Processing delayed",
  catchingUp: "Catching up",
};

function Live(props: { status: Status }) {
  const status = () => props.status;
  const time = (at: string | null) =>
    stamp(
      at,
      stamp(at, "YYYY-MM-DD") === stamp(status().asOf, "YYYY-MM-DD")
        ? "HH:mm:ss"
        : "MMM D HH:mm:ss",
    );
  return (
    <section
      class={status().state === "current" ? "status" : "status delayed"}
      id="status"
      aria-label="Current feed status"
    >
      <div class="live">
        <span class="beacon">
          <svg
            width="25"
            height="25"
            viewBox="0 0 24 24"
            stroke="currentColor"
            stroke-width="1.7"
            fill="none"
            stroke-linecap="round"
          >
            <circle cx="12" cy="12" r="1.8" fill="currentColor" stroke="none" />
            <path d="M8 8a5.66 5.66 0 0 0 0 8m8-8a5.66 5.66 0 0 1 0 8M5 5a9.9 9.9 0 0 0 0 14M19 5a9.9 9.9 0 0 1 0 14" />
          </svg>
        </span>
        <div>
          <span role="status">{stateLabel[status().state]}</span>
          <div class="mini">{stamp(status().asOf, "MMM D · HH:mm [UTC]")}</div>
        </div>
      </div>
      <dl>
        <dt>Last poll</dt>
        <dd>{time(status().lastPoll)}</dd>
      </dl>
      <dl>
        <dt>Last processed</dt>
        <dd>{time(status().lastProcessed)}</dd>
      </dl>
      <dl>
        <dt>Last feed update</dt>
        <dd>{time(status().lastUpdate)}</dd>
      </dl>
      <dl>
        <dt>Queued polls</dt>
        <dd>{number(status().pending)}</dd>
      </dl>
      <dl>
        <dt>Active sessions</dt>
        <dd>{number(status().activeSessions)}</dd>
      </dl>
    </section>
  );
}
const outcomes = {
  ok: "Recovered",
  pending: "In progress",
  warning: "Gap remains",
  critical: "Critical gap",
};

function Retry(props: { name: string; retry: () => void }) {
  return (
    <p role="alert" class="panel wide">
      Unable to load {props.name}.{" "}
      <button class="retry" onClick={() => props.retry()}>
        Retry
      </button>
    </p>
  );
}

export function AboutData() {
  const status = useCollectionStatus();
  const history = useCollectionHistory();
  const stats = () => (history.isSuccess ? history.data : null);
  return (
    <Layout>
      <div class="about-data">
        <section class="hero">
          <div>
            <h1>About the data</h1>
            <p>
              We check the Virtual NAS feed on VATSIM about every 15 seconds. Each new feed
              timestamp counts as one update, even when the same controllers stay on position.
            </p>
          </div>
          <span class="time">
            <svg
              width="15"
              height="15"
              viewBox="0 0 20 20"
              fill="none"
              stroke="currentColor"
              stroke-width="1.6"
            >
              <circle cx="10" cy="10" r="8.5" />
              <path d="M10 4.5v6l4 2" />
            </svg>
            All times UTC
          </span>
        </section>

        <Show when={!status.error} fallback={<Retry name="live status" retry={status.refetch} />}>
          <Show
            when={status.isSuccess && status.data}
            fallback={
              <p role="status" class="panel">
                Checking live status…
              </p>
            }
          >
            {(data) => <Live status={data()} />}
          </Show>
        </Show>
        <div class="data-grid">
          <Show
            when={!history.error}
            fallback={<Retry name="collection history" retry={history.refetch} />}
          >
            <Show
              when={stats()}
              fallback={
                <p role="status" class="panel wide">
                  Loading collection history…
                </p>
              }
            >
              {(data) => (
                <>
                  <Activity days={data().days} />
                  <Totals stats={data()} />
                </>
              )}
            </Show>
          </Show>
          <Methodology />
          <Show when={stats()}>{(data) => <Coverage stats={data()} />}</Show>
        </div>
      </div>
    </Layout>
  );
}

function Coverage(props: { stats: History }) {
  const stats = () => props.stats;
  return (
    <section class="panel" id="coverage">
      <h2>Gaps and recoveries</h2>
      <p class="sub">
        A polling gap is more than {stats().gapSeconds} seconds between consecutive captures after
        we include backup data. An unchanged feed still counts as a successful poll.
      </p>
      <Show when={stats().recoveries[0]} fallback={<p>No recorded recoveries.</p>}>
        {(event) => <Recovery event={event()} />}
      </Show>
      <Show when={stats().recoveries.length > 1}>
        <details class="more">
          <summary>Previous recoveries</summary>
          <For each={stats().recoveries.slice(1)}>{(event) => <Recovery event={event} />}</For>
        </details>
      </Show>
      <h3 class="recent">Recent polling gaps</h3>
      <Gaps rows={stats().recentGaps.slice(0, 3)} />
      <Show when={stats().recentGaps.length > 3}>
        <details>
          <summary>Earlier gaps</summary>
          <Gaps rows={stats().recentGaps.slice(3)} />
        </details>
      </Show>
      <details>
        <summary>What happens during an outage?</summary>
        <p>
          A second collector records polls independently. When the primary returns, it checks the
          backup and fills in missing polls before processing resumes in order. If neither collector
          saw a change, we may miss it. A gap alone cannot tell us which sessions were affected.
        </p>
      </details>
      <details>
        <summary>Why is the last feed update older?</summary>
        <p>
          The latest poll tells you when we checked. The feed timestamp tells you when vNAS last
          published a new version. Many successful polls can return the same version.
        </p>
      </details>
    </section>
  );
}

function Recovery(props: { event: History["recoveries"][number] }) {
  const e = () => props.event;
  const end = () =>
    stamp(
      e().end,
      stamp(e().start, "YYYY-MM-DD") === stamp(e().end, "YYYY-MM-DD")
        ? "HH:mm:ss"
        : "MMM D, YYYY HH:mm:ss",
    );
  return (
    <div class={e().outcome === "ok" ? "event" : "event warning"}>
      <div class="spread">
        <h3>{stamp(e().start, "MMM D, YYYY")}</h3>
        <span class="outcome">
          <Show when={e().outcome === "ok"}>
            <svg
              viewBox="0 0 20 20"
              fill="none"
              stroke="currentColor"
              stroke-width="1.8"
              aria-hidden="true"
            >
              <circle cx="10" cy="10" r="8" />
              <path d="M6 10l3 3 5-6" />
            </svg>
          </Show>
          {outcomes[e().outcome]}
        </span>
      </div>
      <p>
        {stamp(e().start, "HH:mm:ss")} – {end()} UTC
      </p>
      <div class="sub">
        <Show when={e().restored !== null} fallback="Checking the backup for missing polls.">
          <strong>
            {number(e().restored!)} restored · {duration(e().longestSeconds)} longest interval
          </strong>
          <br />
          The interruption lasted {duration((Date.parse(e().end) - Date.parse(e().start)) / 1000)}.
        </Show>
      </div>
    </div>
  );
}

function Gaps(props: { rows: History["recentGaps"] }) {
  return (
    <Show when={props.rows.length} fallback={<p>No recorded gaps.</p>}>
      <dl class="gaps">
        <For each={props.rows}>
          {(gap) => (
            <div>
              <dt>
                {stamp(gap.start, "MMM D, YYYY")}{" "}
                <time class="gap-time" datetime={gap.start}>
                  {stamp(gap.start, "HH:mm:ss [UTC]")}
                </time>
              </dt>
              <dd>{duration(gap.seconds)}</dd>
            </div>
          )}
        </For>
      </dl>
    </Show>
  );
}

function Totals(props: { stats: History }) {
  const stats = () => props.stats;
  return (
    <section class="panel stats">
      <div class="heading">
        <h2>All-time totals</h2>
        <Show when={stats().firstPoll}>
          {(first) => <span class="mini">Since {stamp(first(), "MMM D, YYYY")}</span>}
        </Show>
      </div>
      <div class="total">
        <strong>{number(stats().checks)}</strong>
        <p class="sub">Polls processed · {number(stats().restored)} restored from backup</p>
      </div>
      <dl>
        <div>
          <dt>Distinct feed updates</dt>
          <dd>{number(stats().updates)}</dd>
        </div>
        <div>
          <dt>Controller sessions</dt>
          <dd>{number(stats().controllerSessions)}</dd>
        </div>
        <div>
          <dt>Callsign sessions</dt>
          <dd>{number(stats().callsignSessions)}</dd>
        </div>
        <div>
          <dt>Position sessions</dt>
          <dd>{number(stats().positionSessions)}</dd>
        </div>
        <div>
          <dt>Polling gaps over {stats().gapSeconds}s</dt>
          <dd>{number(stats().gapCount)}</dd>
        </div>
      </dl>
      <div class="footnote">
        {number(stats().checks - stats().updates)} unchanged polls · Longest interval{" "}
        {duration(stats().longestSeconds)}
      </div>
    </section>
  );
}

function Activity(props: { days: Day[] }) {
  const [range, setRange] = createSignal(30);
  const [selected, select] = createSignal<string | undefined>(undefined);
  const days = createMemo(() => props.days.slice(-range()));
  const current = createMemo(
    () => days().find((d) => d.day === selected()) ?? days()[days().length - 1],
  );
  const peak = createMemo(() =>
    Math.max(6000, ...days().map((d) => Math.ceil(d.checks / 2000) * 2000)),
  );
  return (
    <section class="panel" aria-label="Daily activity">
      <div class="heading">
        <h2>Daily activity</h2>
        <div class="switch" aria-label="Chart date range" role="group">
          <For each={[7, 30]}>
            {(n) => (
              <button
                aria-pressed={range() === n ? "true" : "false"}
                onClick={() => {
                  setRange(n);
                  select(undefined);
                }}
              >
                {n} days
              </button>
            )}
          </For>
        </div>
      </div>
      <div class="legend">
        <span class="key">New update</span>
        <span class="key">Unchanged</span>
        <span class="key">Gap</span>
      </div>
      <div style={{ "--count": days().length }}>
        <div class="chart">
          <div class="line" style={{ top: "0" }}>
            <span>{peak() / 1000}k</span>
          </div>
          <div class="line" style={{ top: "50%" }}>
            <span>{peak() / 2000}k</span>
          </div>
          <div class="line" style={{ top: "100%" }}>
            <span>0</span>
          </div>
          <div class="bars" role="group" aria-label="Daily polls">
            <For each={days()}>
              {(d) => (
                <button
                  class="bar"
                  aria-pressed={current()?.day === d.day ? "true" : "false"}
                  aria-label={`${d.day}, ${number(d.checks)} polls, ${number(d.updates)} updates, ${d.gaps} gaps`}
                  onClick={() => select(d.day)}
                  onFocus={() => select(d.day)}
                  onPointerEnter={(e) => {
                    if (e.pointerType === "mouse") select(d.day);
                  }}
                >
                  <Show when={d.gaps > 0}>
                    <span class="gap" />
                  </Show>
                  <span
                    class="same"
                    style={{ height: (100 * (d.checks - d.updates)) / peak() + "%" }}
                  />
                  <span class="new" style={{ height: (100 * d.updates) / peak() + "%" }} />
                </button>
              )}
            </For>
          </div>
        </div>
        <div class={range() === 7 ? "axis week" : "axis"} aria-hidden="true">
          <For each={days()}>
            {(d, i) => (
              <span>
                {(range() === 7 || i() % 6 === 0 || i() === days().length - 1) &&
                  stamp(d.day, "MMM D")}
              </span>
            )}
          </For>
        </div>
      </div>
      <Show when={current()}>
        {(day) => (
          <div class="reading" aria-live="polite">
            <div class="date">
              {stamp(day().day, "MMM D")}
              <span>
                {day().day === props.days[props.days.length - 1]?.day
                  ? "Today so far"
                  : "Full UTC day"}
              </span>
            </div>
            <dl>
              <dt>Polls</dt>
              <dd>{number(day().checks)}</dd>
            </dl>
            <dl>
              <dt>Updates</dt>
              <dd>{number(day().updates)}</dd>
            </dl>
            <dl>
              <dt>Polling gaps</dt>
              <dd>{number(day().gaps)}</dd>
            </dl>
            <Show when={day().gaps}>
              <span class="interval">Longest interval {duration(day().longestSeconds)}</span>
            </Show>
          </div>
        )}
      </Show>
    </section>
  );
}
