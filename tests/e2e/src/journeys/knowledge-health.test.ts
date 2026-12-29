import { expect, test } from "../fixtures";
import {
  createEntry,
  needsWithRefusals,
  personAt,
  signInNeeds,
  spaceWith,
} from "../flows";

test("core/spaces/knowledge: Filter overdue entry in Health and mark it up to date", async ({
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
  const space = await spaceWith(session, `Health notes ${person.username}`);
  const entry = await createEntry(
    session,
    space,
    "guides/oncall-hours",
    "Oncall hours",
    "Check the weekly escalation rota.",
  );
  await session.cli.run(
    "knowledge",
    "review-date",
    entry.id,
    "--space",
    space.slug,
    "--on",
    "2020-01-01",
  );
  const web = org.web ?? discovery.bases.web;
  const reader = session.page;
  await reader.goto(`${web}/${org.slug}/${space.slug}/knowledge?view=health`);
  await reader.getByRole("button", { name: /^Review date passed/ }).click();
  await expect(
    reader.getByRole("button", { name: /^Oncall hours/ }),
  ).toBeVisible();
  await reader
    .getByRole("checkbox", {
      name: "Select \u2068Oncall hours\u2069 to mark up to date",
    })
    .click();
  await reader.getByRole("button", { name: "Mark up to date" }).click();
  await expect(reader.getByText(/Marked 1 entry up to date/)).toBeVisible();
  await expect(
    reader.getByRole("button", { name: /^Oncall hours/ }),
  ).toHaveCount(0);
  await reader.goto(
    `${web}/${org.slug}/${space.slug}/knowledge/guides/oncall-hours`,
  );
  await expect(reader.getByText(/Review date passed/)).toHaveCount(0);
  const shown = await session.cli.run(
    "knowledge",
    "show",
    entry.id,
    "--space",
    space.slug,
  );
  expect(JSON.stringify(shown.output)).toContain("2020-01-01");
});
