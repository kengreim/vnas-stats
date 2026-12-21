import { useNavigate } from "@solidjs/router";
import { createMemo, For, Show } from "solid-js";
import dayjs from "dayjs";
import { useIronMicMonths } from "~/queries/iron-mic";

export function MonthPicker(props: { month: string; current: string }) {
  const navigate = useNavigate();
  const history = useIronMicMonths();
  const months = createMemo(() => {
    const available = history.isSuccess ? (history.data ?? []) : [];
    return [...new Set([props.month, props.current, ...available])].sort().reverse();
  });
  const index = () => months().indexOf(props.month);
  function go(month: string) {
    const [year, m] = month.split("-");
    navigate(month === props.current ? "/" : `/ironmic/${year}/${Number(m)}`);
  }
  return (
    <div class="month">
      <button
        aria-label="Previous month"
        disabled={index() === months().length - 1}
        onClick={() => go(months()[index() + 1])}
      >
        ‹
      </button>
      <label class="scope-select">
        <span class="long">{dayjs.utc(props.month).format("MMMM YYYY")}</span>
        <span class="short">{dayjs.utc(props.month).format("MMM YYYY")}</span>
        <i class="chevron" aria-hidden="true" />
        <select
          aria-label="Iron Mic month"
          value={props.month}
          onChange={(event) => go(event.currentTarget.value)}
        >
          <For each={months()}>
            {(month) => (
              <option value={month} selected={props.month === month}>
                {dayjs.utc(month).format("MMMM YYYY")}
                {month === props.current ? " · Current" : ""}
              </option>
            )}
          </For>
        </select>
      </label>
      <button
        aria-label="Next month"
        disabled={index() === 0}
        onClick={() => go(months()[index() - 1])}
      >
        ›
      </button>
      <Show when={history.isError}>
        <button class="retry-months" onClick={() => void history.refetch()}>
          Retry months
        </button>
      </Show>
    </div>
  );
}
