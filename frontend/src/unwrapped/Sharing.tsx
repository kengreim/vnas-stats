import { useParams } from "@solidjs/router";
import { createEffect, createMemo, createSignal, For, onSettled, Show } from "solid-js";
import { apiUrl } from "../api";
import { useAuth } from "../auth/AuthProvider";
import { makeSelectionPoster, supportsPngCopy } from "./poster";
import { duration, count, yearToDate, type Metric } from "./summary";
import "./story.css";

const labels = {
  totalSeconds: "Time on position",
  activeDays: "Active days",
  positionCount: "Positions",
  topCallsigns: "Top callsigns",
  longestActiveDayStreak: "Longest day streak",
  longestSessionSeconds: "Longest session",
  coworkerCount: "Coworkers",
  artccPeaksWitnessed: "ARTCC peaks witnessed",
  presentAtNetworkPeak: "On at the vNAS peak",
  biggestCrew: "Peak staffing during my shift and ARTCC",
  timePercentile: "Time percentile",
  activeDaysPercentile: "Active days percentile",
  positionCountPercentile: "Positions percentile",
};
type Field = keyof typeof labels;
const keys = Object.keys(labels) as Field[];
type SharingProps = { year: number; hasReport: boolean };
type Link = { id: string; active: boolean; fields: Field[]; expiresAt: string | null };
type Shared = {
  year: number;
  cutoff: string;
  stats: Partial<Record<Exclude<Field, "topCallsigns" | "biggestCrew">, number | boolean>> & {
    topCallsigns?: { callsign: string; seconds: number }[];
    biggestCrew?: { count: number; artccId: string; matchedArtccPeak: boolean };
  };
};

function formatted(s: Shared["stats"], field: Field, separator = ", ") {
  if (field === "topCallsigns")
    return (
      s.topCallsigns?.map((c) => c.callsign + " · " + duration(c.seconds)).join(separator) ||
      undefined
    );
  if (field === "biggestCrew")
    return (
      s.biggestCrew &&
      count(s.biggestCrew.count) +
        " at " +
        s.biggestCrew.artccId +
        (s.biggestCrew.matchedArtccPeak ? " · ARTCC peak" : "")
    );
  const value = s[field];
  if (typeof value === "boolean") return value ? "Yes" : "No";
  if (typeof value !== "number") return;
  if (field.endsWith("Seconds")) return duration(value);
  if (field.endsWith("Percentile")) return count(value) + "% of others below";
  return count(value);
}

const percentileNote =
  "Compared with other vNAS controllers who worked\nat least one hour. Ties count equally.";

function availableFields(data: Shared) {
  return keys.filter((key) => formatted(data.stats, key) != null);
}

// The public page receives only published fields. The editor receives all
// available fields once and passes just the selection to the same renderer.
function createSelectionImage(data: () => Shared | undefined, fields: () => Field[], delay = 0) {
  const selection = createMemo(() => {
    const report = data();
    const selected = fields();
    if (!report || !selected.length) return null;
    const metrics: Metric[] = selected.map((key) => [
      labels[key],
      formatted(report.stats, key, "\n")!,
    ]);
    const note = selected.some((key) => key.endsWith("Percentile")) ? percentileNote : undefined;
    const asOf = yearToDate(report.year, report.cutoff);
    const alt = [
      `My year · vNAS Unwrapped ${report.year}`,
      asOf && `Through ${asOf}`,
      ...metrics.map(([label, value]) => `${label} — ${value}`),
      note,
    ]
      .filter(Boolean)
      .join("\n");
    return { year: report.year, asOf, metrics, note, alt };
  });
  type Image = { blob: Blob; url: string; alt: string };
  const [result, setResult] = createSignal<{
    input: ReturnType<typeof selection>;
    image: Image | null;
  }>();
  createEffect(selection, (input) => {
    if (!input) return;
    let disposed = false;
    let url: string | undefined;
    const timer = window.setTimeout(async () => {
      try {
        const blob = await makeSelectionPoster(input.year, input.asOf, input.metrics, input.note);
        if (disposed) return;
        url = URL.createObjectURL(blob);
        setResult({ input, image: { blob, url, alt: input.alt } });
      } catch {
        if (!disposed) setResult({ input, image: null });
      }
    }, delay);
    return () => {
      disposed = true;
      window.clearTimeout(timer);
      if (url) URL.revokeObjectURL(url);
    };
  });
  // Invalidate the previous PNG immediately, even before the effect runs.
  return () => (result()?.input === selection() ? result()?.image : undefined);
}

