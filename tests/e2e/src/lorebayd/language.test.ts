import { devices, type Page } from "@playwright/test";

import { at } from "../address";
import { expect, test } from "../fixtures";
import { personAt } from "../flows";
import { SignInPage } from "../pages/sign-in";
import { loginOf } from "../target";

async function chooseLanguage(
  page: Page,
  choice: "" | "qaa",
  clickSave = true,
) {
  const language = page.getByRole("combobox", {
    name: "Language",
    exact: true,
  });
  await expect(language).toBeVisible();
  await language.selectOption(choice);
  if (clickSave) {
    await page.getByRole("button", { name: "Save", exact: true }).click();
  }
}

async function chooseLanguageMenu(page: Page, choice: "" | "qaa") {
  const trigger = page.getByRole("button", {
    name: /^Language:/,
  });
  await expect(trigger).toBeVisible();
  await trigger.click();
  const label = choice === "qaa" ? "[qaa] English" : "Automatic";
  await page.getByRole("menuitemradio", { name: label, exact: true }).click();
}

test("web/settings/language: Save from a phone without scripts and use Automatic again", async ({
  target,
  discovery,
  openContext,
  signIn,
}) => {
  const org = await target.makeOrg(1);
  const person = personAt(org, 0);
  const web = discovery.bases.web;
  const settings = at(web, "settings/appearance").href;
  const { page: desktop } = await signIn(org, person);

  const phone = await openContext(undefined, {
    ...devices["iPhone 13"],
    javaScriptEnabled: false,
    locale: "en-US",
  });
  const page = await phone.newPage();
  await new SignInPage(page, web).signIn(loginOf(person), person.password);
  await page.goto(settings);
  await chooseLanguage(page, "qaa");
  await expect(
    page.getByRole("heading", { name: "[qaa] Appearance", exact: true }),
  ).toBeVisible();
  await expect(page.locator("html")).toHaveAttribute("lang", "qaa");

  await desktop.goto(settings);
  await expect(desktop.locator("html")).toHaveAttribute("lang", "qaa");
  await expect(
    desktop.getByRole("combobox", { name: "Language", exact: true }),
  ).toHaveValue("qaa");

  await chooseLanguage(page, "");
  await expect(
    page.getByRole("heading", { name: "Appearance", exact: true }),
  ).toBeVisible();
  await expect(page.locator("html")).toHaveAttribute("lang", "en");
});

test("web/settings/language: Redraw another tab and keep its Profile draft", async ({
  target,
  discovery,
  signIn,
}) => {
  const org = await target.makeOrg(1);
  const { page } = await signIn(org, personAt(org, 0));
  const web = discovery.bases.web;
  const profile = await page.context().newPage();
  const live = profile.waitForResponse("**/web/live?*");
  await profile.goto(at(web, "settings/profile").href);
  await live;
  await profile.locator('[data-profile-edit="name"]').click();
  const name = profile.getByLabel("Name", { exact: true });
  await expect(name).toBeVisible();
  const draft = "A name I am still editing";
  await name.fill(draft);

  await page.goto(at(web, "settings/appearance").href);
  await chooseLanguage(page, "qaa", false);
  await expect(page.locator("html")).toHaveAttribute("lang", "qaa");
  await expect(profile.locator("html")).toHaveAttribute("lang", "qaa");
  await expect(
    profile.getByRole("heading", { name: "[qaa] Profile", exact: true }),
  ).toBeVisible();
  await expect(name).toHaveValue(draft);
});

test("web/settings/language: Pick a language before signing in and keep a typed login", async ({
  target,
  discovery,
  openContext,
  page,
}) => {
  const org = await target.makeOrg(1);
  const person = personAt(org, 0);
  const web = discovery.bases.web;
  const signInUrl = at(web, "sign-in").href;

  const phone = await openContext(undefined, {
    ...devices["iPhone 13"],
    javaScriptEnabled: false,
    locale: "en-US",
  });
  const phonePage = await phone.newPage();
  await phonePage.goto(signInUrl);
  await chooseLanguage(phonePage, "qaa");
  await expect(phonePage.locator("html")).toHaveAttribute("lang", "qaa");
  await new SignInPage(phonePage, web).submit(loginOf(person), person.password);
  await expect(phonePage).not.toHaveURL(/\/sign-in/);
  await expect(phonePage.locator("html")).toHaveAttribute("lang", "qaa");
  expect(
    (await phone.cookies(web)).find(
      ({ name }) => name === "__Host-lorebay-language",
    ),
  ).toBeUndefined();

  await page.goto(signInUrl);
  const login = page.getByLabel(/^(Username or email|Email)$/);
  await login.fill("draft-login");
  await chooseLanguageMenu(page, "qaa");
  await expect(page.locator("html")).toHaveAttribute("lang", "qaa");
  await expect(login).toHaveValue("draft-login");
  await chooseLanguageMenu(page, "");
  await expect(page.locator("html")).toHaveAttribute("lang", "en");
  await expect(login).toHaveValue("draft-login");
});
