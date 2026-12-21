import { createMemo, createSignal, For, Show, onSettled } from "solid-js";
import dayjs from "dayjs";
import utc from "dayjs/plugin/utc";
import type { IronMicResponse } from "~/bindings";
import { Layout } from "~/components/layout/Layout";
import { useIronMicStatsQuery, REFRESH_MS } from "~/queries/iron-mic";
import { useCollectionStatus } from "~/queries/collection";
import { MonthPicker } from "~/iron-mic/MonthPicker";
import { SeasonBanner, seasonYear } from "~/iron-mic/SeasonBanner";
import "./iron-mic/iron-mic.css";

dayjs.extend(utc);

const categories = [
  { name: "Ground", suffixes: ["GND"] },
  { name: "Tower", suffixes: ["TWR"] },
  { name: "TRACON", suffixes: ["APP", "DEP"] },
  { name: "Center", suffixes: ["CTR"] },
];

export default function App(props: { month?: string }) {
  const [now, setNow] = createSignal(Date.now());
  onSettled(() => {
    const id = setInterval(() => setNow(Date.now()), 1000);
    return () => clearInterval(id);
  });
  const current = createMemo(() => dayjs.utc(now()).format("YYYY-MM"));
  const month = createMemo(() => props.month?.slice(0, 7) ?? current());
  const live = createMemo(() => month() === current());
  const start = createMemo(() => dayjs.utc(month()).startOf("month"));
  const season = createMemo(() => (live() ? seasonYear(current()) : null));
  const query = useIronMicStatsQuery(
    () => start().toISOString(),
    () => start().add(1, "month").toISOString(),
    live,
  );
  const status = useCollectionStatus(live);
  const feed = () => (live() && status.isSuccess ? status.data : undefined);
  const currentFeed = () => feed()?.state === "current" && !query.error;
  const countdown = () => {
    const elapsed = Math.max(0, now() - query.dataUpdatedAt);
    return Math.max(0, Math.ceil((REFRESH_MS - elapsed) / 1000));
  };

  return (
    <Layout>
      <div class="iron-mic site-width">
        <Show keyed when={season()}>
          {(year) => <SeasonBanner year={year} />}
        </Show>
        <div class="row">
          <div class="title">
            <h1 aria-label={`Iron Mic: ${start().format("MMMM YYYY")}`}>Iron Mic</h1>
            <Show when={currentFeed()}>
              <span class="live">
                <i />
                LIVE
              </span>
            </Show>
          </div>
          <div class="controls">
            <div class="legend">
              <Show when={currentFeed()}>
                <span>
                  <i />
                  Staffed now
                </span>
              </Show>
              <Show when={live()} fallback={<a href="/">Current month</a>}>
                <Show when={!query.error && query.dataUpdatedAt}>
                  <span>Refreshing in {countdown()}s</span>
                </Show>
              </Show>
            </div>
            <MonthPicker month={month()} current={current()} />
          </div>
        </div>
        <Show when={live() && !status.isPending && !currentFeed() && !query.error}>
          <div class="warning" role="status">
            <strong>{status.isError ? "Feed status unavailable." : "Updates delayed."}</strong>{" "}
            <Show when={feed()?.lastProcessed}>
              {(time) => (
                <>Last poll processed {dayjs.utc(time()).format("MMM D, HH:mm:ss [UTC]")}. </>
              )}
            </Show>
            <a href="/about#status">Check data status</a>
          </div>
        </Show>
        <Show when={query.error}>
          <div class="warning" role="alert">
            Unable to refresh the standings.{" "}
            <button onClick={() => void query.refetch()}>Try again</button>
          </div>
        </Show>
        <Show when={query.isPending}>
          <p role="status">Loading standings…</p>
        </Show>
        <Show when={query.dataUpdatedAt > 0 && query.data}>
          {(data) => <Standings data={data()} showStaffing={currentFeed()} />}
        </Show>
        <div class="foot">
          <span>
            Ranked by staffed time{" "}
            {live()
              ? "since " + start().format("MMMM D, 00:00 [UTC]")
              : "in " + start().format("MMMM YYYY [UTC]")}
          </span>
          <a href="/about">About the data</a>
        </div>
      </div>
    </Layout>
  );
}

function Standings(props: { data: IronMicResponse; showStaffing: boolean }) {
  const [selected, select] = createSignal(categories[0]);
  const elapsed = () => Math.max(props.data.actualElapsedDurationSeconds, 1);
  return (
    <>
      <div class="categories" role="group" aria-label="Position type">
        <For each={categories}>
          {(group) => (
            <button
              aria-pressed={selected() === group ? "true" : "false"}
              onClick={() => select(group)}
            >
              {group.name}
            </button>
          )}
        </For>
      </div>
      <div class="boards">
        <For each={categories}>
          {(group) => {
            const rows = createMemo(() =>
              props.data.callsigns
                .filter((cs) => group.suffixes.includes(cs.suffix.toUpperCase()))
                .slice(0, 25),
            );
            return (
              <article class={selected() === group ? "selected" : ""}>
                <h2>
                  {group.name} <span>{group.suffixes.join("/")}</span>
                </h2>
                <table aria-label={group.name + " standings"}>
                  <thead>
                    <tr>
                      <th>#</th>
                      <th>Callsign</th>
                      <th>Time</th>
                      <th>Uptime</th>
                    </tr>
                  </thead>
                  <tbody>
                    <For
                      each={rows()}
                      fallback={
                        <tr>
                          <td class="empty" colspan={4}>
                            No recorded time this month.
                          </td>
                        </tr>
                      }
                    >
                      {(item, i) => {
                        const online = () => props.showStaffing && item.isActive;
                        return (
                          <tr class={online() ? "staffed" : ""}>
                            <td>{i() + 1}</td>
                            <td>
                              <Show when={online()}>
                                <span class="sr-only">Staffed now </span>
                              </Show>
                              {item.prefix}_{item.suffix}
                            </td>
                            <td>{formatDuration(item.durationSeconds)}</td>
                            <td>{((100 * item.durationSeconds) / elapsed()).toFixed(1)}%</td>
                          </tr>
                        );
                      }}
                    </For>
                  </tbody>
                </table>
              </article>
            );
          }}
        </For>
      </div>
    </>
  );
}

function formatDuration(seconds: number) {
  const mins = Math.floor(seconds / 60);
  return `${Math.floor(mins / 60)}h ${String(mins % 60).padStart(2, "0")}m`;
}