function Projection(props: { data: Shared }) {
  const fields = createMemo(() => availableFields(props.data));
  const image = createSelectionImage(() => props.data, fields);
  return (
    <article class="uw-projection">
      <Show when={image()}>
        {(png) => <img src={png().url} alt={png().alt} class="uw-recipient-png" />}
      </Show>
      <div>
        <div class="uw-eyebrow">vNAS Unwrapped · {props.data.year}</div>
        <h1>My year on position</h1>
        <Show when={yearToDate(props.data.year, props.data.cutoff)}>
          {(asOf) => <p>Year to date · Through {asOf()}</p>}
        </Show>
        <dl class="uw-rows">
          <For each={fields()} fallback={<p>No selected stats are available for this edition.</p>}>
            {(k) => (
              <div>
                <dt>{labels[k]}</dt>
                <dd>{formatted(props.data.stats, k)}</dd>
              </div>
            )}
          </For>
        </dl>
        <Show when={fields().some((f) => f.endsWith("Percentile"))}>
          <p>{percentileNote}</p>
        </Show>
      </div>
    </article>
  );
}

export function SharedPage() {
  const params = useParams<{ year: string; token: string }>();
  const [data, setData] = createSignal<Shared | null>();
  const [failed, setFailed] = createSignal(false);
  onSettled(() => {
    const ctrl = new AbortController();
    const robots = document.createElement("meta");
    robots.name = "robots";
    robots.content = "noindex,nofollow";
    document.head.append(robots);
    async function load() {
      if (!/^\d{4}$/.test(params.year) || !/^[a-zA-Z0-9_-]{43}$/.test(params.token)) {
        setData(null);
        return;
      }
      try {
        const response = await fetch(apiUrl(`/v1/unwrapped/${params.year}/share/${params.token}`), {
          credentials: "omit",
          cache: "no-store",
          referrerPolicy: "no-referrer",
          signal: ctrl.signal,
          redirect: "error",
        });
        if (response.status === 404) {
          setData(null);
          return;
        }
        if (!response.ok) throw new Error();
        setData(await response.json());
      } catch {
        if (!ctrl.signal.aborted) setFailed(true);
      }
    }
    void load();
    const restore = (event: PageTransitionEvent) => {
      if (!event.persisted) return;
      setData(undefined);
      setFailed(false);
      void load();
    };
    window.addEventListener("pageshow", restore);
    return () => {
      window.removeEventListener("pageshow", restore);
      ctrl.abort();
      robots.remove();
    };
  });
  return (
    <main class="uw-shared">
      {/* Leave this anonymous document on navigation so the app starts its session check. */}
      <a href="/" target="_self" rel="noreferrer">
        <img src="/images/logo.png" alt="vNAS Stats" width="162" />
      </a>
      <Show
        when={!failed()}
        fallback={
          <p>
            Couldn’t load this recap.{" "}
            <button class="uw-link" onClick={() => location.reload()}>
              Try again
            </button>
          </p>
        }
      >
        <Show
          when={data()}
          fallback={
            <p>{data() === null ? "This shared recap is unavailable." : "Loading recap…"}</p>
          }
        >
          {(value) => <Projection data={value()} />}
        </Show>
      </Show>
      <a class="uw-link" href="/unwrapped" target="_self" rel="noreferrer">
        Explore vNAS Unwrapped →
      </a>
    </main>
  );
}

