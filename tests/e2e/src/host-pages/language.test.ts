import { expect, personAt, Shell } from "../index";
import { test } from "./fixture";

test("web/host-pages/language: Use the document language and ignore signed-out cookies after sign-in", async ({
  browser,
  target,
  discovery,
  hostRun,
  signIn,
}) => {
  const bare = await browser.newContext({
    javaScriptEnabled: false,
    locale: "qaa",
  });
  const signedOut = await bare.newPage();
  hostRun.backend.set({ discoveryUnavailable: true });
  const response = await signedOut.goto(discovery.bases.web + "/sign-in");
  expect(response?.headers()["cache-control"]).toContain("private");
  expect(response?.headers()["cache-control"]).toContain("no-store");
  await expect(signedOut.locator("html")).toHaveAttribute("lang", "qaa");
  await expect(
    signedOut.getByRole("heading", {
      name: "[qaa] Lorebay couldn’t load this page",
      exact: true,
    }),
  ).toBeVisible();
  await bare.close();
  hostRun.backend.set({ discoveryUnavailable: false });

  const org = await target.makeOrg(1);
  const { page } = await signIn(org, personAt(org, 0));
  await page.goto(discovery.bases.web + "/help?unknown=1");
  await page.evaluate(() => {
    document.cookie = "__Host-lorebay-language=qaa; Path=/; Secure";
  });
  await page.reload();
  // The account menu opens only once scripts run, after which the client draws the heading.
  await new Shell(page, discovery.bases.web).openAccountMenu();
  await page.keyboard.press("Escape");
  await expect(page.locator("html")).toHaveAttribute("lang", "en");
  await expect(
    page.getByRole("heading", {
      name: "This doesn’t exist or you don’t have access",
      exact: true,
    }),
  ).toBeVisible();
});

test("web/host-pages/language: Use the signed-out choice after the browser session ends", async ({
  target,
  discovery,
  hostRun,
  signIn,
}) => {
  const org = await target.makeOrg(1);
  const { page } = await signIn(org, personAt(org, 0));
  await page.goto(discovery.bases.web + "/help?unknown=1");
  await page.evaluate(() => {
    document.cookie = "__Host-lorebay-language=qaa; Path=/; Secure";
  });
  hostRun.backend.set({ refusal: "session.ended" });

  await page.goto(discovery.bases.web + "/sign-in");
  await expect(page.locator("html")).toHaveAttribute("lang", "qaa");
  await expect(
    page.getByRole("combobox", { name: "Language", exact: true }),
  ).toHaveValue("qaa");
});
