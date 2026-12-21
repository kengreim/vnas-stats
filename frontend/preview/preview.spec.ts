import { expect, test } from "@playwright/test";
import { readFileSync } from "node:fs";
import { site } from "./playwright.config";
import { duration, ironMicPeriodSeconds, uptime } from "../src/unwrapped/summary";
import { samples } from "./samples";
import type { Area, PublicReport } from "../src/unwrapped/summary";

const snapshot = readFileSync(new URL("./data/reports.json", import.meta.url), "utf8");
const { vnas, areas }: { vnas: PublicReport; areas: (PublicReport & Area)[] } =
  JSON.parse(snapshot);
const root = `/unwrapped/${vnas.report.year}`;
const headers = readFileSync(new URL("./dist/_headers", import.meta.url), "utf8");
const policy = headers.match(/Content-Security-Policy: (.+)/)![1];

test.beforeEach(async ({ page }) => {
  // Emulate Pages headers and reject all network access beyond built static files.
  await page.route("**/*", async (route) => {
    const request = route.request();
    const url = new URL(request.url());
    expect(url.origin).toBe(site);
    expect(request.method()).toBe("GET");
    if (request.resourceType() === "document") {
      const response = await route.fetch();
      return route.fulfill({
        response,
        headers: { ...response.headers(), "content-security-policy": policy },
      });
    }
    expect(url.pathname).toMatch(/^\/assets\//);
    await route.continue();
  });
});

test.afterEach(async ({ page }) => {
  expect(await page.pageErrors()).toEqual([]);
  expect(
    (await page.consoleMessages()).filter((m) => m.type() === "error").map((m) => m.text()),
  ).toEqual([]);
});

test("desktop share images stay in place from the first pixel of scrolling", async ({ page }) => {
  for (const viewport of [
    { width: 1280, height: 800 },
    { width: 3840, height: 2160 },
  ]) {
    await page.setViewportSize(viewport);
    for (const path of [root, root + "/artccs/ZOA", root + "/sample/active"]) {
      await page.goto(path);
      const image = page.locator(".uw-sticky img");
      await expect(image).toBeVisible();
      const positions = await image.evaluate(async (el) => {
        await document.fonts.ready;
        const tops = [];
        for (const y of [0, 1, 100, 0]) {
          window.scrollTo(0, y);
          await new Promise(requestAnimationFrame);
          tops.push(el.getBoundingClientRect().top);
        }
        return tops;
      });
      expect.soft(positions, path + " at " + viewport.width).toEqual(Array(4).fill(positions[0]));
    }
  }
});

test("the release contains aggregate reports only and navigates every ARTCC without an API", async ({
  page,
}) => {
  expect(snapshot).not.toMatch(
    /"(cid|reportId|firstAt|sessionStart|biggestCrew|token|user|email|controllerName)":/i,
  );
  expect(headers).toContain("noindex");
  expect(policy).toContain("connect-src 'none'");
  await page.goto("/");
  const recap = page.getByLabel("Recap", { exact: true });
  await expect(recap.locator("optgroup[label=ARTCCs] option")).toHaveCount(areas.length);
  const image = page.locator(".uw-export img");
  await expect(image).toHaveAttribute("alt", /^vNAS ·/);
  const picker = await recap.elementHandle();
  for (const area of areas) {
    await recap.selectOption("artccs/" + area.id);
    await expect(page).toHaveURL(site + root + "/artccs/" + area.id);
    if (area.stats.suppressed) await expect(image).toHaveCount(0);
    else await expect(image).toHaveAttribute("alt", new RegExp("^" + area.id + " ·"));
  }
  expect(await picker.evaluate((el) => el.isConnected)).toBe(true);
  await page.goBack();
  await expect(recap).toHaveValue("artccs/" + areas[areas.length - 2].id);
  await page.setViewportSize({ width: 320, height: 650 });
  await page.goto(root + "/artccs/ZOA");
  await expect(page.locator("header time")).toBeInViewport({ ratio: 1 });
  await page.setViewportSize({ width: 1280, height: 800 });
  await expect(image).toHaveAttribute("alt", /^ZOA ·/);
  await page.getByRole("button", { name: "Go to Summary" }).click();
  await expect(page.getByText("Hours per controller")).toBeInViewport();
});

test("mobile samples show fictional comparisons and support PNGs without sign-in", async ({
  page,
  context,
}) => {
  await page.setViewportSize({ width: 375, height: 812 });
  await context.grantPermissions(["clipboard-read", "clipboard-write"], { origin: site });
  await page.goto(root + "/sample/regular");
  const recap = page.getByLabel("Recap", { exact: true });
  await expect(recap).toHaveValue("sample/regular");
  for (const sample of samples) {
    await recap.selectOption("sample/" + sample.id);
    await expect(page.getByText("Simulated controller")).toBeVisible();
    await expect(page.locator(".uw-export img")).toHaveAttribute(
      "alt",
      new RegExp(
        `^Sample year · .*\\(preview\\)[\\s\\S]*Time on position — ${duration(sample.minutes * 60)}`,
      ),
    );
    await expect(page.getByText(/Sign in|Share my Unwrapped/)).toHaveCount(0);
    expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBe(375);
  }
  await expect(page.getByText("Thanks for taking a shift").first()).toBeVisible();
  await recap.selectOption("sample/visiting");
  await page.getByText("See all comparisons").click();
  await expect(page.getByLabel("Compare within").locator("option")).toHaveText([
    "vNAS",
    "ZOA",
    "ZSE",
    "ZLA",
  ]);
  await page.getByRole("button", { name: "Copy image" }).click();
  await expect(page.getByRole("status")).toContainText("Image copied");
  const download = page.waitForEvent("download");
  await page.getByRole("link", { name: "Save PNG" }).click();
  expect((await download).suggestedFilename()).toContain("sample-year");
});

test("public links stay in the preview and private routes don't exist", async ({ page }) => {
  await page.goto(root);
  await page.getByRole("link", { name: /Explore a sample controller/ }).click();
  await expect(page).toHaveURL(site + root + "/sample/regular");
  await page.getByRole("link", { name: /All of vNAS/ }).click();
  await expect(page).toHaveURL(site + root);
  for (const path of ["/me", "/share/invalid"]) {
    await page.goto(root + path);
    await expect(page.getByRole("heading", { name: /isn't available/ })).toBeVisible();
  }
});

test("records tables, position types and anonymous controllers", async ({ page }) => {
  await page.goto(root + "/artccs/ZOA");
  await page.getByRole("button", { name: "Go to Records" }).click();
  await expect(page.locator(".uw-export img")).toHaveAttribute("alt", /Longest callsign run/);
  await page.getByText("Staffing records", { exact: true }).click();
  await expect(page.getByText("Only ARTCC with Center online")).toBeVisible();
  const zoa = areas.find((a) => a.id === "ZOA")!.stats;
  if (zoa.suppressed || !zoa.coverage) throw Error("Missing ZOA coverage");
  const run = zoa.coverage.longest;
  await expect(page.getByText("Continuous staffing", { exact: true }).locator("..")).toContainText(
    duration(run.seconds) + " · " + run.controllerCount + " contributors",
  );
  await expect(page.getByText("Most contributors in one run")).toHaveCount(0);
  await expect(page.getByText(/Airport time includes Tower/)).toBeVisible();
  await page.getByText("Top 10 controllers by hours").click();
  const leaders = page.getByRole("table", { name: "Top controllers" });
  await expect(leaders.locator("tbody tr")).toHaveCount(10);
  await expect(leaders.getByRole("columnheader")).toHaveText(["Rank", "Hours", "Days", "Favorite"]);
  await expect(page.getByText("Continuous Center staffing")).toHaveCount(0);
  await expect(page.getByText("Longest Center run")).toBeVisible();
  await page.getByText("Longest sessions", { exact: true }).click();
  const group = page.getByRole("group", { name: "Position type", exact: true });
  const all = group.getByRole("button", { name: "All", exact: true });
  await expect(group.locator("button").first()).toHaveText("All");
  await expect(all).toHaveAttribute("aria-pressed", "true");
  const area = areas.find((a) => a.id === "ZOA")!;
  if (area.stats.suppressed || !area.stats.highlights) throw Error("Expected public records");
  const top = Object.values(area.stats.highlights.sessions)
    .flat()
    .sort((a, b) => b.seconds - a.seconds)
    .slice(0, 5);
  const results = page
    .getByRole("table", { name: "Longest recorded sessions" })
    .locator("tbody tr");
  await expect(results).toHaveText(
    top.map(
      (r) =>
        "#" +
        (top.findIndex((o) => o.seconds === r.seconds) + 1) +
        r.callsign +
        duration(r.seconds),
    ),
  );
  for (const key of ["DEL", "GND", "TWR", "APP/DEP", "CTR"]) {
    await page.getByRole("button", { name: key, exact: true }).click();
    const table = page.getByRole("table", { name: "Longest recorded sessions" });
    await expect(table.locator("tbody tr")).toHaveCount(5);
    await expect(table.locator("tbody tr").first()).toContainText(
      key === "APP/DEP" ? /_(APP|DEP)/ : "_" + key,
    );
  }
  await all.click();
  await expect(results.first()).toContainText(top[0].callsign);
});

test("compare ARTCC hours, network shares and local shares by type", async ({ page }) => {
  if (vnas.stats.suppressed || !vnas.stats.activity.categories)
    throw Error("Missing network totals");
  await page.goto(root);
  await page.getByRole("button", { name: "Go to ARTCCs" }).click();
  const group = page.getByRole("group", { name: "ARTCC position type" });
  const table = page.getByRole("region", { name: "ARTCC contributions" });
  const rows = table.locator("tbody tr");
  const zoa = vnas.artccs!.find((a) => a.id === "ZOA")!;
  for (const type of ["CTR", "TRACON", "TWR", "GND", "DEL"] as const) {
    await group.getByRole("button", { name: type, exact: true }).click();
    const seconds = zoa.categorySeconds![type]!;
    const total = vnas.stats.activity.categories[type]!.seconds;
    const row = rows.filter({ hasText: "ZOA" });
    await expect(row.locator("td:not(:first-child)")).toHaveText([
      duration(seconds),
      ((100 * seconds) / total).toFixed(2) + "%",
      ((100 * seconds) / zoa.totalSeconds!).toFixed(2) + "%",
    ]);
    const rank = page.getByLabel("Rank by");
    const original = await row.elementHandle();
    for (const order of ["hours", "mix"]) {
      await rank.selectOption(order);
      const score = (a: typeof zoa) =>
        (a.categorySeconds?.[type] ?? 0) / (order === "hours" ? 1 : a.totalSeconds!);
      const best = [...vnas.artccs!]
        .filter((a) => a.totalSeconds)
        .sort((a, b) => score(b) - score(a))[0];
      await expect(rows.first()).toContainText(best.id);
      expect(await original.evaluate((el) => el.isConnected)).toBe(true);
    }
    await rank.selectOption("hours");
  }
  await page.setViewportSize({ width: 320, height: 680 });
  await page.getByRole("button", { name: "Go to ARTCCs" }).click();
  await group.getByRole("button", { name: "TRACON" }).click();
  await expect(table.getByRole("columnheader")).toHaveCount(4);
  expect(await table.evaluate((el) => el.scrollWidth <= el.clientWidth)).toBe(true);
  await group.getByRole("button", { name: "All", exact: true }).click();
  await expect(table.getByRole("columnheader")).toHaveCount(3);
});

test("local labels respect daylight time without changing any calendar cell", async ({ page }) => {
  await page.goto(root);
  await page.getByRole("button", { name: "Go to Calendar" }).click();
  const cells = () =>
    page.locator(".uw-days span").evaluateAll((nodes) => nodes.map((n) => n.getAttribute("style")));
  const day = page.getByLabel("Inspect a day");
  await day.fill("2026-03-08");
  const before = await cells();
  const ticks = page.locator(".uw-ticks span");
  const bars = () =>
    page
      .locator(".uw-bars button span")
      .evaluateAll((elements) => elements.map((e) => e.getAttribute("style")));
  const initialBars = await bars();
  await expect(ticks).toHaveText(["00Z", "06Z", "12Z", "18Z", "23Z"]);
  const zone = page.getByLabel("Display time zone");
  await zone.selectOption("Pacific/Honolulu");
  await expect(ticks.first()).toHaveText("14 HST");
  await zone.selectOption("America/Los_Angeles");
  await expect(ticks.first()).toHaveText("16 PST 17 PDT");
  await expect(ticks.last()).toHaveText("15 PST 16 PDT");
  expect(await bars()).toEqual(initialBars);
  await expect(page.locator(".uw-zone-note").last()).toContainText(
    /Mar 7.*4:00 PM PST.*Mar 8.*5:00 PM PDT/,
  );
  expect(await cells()).toEqual(before);
  await expect(day).toHaveValue("2026-03-08");
  await page.getByRole("button", { name: /^00Z ·/ }).click();
  await expect(page.locator(".uw-zone-note").first()).toContainText(/4:00 PM PST.*5:00 PM PDT/);
  await page.reload();
  await expect(zone).toHaveValue("America/Los_Angeles");
  await page.getByRole("button", { name: "Go to Peak staffing" }).click();
  await expect(page.locator(".uw-chart figcaption").filter({ hasText: "Staffing" })).toContainText(
    /P[SD]T/,
  );
  await zone.selectOption("UTC");
  await expect(page.locator(".uw-zone-note")).toHaveCount(0);
});

test("sample sessions and image previews keep exact timestamps off the PNG", async ({ page }) => {
  await page.setViewportSize({ width: 375, height: 812 });
  await page.goto(root + "/sample/active");
  await page.getByRole("button", { name: "Go to Records" }).click();
  await page.getByText("Your longest sessions").click();
  await expect(page.locator(".uw-session")).toHaveCount(10);
  await page.getByLabel("Display time zone").selectOption("America/New_York");
  await expect(page.locator(".uw-session").first()).toContainText(/E[SD]T/);
  await page
    .getByRole("button", { name: /Preview image for/ })
    .first()
    .click();
  const image = page.locator(".uw-export img");
  await expect(image).toHaveAttribute("alt", /vNAS rank/);
  await expect(image).not.toHaveAttribute("alt", /E[SD]T|\d\d:\d\d|2026-/);
  await page.getByRole("button", { name: /Back/ }).click();
  await page.getByText("Your contribution by ARTCC").click();
  await expect(page.getByRole("table", { name: "Contribution by ARTCC" })).toContainText(/ZOA/);
});

test("Iron Mic uses elapsed UTC seconds through the cutoff, including leap days", () => {
  const day = 86400;
  const cutoff = "2028-03-02T12:00:00Z";
  expect(ironMicPeriodSeconds(2028, cutoff)).toBe(61.5 * day);
  expect(ironMicPeriodSeconds(2028, cutoff, 0)).toBe(31 * day);
  expect(ironMicPeriodSeconds(2028, cutoff, 1)).toBe(29 * day);
  expect(ironMicPeriodSeconds(2028, cutoff, 2)).toBe(1.5 * day);
  expect(ironMicPeriodSeconds(2028, "2029-01-01T00:00:00Z")).toBe(366 * day);
  expect(uptime(day, 1.5 * day)).toBe("66.7%");
  expect(uptime(0, 0)).toBe("—");
});

test("Iron Mic counts completed contests and keeps ARTCC results local", async ({ page }) => {
  if (vnas.stats.suppressed || !vnas.stats.ironMic) throw Error("Expected Iron Mic snapshot");
  const { months, annual, completedMonths, runnersUp } = vnas.stats.ironMic;
  const wins = months.slice(0, completedMonths).flat();
  await page.goto(root);
  await page.getByRole("button", { name: "Go to Iron Mic" }).click();
  await expect(page.locator(".uw-export img")).toHaveAttribute(
    "alt",
    new RegExp("Unique Iron Mic winners — " + new Set(wins.map((w) => w.callsign)).size + "\\b"),
  );
  const mic = page.getByRole("region", { name: "Iron Mic" });
  const { year, cutoff } = vnas.report;
  const elapsed = (Date.parse(cutoff) - Date.UTC(year, 0, 1)) / 1000;
  const expected = (seconds: number, i?: number) => {
    const period =
      i == null
        ? elapsed
        : ((i < completedMonths ? Date.UTC(year, i + 1, 1) : Date.parse(cutoff)) -
            Date.UTC(year, i, 1)) /
          1000;
    return ((100 * seconds) / period).toFixed(1) + "%";
  };
  const calendar = mic.locator(".uw-mic-calendar > li");
  await expect(calendar).toHaveCount(months.length);
  await expect(mic.locator(".uw-mic-open")).toHaveCount(months.length - completedMonths);
  for (const [i, rows] of months.entries()) {
    for (const row of rows) {
      const result = calendar.nth(i).locator("li").filter({ hasText: row.callsign });
      await expect(result).toContainText(duration(row.seconds));
      await expect(result.locator(".uw-uptime")).toHaveText(expected(row.seconds, i) + " uptime");
      if (row.artcc) await expect(result).toContainText(row.artcc);
    }
  }
  for (const row of annual) {
    const result = mic.locator(".uw-mic-annual li").filter({ hasText: row.callsign });
    await expect(result.locator(".uw-uptime")).toHaveText(expected(row.seconds) + " uptime");
  }
  await expect(mic).not.toContainText(/SJU_APP|Tied callsigns/);
  expect(runnersUp?.length).toBe(8);
  await expect(mic.locator(".uw-mic-podium li")).toHaveCount(12);
  await expect(calendar.locator("li")).toHaveCount(months.flat().length);
  for (const row of runnersUp!) {
    const result = mic.locator(".uw-mic-podium li").filter({ hasText: row.callsign });
    await expect(result).toContainText("#" + row.rank + " · " + row.artcc);
    await expect(result).toContainText(duration(row.seconds));
    await expect(result).toContainText(expected(row.seconds) + " uptime");
  }
  const best = Math.max(...annual.map((w) => w.seconds));
  expect(await page.locator(".uw-export img").getAttribute("alt")).toContain(expected(best));
  const before = await mic.locator(".uw-uptime").allTextContents();
  await page.getByLabel("Display time zone").selectOption("America/Los_Angeles");
  await expect(mic.locator(".uw-uptime")).toHaveText(before);
  await page.setViewportSize({ width: 320, height: 700 });
  await page.getByRole("button", { name: "Go to Iron Mic" }).click();
  await expect(mic).toBeVisible();
  expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBe(320);
  await page.setViewportSize({ width: 1280, height: 800 });
  for (const id of ["ZLA", "ZOA", "ZAB", "ZTL"]) {
    const local = wins.filter((w) => w.artcc === id);
    await page.getByLabel("Recap", { exact: true }).selectOption("artccs/" + id);
    await page.getByRole("button", { name: "Go to Summary" }).click();
    await expect(mic).toContainText("Iron Mic · " + local.length + " monthly");
    await expect(mic.locator(".uw-mic-podium")).toHaveCount(0);
    const localUptime = [
      ...annual.filter((w) => w.artcc === id).map((w) => expected(w.seconds)),
      ...months.flatMap((rows, i) =>
        rows.filter((w) => w.artcc === id).map((w) => expected(w.seconds, i)),
      ),
    ].map((value) => value + " uptime");
    expect((await mic.locator(".uw-uptime").allTextContents()).sort()).toEqual(localUptime.sort());
    const winners = mic.locator(".uw-mic-calendar > li:not(.uw-mic-open) strong");
    await expect(winners).toHaveCount(local.length);
    expect((await winners.allTextContents()).sort()).toEqual(local.map((w) => w.callsign).sort());
  }
});

test("position and rating counts reflect each scope's peak", async ({ page }) => {
  await page.goto(root);
  await expect(page.locator(".uw-chapter").first()).toContainText(
    "At least one Center position was staffed",
  );
  for (const data of [vnas, areas.find((a) => a.id === "ZOA")!]) {
    if (data.id) await page.getByLabel("Recap", { exact: true }).selectOption("artccs/" + data.id);
    const stats = data.stats;
    if (stats.suppressed || !stats.peakBreakdown) throw Error("Missing peak counts");
    await page.getByRole("button", { name: "Go to Peak staffing" }).click();
    const peak = page.locator(".uw-peak");
    await expect(peak).toContainText("APP/DEP" + stats.peakBreakdown.byPosition.TRACON);
    for (const [name, values] of [
      ["Position", stats.peakBreakdown.byPosition],
      ["Rating", stats.peakBreakdown.byRating],
    ] as const) {
      await peak.getByRole("button", { name }).click();
      const counts = await peak.locator("dd b").allTextContents();
      expect(counts.map(Number).sort()).toEqual(Object.values(values).sort());
      expect(counts.reduce((sum, c) => sum + Number(c), 0)).toBe(stats.peak.count);
    }
  }
});