export function LinkManager(props: SharingProps) {
  const [open, setOpen] = createSignal(false);
  let dialog!: HTMLDialogElement;
  return (
    <>
      <button
        type="button"
        class="uw-share-button"
        aria-label="Share my Unwrapped"
        aria-haspopup="dialog"
        onClick={() => {
          setOpen(true);
          dialog.showModal();
        }}
      >
        <svg
          aria-hidden="true"
          viewBox="0 0 24 24"
          fill="none"
          stroke="currentColor"
          stroke-width="2"
          stroke-linecap="round"
        >
          <circle cx="18" cy="5" r="3" />
          <circle cx="6" cy="12" r="3" />
          <circle cx="18" cy="19" r="3" />
          <path d="M8.6 10.5 15.4 6.5M8.6 13.5l6.8 4" />
        </svg>
        <span>
          Share<span class="uw-share-long"> my Unwrapped</span>
        </span>
      </button>
      <dialog
        ref={dialog}
        class="uw-share-dialog uw-details"
        aria-labelledby="uw-share-title"
        onClose={() => setOpen(false)}
      >
        <div class="uw-share-heading">
          <div>
            <div class="uw-eyebrow">{props.year} Unwrapped</div>
            <h2 id="uw-share-title">Share my Unwrapped</h2>
          </div>
          <button type="button" aria-label="Close link settings" onClick={() => dialog.close()}>
            ×
          </button>
        </div>
        <Show when={open()}>
          <Editor year={props.year} hasReport={props.hasReport} />
        </Show>
      </dialog>
    </>
  );
}

