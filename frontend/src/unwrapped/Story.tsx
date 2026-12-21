import { createSignal, For, onSettled, Show, type ParentProps } from "solid-js";
import { instant, timeOnDate, utc } from "./TimeZone";
import { IronMicRecap } from "./IronMic";
import { Visual } from "./Charts";
import { ShareCard } from "./ShareCard";
import { PublicRecords, PersonalRecords } from "./Records";
import { duration, count, type Summary } from "./summary";
import { type Chapter, type Ranking, type Story } from "./stories";
import "./story.css";

function caption(chapter: Chapter) {
  if (!utc() && chapter.instant) {
    const { at, label } = chapter.instant;
    const local = chapter.chart?.kind === "timeline" ? timeOnDate(at) : instant(at);
    return chapter.caption.replace(label, local);
  }
  return chapter.caption;
}

function rankText(r: Ranking) {
  const c = r.comparison;
  if (c.tieCount === c.groupSize) return "All tied";
  return `${c.tieCount > 1 ? "Tied " : ""}#${count(c.rank)} of ${count(c.groupSize)}`;
}

function Rank(props: { item: Ranking; personal: boolean }) {
  const c = props.item.comparison;
  const exact = !props.personal;
  const total = exact ? c.groupSize : 100;
  const filled = exact ? c.groupSize - c.rank - c.tieCount + 1 : (c.percentile ?? 0);
  return (
    <div class="uw-rank">
      <div>
        <strong>{props.item.label}</strong> · {props.item.value}
      </div>
      <span>
        {rankText(props.item)}
        {c.percentile != null && ` · ${c.percentile}% of others below`}
      </span>
      <Show when={c.percentile != null}>
        <div class="uw-dots" aria-hidden="true">
          <For each={Array.from({ length: total }, (_, i) => i)}>
            {(i) => <i class={i < filled ? "filled" : ""} />}
          </For>
        </div>
      </Show>
    </div>
  );
}

function Comparisons(props: { story: Story; select: (chapter: Chapter) => void }) {
  const groups = props.story.groups;
  const [index, setIndex] = createSignal(0);
  const group = () => groups[index()];
  const personal = props.story.personal;
  function show(r: Ranking) {
    const c = r.comparison;
    const scope = group().scope;
    const summary = props.story.chapters[0].image;
    const image: Summary = {
      ...summary,
      headline: [r.label, r.value],
      details: [
        ["Group", scope],
        ["Rank", rankText(r)],
        c.percentile == null
          ? ["Group size", count(c.groupSize)]
          : ["Others below", c.percentile + "%"],
      ],
    };
    props.select({
      label: "Comparison",
      title: r.label,
      caption: `${rankText(r)} among ${scope} ${personal ? "controllers with at least one hour on position" : "ARTCCs"}.`,
      image,
    });
  }
  return (
    <details class="uw-details" id="comparisons">
      <summary>See all comparisons</summary>
      <Show when={groups.length > 1}>
        <label class="uw-scope">
          Compare within
          <select value={String(index())} onChange={(e) => setIndex(Number(e.currentTarget.value))}>
            <For each={groups}>{(g, i) => <option value={String(i())}>{g.scope}</option>}</For>
          </select>
        </label>
      </Show>
      <p>
        {personal
          ? "Only controllers with at least one hour in the selected area count. At least 20 are needed for a comparison."
          : "Each ARTCC counts once. Groups of fewer than ten show rank only."}{" "}
        Equal values share a rank. Percentages count only other participants with a strictly lower
        value, rounded down.
      </p>
      <For each={group().rows} fallback={<p>No eligible comparison for this group.</p>}>
        {(r) => (
          <div class="uw-rank-row">
            <Rank item={r} personal={personal} />
            <button
              class="uw-secondary"
              aria-label={`Preview share card for ${r.label}`}
              onClick={() => show(r)}
            >
              Preview share card
            </button>
          </div>
        )}
      </For>
    </details>
  );
}

