import { useNavigate } from "@solidjs/router";
import { For, Show, type ParentProps } from "solid-js";
import { ZonePicker } from "./TimeZone";
import type { Area } from "./summary";

export const artccResource = (id: string) => `artccs/${encodeURIComponent(id)}`;
export type View = { year: number; resource: string };

export function RecapPicker(
  props: ParentProps<{
    view: View;
    years: number[];
    toolbarRef?: (element: HTMLDivElement) => void;
  }>,
) {
  const navigate = useNavigate();
  const change = (year: number, resource: string) =>
    navigate(`/unwrapped/${year}${resource === "vnas" ? "" : "/" + resource}`);
  const selectClass =
    "max-w-full min-w-0 cursor-pointer truncate rounded-lg border border-slate-300 bg-white px-3 py-2 text-sm font-semibold";
  return (
    <div class="uw-picker flex items-center gap-3" ref={(el) => props.toolbarRef?.(el)}>
      <span class="mr-auto hidden shrink-0 text-lg font-bold tracking-tight sm:inline">
        Year in review
      </span>
      <select
        aria-label="Report year"
        class={selectClass + " shrink-0"}
        value={String(props.view.year)}
        onChange={(event) => change(Number(event.currentTarget.value), props.view.resource)}
      >
        <For each={props.years}>{(y) => <option value={String(y)}>{y}</option>}</For>
      </select>
      <select
        aria-label="Recap"
        class={selectClass + " flex-1 sm:w-60 sm:flex-none"}
        value={props.view.resource}
        onChange={(event) => change(props.view.year, event.currentTarget.value)}
      >
        <option value="vnas">All of vNAS</option>
        {props.children}
      </select>
      <ZonePicker />
    </div>
  );
}

export function AreaOptions(props: { areas?: Area[]; loading?: boolean; selectedId?: string }) {
  return (
    <optgroup label="ARTCCs">
      <Show
        keyed
        when={!props.areas?.some((area) => area.id === props.selectedId) && props.selectedId}
      >
        {(id) => (
          <option value={artccResource(id)} selected disabled>
            {id}
          </option>
        )}
      </Show>
      <For
        each={props.areas}
        fallback={
          <option disabled>{props.loading ? "Loading ARTCCs…" : "ARTCCs unavailable"}</option>
        }
      >
        {(area) => (
          <option value={artccResource(area.id)} selected={props.selectedId === area.id}>
            {area.id} · {area.name}
          </option>
        )}
      </For>
    </optgroup>
  );
}
