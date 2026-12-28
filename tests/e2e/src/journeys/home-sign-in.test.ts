import { at } from "../address";
import { expect, test } from "../fixtures";
import { browserSignInNeeds, needsWithRefusals, personAt } from "../flows";
import { SignInPage } from "../pages/sign-in";
import { loginOf } from "../target";

test("web/account/accounts: Open Home in the tab that signed in", async ({
  target,
  discovery,
  page,
}) => {
  const org = await target.makeOrg(1);
  if (
    !(await needsWithRefusals(
      { discovery, page, org },
      ...browserSignInNeeds,
      "surface.home",
    ))
  )
    return;
  const person = personAt(org, 0);
  const web = org.web ?? discovery.bases.web;
  const home = at(web, "home");
  const signIn = new SignInPage(page, web);
  await signIn.open();

  let homeRequests = 0;
  page.on("request", (request) => {
    const url = new URL(request.url());
    if (url.origin === home.origin && url.pathname === home.pathname)
      homeRequests += 1;
  });

  await signIn.submit(loginOf(person), person.password);
  home.searchParams.set("namespace", org.slug);
  await expect(page).toHaveURL(home.href);
  await expect(
    page.getByRole("heading", { name: "Home", exact: true }),
  ).toBeVisible();
  expect(homeRequests).toBeLessThanOrEqual(5);
});
