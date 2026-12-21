import { test, expect } from "@playwright/test";
import { api, site } from "../playwright.config";

const path = "/ironmic/2026/1?view=top#table";
const login = { name: "Sign in with VATSIM" };

test.afterEach(async ({ page }) => {
  expect(await page.pageErrors()).toHaveLength(0);
  const warnings = (await page.consoleMessages()).filter((message) => message.type() === "warning");
  expect(warnings.map((message) => message.text())).toEqual([]);
});

test.beforeEach(async ({ page }) => {
  await page.route(api + "/v1/callsigns/months", (route) => route.fulfill({ json: ["2026-01"] }));
  await page.route(api + "/v1/collection/status", (route) =>
    route.fulfill({ json: { state: "current" } }),
  );
  await page.route(api + "/v1/unwrapped/years", (route) => route.fulfill({ json: [] }));
  await page.route(api + "/v1/callsigns/top?*", async (route) => {
    expect(await route.request().headerValue("cookie")).toBeNull();
    const params = new URL(route.request().url()).searchParams;
    await route.fulfill({
      headers: { "access-control-allow-origin": "*" },
      json: {
        start: params.get("start"),
        end: params.get("end"),
        actualElapsedDurationSeconds: 7200,
        callsigns: [{ prefix: "OAK", suffix: "CTR", durationSeconds: 3600, isActive: true }],
      },
    });
  });
});

test("sign in and sign out on different origins and keep the current page", async ({
  page,
  context,
  request,
}) => {
  await page.goto(path);
  await expect(page.getByRole("heading", { name: "Iron Mic: January 2026" })).toBeVisible();
  await expect(page.getByText("OAK_CTR")).toBeVisible();
  await expect(page.getByText("50.0%")).toBeVisible();
  const authCookies: string[] = [];
  page.on("response", async (response) => {
    if (response.url().startsWith(api + "/v1/auth/") && response.status() === 303) {
      const cookie = await response.headerValue("set-cookie");
      if (cookie) authCookies.push(cookie.split(";")[0]);
    }
  });
  await page.getByRole("button", login).click();
  await expect(page.getByText("CID 1234567")).toBeVisible();
  await expect(page).toHaveURL(site + path);
  await expect(page.getByText("OAK_CTR")).toBeVisible();
  expect(authCookies).toHaveLength(2);
  expect(authCookies[0]).not.toEqual(authCookies[1]);
  const replay = (cookie: string) => request.get(api + "/v1/auth/me", { headers: { cookie } });
  expect((await replay(authCookies[0])).status()).toBe(401);
  const [session] = await context.cookies(api);
  expect(session).toMatchObject({ httpOnly: true, sameSite: "Lax" });
  await page.reload();
  await expect(page.getByText("CID 1234567")).toBeVisible();
  const other = await context.newPage();
  await other.goto("/privacy");
  await expect(other.getByText("CID 1234567")).toBeVisible();
  await page.getByRole("button", { name: "Sign out" }).click();
  await expect(page.getByRole("button", login)).toBeVisible();
  await expect(other.getByRole("button", login)).toBeVisible();
  expect(await context.cookies(api)).toHaveLength(0);
  expect((await replay(authCookies[1])).status()).toBe(401);
  await expect(page.getByText("OAK_CTR")).toBeVisible();
});

test("live rankings stay public and session failures can be retried", async ({ page }) => {
  await page.setViewportSize({ width: 360, height: 740 });
  await page.route(
    api + "/v1/auth/me",
    (route) =>
      route.fulfill({
        status: 503,
        headers: {
          "access-control-allow-origin": site,
          "access-control-allow-credentials": "true",
        },
      }),
    { times: 1 },
  );
  await page.goto("/");
  await expect(page.getByText(/Refreshing in/)).toBeVisible();
  await page.getByRole("button", { name: "Center", exact: true }).click();
  await expect(page.getByText("OAK_CTR")).toBeVisible();
  await page.getByRole("button", { name: "Retry sign-in" }).click();
  await expect(page.getByRole("button", login)).toBeVisible();
  await page.getByLabel("Iron Mic month").selectOption("2026-01");
  await expect(page.getByRole("heading", { name: "Iron Mic: January 2026" })).toBeVisible();
  await page.getByRole("link", { name: "Privacy Policy" }).click();
  await expect(page.getByRole("heading", { name: "vNAS Stats Privacy Policy" })).toBeVisible();
});

test("the navbar works while rankings are loading and after a failure", async ({ page }) => {
  let release!: () => void;
  const pending = new Promise<void>((resolve) => {
    release = resolve;
  });
  await page.route(
    api + "/v1/callsigns/top?*",
    async (route) => {
      await pending;
      await route.fulfill({ status: 503, headers: { "access-control-allow-origin": "*" } });
    },
    { times: 1 },
  );
  await page.goto("/");
  await expect(page.getByRole("status")).toBeVisible();
  await expect(page.getByRole("button", login)).toBeVisible();
  release();
  await expect(page.getByRole("alert")).toBeVisible();
  await page.getByRole("button", { name: "Try again" }).click();
  await expect(page.getByText("OAK_CTR")).toBeVisible();
});

