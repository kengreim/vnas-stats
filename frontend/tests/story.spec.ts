import { test, expect, type Page } from "@playwright/test";
import { api, site } from "../playwright.config";
import { payload, report } from "./edition";

const db = !!process.env.VNAS_PLAYWRIGHT_PG_PORT;
const area = { id: "ZOA", name: "Oakland" };
const base = api + "/v1/unwrapped";
const headers = { "access-control-allow-origin": site, "access-control-allow-credentials": "true" };
const login = async (page: Page) => {
  await page.goto("/unwrapped/2026/me");
  await page.getByRole("main").getByRole("button", { name: "Sign in with VATSIM" }).click();
  await expect(page.getByRole("heading", { name: "Your first check-in" })).toBeVisible();
};
test.beforeEach(async ({ page }) => {
  if (db) return;
  const routes: Record<string, unknown> = {
    "/years": [report],
    "/2026/artccs": { report, artccs: [area] },
    "/2026/vnas": {
      report,
      stats: payload.network,
      artccs: [{ ...area, hoursPercent: 100, controllersAtNetworkPeak: 7 }],
    },
    "/2026/artccs/ZOA": { ...area, report, stats: payload.area },
    "/2026/me": { report, stats: payload.controller, artccs: [{ ...area, stats: payload.local }] },
  };
  await page.route(base + "/**", (route) =>
    route.fulfill({ headers, json: routes[route.request().url().slice(base.length)] }),
  );
});
test.afterEach(async ({ page }) => {
  expect(await page.pageErrors()).toHaveLength(0);
  expect(
    (await page.consoleMessages())
      .filter((m) => m.type() === "warning")
      .map((m) => m.text().split("\n")[0]),
  ).toEqual([]);
});

test("desktop scrolling changes the share image and a year-long breakdown links to each ARTCC", async ({
  page,
}) => {
  await page.goto("/unwrapped");
  await expect(page.getByRole("heading", { name: "7 on position" })).toBeVisible();
  await expect(page.getByRole("img", { name: /Staffing from/ })).toBeVisible();
  const poster = page.locator(".uw-sticky img");
  await expect(poster).toHaveAttribute("alt", /Peak staffing — 7/);
  await expect(page.locator(".uw-chapter")).toHaveCount(6);
  await expect(page.getByRole("button", { name: /Next/ })).toHaveCount(0);
  await page.mouse.wheel(0, 520);
  await expect(page.getByRole("button", { name: "Go to Coverage" })).toHaveAttribute(
    "aria-current",
    "step",
  );
  await expect(poster).toHaveAttribute("alt", /Controllers — 10/);
  await expect(poster).toBeInViewport();
  await page.keyboard.press("ArrowRight");
  await expect(page.getByRole("heading", { name: "23Z was busiest" })).toBeInViewport();
  await page.getByRole("button", { name: /02Z ·/ }).click();
  await expect(page.getByRole("button", { name: /02Z ·/ })).toHaveAttribute("aria-pressed", "true");
  await page.getByRole("button", { name: "Go to Calendar" }).click();
  await page.getByLabel("Inspect a day").fill("2026-01-02");
  await expect(page.getByText("January 2 · 1h 0m")).toBeVisible();
  await page.getByRole("button", { name: "Go to ARTCCs" }).click();
  await expect(page.getByRole("columnheader")).toHaveText([
    "ARTCC",
    "Controller time",
    "vNAS share",
  ]);
  await expect(page.getByRole("table")).not.toContainText(/peak/i);
  await page.getByRole("link", { name: /ZOA/ }).click();
  await expect(page.getByText("Tied #2 of 26 · 88% of others below").first()).toBeVisible();
  await page.getByText("Skip to summary").click();
  await expect(page.getByRole("heading", { name: "A year at ZOA" })).toBeInViewport();
  await page.getByRole("button", { name: /Back to top/ }).click();
  await expect(page.getByRole("heading", { name: "10 controllers" })).toBeInViewport();
});

