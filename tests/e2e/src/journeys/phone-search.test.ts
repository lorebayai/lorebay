import { at } from "../address";
import { expect, test } from "../fixtures";
import { needsWithRefusals, personAt, signInNeeds, spaceWith } from "../flows";

test("web/shell/search: type into Search on a phone and open a result", async ({
  target,
  discovery,
  page,
  signIn,
  openContext,
}) => {
  const org = await target.makeOrg(1);
  if (
    !(await needsWithRefusals(
      { discovery, page, org },
      ...signInNeeds,
      "surface.web_api",
      "surface.search_by_name",
    ))
  ) {
    return;
  }
  const web = org.web ?? discovery.bases.web;
  const person = personAt(org, 0);
  const session = await signIn(org, person);
  const spaceName = `Fieldwork ${person.username}`;
  const space = await spaceWith(session, spaceName);

  const storage = await session.page.context().storageState();
  const phone = await openContext(storage, {
    viewport: { width: 393, height: 659 },
    hasTouch: true,
  });
  try {
    const tab = await phone.newPage();
    await tab.goto(at(web, org.slug).href);

    const searchButton = tab
      .getByRole("banner")
      .getByRole("button", { name: "Search", exact: true });
    await expect(searchButton).toBeVisible();
    await searchButton.tap();

    const dialog = tab.getByRole("dialog", { name: "Search", exact: true });
    await expect(dialog).toBeVisible();
    await expect(tab.locator("[data-page-frame][inert]")).toHaveCount(1);
    await expect(
      tab.getByRole("navigation", { name: "Phone navigation", exact: true }),
    ).not.toHaveAttribute("inert");

    const input = dialog.getByRole("combobox");
    await input.tap();
    await tab.keyboard.type(spaceName);
    await expect(input).toHaveValue(spaceName);

    const option = dialog.getByRole("option", { name: spaceName });
    await expect(option).toBeVisible();
    await option.tap();

    await tab.waitForURL((url) =>
      url.pathname.startsWith(`/${encodeURIComponent(org.slug)}/${space.slug}`),
    );
    await expect(dialog).toBeHidden();
    await expect(tab.locator("[data-page-frame][inert]")).toHaveCount(0);
  } finally {
    await phone.close();
  }
});