test("only the frontend can read private data or submit logout", async ({ request }) => {
  const foreign = "https://stats.example.invalid";
  for (const route of ["/auth/me", "/unwrapped/2026/me", "/activity/timeseries"]) {
    const response = await request.get(api + "/v1" + route, { headers: { origin: foreign } });
    expect(response.status()).toBe(401);
    expect(response.headers()["access-control-allow-origin"]).toBeUndefined();
    expect(response.headers()["cache-control"]).toBe("private, no-store");
  }
  const logout = api + "/v1/auth/logout";
  expect((await request.get(logout)).status()).toBe(405);
  expect((await request.post(logout)).status()).toBe(403);
  expect((await request.post(logout, { headers: { origin: foreign } })).status()).toBe(403);
  const preflight = async (path: string, origin: string) =>
    (
      await request.fetch(api + path, {
        method: "OPTIONS",
        headers: { origin, "access-control-request-method": "GET" },
      })
    ).headers();
  for (const route of [
    "/v1/callsigns/top",
    "/v1/callsigns/months",
    "/v1/collection/status",
    "/v1/collection/history",
    "/v1/unwrapped/years",
    "/v1/unwrapped/2026/vnas",
    "/v1/unwrapped/2026/artccs/ZOA",
  ]) {
    const headers = await preflight(route, foreign);
    expect(headers["access-control-allow-origin"]).toBe(foreign);
    expect(headers["access-control-allow-credentials"]).toBeUndefined();
  }
  const headers = await preflight("/v1/unwrapped/2026/me/shares", site);
  expect(headers["access-control-allow-origin"]).toBe(site);
  expect(headers["access-control-allow-credentials"]).toBe("true");
  expect(headers["access-control-allow-methods"]).toContain("PATCH");
});

test("reject forged callbacks, replay and unsafe return destinations", async ({ request }) => {
  const redirect = async (url: string) => {
    const response = await request.get(url, { maxRedirects: 0 });
    expect(response.status()).toBe(303);
    expect(response.headers()["cache-control"]).toBe("private, no-store");
    return response.headers().location;
  };
  const start = (target: string) =>
    redirect(api + "/v1/auth/login?returnTo=" + encodeURIComponent(target));
  await start(path);
  const invalid = await request.get(api + "/v1/auth/callback?code=x&state=untrusted");
  expect(invalid.status()).toBe(400);
  expect(await invalid.text()).not.toContain("untrusted");
  for (const target of [
    "//attacker.invalid",
    "/\\attacker.invalid",
    "https://attacker.invalid/",
    "/unwrapped/2026/share/token",
  ]) {
    const authorize = await start(target);
    const provider = await request.get(authorize, { maxRedirects: 0 });
    const callback = api + provider.headers().location;
    expect(await redirect(callback)).toBe(site + "/");
    expect((await request.get(callback)).status()).toBe(400);
  }
});

test("an expired private request clears the recap and keeps public data", async ({
  page,
  context,
}) => {
  await page.goto("/tests/session.html");
  await page.getByRole("button", login).click();
  await expect(page.getByText("Controller 1234567")).toBeVisible();
  await page.getByText("Cache reports").click();
  await page.getByText("Inspect cache").click();
  await expect(page.locator("output")).toHaveText("personal rankings");
  await context.clearCookies();
  await page.getByText("Read recap").click();
  await expect(page.getByRole("button", login)).toBeVisible();
  await expect(page.getByText("Controller 1234567")).toHaveCount(0);
  await page.getByText("Inspect cache").click();
  await expect(page.locator("output")).toHaveText("rankings");
});

test("switching controllers clears the previous controller's cache and local state", async ({
  page,
}) => {
  await page.goto("/tests/session.html");
  await page.getByRole("button", login).click();
  await expect(page.getByText("Controller 1234567")).toBeVisible();
  await page.getByLabel("Draft").fill("private draft");
  await page.getByText("Cache reports").click();
  await page.route(api + "/v1/auth/me", (route) =>
    route.fulfill({
      json: { cid: 7654321 },
      headers: { "access-control-allow-origin": site, "access-control-allow-credentials": "true" },
    }),
  );
  await page.evaluate(() => window.dispatchEvent(new Event("focus")));
  await expect(page.getByText("Controller 7654321")).toBeVisible();
  await expect(page.getByLabel("Draft")).toHaveValue("");
  await page.getByText("Inspect cache").click();
  await expect(page.locator("output")).toHaveText("rankings");
});

test("cancelling VATSIM Connect returns to the public page signed out", async ({ page }) => {
  const start = await page.request.get(
    api + "/v1/auth/login?returnTo=" + encodeURIComponent(path),
    {
      maxRedirects: 0,
    },
  );
  const state = new URL(start.headers().location).searchParams.get("state");
  expect(state).toBeTruthy();
  await page.goto(api + "/v1/auth/callback?error=access_denied&state=" + state);
  await expect(page).toHaveURL(site + path);
  await expect(page.getByRole("button", login)).toBeVisible();
  await expect(page.getByText("OAK_CTR")).toBeVisible();
});
