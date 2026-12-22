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
  await page.goto("/unwrapped/2026");
  await expect(page.getByRole("heading", { name: "10 controllers" })).toBeInViewport();
  await expect(page.getByRole("img", { name: /Staffing from/ })).toBeVisible();
  const poster = page.locator(".uw-sticky img");
  await expect(poster).toHaveAttribute("alt", /Controllers — 10/);
  await expect(page.locator(".uw-jumps button")).toHaveText([
    "01 Coverage",
    "02 Daily rhythm",
    "03 Calendar",
    "04 ARTCCs",
    "05 Peak staffing",
    "06 Summary",
  ]);
  await expect(page.locator(".uw-chapter")).toHaveCount(6);
  await expect(page.getByRole("button", { name: /Next/ })).toHaveCount(0);
  await page.mouse.wheel(0, 520);
  await expect(page.getByRole("button", { name: "Go to Daily rhythm" })).toHaveAttribute(
    "aria-current",
    "step",
  );
  await expect(poster).toHaveAttribute("alt", /Busiest UTC hour — 23Z/);
  await expect(poster).toBeInViewport();
  await expect(page.getByRole("heading", { name: "23Z was busiest" })).toBeInViewport();
  await page.getByRole("button", { name: /02Z ·/ }).click();
  await expect(page.getByRole("button", { name: /02Z ·/ })).toHaveAttribute("aria-pressed", "true");
  await page.keyboard.press("ArrowRight");
  await expect(page.getByLabel("Inspect a day")).toBeInViewport();
  await page.getByLabel("Inspect a day").fill("2026-01-02");
  await expect(page.getByText("January 2 · 1h 0m")).toBeVisible();
  await page.getByRole("button", { name: "Go to ARTCCs" }).click();
  await expect(page.getByRole("columnheader")).toHaveText([
    "ARTCC",
    "Controller time",
    "vNAS share",
  ]);
  await expect(page.getByRole("table")).not.toContainText(/peak/i);
  await page.getByRole("button", { name: "Go to Peak staffing" }).click();
  await expect(poster).toHaveAttribute("alt", /Peak staffing — 7/);
  await page.getByRole("button", { name: "Go to ARTCCs" }).click();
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
  await page.getByRole("button", { name: "Preview share card for Time on position" }).click();
  await expect(image).toHaveAttribute("alt", /Others below — 80%/);
  await expect(image).toHaveAttribute("alt", /Group — ZOA/);
  await page.getByRole("button", { name: /Back/ }).click();
  await expect(image).toHaveAttribute("alt", /Peak on my shift — 7/);
  expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBe(360);
});

test("mobile sharing stays in reach and closes without publishing", async ({ page }) => {
  await page.setViewportSize({ width: 320, height: 700 });
  const requests: string[] = [];
  await page.route(base + "/2026/me/shares**", (route) => {
    requests.push(route.request().method());
    const json = route.request().url().endsWith("/preview")
      ? {
          year: 2026,
          cutoff: report.cutoff,
          stats: {
            totalSeconds: 90000,
            activeDays: 4,
            presentAtNetworkPeak: false,
            timePercentile: 0,
          },
        }
      : [];
    return route.fulfill({ headers, json });
  });
  await login(page);
  await page.getByRole("button", { name: "Go to By month" }).click();
  const share = page.locator(".uw-picker").getByRole("button", { name: "Share my Unwrapped" });
  await expect(share).toBeInViewport({ ratio: 1 });
  expect(requests).toEqual([]);
  await share.click();
  const dialog = page.getByRole("dialog", { name: "Share my Unwrapped" });
  const png = dialog.locator("img");
  await expect(png).toBeInViewport();
  await expect(png).toHaveAttribute("alt", /On at the vNAS peak — No/);
  await expect(png).toHaveAttribute("alt", /Time percentile — 0%/);
  await expect(dialog.getByRole("checkbox")).toHaveCount(0);
  await dialog.getByRole("button", { name: /Choose stats/ }).click();
  await expect(dialog.getByLabel("Active days", { exact: true })).toBeChecked();
  await expect(dialog.getByRole("checkbox", { checked: false })).toHaveCount(0);
  await expect(dialog.getByLabel("Positions percentile")).toHaveCount(0);
  await dialog.getByRole("button", { name: "Deselect all" }).click();
  await expect(dialog.getByRole("checkbox", { checked: true })).toHaveCount(0);
  await expect(dialog.getByText("Create public link")).toBeDisabled();
  await expect(png).toHaveCount(0);
  await expect(dialog.getByText("Copy PNG")).toBeDisabled();
  await dialog.getByRole("button", { name: "Select all" }).click();
  await expect(dialog.getByRole("checkbox", { checked: true })).toHaveCount(4);
  expect(await dialog.evaluate((el) => el.scrollWidth <= el.clientWidth)).toBe(true);
  await page.keyboard.press("Escape");
  await expect(share).toBeFocused();
  await expect(page.locator(".uw-editor")).toHaveCount(0);
  expect(requests).toEqual(["GET", "POST"]);
  await page.route(base + "/2026/me/shares", (route) => route.fulfill({ headers, status: 404 }));
  await share.click();
  await expect(dialog).toContainText("Public links are disabled");
  await dialog.getByRole("button", { name: "Close link settings" }).click();
  await expect(dialog).toBeHidden();
});