function Editor(props: SharingProps) {
  const auth = useAuth();
  const base = `/v1/unwrapped/${props.year}/me/shares` as const;
  const [active, setActive] = createSignal<Link | null>();
  const [fields, setFields] = createSignal<Field[]>([]);
  const [report, setReport] = createSignal<Shared>();
  const available = createMemo(() => {
    const data = report();
    return data ? availableFields(data) : [];
  });
  const allSelected = () => fields().length === available().length;
  const [expanded, setExpanded] = createSignal(false);
  const [zoom, setZoom] = createSignal(false);
  const image = createSelectionImage(report, fields, 100);
  const [loadFailed, setLoadFailed] = createSignal(false);
  const [url, setUrl] = createSignal("");
  const [message, setMessage] = createSignal("");
  const [busy, setBusy] = createSignal(false);
  const [disabled, setDisabled] = createSignal(false);
  const canCopy = supportsPngCopy();
  const filename = `vnas-unwrapped-${props.year}-my-year.png`;
  const ctrl = new AbortController();
  const [expiry, setExpiry] = createSignal("0");

  async function request<T>(path: `/v1/${string}`, method: string, body?: unknown): Promise<T> {
    const response = await auth.privateRequest(path, {
      signal: ctrl.signal,
      method,
      ...(body
        ? { headers: { "Content-Type": "application/json" }, body: JSON.stringify(body) }
        : {}),
    });
    if (response.status === 409 || (method !== "GET" && response.status === 404))
      throw new Error("This link or report has changed. Close and reopen link settings.");
    if (method === "GET" && response.status === 404) {
      setDisabled(true);
      throw new Error("Public links are disabled. You can still copy or save your image.");
    }
    if (!response.ok)
      throw new Error("Couldn’t update link settings. Check your connection and try again.");
    return response.status === 204 ? (undefined as T) : response.json();
  }
  async function run(work: () => Promise<void>) {
    if (busy()) return;
    setBusy(true);
    setMessage("");
    try {
      await work();
    } catch (error) {
      if (!ctrl.signal.aborted)
        setMessage(
          error instanceof Error && error.constructor === Error
            ? error.message
            : "Couldn’t reach the sharing service. Please try again.",
        );
    } finally {
      setBusy(false);
    }
  }
  function refresh() {
    return run(async () => {
      const list = await request<Link[]>(base, "GET");
      const link = list.find((item) => item.active) ?? null;
      setActive(link);
      if (!props.hasReport) return;
      setLoadFailed(false);
      try {
        const data = await request<Shared>(`${base}/preview`, "POST", { fields: keys });
        const choices = availableFields(data);
        setReport(data);
        setFields(link ? choices.filter((key) => link.fields.includes(key)) : choices);
      } catch (error) {
        setLoadFailed(true);
        throw error;
      }
    });
  }
  onSettled(() => {
    void refresh();
    return () => ctrl.abort();
  });
  function selectFields(selected: Field[]) {
    setMessage("");
    setZoom(false);
    setFields(available().filter((key) => selected.includes(key)));
  }
  function copyImage() {
    const png = image();
    if (!png) return;
    return run(async () => {
      try {
        await navigator.clipboard.write([new ClipboardItem({ "image/png": png.blob })]);
        setMessage("PNG copied. Paste it into Discord or another chat.");
      } catch {
        setMessage("Couldn’t copy the image. Save the PNG and attach it instead.");
      }
    });
  }
  function changed(link: Link) {
    return (
      fields().length !== link.fields.length || fields().some((key) => !link.fields.includes(key))
    );
  }
  function issue() {
    const old = active();
    if (
      !image() ||
      (old &&
        !window.confirm("Replace the active link? Its current URL will stop working immediately."))
    )
      return;
    return run(async () => {
      const days = Number(expiry());
      const result = await request<{ link: Link; url: string }>(base, "POST", {
        fields: fields(),
        replaceId: old?.id,
        expiresAt: days ? new Date(Date.now() + days * 86400000).toISOString() : null,
      });
      setActive(result.link);
      setUrl(result.url);
      setMessage("Link created. Copy the URL before leaving these settings.");
    });
  }
  function edit(link: Link) {
    if (!image()) return;
    return run(async () => {
      setActive(await request<Link>(`${base}/${link.id}`, "PATCH", { fields: fields() }));
      setMessage("Updated the fields on the existing link.");
    });
  }
  function revoke(link: Link) {
    if (
      !window.confirm(
        "Revoke the link? This stops future visits. Saved images and copies will remain.",
      )
    )
      return;
    return run(async () => {
      await request(`${base}/${link.id}`, "DELETE");
      setUrl("");
      setActive(null);
      setMessage("Link revoked.");
    });
  }
  return (
    <div class="uw-editor">
      <Show when={report() && available().length}>
        <div class="uw-share-layout">
          <div class="uw-choices">
            <button
              class="uw-choose-toggle"
              type="button"
              aria-controls="uw-fields"
              aria-expanded={expanded() ? "true" : "false"}
              onClick={() => setExpanded(!expanded())}
            >
              <span>
                Choose stats · {fields().length} of {available().length}
              </span>
              <span>{expanded() ? "Done ↑" : "Edit ↓"}</span>
            </button>
            <fieldset id="uw-fields" data-expanded={expanded() ? "yes" : "no"} disabled={busy()}>
              <legend class="w-full">
                <span class="flex flex-wrap items-center justify-between gap-x-2">
                  Choose what to share
                  <button
                    type="button"
                    class="uw-link min-h-10"
                    disabled={busy()}
                    onClick={() => selectFields(allSelected() ? [] : available())}
                  >
                    {allSelected() ? "Deselect all" : "Select all"}
                  </button>
                </span>
              </legend>
              <For each={available()}>
                {(key) => (
                  <label>
                    <input
                      type="checkbox"
                      checked={fields().includes(key)}
                      onChange={(e) =>
                        selectFields(
                          e.currentTarget.checked
                            ? [...fields(), key]
                            : fields().filter((k) => k !== key),
                        )
                      }
                    />
                    {labels[key]}
                  </label>
                )}
              </For>
            </fieldset>
          </div>
          <div class="uw-image-panel">
            <div class="uw-preview-frame" data-zoom={zoom() ? "yes" : "no"}>
              <Show
                when={image()}
                fallback={
                  <p>
                    {!fields().length
                      ? "Select a stat to preview your PNG."
                      : image() === null
                        ? "Couldn’t render the PNG. Try changing your selection."
                        : "Preparing PNG…"}
                  </p>
                }
              >
                {(png) => (
                  <button
                    type="button"
                    aria-label={zoom() ? "Fit preview" : "Enlarge preview"}
                    onClick={() => setZoom(!zoom())}
                  >
                    <img src={png().url} alt={png().alt} />
                    <svg
                      aria-hidden="true"
                      viewBox="0 0 24 24"
                      fill="none"
                      stroke="currentColor"
                      stroke-width="2"
                    >
                      <circle cx="10" cy="10" r="7" />
                      <path d="M15 15l6 6M6 10h8" />
                      <Show when={!zoom()}>
                        <path d="M10 6v8" />
                      </Show>
                    </svg>
                  </button>
                )}
              </Show>
            </div>
            <div class="uw-share-actions">
              <Show when={canCopy}>
                <button class="uw-next" disabled={busy() || !image()} onClick={copyImage}>
                  Copy PNG
                </button>
              </Show>
              <Show
                when={image()}
                fallback={
                  <button disabled class="uw-secondary">
                    Save PNG
                  </button>
                }
              >
                {(png) => (
                  <a class="uw-secondary" href={png().url} download={filename}>
                    Save PNG
                  </a>
                )}
              </Show>
            </div>
          </div>
        </div>
        <p class="uw-privacy">
          Your name, CID and exact shift times stay private. Saving a PNG doesn’t publish a link.
        </p>
      </Show>
      <Show when={!busy() && !disabled() && (active() === undefined || loadFailed())}>
        <button class="uw-secondary" onClick={refresh}>
          Try again
        </button>
      </Show>
      <Show when={active() !== undefined}>
        <Show when={!props.hasReport || (report() && !available().length)}>
          <p>No stats are available to share this year.</p>
        </Show>
        <Show when={active() || available().length}>
          <section class="uw-link-settings" aria-label="Public link">
            <div class="flex flex-wrap items-center justify-between gap-2">
              <h3>{active() ? "Active public link" : "Share a public link"}</h3>
              <Show when={active()}>
                {(link) => (
                  <button
                    class="uw-link uw-revoke"
                    disabled={busy()}
                    onClick={() => revoke(link())}
                  >
                    Revoke link
                  </button>
                )}
              </Show>
            </div>
            <Show
              when={active()}
              fallback={
                <p>
                  Anyone with the link can see your selected stats. They update with each published
                  report.
                </p>
              }
            >
              {(link) => (
                <>
                  <p>
                    {link().expiresAt
                      ? "Expires " + new Date(link().expiresAt!).toLocaleDateString()
                      : "No expiry"}{" "}
                    · Updates with each published report.
                  </p>
                  <Show when={report() && changed(link())}>
                    <div class="uw-unsaved">
                      <span>Your selection differs from the public link.</span>
                      <button
                        class="uw-next"
                        disabled={busy() || !image()}
                        onClick={() => edit(link())}
                      >
                        Update existing link
                      </button>
                    </div>
                  </Show>
                  <Show
                    keyed
                    when={url()}
                    fallback={
                      <p>The URL is shown only when created. Replace it if you’ve lost it.</p>
                    }
                  >
                    <div class="uw-url">
                      <input
                        aria-label="Share URL"
                        readonly
                        value={url()}
                        ref={(input) => requestAnimationFrame(() => input.focus())}
                        onFocus={(e) => e.currentTarget.select()}
                      />
                      <button
                        class="uw-secondary"
                        onClick={async () => {
                          try {
                            await navigator.clipboard.writeText(url());
                            setMessage("Link copied.");
                          } catch {
                            setMessage("Select the URL and copy it manually.");
                          }
                        }}
                      >
                        Copy share link
                      </button>
                    </div>
                  </Show>
                  <details>
                    <summary>Shared stats ({link().fields.length})</summary>
                    <p>
                      {link()
                        .fields.map((k) => labels[k])
                        .join(", ")}
                    </p>
                  </details>
                </>
              )}
            </Show>
            <Show when={available().length}>
              <div class="uw-issue">
                <label>
                  {active() ? "Replacement expiry" : "Link expiry"}{" "}
                  <select
                    disabled={busy()}
                    onChange={(e) => setExpiry(e.currentTarget.value)}
                    value={expiry()}
                  >
                    <option value="0">No expiry</option>
                    <option value="7">7 days</option>
                    <option value="30">30 days</option>
                    <option value="365">365 days</option>
                  </select>
                </label>
                <button
                  class={active() ? "uw-secondary" : "uw-next"}
                  disabled={busy() || !image()}
                  onClick={issue}
                >
                  {active() ? "Replace link" : "Create public link"}
                </button>
              </div>
            </Show>
          </section>
        </Show>
      </Show>
      <p role="status">{busy() ? "Working…" : message()}</p>
    </div>
  );
}
