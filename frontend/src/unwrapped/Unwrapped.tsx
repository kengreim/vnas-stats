import { useParams } from "@solidjs/router";
import { useQuery } from "@tanstack/solid-query";
import { createMemo, For, Show, snapshot } from "solid-js";
import { apiUrl } from "~/api";
import { RequireAuth, useAuth } from "~/auth/AuthProvider";
import { Layout } from "~/components/layout/Layout";
import { LinkManager } from "./Sharing";
import { StoryView } from "./Story";
import { publicStory, personalStory } from "./stories";
import { type Area, type Edition, type PersonalReport, type PublicReport } from "./summary";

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
        return data?.report.schemaVersion === 3 ? personalStory(data) : null;
      }
      const data = await read<PublicReport>(
        await fetch(apiUrl(path), { credentials: "omit", signal }),
      );
      return data?.report.schemaVersion === 3 ? publicStory(data) : null;
    },
    retry: false,
    refetchOnWindowFocus: false,
  }));
  // Each edition is immutable. Rebuild the entire viewer if the API supplies a correction.
  const edition = createMemo(() => snapshot(query.data));
  return (
    <Show
      keyed
      when={edition()}
      fallback={
        <div class="py-12">
          <p>
            {personal
              ? "No eligible controlling time was recorded this year. Only non-observer, non-ATIS time in the UTC reporting window counts."
              : "There’s no shareable summary for this selection. Try the vNAS view."}
          </p>
          <a class="mr-5 underline" href={`/unwrapped/${year}`}>
            See the vNAS recap
          </a>
          <Show when={personal}>
            <a class="underline" href="mailto:admin@vnas-stats.com">
              Report missing time
            </a>
          </Show>
          <Show when={personal && !preview}>
            <LinkManager year={year} />
          </Show>
        </div>
      }
    >
      {(story) => <StoryView story={story} />}
    </Show>
  );
}

function EditionView(props: { view: View; years: number[] }) {
  const { year, resource } = props.view;
  const auth = useAuth();
  const areas = publicQuery<{ artccs: Area[] }>(`${base}/${year}/artccs`);
  const link = (y: number, route: string) =>
    `/unwrapped/${y}${route === "vnas" ? "" : "/" + route}`;
  const selectClass =
    "max-w-full min-w-0 cursor-pointer truncate rounded-lg border border-slate-300 bg-white px-3 py-2 text-sm font-semibold";
  return (
    <>
      <div class="mb-4 flex items-center gap-3">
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
          <Show when={!auth.user()}>
            <div class="pt-10 pb-5">
              <h1 class="text-3xl font-bold">Your {year} on position</h1>
              <p class="mt-3 max-w-xl">
                Sign in with VATSIM to see your shifts, favorite callsigns and busiest days. Your
                recap stays private until you choose what to share.
              </p>
            </div>
          </Show>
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
        class="mx-auto max-w-5xl px-5 py-4 text-slate-900 sm:px-10 md:py-6"
        style={{ "font-family": '"Plus Jakarta Sans Variable", sans-serif' }}
      >
        <Editions personal={props.personal} />
      </section>
    </Layout>
  );
}