test("Copy PNG pastes only the selected stats without publishing a link", async ({
  page,
  context,
}) => {
  test.skip(!db, "Run pnpm test:postgres for the real preview endpoint");
  await context.grantPermissions(["clipboard-read", "clipboard-write"], { origin: site });
  await login(page);
  const requests: string[] = [];
  page.on("request", (request) => {
    if (request.url().includes("/me/shares") && request.method() !== "OPTIONS")
      requests.push(request.method() + " " + request.url().slice(base.length));
  });
  await page.getByRole("button", { name: "Share my Unwrapped" }).click();
  const dialog = page.getByRole("dialog");
  await dialog.getByRole("button", { name: "Deselect all" }).click();
  // Inspect the actual canvas text without relying on OCR or platform fonts.
  await page.evaluate(() => {
    const drawn: string[] = [];
    const original = CanvasRenderingContext2D.prototype.fillText;
    CanvasRenderingContext2D.prototype.fillText = function (value, ...args) {
      drawn.push(value);
      document.body.dataset.posterText = drawn.join("\n");
      original.call(this, value, ...args);
    };
  });
  await dialog.getByLabel("Time on position").check();
  await dialog.getByLabel("Top callsigns").check();
  const png = dialog.locator("img");
  await expect(png).toHaveAttribute("alt", /OAK_TWR/);
  await expect(dialog.getByRole("link", { name: "Save PNG" })).toHaveAttribute(
    "href",
    (await png.getAttribute("src"))!,
  );
  await dialog.getByRole("button", { name: "Copy PNG" }).click();
  await expect(dialog.getByRole("status")).toContainText("PNG copied");
  const text = await page.locator("body").getAttribute("data-poster-text");
  expect(text).toContain("25h 0m");
  expect(text).toContain("OAK_TWR · 14h 30m");
  expect(text).toContain("YTD · DEC 16, 12:00 UTC");
  expect(text).not.toMatch(/Active days|1234567|16:20|percentile|share\//i);
  expect(requests).toEqual(["GET /2026/me/shares", "POST /2026/me/shares/preview"]);
  await expect(dialog.getByText("Create public link")).toBeEnabled();
  await page.keyboard.press("Escape");
  await page.evaluate(() => {
    const chat = document.createElement("div");
    chat.contentEditable = "true";
    chat.id = "chat";
    document.body.append(chat);
    chat.focus();
  });
  await page.keyboard.press("Control+v");
  await expect(page.locator("#chat img")).toHaveJSProperty("naturalWidth", 1080);
});

test("the preview can be saved if clipboard access is denied and expires on selection changes", async ({
  page,
}) => {
  await page.setViewportSize({ width: 360, height: 700 });
  await page.addInitScript(() =>
    Object.defineProperty(navigator.clipboard, "write", {
      value: () => Promise.reject(new Error("denied")),
    }),
  );
  await page.route(base + "/2026/me/shares", (route) => route.fulfill({ headers, json: [] }));
  let previews = 0;
  await page.route(base + "/2026/me/shares/preview", (route) => {
    previews++;
    return route.fulfill({
      headers,
      json: { year: 2026, cutoff: report.cutoff, stats: { totalSeconds: 90000, activeDays: 4 } },
    });
  });
  await login(page);
  await page.getByRole("button", { name: "Share my Unwrapped" }).click();
  const dialog = page.getByRole("dialog");
  const png = dialog.locator("img");
  await expect(png).toHaveAttribute("alt", /Active days/);
  const original = await png.getAttribute("src");
  const copy = dialog.getByRole("button", { name: "Copy PNG" });
  await copy.click();
  await expect(dialog.getByRole("status")).toContainText("Couldn’t copy");
  const save = dialog.getByRole("link", { name: "Save PNG" });
  const download = page.waitForEvent("download");
  await save.click();
  expect((await download).suggestedFilename()).toBe("vnas-unwrapped-2026-my-year.png");
  await dialog.getByRole("button", { name: /Choose stats/ }).click();
  await dialog.getByLabel("Active days", { exact: true }).uncheck();
  await expect(png).toHaveAttribute("alt", /25h 0m/);
  await expect(png).not.toHaveAttribute("alt", /Active days/);
  await expect(save).not.toHaveAttribute("href", original!);
  await expect(save).toHaveAttribute("href", (await png.getAttribute("src"))!);
  expect(previews).toBe(1);
});

test("a late PNG cannot replace a newer selection or enable actions while rendering", async ({
  page,
}) => {
  await page.route(base + "/2026/me/shares", (route) => route.fulfill({ headers, json: [] }));
  await page.route(base + "/2026/me/shares/preview", (route) =>
    route.fulfill({
      headers,
      json: {
        year: 2026,
        cutoff: report.cutoff,
        stats: { totalSeconds: 90000, activeDays: 4, coworkerCount: 9 },
      },
    }),
  );
  await login(page);
  await page.getByRole("button", { name: "Share my Unwrapped" }).click();
  const dialog = page.getByRole("dialog");
  const png = dialog.locator("img");
  await expect(png).toHaveAttribute("alt", /Coworkers/);
  await page.evaluate(() => {
    const encode = HTMLCanvasElement.prototype.toBlob;
    HTMLCanvasElement.prototype.toBlob = function (callback, ...args) {
      HTMLCanvasElement.prototype.toBlob = encode;
      encode.call(
        this,
        (blob) => {
          window.addEventListener("finish-png", () => callback(blob), { once: true });
          document.body.dataset.delayed = "true";
        },
        ...args,
      );
    };
  });
  await dialog.getByLabel("Coworkers").uncheck();
  await expect(page.locator("body")).toHaveAttribute("data-delayed", "true");
  await expect(dialog.getByText("Copy PNG")).toBeDisabled();
  await expect(dialog.getByText("Create public link")).toBeDisabled();
  await expect(dialog.getByRole("link", { name: "Save PNG" })).toHaveCount(0);
  await dialog.getByLabel("Active days", { exact: true }).uncheck();
  await expect(png).toHaveAttribute("alt", /25h 0m/);
  const current = await png.getAttribute("src");
  await page.evaluate(async () => {
    window.dispatchEvent(new Event("finish-png"));
    await new Promise(requestAnimationFrame);
  });
  await expect(png).toHaveAttribute("src", current!);
  await expect(png).not.toHaveAttribute("alt", /Coworkers|Active days/);
  await expect(dialog.getByRole("link", { name: "Save PNG" })).toHaveAttribute("href", current!);
  await expect(dialog.getByText("Create public link")).toBeEnabled();
});

test("a recipient sees only previewed fields through edits, replacement and revocation", async ({
  page,
  browser,
}) => {
  test.skip(!db, "Run pnpm test:postgres for real share mutations");
  await login(page);
  await expect(page.locator(".uw-export img")).toHaveAttribute(
    "alt",
    /Year to date · Through Dec 16, 12:00 UTC/,
  );
  await expect(page.locator(".uw-story time").first()).toHaveText("Dec 16, 12:00 UTC");
  await page.getByRole("button", { name: "Share my Unwrapped" }).click();
  const editor = page.locator(".uw-editor");
  const png = editor.locator("img");
  await expect(png).toHaveAttribute("alt", /Active days/);
  await expect(editor.getByRole("checkbox", { checked: true })).toHaveCount(12);
  await editor.getByRole("button", { name: "Deselect all" }).click();
  await expect(editor.getByText("Create public link")).toBeDisabled();
  await editor.getByLabel("Time on position").check();
  await expect(png).toHaveAttribute("alt", /25h 0m/);
  await expect(png).toHaveAttribute("alt", /Through Dec 16, 12:00 UTC/);
  const originalAlt = await png.getAttribute("alt");
  await editor.getByLabel("Link expiry").selectOption("7");
  await editor.getByText("Create public link").click();
  const url = editor.getByLabel("Share URL");
  await expect(url).toBeInViewport();
  const original = await url.inputValue();
  const recipient = await browser.newPage();
  await recipient.goto(original);
  const projection = recipient.locator(".uw-projection");
  await expect(projection.locator("img")).toHaveAttribute("alt", originalAlt!);
  await expect(projection).toContainText("25h 0m");
  await expect(projection).toContainText("Through Dec 16, 12:00 UTC");
  await expect(recipient.locator("body")).not.toContainText(/1234567|Active days|OAK_TWR|16:20/);
  await expect(recipient.locator("meta[name=robots]")).toHaveAttribute(
    "content",
    "noindex,nofollow",
  );
  await editor.getByLabel("Active days", { exact: true }).check();
  await expect(png).toHaveAttribute("alt", /Active days/);
  await recipient.reload();
  await expect(projection.locator("img")).toHaveAttribute("alt", originalAlt!);
  await editor.getByText("Update existing link").click();
  await expect(editor).toContainText("Updated the fields");
  await recipient.reload();
  await expect(projection).toContainText("Active days");
  await page.setViewportSize({ width: 360, height: 700 });
  await page.reload();
  await page.getByRole("button", { name: "Share my Unwrapped" }).click();
  await expect(editor).toContainText("The URL is shown only");
  await editor.getByRole("button", { name: /Choose stats/ }).click();
  await expect(editor.getByRole("checkbox", { checked: true })).toHaveCount(2);
  await expect(editor.getByLabel("Top callsigns")).not.toBeChecked();
  await expect(url).toHaveCount(0);
  await editor.getByRole("button", { name: /Choose stats/ }).click();
  page.on("dialog", (dialog) => dialog.accept());
  await editor.getByText("Replace link").click();
  await expect(url).toBeInViewport();
  await expect(editor.getByRole("status")).toBeInViewport();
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
  await page.getByRole("button", { name: "Go to Daily rhythm" }).click();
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
  await expect(page.getByLabel("Report year")).toHaveValue(db ? "2027" : "2026");
  await expect(
    page.getByRole("heading", { name: db ? "25 controllers" : "10 controllers" }),
  ).toBeInViewport();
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
  await page.getByRole("button", { name: "Preview share card for Time staffed" }).click();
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

test("wide desktops scale the story and keep the original PNG and sticky actions in view", async ({
  page,
}) => {
  await page.setViewportSize({ width: 3840, height: 2160 });
  await page.goto("/unwrapped/2026");
  const poster = page.locator(".uw-sticky img");
  await expect(poster).toBeVisible();
  const layout = async () =>
    page.locator(".uw-flow").evaluate((el) => ({
      story: el.clientWidth,
      text: parseFloat(getComputedStyle(el.querySelector(".uw-caption")!).fontSize),
      poster: el.querySelector(".uw-poster")!.clientWidth,
      overflow: document.documentElement.scrollWidth - window.innerWidth,
    }));
  const large = await layout();
  expect(large.story).toBeGreaterThan(2300);
  expect(large.text).toBeGreaterThan(30);
  expect(large.poster).toBeGreaterThan(800);
  expect(large.overflow).toBe(0);
  await expect(poster).toHaveJSProperty("naturalWidth", 1080);
  await expect(poster).toHaveJSProperty("naturalHeight", 1350);
  const save = page.getByRole("link", { name: "Save PNG" });
  await expect(save).toBeInViewport({ ratio: 1 });
  const initialTop = await poster.evaluate((el) => el.getBoundingClientRect().top);
  await page.getByRole("button", { name: "Go to Calendar" }).click();
  await expect(poster).toHaveAttribute("alt", /Busiest UTC day/);
  expect(await poster.evaluate((el) => el.getBoundingClientRect().top)).toBe(initialTop);
  await expect(page.getByLabel("Inspect a day")).toBeInViewport();
  await expect(save).toBeInViewport({ ratio: 1 });
  await page.setViewportSize({ width: 1920, height: 820 });
  await expect(save).toBeInViewport({ ratio: 1 });
  const shorter = await layout();
  expect(shorter.poster).toBeLessThan(large.poster);
  expect(shorter.overflow).toBe(0);
  await page.setViewportSize({ width: 1280, height: 720 });
  const laptop = await layout();
  expect(laptop.story).toBeLessThanOrEqual(1024);
  expect(laptop.text).toBe(16);
  expect(laptop.overflow).toBe(0);
});

test("year and recap controls stay usable above the story on desktop and mobile", async ({
  page,
}) => {
  await page.goto("/unwrapped/2026");
  const picker = page.locator(".uw-picker");
  const year = page.getByLabel("Report year");
  const recap = page.getByLabel("Recap", { exact: true });
  await page.getByRole("button", { name: "Go to Calendar" }).click();
  await expect(page.getByLabel("Inspect a day")).toBeInViewport();
  await expect(picker.getByText("Year in review")).toBeInViewport({ ratio: 1 });
  await expect(year).toBeInViewport({ ratio: 1 });
  await expect(recap).toBeInViewport({ ratio: 1 });
  const rect = async (selector: string) =>
    page
      .locator(selector)
      .first()
      .evaluate((el) => el.getBoundingClientRect().toJSON());
  expect((await rect(".uw-picker")).top).toBeCloseTo((await rect("header")).bottom, 0);
  expect((await rect(".uw-jumps")).top).toBeCloseTo((await rect(".uw-picker")).bottom, 0);
  expect((await rect(".uw-sticky")).top).toBeGreaterThan((await rect(".uw-jumps")).bottom);
  await recap.selectOption("artccs/ZOA");
  await expect(page).toHaveURL(/artccs\/ZOA$/);
  await expect(page.locator(".uw-export img")).toHaveAttribute("alt", /ZOA · vNAS Unwrapped 2026/);
  await expect.poll(() => page.evaluate(() => window.scrollY)).toBe(0);
  await page.setViewportSize({ width: 375, height: 700 });
  await page.getByRole("button", { name: "Go to Calendar" }).click();
  await page.evaluate(() => window.scrollTo(0, 350));
  await expect(year).toBeInViewport({ ratio: 1 });
  await expect(recap).toBeInViewport({ ratio: 1 });
  expect((await rect(".uw-picker")).top).toBeCloseTo((await rect("header")).bottom, 0);
  await page.keyboard.press("ArrowRight");
  await expect(page.locator(".uw-nav")).toContainText("Peak staffing");
  await expect
    .poll(async () => (await rect(".uw-nav")).top)
    .toBeCloseTo((await rect(".uw-picker")).bottom, 0);
});

test("summary percentiles use the selected rating and support editions without rating groups", async ({
  page,
}) => {
  const overall = { groupSize: 25, p25: 3600, p50: 7200, p75: 10800, p90: 14400 };
  const student1 = { groupSize: 20, p25: 3600, p50: 5400, p75: 7200, p90: 9000 };
  const data = (local: boolean) => ({
    report,
    ...(local ? area : {}),
    stats: {
      ...(local ? payload.area : payload.network),
      controllerCount: 25,
      controllerTimePercentiles: { overall, byRating: local ? {} : { student1 } },
    },
  });
  await page.route(base + "/2026/vnas", (route) => route.fulfill({ headers, json: data(false) }));
  await page.route(base + "/2026/artccs/ZOA", (route) =>
    route.fulfill({ headers, json: data(true) }),
  );
  await page.goto("/unwrapped/2026");
  await page.getByRole("button", { name: "Go to Summary" }).click();
  const panel = page.locator(".uw-percentiles");
  const rating = page.getByLabel("Controller rating");
  await expect(panel).toContainText("25 controllers with at least one hour across vNAS");
  await expect(panel.locator("dd")).toHaveText(["1h 0m", "2h 0m", "3h 0m", "4h 0m"]);
  await rating.selectOption({ label: "S1" });
  await expect(panel).toContainText("20 controllers with at least one hour as S1 across vNAS");
  await expect(panel.locator("dd")).toHaveText(["1h 0m", "1h 30m", "2h 0m", "2h 30m"]);
  await rating.selectOption("");
  await expect(panel.locator("dd").last()).toHaveText("4h 0m");
  await page.setViewportSize({ width: 360, height: 800 });
  await page.goto("/unwrapped/2026/artccs/ZOA");
  await page.getByText("Skip to summary").click();
  await expect(panel).toContainText("25 controllers with at least one hour at ZOA");
  await expect(rating).toHaveCount(0);
  expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBe(360);
});
