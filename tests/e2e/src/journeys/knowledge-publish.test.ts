import type { Dialog } from "@playwright/test";
import { expect, test } from "../fixtures";
import {
  createEntry,
  needsWithRefusals,
  personAt,
  signInNeeds,
  spaceWith,
} from "../flows";
import { KnowledgePage } from "../pages/knowledge";

test("core/spaces/knowledge: Keep the publish confirmation through resize and navigation", async ({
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
  const space = await spaceWith(session, `Launch notes ${person.username}`);
  await createEntry(session, space, "handoff", "Handoff", "Who takes over.");
  const writer = session.page;
  const knowledge = new KnowledgePage(writer, org.web ?? discovery.bases.web);
  await writer.setViewportSize({ width: 390, height: 844 });
  await knowledge.openLanding(org.slug, space.slug);
  const written = "Review the checklist before the launch.";
  await knowledge.startEntry(
    "Launch checklist",
    `${written}\n\n[Read the handoff](entry:handoff)`,
  );

  await knowledge.withHeldPublish("Launch checklist", async (confirmation) => {
    await expect(
      confirmation.getByRole("button", { name: "Publishing…" }),
    ).toBeVisible();
    await expect(
      confirmation.getByRole("button", { name: "Cancel" }),
    ).toBeDisabled();
    await writer.keyboard.press("Escape");
    await expect(confirmation).toBeVisible();
    await writer.setViewportSize({ width: 1280, height: 844 });
    const inline = writer.getByRole("region", { name: "Publish this change?" });
    await expect(
      inline.getByRole("button", { name: "Publishing…" }),
    ).toBeVisible();
    await expect(inline.getByRole("button", { name: "Cancel" })).toBeDisabled();
    const acceptLeave = (dialog: Dialog) => dialog.accept();
    writer.on("dialog", acceptLeave);
    await inline.getByRole("link", { name: "Read the handoff" }).click();
    writer.off("dialog", acceptLeave);
    await expect(inline).toBeVisible();

    await writer.goBack();
    await expect(inline).toBeVisible();
    await writer
      .getByRole("link", { name: /^Handoff\b/u })
      .first()
      .click();
    await expect(inline).toBeVisible();
  });
  await knowledge.expectEntryText(written);
});
