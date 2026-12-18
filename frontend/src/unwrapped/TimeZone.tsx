import { createSignal, For } from "solid-js";

const zones = [
  ["UTC", "UTC", "UTC"],
  ["local", "Local", "Browser time"],
  ["America/New_York", "ET", "Eastern"],
  ["America/Chicago", "CT", "Central"],
  ["America/Denver", "MT", "Mountain"],
  ["America/Los_Angeles", "PT", "Pacific"],
  ["America/Anchorage", "AK", "Alaska"],
  ["Pacific/Honolulu", "HI", "Hawaii"],
];
const key = "unwrapped.timeZone";
function initial() {
  try {
    const saved = localStorage.getItem(key);
    if (saved && zones.some(([id]) => id === saved)) return saved;
  } catch {
    /* Storage can be disabled. */
  }
  return "UTC";
}
const [zone, setZone] = createSignal(initial());
export const utc = () => zone() === "UTC";
const displayZone = () => (zone() === "local" ? undefined : zone());
const formatter = (date: boolean, compact = false) =>
  new Intl.DateTimeFormat("en-US", {
    timeZone: displayZone(),
    ...(date && { month: "short", day: "numeric" }),
    hour: compact ? "2-digit" : "numeric",
    hourCycle: compact ? "h23" : "h12",
    minute: "2-digit",
    timeZoneName: "short",
  });

export function instant(at: string, date = true) {
  const d = new Date(at);
  if (!utc()) return formatter(date).format(d);
  const prefix = date
    ? d.toLocaleDateString("en-US", { month: "short", day: "numeric", timeZone: "UTC" }) + " · "
    : "";
  return prefix + d.toISOString().slice(11, 16) + "Z";
}

export function timeOnDate(at: string) {
  const date = new Date(at).toLocaleDateString("en-US", {
    month: "short",
    day: "numeric",
    timeZone: displayZone(),
  });
  return instant(at, false) + " on " + date;
}

export function dayRange(date: string, cutoff: string) {
  const start = Date.parse(date + "T00:00:00Z");
  return (
    instant(date) +
    " – " +
    instant(new Date(Math.min(start + 86400000, Date.parse(cutoff))).toISOString())
  );
}

// The annual bar has no single date. Show each wall-clock equivalent
// observed for this UTC hour, without rotating or recomputing the buckets.
export function hourEquivalents(hour: number, year: number, cutoff: string, compact = false) {
  const fmt = formatter(false, compact);
  const labels = new Set<string>();
  const end = Date.parse(cutoff);
  for (let t = Date.UTC(year, 0, 1, hour); t < end; t += 86400000) labels.add(fmt.format(t));
  if (!labels.size) return "—";
  if (!compact) return [...labels].join(" / ");
  // Preserve minutes for half-hour and quarter-hour offsets. Numeric
  // zone names are expanded in the selected bar's readout.
  return [...labels]
    .map((label) => label.replace(/:00 /, " ").replace(/ GMT[+-].*$/, ""))
    .join("\n");
}

export function ZonePicker() {
  return (
    <select
      aria-label="Display time zone"
      title="Display time zone. Days and hours are grouped in UTC."
      class="uw-zone cursor-pointer rounded-lg border border-slate-300 bg-white py-2 text-sm font-semibold"
      value={zone()}
      onChange={(event) => {
        const selected = event.currentTarget.value;
        setZone(selected);
        try {
          localStorage.setItem(key, selected);
        } catch {
          /* Use this tab only. */
        }
      }}
    >
      <For each={zones}>
        {([id, label, name]) => (
          <option value={id} title={name}>
            {label}
          </option>
        )}
      </For>
    </select>
  );
}
