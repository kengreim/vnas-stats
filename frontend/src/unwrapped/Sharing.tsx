import { useParams } from "@solidjs/router";
import { createSignal, For, onSettled, Show } from "solid-js";
import { apiUrl } from "../api";
import { useAuth } from "../auth/AuthProvider";
import { duration, count, yearToDate } from "./summary";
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
type Link = { id: string; active: boolean; fields: Field[]; expiresAt: string | null };
type Shared = {
  year: number;
  cutoff: string;
  stats: Partial<Record<Exclude<Field, "topCallsigns" | "biggestCrew">, number | boolean>> & {
    topCallsigns?: { callsign: string; seconds: number }[];
    biggestCrew?: { count: number; artccId: string; matchedArtccPeak: boolean };
  };
};

function formatted(s: Shared["stats"], field: Field) {
  if (field === "topCallsigns")
    return s.topCallsigns?.map((c) => c.callsign + " · " + duration(c.seconds)).join(", ");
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

// Owner preview and anonymous recipients use the same server-filtered projection.
function Projection(props: { data: Shared }) {
  const fields = () => keys.filter((k) => formatted(props.data.stats, k) != null);
  return (
    <article class="uw-projection">
      <div class="uw-eyebrow">vNAS Unwrapped · {props.data.year}</div>
      <Show when={yearToDate(props.data.year, props.data.cutoff)}>
        {(asOf) => <p class="mb-3">Year to date · Through {asOf()}</p>}
      </Show>
      <h2>My year on position</h2>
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
        <p>
          Compared with other vNAS controllers who worked at least one hour. Ties count equally.
        </p>
      </Show>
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

export function LinkManager(props: { year: number }) {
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
            <h2 id="uw-share-title">Share a public link</h2>
          </div>
          <button type="button" aria-label="Close link settings" onClick={() => dialog.close()}>
            ×
          </button>
        </div>
        <Show when={open()}>
          <Editor year={props.year} />
        </Show>
      </dialog>
    </>
  );
}

function Editor(props: { year: number }) {
  const auth = useAuth();
  const base = `/v1/unwrapped/${props.year}/me/shares` as const;
  const [active, setActive] = createSignal<Link | null>();
  const [fields, setFields] = createSignal<Field[]>(["totalSeconds", "activeDays"]);
  const [preview, setPreview] = createSignal<Shared | null>(null);
  const [url, setUrl] = createSignal("");
  const [message, setMessage] = createSignal("");
  const [busy, setBusy] = createSignal(false);
  const [disabled, setDisabled] = createSignal(false);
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
      if (link) setFields(link.fields);
    });
  }
  onSettled(() => {
    void refresh();
    return () => ctrl.abort();
  });
  function toggle(field: Field, checked: boolean) {
    setPreview(null);
    setMessage("");
    setFields((old) => (checked ? [...old, field] : old.filter((k) => k !== field)));
  }
  function inspect() {
    return run(async () => {
      setPreview(null);
      const data = await request<Shared>(`${base}/preview`, "POST", { fields: fields() });
      if (fields().some((key) => formatted(data.stats, key) == null)) {
        const missing = fields()
          .filter((key) => formatted(data.stats, key) == null)
          .map((k) => labels[k])
          .join(", ");
        setMessage(`Unavailable this year. Deselect ${missing} to continue.`);
        return;
      }
      setPreview(data);
    });
  }
  function issue() {
    const old = active();
    if (
      !preview() ||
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
      setPreview(null);
      setMessage("Link created. Copy the URL before leaving these settings.");
    });
  }
  function edit(link: Link) {
    if (!preview()) return;
    return run(async () => {
      setActive(await request<Link>(`${base}/${link.id}`, "PATCH", { fields: fields() }));
      setPreview(null);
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
      setPreview(null);
      setMessage("Link revoked.");
    });
  }
  return (
    <div class="uw-editor">
      <p>
        Choose your stats and preview them before sharing. Anyone with the link can see and forward
        your selection. It updates with each published report for {props.year}. Your name, CID and
        exact shift times stay private.
      </p>
      <Show
        when={active() !== undefined}
        fallback={
          <Show when={!busy() && !disabled()}>
            <button class="uw-secondary" onClick={refresh}>
              Try again
            </button>
          </Show>
        }
      >
        <Show when={active()}>
          {(link) => (
            <div class="uw-active">
              <strong>
                Active link ·{" "}
                {link().expiresAt
                  ? "Expires " + new Date(link().expiresAt!).toLocaleDateString()
                  : "No expiry"}
              </strong>
              <p>
                Visible fields ·{" "}
                {link()
                  .fields.map((k) => labels[k])
                  .join(", ")}
              </p>
              <Show
                when={url()}
                fallback={<p>The URL is shown only when created. Replace it if you’ve lost it.</p>}
              >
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
              </Show>
              <button class="uw-link text-red-800" disabled={busy()} onClick={() => revoke(link())}>
                Revoke link
              </button>
            </div>
          )}
        </Show>
        <fieldset disabled={busy()}>
          <legend>Choose what to share</legend>
          <For each={keys}>
            {(key) => (
              <label>
                <input
                  type="checkbox"
                  checked={fields().includes(key)}
                  onChange={(e) => toggle(key, e.currentTarget.checked)}
                />
                {labels[key]}
              </label>
            )}
          </For>
        </fieldset>
        <button class="uw-secondary" disabled={busy() || !fields().length} onClick={inspect}>
          Preview shared recap
        </button>
        <Show when={preview()}>
          {(data) => (
            <>
              <div
                class="uw-link-preview"
                tabindex={-1}
                ref={(el) => requestAnimationFrame(() => el.focus())}
              >
                <Projection data={data()} />
              </div>
              <Show when={active()}>
                {(link) => (
                  <button class="uw-next" disabled={busy()} onClick={() => edit(link())}>
                    Update existing link
                  </button>
                )}
              </Show>
              <div class="uw-issue">
                <label>
                  {active() ? "Replacement expiry" : "Link expiry"}{" "}
                  <select onChange={(e) => setExpiry(e.currentTarget.value)} value={expiry()}>
                    <option value="0">No expiry</option>
                    <option value="7">7 days</option>
                    <option value="30">30 days</option>
                    <option value="365">365 days</option>
                  </select>
                </label>
                <button class="uw-next" disabled={busy()} onClick={issue}>
                  {active() ? "Replace link" : "Create public link"}
                </button>
              </div>
            </>
          )}
        </Show>
      </Show>
      <p role="status">{busy() ? "Working…" : message()}</p>
    </div>
  );
}