function CopyLink(props: { path: string }) {
  const [label, setLabel] = createSignal("Copy link");
  return (
    <button
      class="uw-link"
      onClick={async () => {
        const url = new URL(props.path, location.origin).href;
        try {
          await navigator.clipboard.writeText(url);
          setLabel("Link copied");
        } catch {
          setLabel(url);
        }
      }}
    >
      {label()}
    </button>
  );
}

export function StoryView(props: ParentProps<{ story: Story; monthlyLinks?: boolean }>) {
  const story = props.story;
  const { chapters, personal } = story;
  const [index, setIndex] = createSignal(0);
  const [extra, setExtra] = createSignal<Chapter | null>(null);
  const last = chapters.length - 1;
  const current = () => extra() ?? chapters[index()];
  const year = chapters[0].image.year;
  const { preview, asOf } = chapters[0].image;
  const lead = personal
    ? story.groups[0]?.rows
        .filter((r) => r.label === "Time on position" || r.label === "Active days")
        .sort((a, b) => (b.comparison.percentile ?? 0) - (a.comparison.percentile ?? 0))[0]
    : story.groups[0]?.rows[0];
  let section!: HTMLElement;
  const media = window.matchMedia("(min-width: 900px)");
  const [wide, setWide] = createSignal(media.matches);
  const scrolling = () => wide() && !extra();
  const articles: HTMLElement[] = [];
  let frame = 0;
  const storyTop = () => parseFloat(getComputedStyle(section).scrollMarginTop);

  function followScroll() {
    if (!scrolling()) return;
    // Keep the export in sync with the chapter crossing the reading line.
    const line = Math.max(180, window.innerHeight * 0.44);
    let active = 0;
    for (let i = 1; i < articles.length; i++) {
      if (articles[i].getBoundingClientRect().top > line) break;
      active = i;
    }
    setIndex(active);
  }
  function onScroll() {
    if (frame || !scrolling()) return;
    frame = requestAnimationFrame(() => {
      frame = 0;
      followScroll();
    });
  }
  function move(to: number) {
    const target = Math.min(last, Math.max(0, to));
    setExtra(null);
    setIndex(target);
    requestAnimationFrame(() => {
      if (!section.isConnected) return;
      if (scrolling()) {
        if (target === 0) window.scrollTo({ top: 0 });
        else articles[target]?.scrollIntoView({ block: "start" });
      } else if (section.getBoundingClientRect().top < storyTop()) {
        section.scrollIntoView({ block: "start" });
      }
    });
  }
  onSettled(() => {
    function resize() {
      if (wide() === media.matches) {
        onScroll();
        return;
      }
      const bounds = section.getBoundingClientRect();
      const top = storyTop();
      const inside = bounds.top <= top && bounds.bottom > top;
      setWide(media.matches);
      if (inside && !extra()) move(index());
    }
    onScroll();
    window.addEventListener("scroll", onScroll, { passive: true });
    window.addEventListener("resize", resize);
    const key = (event: KeyboardEvent) => {
      if (
        event.altKey ||
        event.metaKey ||
        event.ctrlKey ||
        event.shiftKey ||
        event.defaultPrevented ||
        (event.target instanceof Element &&
          event.target.closest("input,select,textarea,[contenteditable],dialog,.uw-details"))
      )
        return;
      if (event.key === "ArrowRight" || event.key === "ArrowLeft") {
        event.preventDefault();
        move(index() + (event.key === "ArrowRight" ? 1 : -1));
      }
    };
    window.addEventListener("keydown", key);
    return () => {
      cancelAnimationFrame(frame);
      window.removeEventListener("keydown", key);
      window.removeEventListener("scroll", onScroll);
      window.removeEventListener("resize", resize);
    };
  });
  function Narrative({ chapter }: { chapter: Chapter }) {
    return (
      <div class="uw-copy">
        <div class="uw-eyebrow">
          {year} Unwrapped {preview && " · Preview"}
          <Show when={scrolling()}> · {chapter.label}</Show>
        </div>
        <Show when={asOf && chapter === chapters[0]}>
          <p class="mb-3 text-sm font-semibold text-emerald-800">
            Year to date · Through <time datetime={story.cutoff}>{asOf}</time> · Updated daily
          </p>
        </Show>
        <Show when={chapter === chapters[0] || !scrolling()} fallback={<h2>{chapter.title}</h2>}>
          <h1>{chapter.title}</h1>
        </Show>
        <p class="uw-caption">{caption(chapter)}</p>
        <Show when={scrolling() && chapter === chapters[last]}>
          <Visual
            chart={{ kind: "rows", items: [chapter.image.headline, ...chapter.image.details] }}
            year={year}
            cutoff={story.cutoff}
          />
        </Show>
        <Show keyed when={chapter.publicRecords}>
          {(stats) => <PublicRecords stats={stats} />}
        </Show>
        <Show keyed when={chapter.personalRecords}>
          {(data) => (
            <PersonalRecords
              data={data}
              share={(row) => {
                const category = row.category === "TRACON" ? "APP/DEP" : row.category;
                setExtra({
                  label: "Session",
                  title: row.callsign,
                  caption:
                    "Your recorded session compared with other " +
                    category +
                    " sessions across vNAS.",
                  image: {
                    ...chapter.image,
                    headline: ["Session length", duration(row.seconds)],
                    details: [
                      ["Callsign", row.callsign],
                      ["Position type", category],
                      [
                        "vNAS rank",
                        "#" + count(row.network.rank) + " of " + count(row.network.groupSize),
                      ],
                    ],
                  },
                });
                section.scrollIntoView({ block: "start" });
                section.focus();
              }}
            />
          )}
        </Show>
        <Show keyed when={chapter.chart}>
          {(chart) => <Visual chart={chart} year={year} cutoff={story.cutoff} />}
        </Show>
        <Show keyed when={chapter.ironMic}>
          {(mic) => (
            <IronMicRecap
              {...mic}
              year={year}
              cutoff={story.cutoff}
              monthlyLinks={props.monthlyLinks}
            />
          )}
        </Show>
        <Show
          when={
            lead &&
            (chapter === chapters[last] ||
              chapter.label === "Coverage" ||
              chapter.label === "Check-in")
          }
        >
          <Rank item={lead!} personal={personal} />
        </Show>
        <div class="uw-links">
          <Show
            when={
              import.meta.env.VITE_PUBLIC_ONLY === "true" && chapter.link?.href.endsWith("/me")
                ? undefined
                : chapter.link
            }
          >
            {(link) => <a href={link().href}>{link().label} →</a>}
          </Show>
          <Show when={!personal && !preview && (!scrolling() || chapter === chapters[last])}>
            <CopyLink path={story.path} />
          </Show>
          <Show when={scrolling() && chapter === chapters[0] && last > 0}>
            <button class="uw-down" onClick={() => move(1)}>
              Scroll to explore ↓
            </button>
          </Show>
          <Show when={scrolling() && chapter === chapters[last] && last > 0}>
            <button onClick={() => move(0)}>Back to top ↑</button>
          </Show>
          <Show
            when={scrolling() ? chapter === chapters[0] && last > 0 : index() !== last || extra()}
          >
            <button onClick={() => move(last)}>Skip to summary</button>
          </Show>
        </div>
      </div>
    );
  }
  function Export(props: { chapter: Chapter }) {
    const { chapter } = props;
    return (
      <ShareCard card={chapter.image} suffix={chapter === chapters[last] ? "" : chapter.label} />
    );
  }
  let start: number[] | undefined;
  return (
    <>
      <section ref={section} tabindex={-1} class="uw-story" aria-label={`${year} Unwrapped story`}>
        <Show
          when={scrolling()}
          fallback={
            <>
              <nav aria-label="Story navigation" class="uw-nav">
                <button
                  class="uw-secondary"
                  disabled={!extra() && index() === 0}
                  onClick={() => move(extra() ? index() : index() - 1)}
                >
                  ← Back
                </button>
                <div class="uw-track">
                  <div aria-live="polite">
                    {extra()
                      ? "Comparison"
                      : `${index() + 1} / ${chapters.length} · ${current().label}`}
                  </div>
                  <div class="uw-steps">
                    <For each={chapters}>
                      {(chapter, i) => (
                        <button
                          aria-label={`Go to ${chapter.label}`}
                          aria-current={!extra() && index() === i() ? "step" : undefined}
                          class={index() >= i() ? "seen" : ""}
                          onClick={() => move(i())}
                        />
                      )}
                    </For>
                  </div>
                </div>
                <button class="uw-next" onClick={() => move(index() === last ? 0 : index() + 1)}>
                  {index() === last ? "Replay" : "Next →"}
                </button>
              </nav>
              <div
                class="uw-pane"
                onTouchStart={(e) => {
                  start =
                    e.touches.length === 1
                      ? [e.touches[0].clientX, e.touches[0].clientY]
                      : undefined;
                }}
                onTouchEnd={(e) => {
                  if (!start) return;
                  const dx = e.changedTouches[0].clientX - start[0];
                  const dy = e.changedTouches[0].clientY - start[1];
                  if (Math.abs(dx) > 65 && Math.abs(dx) > 2 * Math.abs(dy))
                    move(index() + (dx < 0 ? 1 : -1));
                  start = undefined;
                }}
              >
                <Show keyed when={current()}>
                  {(chapter) => (
                    <div class="uw-reveal">
                      <Narrative chapter={chapter} />
                      <Export chapter={chapter} />
                    </div>
                  )}
                </Show>
              </div>
            </>
          }
        >
          <Show when={last > 0}>
            <nav class="uw-jumps" aria-label="Story navigation">
              <For each={chapters}>
                {(chapter, i) => (
                  <button
                    aria-label={`Go to ${chapter.label}`}
                    aria-current={index() === i() ? "step" : undefined}
                    onClick={() => move(i())}
                  >
                    <span>{String(i() + 1).padStart(2, "0")}</span> {chapter.label}
                  </button>
                )}
              </For>
            </nav>
          </Show>
          <div class="uw-flow">
            <div class="uw-reading">
              <For each={chapters}>
                {(chapter, i) => (
                  <article
                    ref={(el) => {
                      articles[i()] = el;
                    }}
                    class="uw-chapter"
                    data-active={index() === i() ? "true" : undefined}
                  >
                    <Narrative chapter={chapter} />
                  </article>
                )}
              </For>
            </div>
            <aside class="uw-sticky" aria-label="Share the current section">
              <Show keyed when={current()}>
                {(chapter) => <Export chapter={chapter} />}
              </Show>
            </aside>
          </div>
        </Show>
      </section>
      <Show when={personal && !preview}>{props.children}</Show>
      <Show when={story.groups.length > 0}>
        <Comparisons
          story={story}
          select={(chapter) => {
            setExtra(chapter);
            section.scrollIntoView({ block: "start" });
            section.focus();
          }}
        />
      </Show>
      <details class="uw-details">
        <summary>Read the full recap</summary>
        <For each={chapters}>
          {(chapter) => (
            <article class="uw-transcript">
              <h2>{chapter.title}</h2>
              <p>{caption(chapter)}</p>
              <dl class="uw-rows">
                <For each={[chapter.image.headline, ...chapter.image.details]}>
                  {(metric) => (
                    <div>
                      <dt>{metric[0]}</dt>
                      <dd>{metric[1]}</dd>
                    </div>
                  )}
                </For>
              </dl>
            </article>
          )}
        </For>
      </details>
      <details class="uw-details">
        <summary>How we counted</summary>
        <p>
          We counted controlling sessions recorded by the Virtual NAS feed from January 1, {year} at
          00:00Z until {new Date(story.cutoff).toUTCString()}. Observers and ATIS connections are
          excluded. All dates use UTC.
        </p>
        <p>
          Controller time adds up each person’s time on position. Time staffed counts simultaneous
          shifts once. Center coverage measures the share of time with at least one _CTR position
          staffed. ARTCCs include visitors wherever they worked.
        </p>
      </details>
    </>
  );
}
