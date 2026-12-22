import { test, expect } from "@playwright/test";
import { api } from "../playwright.config";

test.skip(!process.env.VNAS_PLAYWRIGHT_PG_PORT, "Requires the Rust-generated PostgreSQL edition");

test.afterEach(async ({ page }) => {
  expect(await page.pageErrors()).toEqual([]);
});

test("published vNAS and ARTCC stories include the preview features without private stats", async ({
  page,
  request,
}) => {
  const base = api + "/v1/unwrapped";
  expect((await request.get(base + "/2027/me")).status()).toBe(401);
  expect((await request.get(base + "/preview/2027/vnas")).status()).toBe(404);
  for (const path of ["/2027/vnas", "/2027/artccs/ZSE"]) {
    const response = await request.get(base + path);
    expect(response.ok()).toBeTruthy();
    expect(await response.text()).not.toMatch(
      /"(cid|leaderIndex|personalRecords|sessionStart)"\s*:/i,
    );
  }

  await page.goto("/unwrapped");
  await expect(page.getByLabel("Report year")).toHaveValue("2027");
  await expect(page.locator(".uw-jumps button")).toHaveCount(8);
  await expect(page.locator(".uw-export img")).not.toHaveAttribute("alt", /preview|year to date/i);
  await expect(page.getByText(/Updated daily/)).toHaveCount(0);
  await page.getByLabel("Display time zone").selectOption("America/Los_Angeles");
  await expect(page.locator(".uw-ticks span").first()).toHaveText("16 PST 17 PDT");

  await page
    .getByRole("group", { name: "ARTCC position type" })
    .getByRole("button", { name: "CTR", exact: true })
    .click();
  const areas = page.getByRole("region", { name: "ARTCC contributions" });
  await expect(areas.locator("tbody tr")).toHaveCount(3);
  await expect(areas.getByRole("columnheader")).toHaveCount(4);
  const peak = page.locator(".uw-peak");
  await peak.getByRole("button", { name: "Rating" }).click();
  await expect(peak.locator("dd b")).toHaveText(["25"]);
  await page.getByText("Staffing records", { exact: true }).click();
  await expect(page.getByText("Continuous staffing", { exact: true }).locator("..")).toContainText(
    "1h 34m · 25 contributors",
  );
  await page.getByText("Top 10 controllers by hours").click();
  await expect(
    page.getByRole("table", { name: "Top controllers" }).locator("tbody tr"),
  ).toHaveCount(10);
  await expect(page.locator(".uw-you")).toHaveCount(0);
  await page.getByText("Longest sessions", { exact: true }).click();
  await expect(
    page.getByRole("table", { name: "Longest recorded sessions" }).locator("tbody tr"),
  ).toHaveCount(5);
  await page.getByLabel("Controller rating").selectOption("controller1");
  await expect(page.locator(".uw-percentiles")).toContainText(
    "25 controllers with at least one hour as C1",
  );

  await page.getByRole("button", { name: "Go to Iron Mic" }).click();
  await expect(page.locator(".uw-export img")).toHaveAttribute(
    "alt",
    /Unique Iron Mic winners — 4/,
  );
  await expect(page.locator(".uw-mic-podium .uw-uptime")).toHaveCount(12);
  await expect(page.locator(".uw-mic-calendar > li")).toHaveCount(12);
  await expect(page.locator(".uw-mic-calendar h4 a").first()).toHaveAttribute(
    "href",
    "/ironmic/2027/1",
  );
  await expect(page.locator(".uw-mic-calendar .uw-uptime")).toHaveCount(48);
  await page.getByLabel("Recap", { exact: true }).selectOption("artccs/ZSE");
  await expect(page.locator(".uw-mic-local")).toContainText("48 monthly wins");
  await expect(page.locator(".uw-mic-podium")).toHaveCount(0);
});

test("signed-in controller sees personal records, comparisons and private leaderboard marker", async ({
  page,
}) => {
  await page.goto("/unwrapped/2027/me");
  await page.getByRole("main").getByRole("button", { name: "Sign in with VATSIM" }).click();
  await expect(page.getByRole("heading", { name: "Your first check-in" })).toBeVisible();
  await page.getByText("Your longest sessions").click();
  await expect(page.locator(".uw-session")).toHaveCount(10);
  await page
    .getByRole("button", { name: /Preview image for/ })
    .first()
    .click();
  const image = page.locator(".uw-export img");
  await expect(image).toHaveAttribute("alt", /vNAS rank/);
  await expect(image).not.toHaveAttribute("alt", /1234567|2027-|\d\d:\d\d/);
  await page.getByRole("button", { name: /Back/ }).click();
  await page.getByText("Your contribution by ARTCC").click();
  await expect(
    page.getByRole("table", { name: "Contribution by ARTCC" }).locator("tbody tr"),
  ).toHaveCount(3);
  await page.getByText("See all comparisons").click();
  await expect(page.getByLabel("Compare within").locator("option")).toHaveCount(4);
  const share = page.getByRole("button", { name: "Share my Unwrapped" });
  await expect(share).toBeInViewport();
  await page.getByLabel("Recap", { exact: true }).selectOption("vnas");
  await expect(share).toHaveCount(0);
  await page.getByText("Top 10 controllers by hours").click();
  await expect(page.locator(".uw-you")).toContainText("#1 · You");
});
