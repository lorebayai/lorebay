import { expect, test } from "../fixtures";
import {
  createEntry,
  needsWithRefusals,
  personAt,
  signInNeeds,
  spaceWith,
} from "../flows";
import { KnowledgePage } from "../pages/knowledge";

test("core/spaces/knowledge: Keep an unsaved draft open when the entry moves underneath it", async ({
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
    )) ||
    !test.needs("surface.space_pages")
  )
    return;
  const person = personAt(org, 0);
  const session = await signIn(org, person);
  const space = await spaceWith(session, `Move draft ${person.username}`, []);
  const entry = await createEntry(
    session,
    space,
    "HR Policies/Guide",
    "Guide",
    "Original text.",
  );
  const writer = session.page;
  const knowledge = new KnowledgePage(writer, org.web ?? discovery.bases.web);
  await writer.goto(
    knowledge.address(org.slug, space.slug, "HR Policies", "Guide").href,
  );
  await knowledge.expectEntryText("Original text.");
  await knowledge.editEntry("Guide");
  const body = knowledge.write();
  await body.fill("Unsaved paragraph.");

  const refreshed = writer.waitForResponse(
    (response) =>
      response.request().headers().rsc === "1" &&
      response.url().includes("/knowledge/HR%20Policies/Guide"),
  );
  await session.cli.run(
    "knowledge",
    "move",
    entry.key,
    "--space",
    space.slug,
    "--to",
    "Team Guides/Guide",
  );
  await refreshed;

  await expect(writer).toHaveURL(/\/knowledge\/HR%20Policies\/Guide$/u);
  await knowledge.expectBodyText(body, "Unsaved paragraph.");

  await writer.getByRole("button", { name: "Close", exact: true }).click();
  await expect(writer).toHaveURL(/\/knowledge\/Team%20Guides\/Guide$/u);
  await expect(writer.getByText("Your draft", { exact: true })).toBeVisible();
  await expect(
    writer.getByRole("button", { name: "Go on", exact: true }),
  ).toBeVisible();
  await knowledge.expectEntryText("Original text.");
  await writer.getByRole("button", { name: "Go on", exact: true }).click();
  await knowledge.expectBodyText(body, "Unsaved paragraph.");
});
