import { createRouter, useParams } from "@solidjs/router";
import { render } from "@solidjs/web";
import { createMemo, For, Show } from "solid-js";
import logo from "../public/images/logo.png";
import { AreaOptions, artccResource, RecapPicker } from "../src/unwrapped/RecapPicker";
import { StoryView } from "../src/unwrapped/Story";
import { publicStory, personalStory, type Story } from "../src/unwrapped/stories";
import type { Area, PublicReport } from "../src/unwrapped/summary";
import { sampleReport, samples } from "./samples";
import snapshot from "./data/reports.json?raw";
import "./preview.css";

const { vnas, areas }: { vnas: PublicReport; areas: (PublicReport & Area)[] } =
  JSON.parse(snapshot);
const { year, cutoff } = vnas.report;
const root = `/unwrapped/${year}`;
const example = root + "/sample/regular";
const date = new Date(cutoff).toLocaleDateString("en-US", {
  month: "short",
  day: "numeric",
  year: "numeric",
  timeZone: "UTC",
});

function getStory(id?: string, sampleId?: string): Story | null {
  if (sampleId) {
    const profile = samples.find((s) => s.id === sampleId);
    if (!profile) return null;
    const story = personalStory(sampleReport(profile, vnas.report));
    for (const chapter of story.chapters) chapter.image.subject = "Sample year";
    return story;
  }
  const data = id ? areas.find((area) => area.id === id) : vnas;
  const story = data && publicStory(data);
  if (!story) return null;
  const summary = story.chapters[story.chapters.length - 1];
  summary.link = { label: "Explore a sample controller", href: example };
  return story;
}

function Preview() {
  const params = useParams<{ year?: string; id?: string; sample?: string }>();
  const id = () => params.id?.toUpperCase();
  const story = createMemo(() =>
    params.year && params.year !== String(year) ? null : getStory(id(), params.sample),
  );
  const resource = () =>
    params.sample
      ? "sample/" + params.sample
      : params.id
        ? artccResource(params.id.toUpperCase())
        : "vnas";
  return (
    <>
      <header class="fixed inset-x-0 top-0 z-50 border-b bg-secondary px-4 md:px-12">
        <div class="mx-auto flex h-16 max-w-screen-2xl items-center gap-3 md:gap-6">
          <a href={root}>
            <img class="w-24 sm:w-40 lg:w-48" src={logo} alt="vNAS Stats" />
          </a>
          <div class="text-xs leading-relaxed text-slate-600 sm:text-sm">
            <strong class="block text-emerald-800">
              {params.sample ? "Simulated controller" : "Feedback preview"}
            </strong>
            <Show when={!params.sample} fallback="Fictional data and ranks">
              <time datetime={cutoff}>
                Through {date}
                <span class="hidden sm:inline"> · {cutoff.slice(11, 16)}Z</span>
              </time>
            </Show>
          </div>
          <a
            class="ml-auto hidden shrink-0 text-xs font-bold text-emerald-800 hover:underline min-[375px]:inline sm:text-sm"
            href={params.sample ? root : example}
          >
            {params.sample ? "All of vNAS" : "Sample year"}&nbsp;→
          </a>
        </div>
      </header>
      <main class="uw-page mx-auto px-5 pt-16.25 pb-12 text-slate-900 sm:px-10">
        <RecapPicker years={[year]} view={{ year, resource: resource() }}>
          <optgroup label="Sample controllers">
            <For each={samples}>
              {(sample) => <option value={"sample/" + sample.id}>{sample.label}</option>}
            </For>
          </optgroup>
          <AreaOptions areas={areas} selectedId={id()} />
        </RecapPicker>
        <Show keyed when={story()} fallback={<Unavailable />}>
          {(current) => <StoryView story={current} />}
        </Show>
      </main>
    </>
  );
}

function Unavailable() {
  return (
    <div class="mx-auto max-w-xl px-4 py-16">
      <h1 class="mb-4 text-2xl font-bold">This recap isn't available in the preview.</h1>
      <a class="underline" href={root}>
        Explore the {year} vNAS recap
      </a>
    </div>
  );
}

const Router = createRouter({
  routes: [
    {
      path: [
        "/",
        "/unwrapped",
        "/unwrapped/:year",
        "/unwrapped/:year/artccs/:id",
        "/unwrapped/:year/sample/:sample",
      ],
      component: Preview,
    },
    { path: "/*missing", component: Unavailable },
  ],
});

render(() => <Router />, document.getElementById("root")!);
