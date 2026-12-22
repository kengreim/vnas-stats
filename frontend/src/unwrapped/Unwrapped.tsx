import { publicQuery, read } from "~/queries/unwrapped";
import { Portal } from "@solidjs/web";
import { useMatch, useParams } from "@solidjs/router";
import { useQuery } from "@tanstack/solid-query";
import { createEffect, createMemo, createSignal, Errored, Loading, Show, snapshot } from "solid-js";
import { apiUrl } from "~/api";
import { RequireAuth, useAuth } from "~/auth/AuthProvider";
import { Layout } from "~/components/layout/Layout";
import { AreaOptions, RecapPicker, artccResource, type View } from "./RecapPicker";
import { LeaderContext } from "./Records";
import { availableShareFields, LinkManager } from "./Sharing";
import { StoryView } from "./Story";
import { publicStory, personalStory } from "./stories";
import { type Area, type Edition, type PersonalReport, type PublicReport } from "./summary";

const preview = import.meta.env.DEV && Number(import.meta.env.VITE_UNWRAPPED_PREVIEW_YEAR);
const base = preview ? "/v1/unwrapped/preview" : "/v1/unwrapped";

type ReportProps = { view: View; toolbar?: HTMLDivElement };

function Recap(props: ReportProps) {
  const auth = useAuth();
  const { year, resource } = props.view;
  const personal = resource === "me";
  const path = `${base}/${year}/${resource}` as const;
  const query = useQuery(() => ({
    // Leaving My year should discard its data even though the app stays mounted.
    gcTime: personal ? 0 : undefined,
    queryKey: personal ? ["private", auth.user()?.cid, "unwrapped", path] : ["unwrapped", path],
    queryFn: async ({ signal }) => {
      if (personal) {
        const data = await read<PersonalReport>(await auth.privateRequest(path, { signal }));
        return data?.report.schemaVersion === 3
          ? { story: personalStory(data), available: availableShareFields(data.stats) }
          : null;
      }
      const data = await read<PublicReport>(
        await fetch(apiUrl(path), { credentials: "omit", signal }),
      );
      return data?.report.schemaVersion === 3 ? { story: publicStory(data), available: [] } : null;
    },
    retry: false,
    refetchOnWindowFocus: false,
  }));
  // Resolve the viewer's own row only when they open the table. Never
  // attach identifiers or an account-specific response to a public query.
  const [opened, setOpened] = createSignal(false);
  const [marker, setMarker] = createSignal<{ cid: number; reportId: string; index: number } | null>(
    null,
  );
  createEffect(
    () => (opened() && !personal && !preview ? auth.user()?.cid : undefined),
    (cid) => {
      if (!cid) return;
      const request = new AbortController();
      const { signal } = request;
      auth
        .privateRequest(`${base}/${year}/me`, { signal })
        .then(read<PersonalReport>)
        .then((data) => {
          if (signal.aborted || !data?.report.reportId) return;
          const stats =
            resource === "vnas"
              ? data.stats
              : data.artccs.find((a) => artccResource(a.id) === resource)?.stats;
          if (stats?.leaderIndex != null)
            setMarker({ cid, reportId: data.report.reportId, index: stats.leaderIndex });
        })
        .catch(() => {
          /* The anonymous table remains usable without a marker. */
        });
      return () => {
        request.abort();
        setMarker(null);
      };
    },
  );
  const viewer = {
    open: () => setOpened(true),
    index: () => {
      const match = marker();
      return match && auth.user()?.cid === match.cid && match.reportId === edition()?.reportId
        ? match.index
        : undefined;
    },
  };
  // Each edition is immutable. Rebuild the entire viewer if the API supplies a correction.
  const report = createMemo(() => snapshot(query.data));
  const edition = () => report()?.story;
  return (
    <Errored
      fallback={(_, retry) => (
        <div role="alert" class="py-12">
          Unable to load this recap.{" "}
          <button
            class="cursor-pointer underline"
            onClick={() => {
              void query.refetch();
              retry();
            }}
          >
            Try again
          </button>
        </div>
      )}
    >
      {/* Keep link settings scoped to the signed-in controller and report year.
          Owners can still revoke a link if their recap becomes unavailable. */}
      <Show
        keyed
        when={personal && !preview && !edition()?.chapters[0].image.preview && props.toolbar}
      >
        {(toolbar) => (
          <Portal mount={toolbar}>
            <LinkManager year={year} available={report()?.available ?? []} />
          </Portal>
        )}
      </Show>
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
          </div>
        }
      >
        {(story) => (
          <LeaderContext value={viewer}>
            <StoryView story={story} monthlyLinks />
          </LeaderContext>
        )}
      </Show>
    </Errored>
  );
}

function Report(props: ReportProps) {
  const auth = useAuth();
  const { year, resource } = props.view;
  return (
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
          <Recap view={props.view} toolbar={props.toolbar} />
        </RequireAuth>
      </Show>
    </Show>
  );
}

function YearAreas(props: { year: number }) {
  const params = useParams<{ id?: string }>();
  const areas = publicQuery<{ artccs: Area[] }>(`${base}/${props.year}/artccs`);
  return (
    <AreaOptions
      areas={areas.isSuccess ? areas.data?.artccs : undefined}
      loading={areas.isPending}
      selectedId={params.id?.toUpperCase()}
    />
  );
}

function EditionView(props: { view: View; years: number[] }) {
  const [toolbar, setToolbar] = createSignal<HTMLDivElement>();
  return (
    <>
      <RecapPicker view={props.view} years={props.years} toolbarRef={setToolbar}>
        <Show when={import.meta.env.VITE_PUBLIC_ONLY !== "true"}>
          <option value="me">My year</option>
        </Show>
        <Show keyed when={props.view.year}>
          {(year) => <YearAreas year={year} />}
        </Show>
      </RecapPicker>
      <Show keyed when={props.view}>
        {(view) => (
          <Loading
            fallback={
              <p class="min-h-dvh py-12 text-slate-600" role="status">
                Loading recap…
              </p>
            }
          >
            <Report view={view} toolbar={toolbar()} />
          </Loading>
        )}
      </Show>
    </>
  );
}

function Editions() {
  const personal = useMatch(() => "/unwrapped/:year/me");
  const params = useParams<{ year?: string; id?: string }>();
  const editions = preview ? null : publicQuery<Edition[]>("/v1/unwrapped/years");
  const years = createMemo(() =>
    preview ? [preview] : (editions?.data ?? []).map((item) => item.year),
  );
  const view = createMemo(() => {
    const year = params.year ? Number(params.year) : years()[0];
    if (!years().includes(year)) return null;
    const resource = personal()
      ? "me"
      : params.id
        ? artccResource(params.id.toUpperCase())
        : "vnas";
    return { year, resource };
  });
  return (
    <Show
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
      {(current) => <EditionView view={current()} years={years()} />}
    </Show>
  );
}

export function Unwrapped() {
  return (
    <Layout>
      <section
        class="uw-page mx-auto px-5 pb-4 text-slate-900 sm:px-10 md:pb-6"
        style={{ "font-family": '"Plus Jakarta Sans Variable", sans-serif' }}
      >
        <Editions />
      </section>
    </Layout>
  );
}
