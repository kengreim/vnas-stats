import { For, Show } from "solid-js";
import { month } from "./stories";
import {
  duration,
  ironMicPeriodSeconds,
  uptime,
  type IronMic,
  type IronMicWinner,
} from "./summary";

const categories = {
  GND: "Ground",
  TWR: "Tower",
  TRACON: "APP/DEP",
  CTR: "Center",
};

function Standings(props: { rows: IronMicWinner[]; elapsed: number; local?: boolean }) {
  return (
    <ul class="uw-mic-results">
      <For each={Object.entries(categories)}>
        {([key, label]) => (
          <For each={props.rows.filter((row) => row.category === key)}>
            {(row) => (
              <li>
                <span>
                  {label}
                  {!props.local && row.artcc && " · " + row.artcc}
                </span>
                <strong>{row.callsign}</strong>
                <div class="uw-mic-time">
                  <span>{duration(row.seconds)}</span>
                  <span class="uw-uptime">{uptime(row.seconds, props.elapsed)} uptime</span>
                </div>
              </li>
            )}
          </For>
        )}
      </For>
    </ul>
  );
}

function AnnualStandings(props: { recap: IronMic; elapsed: number }) {
  const leaders = props.recap.annual.map((row) => ({ ...row, rank: 1 }));
  const rows = [...leaders, ...(props.recap.runnersUp ?? [])];
  return (
    <div class="uw-mic-podium">
      <For each={Object.entries(categories)}>
        {([key, label]) => {
          const group = rows.filter((row) => row.category === key);
          return (
            <Show when={group.length}>
              <div>
                <h4>{label}</h4>
                <ol aria-label={label + " standings"}>
                  <For each={group}>
                    {(row) => (
                      <li>
                        <span>
                          #{row.rank}
                          {row.artcc && " · " + row.artcc}
                        </span>
                        <strong>{row.callsign}</strong>
                        <span>{duration(row.seconds)}</span>
                        <span class="uw-uptime">{uptime(row.seconds, props.elapsed)} uptime</span>
                      </li>
                    )}
                  </For>
                </ol>
              </div>
            </Show>
          );
        }}
      </For>
    </div>
  );
}

export function IronMicRecap(props: {
  recap: IronMic;
  id?: string;
  year: number;
  cutoff: string;
  monthlyLinks?: boolean;
}) {
  const { recap, id, year, cutoff } = props;
  const { months, completedMonths, annual } = recap;
  const wins = months.slice(0, completedMonths).flat().length;
  const partial = months.length > completedMonths;
  const annualSeconds = ironMicPeriodSeconds(year, cutoff);
  return (
    <section class={id ? "uw-mic uw-mic-local" : "uw-mic"} aria-label="Iron Mic">
      <Show when={id}>
        <h3>
          Iron Mic · {wins} monthly {wins === 1 ? "win" : "wins"}
        </h3>
        <Show when={!wins && completedMonths > 0}>
          <p>No callsign in {id} won a completed monthly contest.</p>
        </Show>
      </Show>
      <Show when={annual.length}>
        <div class="uw-mic-annual">
          <h3>{completedMonths === 12 ? "Full-year winners" : "Year-to-date leaders"}</h3>
          <Show
            when={!id && recap.runnersUp?.length}
            fallback={<Standings rows={annual} elapsed={annualSeconds} local={!!id} />}
          >
            <p>Top three callsigns by staffed time since January 1.</p>
            <AnnualStandings recap={recap} elapsed={annualSeconds} />
          </Show>
        </div>
      </Show>
      <Show when={!id || months.some((rows) => rows.length)}>
        <Show when={!id}>
          <h3>Monthly standings</h3>
        </Show>
        <Show when={!id || (partial && months[completedMonths].length)}>
          <p>
            {!id && "Each contest ranks callsigns by staffed time in a UTC month. "}
            {partial &&
              month(completedMonths) + " is still in progress and doesn’t count toward wins."}
          </p>
        </Show>
        <ol class="uw-mic-calendar" aria-label="Monthly Iron Mic standings">
          <For each={months}>
            {(rows, i) => (
              <Show when={!id || rows.length}>
                <li class={i() === completedMonths ? "uw-mic-open" : undefined}>
                  <h4>
                    <Show when={props.monthlyLinks && rows.length} fallback={month(i())}>
                      <a
                        href={`/ironmic/${year}/${i() + 1}`}
                        aria-label={`View ${month(i())} ${year} Iron Mic standings`}
                      >
                        {month(i())}
                      </a>
                    </Show>
                    {i() === completedMonths && " · In progress"}
                  </h4>
                  <Show when={rows.length} fallback={<p>No qualifying callsigns</p>}>
                    <Standings
                      rows={rows}
                      elapsed={ironMicPeriodSeconds(year, cutoff, i())}
                      local={!!id}
                    />
                  </Show>
                </li>
              </Show>
            )}
          </For>
        </ol>
      </Show>
    </section>
  );
}
