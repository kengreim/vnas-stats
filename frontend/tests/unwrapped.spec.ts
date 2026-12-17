import { expect, test } from "@playwright/test";
import { api, site } from "../playwright.config";

const report = { year: 2026, schemaVersion: 3, cutoff: "2027-01-01T00:00:00Z" };
const base = api + "/v1/unwrapped";
const area = { id: "ZOA", name: "Oakland" };
const stats = {
  activity: {
    totalSeconds: 432000,
    activeDays: 55,
    sessionCount: 65,
    positionCount: 12,
    topCallsigns: [{ callsign: "OAK_TWR" }],
  },
  controllerCount: 79,
  staffedSeconds: 360000,
  centerCoveragePercent: 71.42,
  peak: { count: 15 },
};
const headers = { "access-control-allow-origin": site, "access-control-allow-credentials": "true" };

test.beforeEach(async ({ page }) => {
  await page.route(base + "/**", async (route) => {
    const path = route.request().url().slice(base.length);
    if (path !== "/2026/me") expect(await route.request().headerValue("cookie")).toBeNull();
    const json = {
      "/years": [report],
      "/2026/artccs": { report, artccs: [area] },
      "/2026/vnas": { report, stats },
      "/2026/artccs/ZOA": { report, stats, ...area },
      "/2026/me": {
        report,
        stats: {
          activity: stats.activity,
          biggestCrew: { count: 8, sessionStart: "PRIVATE TIME" },
          cid: 1234567,
          name: "PRIVATE NAME",
        },
      },
    }[path];
    if (!json) return route.abort();
    await route.fulfill({ json, headers });
  });
});

test.afterEach(async ({ page }) => {
  expect(await page.pageErrors()).toHaveLength(0);
  expect(
    (await page.consoleMessages())
      .filter((message) => message.type() === "warning")
      .map((message) => message.text()),
  ).toEqual([]);
});

test("copy the network image and paste a full-size PNG into a chat editor", async ({
  page,
  context,
}) => {
  await context.grantPermissions(["clipboard-read", "clipboard-write"], { origin: site });
  await page.goto("/unwrapped");
  await expect(page.getByRole("img", { name: /Center coverage/ })).toHaveAttribute("alt", /71.42%/);
  await page.getByRole("button", { name: "Copy image" }).click();
  await expect(page.getByRole("status")).toContainText("Image copied");
  await page.evaluate(() => {
    const chat = document.createElement("div");
    chat.contentEditable = "true";
    chat.id = "chat";
    document.body.append(chat);
    chat.focus();
  });
  await page.keyboard.press("Control+v");
  const pasted = page.locator("#chat img");
  await expect(pasted).toBeVisible();
  expect(
    await pasted.evaluate((el: HTMLImageElement) => [el.naturalWidth, el.naturalHeight]),
  ).toEqual([1080, 1350]);
  await page.getByLabel("Recap").selectOption("artccs/ZOA");
  await expect(page.getByRole("img", { name: /ZOA · vNAS Unwrapped/ })).toHaveAttribute(
    "alt",
    /Time staffed — 100h 0m/,
  );
  await expect(page.getByLabel("Recap")).toHaveValue("artccs/ZOA");
});

test("the mobile preview can be saved when the clipboard is blocked", async ({ page }) => {
  await page.setViewportSize({ width: 360, height: 800 });
  await page.addInitScript(() =>
    Object.defineProperty(navigator.clipboard, "write", {
      value: () => Promise.reject(new Error("denied")),
    }),
  );
  await page.goto("/unwrapped/2026/artccs/ZOA");
  await page.getByRole("button", { name: "Copy image" }).click();
  await expect(page.getByRole("status")).toContainText("Couldn’t copy");
  expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBe(360);
  const preview = await page.getByRole("img", { name: /ZOA · vNAS Unwrapped/ }).getAttribute("src");
  const save = page.getByRole("link", { name: "Save PNG" });
  await expect(save).toHaveAttribute("href", preview!);
  const download = page.waitForEvent("download");
  await save.click();
  expect((await download).suggestedFilename()).toBe("vnas-unwrapped-2026-zoa.png");
});

test("personal exports require login and use only the projected fields", async ({ page }) => {
  await page.goto("/unwrapped/2026/me");
  await expect(
    page.getByRole("main").getByRole("button", { name: "Sign in with VATSIM" }),
  ).toBeVisible();
  await expect(page.getByText("Copy image")).toHaveCount(0);
  await page.getByRole("main").getByRole("button", { name: "Sign in with VATSIM" }).click();
  const image = page.getByRole("img", { name: /My year · vNAS Unwrapped/ });
  await expect(image).toHaveAttribute("alt", /OAK_TWR/);
  await expect(image).not.toHaveAttribute("alt", /PRIVATE|1234567/);
  await page.getByRole("button", { name: "Sign out" }).click();
  await expect(image).toHaveCount(0);
  await expect(page.getByText("Copy image")).toHaveCount(0);
});

test("no publication or suppressed data produces no export", async ({ page }) => {
  await page.route(base + "/years", (route) => route.fulfill({ json: [], headers }), { times: 1 });
  await page.goto("/unwrapped");
  await expect(page.getByText(/hasn’t been published/)).toBeVisible();
  await page.route(base + "/2026/artccs/ZOA", (route) =>
    route.fulfill({
      json: { report, ...area, stats: { controllerCount: 1, suppressed: true } },
      headers,
    }),
  );
  await page.goto("/unwrapped/2026/artccs/ZOA");
  await expect(page.getByText(/no shareable summary/)).toBeVisible();
  await expect(page.getByText("Copy image")).toHaveCount(0);
});

test("partial reports are marked and still downloadable without a clipboard", async ({ page }) => {
  await page.addInitScript(() =>
    Object.defineProperty(navigator, "clipboard", { value: undefined }),
  );
  await page.route(base + "/2026/vnas", (route) =>
    route.fulfill({
      json: { report: { ...report, cutoff: "2026-12-16T12:00:00Z" }, stats },
      headers,
    }),
  );
  await page.goto("/unwrapped/2026");
  await expect(page.getByRole("img", { name: /vNAS Unwrapped 2026 \(preview\)/ })).toBeVisible();
  await expect(page.getByRole("link", { name: "Save PNG" })).toBeVisible();
  await expect(page.getByRole("button", { name: "Copy image" })).toHaveCount(0);
});
