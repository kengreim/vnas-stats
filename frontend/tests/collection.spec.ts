import { test, expect } from "@playwright/test";
import { api } from "../playwright.config";

test("public collection snapshots count distinct updates and use capture times across recovery", async ({
  page,
  request,
}) => {
  test.skip(!process.env.VNAS_PLAYWRIGHT_PG_PORT, "Requires PostgreSQL fixtures");
  const status = await request.get(api + "/v1/collection/status");
  expect(status.status()).toBe(200);
  expect(await status.json()).toMatchObject({
    state: "pollDelayed",
    pending: 0,
    activeSessions: 0,
  });
  const response = await request.get(api + "/v1/collection/history");
  expect(response.status()).toBe(200);
  expect(response.headers()["cache-control"]).toBe("no-store");
  const history = await response.json();
  expect(history).toMatchObject({
    checks: 8,
    updates: 2,
    restored: 4,
    gapCount: 1,
    gapSeconds: 65,
    longestSeconds: 90,
    recentGaps: [{ seconds: 90 }],
    recoveries: [{ outcome: "ok", restored: 4, longestSeconds: 15 }],
  });
  expect(history.days).toHaveLength(30);
  expect(history.days[28]).toMatchObject({ checks: 8, updates: 2, gaps: 1 });
  expect(history.days[29]).toMatchObject({ checks: 0, updates: 0, longestSeconds: null });
  expect(JSON.stringify(history)).not.toMatch(/queue_id|poll_ids|payload|cid|secret/i);

  await page.goto("/about");
  await expect(page.getByText("Polling delayed")).toBeVisible();
  await expect(page.getByText(/6 unchanged polls/)).toBeVisible();
  await expect(page.getByText(/4 restored · 15s longest/)).toBeVisible();
  const activity = page.getByRole("region", { name: "Daily activity" });
  await expect(activity.getByRole("button", { name: /polls/ })).toHaveCount(30);
  await activity.getByRole("button", { name: "7 days" }).click();
  await expect(activity.getByRole("button", { name: /polls/ })).toHaveCount(7);
  await activity.getByRole("button", { name: /8 polls/ }).click();
  await expect(activity).toContainText("Longest interval 1m 30s");
  await page.getByText("How does Iron Mic uptime work?").click();
  await expect(page.getByText(/25% uptime/)).toBeVisible();
  await page.setViewportSize({ width: 360, height: 800 });
  expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(360);
  expect(await page.pageErrors()).toEqual([]);
});

test("a failed history request leaves live status visible and retries independently", async ({
  page,
}) => {
  await page.route("**/v1/collection/status", (route) =>
    route.fulfill({
      json: {
        state: "reconciling",
        asOf: new Date().toISOString(),
        activeSessions: 22,
        pending: 3,
        lastPoll: null,
        lastProcessed: null,
        lastUpdate: null,
      },
    }),
  );
  await page.route("**/v1/collection/history", (route) => route.fulfill({ status: 503 }));
  await page.goto("/collection");
  await expect(page.getByText("Reconciling polls")).toBeVisible();
  await expect(page.getByRole("alert")).toContainText("Unable to load collection history");
  await page.route("**/v1/collection/history", (route) =>
    route.fulfill({
      json: {
        checks: 0,
        updates: 0,
        firstPoll: null,
        lastPoll: null,
        controllerSessions: 0,
        positionSessions: 0,
        callsignSessions: 0,
        restored: 0,
        gapCount: 0,
        gapSeconds: 65,
        longestSeconds: null,
        days: [{ day: "2026-12-21", checks: 0, updates: 0, gaps: 0, longestSeconds: null }],
        recentGaps: [],
        recoveries: [],
      },
    }),
  );
  await page.getByRole("button", { name: "Retry", exact: true }).click();
  await expect(page.getByText("No recorded gaps.")).toBeVisible();
  await expect(page.getByText("No recorded recoveries.")).toBeVisible();
  expect(await page.pageErrors()).toEqual([]);
});
