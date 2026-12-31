import { at, sameAddress } from "../address";
import { expect, test } from "../fixtures";
import { needsWithRefusals, personAt, signInNeeds } from "../flows";
import { KnowledgePage } from "../pages/knowledge";
import { Shell } from "../pages/shell";
import { SpaceSettingsPage } from "../pages/space-settings";

test("core/spaces/knowledge: Publish and find Chinese Knowledge in a new space", async ({
  target,
  discovery,
  page,
  signIn,
}) => {
  const org = await target.makeOrg(1);
  if (
    !(await needsWithRefusals(
      { discovery, page, org },
      ...signInNeeds,
      "surface.web_api",
      "surface.namespace_page",
      "surface.search_by_name",
      "surface.space_pages",
      "surface.space_settings",
    ))
  )
    return;

  const { page: writer } = await signIn(org, personAt(org, 0));
  const web = org.web ?? discovery.bases.web;
  const slug = "product-team";
  const space = at(web, `${org.slug}/${slug}`);
  await writer.goto(at(web, org.slug).href);
  await writer
    .getByRole("button", { name: "Create a space", exact: true })
    .click();
  const create = writer.getByRole("button", {
    name: "Create space",
    exact: true,
  });
  await create.click();
  await expect(
    writer.getByText("Enter a space name.", { exact: true }),
  ).toBeVisible();
  await writer
    .getByRole("textbox", { name: "Name", exact: true })
    .fill("产品团队");
  await expect(
    writer.getByText(
      "Choose a web address. This name has no Latin letters or numbers.",
    ),
  ).toBeVisible();
  await writer
    .getByRole("textbox", { name: "Address", exact: true })
    .fill(slug);
  await create.click();
  await writer.waitForURL((url) => sameAddress(url, space));

  await new SpaceSettingsPage(writer, web).open(org.slug, slug);
  await writer.getByRole("button", { name: "Edit Name", exact: true }).click();
  const name = writer.getByRole("textbox", { name: "Space name" });
  await name.fill("فريق المنتجات 产品团队");
  await expect(name).toHaveCSS("direction", "rtl");
  const withinLimit = "𠀀".repeat(99);
  await name.fill(withinLimit + "望\u{E0100}");
  await expect(name).toHaveValue(withinLimit);
  await name.fill(withinLimit + "望");
  await name.press("End");
  await writer.keyboard.insertText("\u{E0100}");
  await expect(name).toHaveValue(withinLimit + "望");
  await name.fill("产品团队协作");
  await writer.getByRole("button", { name: "Save", exact: true }).click();
  await expect(
    writer.getByRole("main").getByText("产品团队协作", { exact: true }),
  ).toBeVisible();

  const knowledge = new KnowledgePage(writer, web);
  await knowledge.openLanding(org.slug, slug);
  const title = "团队「假期规定」";
  const body = "请提前两周提交休假申请。";
  await knowledge.startEntry(title, body);
  await knowledge.submit("Publish");
  await knowledge.expectEntryText(body);

  const search = await new Shell(writer, web).searchPages("假期规定");
  await expect(
    search.getByRole("option", { name: new RegExp(title, "u") }),
  ).toBeVisible();

  const longQuery = "𠀀".repeat(150);
  const response = writer.waitForResponse((response) => {
    const url = new URL(response.url());
    return (
      url.pathname === at(web, "web/search").pathname &&
      url.searchParams.get("q") === longQuery
    );
  });
  await search.getByRole("combobox").fill(longQuery);
  expect((await response).status()).toBe(200);
});