test("personal timeline, individual PNGs, scoped comparisons and reduced motion", async ({
  page,
}) => {
  await page.setViewportSize({ width: 360, height: 810 });
  await page.emulateMedia({ reducedMotion: "reduce" });
  await login(page);
  await expect(page.locator(".uw-reveal")).toHaveCSS("animation-name", "none");
  await page.getByRole("button", { name: "Go to By month" }).click();
  await expect(page.getByRole("img", { name: /Busiest month — January/ })).toBeVisible();
  await page.getByRole("button", { name: "Go to Peak on my shift" }).click();
  await expect(page.getByText(/At 16:20Z/).first()).toBeVisible();
  const image = page.getByRole("img", { name: /My year · vNAS/ });
  await expect(image).toHaveAttribute("alt", /Peak on my shift — 7/);
  await expect(image).not.toHaveAttribute("alt", /16:|1234567|percentile|Rank/);
  await page.getByText("See all comparisons").click();
  await page.getByLabel("Compare within").selectOption({ label: "ZOA" });
  await page.getByRole("button", { name: "Preview Time on position comparison image" }).click();
  await expect(image).toHaveAttribute("alt", /Others below — 80%/);
  await expect(image).toHaveAttribute("alt", /Group — ZOA/);
  await page.getByRole("button", { name: /Back/ }).click();
  await expect(image).toHaveAttribute("alt", /Peak on my shift — 7/);
  expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBe(360);
});

test("a recipient sees only previewed fields through edits, replacement and revocation", async ({
  page,
  browser,
}) => {
  test.skip(!db, "Run pnpm test:postgres for real share mutations");
  await login(page);
  await page.getByRole("button", { name: "Share my Unwrapped" }).click();
  const editor = page.locator(".uw-editor");
  await editor.getByLabel("Active days", { exact: true }).uncheck();
  await editor.getByText("Preview shared recap").click();
  await expect(editor.locator(".uw-projection")).toContainText("25h 0m");
  await editor.getByLabel("Link expiry").selectOption("7");
  await editor.getByText("Create public link").click();
  const url = editor.getByLabel("Share URL");
  await expect(url).toBeVisible();
  const original = await url.inputValue();
  const recipient = await browser.newPage();
  await recipient.goto(original);
  const projection = recipient.locator(".uw-projection");
  await expect(projection).toContainText("25h 0m");
  await expect(recipient.locator("body")).not.toContainText(/1234567|Active days|OAK_TWR|16:20/);
  await expect(recipient.locator("meta[name=robots]")).toHaveAttribute(
    "content",
    "noindex,nofollow",
  );
  await editor.getByLabel("Active days", { exact: true }).check();
  await editor.getByText("Preview shared recap").click();
  await editor.getByText("Update existing link").click();
  await expect(editor).toContainText("Updated the fields");
  await recipient.reload();
  await expect(projection).toContainText("Active days");
  await page.reload();
  await page.getByRole("button", { name: "Share my Unwrapped" }).click();
  await expect(editor).toContainText("The URL is shown only");
  await expect(url).toHaveCount(0);
  await editor.getByText("Preview shared recap").click();
  page.on("dialog", (dialog) => dialog.accept());
  await editor.getByText("Replace link").click();
  await expect(url).toBeVisible();
  const replacement = await url.inputValue();
  expect(replacement).not.toEqual(original);
  await recipient.reload();
  await expect(recipient.getByText(/recap is unavailable/)).toBeVisible();
  await recipient.goto(replacement);
  await expect(projection).toContainText("Active days");
  await editor.getByText("Revoke link").click();
  await expect(editor).toContainText("Link revoked.");
  await recipient.reload();
  await expect(recipient.getByText(/recap is unavailable/)).toBeVisible();
  await recipient.close();
});

test("a deferred canvas encoder cannot strand the export or restore an old card", async ({
  page,
}) => {
  await page.addInitScript(() => {
    HTMLCanvasElement.prototype.toBlob = () => {};
  });
  await page.goto("/unwrapped/2026");
  await page.getByRole("button", { name: "Go to Coverage" }).click();
  await page.getByRole("button", { name: "Go to Calendar" }).click();
  await expect(page.getByRole("img", { name: /Busiest UTC day — May 2/ })).toBeVisible();
  await expect(page.getByRole("link", { name: "Save PNG" })).toHaveAttribute(
    "download",
    /calendar\.png/,
  );
});

