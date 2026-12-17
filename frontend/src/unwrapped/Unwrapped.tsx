import { useParams } from "@solidjs/router";
import { useQuery } from "@tanstack/solid-query";
import { createMemo, For, Show } from "solid-js";
import { apiUrl } from "~/api";
import { RequireAuth, useAuth } from "~/auth/AuthProvider";
import { Layout } from "~/components/layout/Layout";
import { ShareCard } from "./ShareCard";
import {
  personalSummary,
  publicSummary,
  type Area,
  type Edition,
  type PersonalReport,
  type PublicReport,
} from "./summary";

const preview = import.meta.env.DEV && Number(import.meta.env.VITE_UNWRAPPED_PREVIEW_YEAR);
const base = preview ? "/v1/unwrapped/preview" : "/v1/unwrapped";

async function read<T>(response: Response): Promise<T | null> {
  if (response.status === 404 || response.status === 401) return null;
  if (!response.ok) throw new Error("Unable to load Unwrapped");
  return response.json();
}

function publicQuery<T>(path: `/v1/unwrapped/${string}`) {
  return useQuery(() => ({
    queryKey: ["unwrapped", path],
    queryFn: async ({ signal }) =>
      read<T>(await fetch(apiUrl(path), { credentials: "omit", signal })),
    retry: false,
    refetchOnWindowFocus: false,
  }));
}

type View = { year: number; resource: string };

function Recap(props: { view: View }) {
  const auth = useAuth();
  const { year, resource } = props.view;
  const personal = resource === "me";
  const path = `${base}/${year}/${resource}` as const;
  const query = useQuery(() => ({
    queryKey: personal ? ["private", auth.user()?.cid, "unwrapped", path] : ["unwrapped", path],
    queryFn: async ({ signal }) => {
      if (personal) {
        const data = await read<PersonalReport>(await auth.privateRequest(path, { signal }));
        return data?.report.schemaVersion === 3 ? personalSummary(data) : null;
      }
      const data = await read<PublicReport>(
        await fetch(apiUrl(path), { credentials: "omit", signal }),
      );
      return data?.report.schemaVersion === 3 ? publicSummary(data) : null;
    },
    retry: false,
    refetchOnWindowFocus: false,
  }));
  const description = () => {
    if (personal)
      return "Your image includes only the stats shown here. Copying it won’t create a public link.";
    if (resource === "vnas")
      return "Peak crew is the most controllers online at once. Center coverage is the share of time with at least one Center staffed.";
    return "Controller time adds everyone’s shifts together. Time staffed counts overlapping shifts once.";
  };
  return (
    <Show
      keyed
      when={query.data}
      fallback={
        <p class="py-12">
          {personal
            ? "No eligible controlling time was recorded for your account this year."
            : "There’s no shareable summary for this selection. Try the vNAS view."}
        </p>
      }
    >
      {(card) => (
        <ShareCard card={card}>
          <p class="mb-1 font-mono text-sm font-semibold tracking-widest text-emerald-800 uppercase md:mb-3">
            {card.year} Unwrapped {card.preview && " · Preview"}
          </p>
          <h1 class="text-3xl font-extrabold tracking-tight text-balance md:text-4xl lg:text-6xl">
            {personal
              ? "My year on position"
              : resource === "vnas"
                ? "A year across vNAS"
                : `A year at ${card.subject}`}
          </h1>
          <p class="mt-3 text-sm leading-relaxed text-slate-600 md:mt-5 md:text-base">
            {description()}
          </p>
        </ShareCard>
      )}
    </Show>
  );
}

function EditionView(props: { view: View; years: number[] }) {
  const { year, resource } = props.view;
  const areas = publicQuery<{ artccs: Area[] }>(`${base}/${year}/artccs`);
  const link = (y: number, route: string) =>
    `/unwrapped/${y}${route === "vnas" ? "" : "/" + route}`;
  const selectClass =
    "max-w-full min-w-0 cursor-pointer truncate rounded-lg border border-slate-300 bg-white px-3 py-2 text-sm font-semibold";
  return (
    <>
      <div class="mb-5 flex items-center gap-3 border-b border-slate-200 pb-4 md:mb-8">
        <span class="mr-auto hidden text-lg font-bold tracking-tight sm:inline">
          Year in review
        </span>
        <select
          aria-label="Report year"
          class={selectClass + " shrink-0"}
          value={String(year)}
          onChange={(event) =>
            window.location.assign(link(Number(event.currentTarget.value), resource))
          }
        >
          <For each={props.years}>{(y) => <option value={String(y)}>{y}</option>}</For>
        </select>
        <select
          aria-label="Recap"
          class={selectClass + " flex-1 sm:w-60 sm:flex-none"}
          value={resource}
          onChange={(event) => window.location.assign(link(year, event.currentTarget.value))}
        >
          <option value="vnas">All of vNAS</option>
          <Show when={import.meta.env.VITE_PUBLIC_ONLY !== "true"}>
            <option value="me">My year</option>
          </Show>
          <optgroup label="ARTCCs">
            <For each={areas.data?.artccs}>
              {(area) => (
                <option value={`artccs/${encodeURIComponent(area.id)}`}>
                  {area.id} · {area.name}
                </option>
              )}
            </For>
          </optgroup>
        </select>
      </div>
      <Show when={resource === "me"} fallback={<Recap view={props.view} />}>
        <Show
          when={import.meta.env.VITE_PUBLIC_ONLY !== "true"}
          fallback={<p>Sign-in is disabled in public preview mode.</p>}
        >
          <RequireAuth>
            <Recap view={props.view} />
          </RequireAuth>
        </Show>
      </Show>
    </>
  );
}

function Editions(props: { personal?: boolean }) {
  const params = useParams<{ year?: string; id?: string }>();
  const editions = preview ? null : publicQuery<Edition[]>("/v1/unwrapped/years");
  const years = createMemo(() =>
    preview ? [preview] : (editions?.data ?? []).map((item) => item.year),
  );
  const view = createMemo(() => {
    const year = params.year ? Number(params.year) : years()[0];
    if (!years().includes(year)) return null;
    const resource = props.personal
      ? "me"
      : params.id
        ? `artccs/${encodeURIComponent(params.id.toUpperCase())}`
        : "vnas";
    return { year, resource };
  });
  return (
    <Show
      keyed
      when={view()}
      fallback={
        <div class="py-16">
          <h1 class="text-4xl font-bold">vNAS Unwrapped</h1>
          <p class="mt-4">
            {years().length
              ? "That year is unavailable."
              : "The first year in review hasn’t been published yet."}
          </p>
          <a class="mt-6 inline-block underline" href={years().length ? "/unwrapped" : "/"}>
            {years().length ? "Open the latest year" : "See Iron Mic"}
          </a>
        </div>
      }
    >
      {(current) => <EditionView view={current} years={years()} />}
    </Show>
  );
}

export function Unwrapped(props: { personal?: boolean }) {
  return (
    <Layout>
      <section
        class="mx-auto max-w-5xl px-5 py-4 text-slate-900 sm:px-10 md:py-10"
        style={{ "font-family": '"Plus Jakarta Sans Variable", sans-serif' }}
      >
        <Editions personal={props.personal} />
      </section>
    </Layout>
  );
}
