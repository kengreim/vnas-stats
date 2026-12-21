import { test, expect, type Page } from "@playwright/test";
import { api } from "../playwright.config";

test.afterEach(async ({ page }) => expect(await page.pageErrors()).toEqual([]));

test("UTC history spans month boundaries and ranks each category separately", async ({
  page,
  request,
}) => {
  test.skip(!process.env.VNAS_PLAYWRIGHT_PG_PORT, "Requires PostgreSQL fixtures");
  const months = await request.get(api + "/v1/callsigns/months");
  expect(await months.json()).toEqual(["2024-02", "2024-01"]);
  const url = api + "/v1/callsigns/top?start=2024-01-01T00:00:00Z&end=2024-02-01T00:00:00Z";
  const original = await request.get(url);
  expect((await original.json()).callsigns).toHaveLength(150);
  await page.goto("/ironmic/2024/1");
  const table = (name: string) => page.getByRole("table", { name: name + " standings" });
  await expect(table("Tower").locator("tbody tr")).toHaveCount(25);
  await expect(table("TRACON").locator("tbody tr")).toHaveCount(25);
  await expect(table("Center")).toContainText("OAK_CTR");
  await expect(table("Center")).toContainText("0h 30m");
  await expect(page.locator("tr.staffed")).toHaveCount(0);
  await page.getByRole("button", { name: "Next month" }).click();
  await expect(page).toHaveURL(/ironmic\/2024\/2$/);
  await expect(table("Center")).toContainText("696h 00m");
  await expect(table("Center")).toContainText("100.0%");
  await page.getByRole("button", { name: "Previous month" }).click();
  await expect(table("Center")).toContainText("0h 30m");
  await page.getByRole("link", { name: "Current month" }).click();
  await expect(page.getByText(/Updates delayed/)).toBeVisible();
  await page.getByRole("link", { name: "Check data status" }).click();
  await expect(page.getByRole("heading", { name: "About the data" })).toBeVisible();
});

async function home(page: Page, date = "2026-12-21T17:00Z") {
  await page.clock.setFixedTime(new Date(date));
  await page.route("**/v1/callsigns/months", (r) => r.fulfill({ json: ["2026-01"] }));
  await page.route("**/v1/callsigns/top?*", (r) => {
    const params = new URL(r.request().url()).searchParams;
    expect(params.get("byCategory")).toBe("true");
    return r.fulfill({
      json: {
        start: params.get("start"),
        end: params.get("end"),
        actualElapsedDurationSeconds: 7200,
        callsigns: [
          { prefix: "SFO", suffix: "GND", durationSeconds: 4200, isActive: false },
          { prefix: "OAK", suffix: "GND", durationSeconds: 3600, isActive: true },
          { prefix: "NCT", suffix: "DEP", durationSeconds: 1500, isActive: true },
        ],
      },
    });
  });
  await page.route("**/v1/collection/status", (r) =>
    r.fulfill({ json: { state: "current", asOf: date } }),
  );
  await page.route("**/v1/unwrapped/years", (r) =>
    r.fulfill({ json: [{ year: 2026, cutoff: "2026-12-21T00:00Z" }] }),
  );
  await page.route("**/v1/unwrapped/2026/artccs", (r) =>
    r.fulfill({ json: { artccs: [{ id: "ZOA", name: "Oakland" }] } }),
  );
}

test("green rows are reserved for current staffing and hidden during a delay", async ({ page }) => {
  await home(page);
  await page.setViewportSize({ width: 390, height: 844 });
  await page.goto("/");
  await expect(page.locator("tr.staffed:visible")).toHaveCount(1);
  await expect(page.locator("tr.staffed:visible")).toContainText("OAK_GND");
  await page.getByRole("button", { name: "TRACON" }).click();
  await expect(page.locator("tr.staffed:visible")).toContainText("NCT_DEP");
  await expect(page.getByRole("navigation")).not.toContainText("Collection");
  await page.route("**/v1/collection/status", (r) =>
    r.fulfill({ json: { state: "pollDelayed", lastProcessed: "2026-12-21T16:00:00Z" } }),
  );
  await page.reload();
  await expect(page.getByText(/Updates delayed/)).toBeVisible();
  await expect(page.locator("tr.staffed")).toHaveCount(0);
  await expect(page.getByText("LIVE", { exact: true })).toHaveCount(0);
  expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(390);
});

test("banner follows publication and keeps separate dismissal for daily and final recaps", async ({
  page,
}) => {
  await home(page);
  await page.goto("/");
  const banner = page.getByRole("region", { name: "Year in review" });
  await expect(banner).toContainText("Year to date");
  await expect(banner.getByRole("link", { name: /My year/ })).toHaveAttribute(
    "href",
    "/unwrapped/2026/me",
  );
  await expect(banner.getByRole("link", { name: "All of vNAS" })).toHaveAttribute(
    "href",
    "/unwrapped/2026",
  );
  await banner.getByRole("button", { name: "Dismiss Unwrapped banner" }).click();
  await page.reload();
  await expect(page.getByText("SFO_GND")).toBeVisible();
  await expect(banner).toHaveCount(0);
  await page.clock.setFixedTime(new Date("2027-01-02T12:00Z"));
  await page.route("**/v1/unwrapped/years", (r) =>
    r.fulfill({ json: [{ year: 2026, cutoff: "2027-01-01T00:00Z" }] }),
  );
  await page.reload();
  await expect(banner).toContainText("Full year");
  await page.route("**/v1/unwrapped/2026/artccs/ZOA", (r) => r.fulfill({ status: 404 }));
  await banner.getByLabel("Choose an ARTCC recap").selectOption("ZOA");
  await expect(page).toHaveURL(/unwrapped\/2026\/artccs\/ZOA$/);
  await page.clock.setFixedTime(new Date("2027-02-01T00:00Z"));
  await page.goto("/");
  await expect(page.getByText("SFO_GND")).toBeVisible();
  await expect(banner).toHaveCount(0);
});