test("a single short visit has a compact private recap without comparisons or preview links", async ({
  page,
}) => {
  await page.setViewportSize({ width: 390, height: 800 });
  const stats = {
    ...payload.controller,
    comparisons: {},
    biggestCrew: null,
    activity: { ...payload.controller.activity, activeDays: 1, totalSeconds: 1780 },
  };
  await page.route(base + "/2026/me", (route) =>
    route.fulfill({ headers, json: { stats, report: { ...report, preview: true }, artccs: [] } }),
  );
  await page.goto("/unwrapped/2026/me");
  await page.getByRole("main").getByRole("button", { name: "Sign in with VATSIM" }).click();
  await expect(page.getByRole("heading", { name: "Thanks for taking a shift" })).toBeVisible();
  await expect(page.locator(".uw-steps button")).toHaveCount(2);
  await expect(page.getByRole("button", { name: "Share my Unwrapped" })).toHaveCount(0);
  await expect(page.locator(".uw-rank")).toHaveCount(0);
  await page.getByText("See all comparisons").click();
  await expect(page.getByText("No eligible comparison for this group.")).toBeVisible();
  await page.getByRole("button", { name: /Next/ }).click();
  await expect(page.getByRole("img", { name: /Time on position — 29m/ })).toBeVisible();
});

test("invalid shared URLs stay anonymous and visitors can return to the main app", async ({
  page,
}) => {
  const requests: string[] = [];
  page.on("request", (request) => {
    if (request.url().startsWith(api)) requests.push(request.url());
  });
  await page.goto("/unwrapped/2026/share/invalid");
  await expect(page.getByText("This shared recap is unavailable.")).toBeVisible();
  expect(requests).toEqual([]);
  await page.getByRole("link", { name: /Explore vNAS Unwrapped/ }).click();
  await expect(page.getByRole("heading", { name: "7 on position" })).toBeVisible();
  await expect(page.getByRole("button", { name: "Sign in with VATSIM" })).toBeVisible();
});

test("the desktop heatmap distinguishes similar totals, equal totals and days outside the preview", async ({
  page,
}) => {
  const days = Object.fromEntries(
    Array.from({ length: 10 }, (_, i) => [
      "2026-01-" + String(i + 1).padStart(2, "0"),
      360000 + Math.floor(i / 2) * 60,
    ]),
  );
  const stats = {
    ...payload.network,
    activity: { ...payload.network.activity, busiestDay: "2026-01-09", dailySeconds: days },
  };
  await page.route(base + "/2026/vnas", (route) =>
    route.fulfill({
      headers,
      json: { stats, report: { ...report, cutoff: "2026-01-12T00:00:00Z" } },
    }),
  );
  await page.goto("/unwrapped/2026");
  await page.getByRole("button", { name: "Go to Calendar" }).click();
  const cells = page.locator(".uw-days span");
  await expect(cells).toHaveCount(11);
  const colors = await cells.evaluateAll((nodes) =>
    nodes.map((el) => getComputedStyle(el).backgroundColor),
  );
  expect(new Set(colors).size).toBe(6);
  expect(colors[0]).toBe(colors[1]);
  await expect(page.getByLabel("Inspect a day")).toHaveAttribute("max", "2026-01-11");
  await cells.last().hover();
  await expect(page.getByText("January 11 · 0m")).toBeVisible();
});

test("desktop comparison preview returns to the selected story when resized", async ({ page }) => {
  await page.goto("/unwrapped/2026/artccs/ZOA");
  await page.getByText("See all comparisons").click();
  await page.getByRole("button", { name: "Preview Time staffed comparison image" }).click();
  const img = page.locator(".uw-export img");
  await expect(img).toHaveAttribute("alt", /Others below — 88%/);
  await page.getByRole("button", { name: /Back/ }).click();
  await expect(page.locator(".uw-jumps")).toBeVisible();
  await page.getByRole("button", { name: "Go to Calendar" }).click();
  await expect(img).toHaveAttribute("alt", /Busiest UTC day/);
  await page.setViewportSize({ width: 390, height: 800 });
  await expect(page.locator(".uw-nav")).toContainText("Calendar");
  await expect(img).toHaveAttribute("alt", /Busiest UTC day/);
  await page.setViewportSize({ width: 1280, height: 800 });
  await expect(page.locator(".uw-jumps [aria-current]")).toContainText("Calendar");
});
