import { createMemo, createSignal, For, Show } from "solid-js";
import { useNavigate } from "@solidjs/router";
import { publicQuery } from "~/queries/unwrapped";
import { yearToDate, type Area, type Edition } from "~/unwrapped/summary";
import { artccResource } from "~/unwrapped/RecapPicker";

// December promotes the current year. January keeps the same edition
// until the end of the launch period, even if the final run is delayed.
export function seasonYear(utcMonth: string) {
  const [year, month] = utcMonth.split("-").map(Number);
  return month === 12 ? year : month === 1 ? year - 1 : null;
}

export function SeasonBanner(props: { year: number }) {
  const years = publicQuery<Edition[]>("/v1/unwrapped/years", 600_000);
  const edition = createMemo(() =>
    years.isSuccess ? years.data?.find((e) => e.year === props.year && !e.preview) : undefined,
  );
  const phase = (): "daily" | "final" | undefined => {
    const report = edition();
    if (!report) return;
    return yearToDate(report.year, report.cutoff) ? "daily" : "final";
  };
  return (
    <Show keyed when={phase()}>
      {(stage) => <Announcement year={props.year} stage={stage} />}
    </Show>
  );
}

function Announcement(props: { year: number; stage: "daily" | "final" }) {
  const key = `unwrapped.dismissed.${props.year}.${props.stage}`;
  const [hidden, hide] = createSignal(false);
  try {
    if (localStorage.getItem(key)) return null;
  } catch {
    /* Storage can be disabled. */
  }
  function dismiss() {
    hide(true);
    try {
      localStorage.setItem(key, "1");
    } catch {
      /* Dismiss for this visit only. */
    }
  }
  const root = `/unwrapped/${props.year}`;
  return (
    <Show when={!hidden()}>
      <section class="promo" aria-label="Year in review">
        <button type="button" class="close" aria-label="Dismiss Unwrapped banner" onClick={dismiss}>
          ×
        </button>
        <div class="kicker">
          {props.stage === "daily" ? "Year to date · Updated daily" : "Full year · Final results"}
        </div>
        <h2>{props.year} Unwrapped</h2>
        <div class="actions">
          <Show when={import.meta.env.VITE_PUBLIC_ONLY !== "true"}>
            <a class="primary" href={root + "/me"}>
              My year <span aria-hidden="true">→</span>
            </a>
          </Show>
          <a href={root}>All of vNAS</a>
          <AreaSelect year={props.year} />
        </div>
      </section>
    </Show>
  );
}

function AreaSelect(props: { year: number }) {
  const navigate = useNavigate();
  const areas = publicQuery<{ artccs: Area[] }>(`/v1/unwrapped/${props.year}/artccs`);
  return (
    <Show when={areas.isSuccess && areas.data?.artccs.length}>
      <label class="scope-select">
        ARTCC <i class="chevron" aria-hidden="true" />
        <select
          aria-label="Choose an ARTCC recap"
          onChange={(event) => {
            const id = event.currentTarget.value;
            if (id) navigate(`/unwrapped/${props.year}/${artccResource(id)}`);
          }}
        >
          <option value="" disabled selected>
            Choose an ARTCC
          </option>
          <For each={areas.data?.artccs}>
            {(area) => (
              <option value={area.id}>
                {area.id} · {area.name}
              </option>
            )}
          </For>
        </select>
      </label>
    </Show>
  );
}
