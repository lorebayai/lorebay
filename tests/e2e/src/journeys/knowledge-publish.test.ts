import type { Dialog } from "@playwright/test";
import { expect, test } from "../fixtures";
import {
  createEntry,
  deletePreviewConfirmation,
  editEntryContent,
  needsWithRefusals,
  personAt,
  showEntry,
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
    const modal = writer.getByRole("dialog", { name: "Publish?" });
    await expect(
      modal.getByRole("button", { name: "Publishing…" }),
    ).toBeVisible();
    await expect(modal.getByRole("button", { name: "Cancel" })).toBeDisabled();
    const acceptLeave = (dialog: Dialog) => dialog.accept();
    writer.on("dialog", acceptLeave);
    await modal.getByRole("link", { name: "Read the handoff" }).click();
    writer.off("dialog", acceptLeave);
    await expect(modal).toBeVisible();

    await writer.goBack();
    await expect(modal).toBeVisible();
    await writer.keyboard.press("Escape");
    await expect(modal).toBeVisible();
  });
  await knowledge.expectEntryText(written);
});

test("core/spaces/knowledge: Review a changed erase preview before erasing", async ({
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
  const space = await spaceWith(session, `Erase review ${person.username}`);
  const name = "Launch checklist";
  const entry = await createEntry(
    session,
    space,
    "launch-checklist",
    name,
    "Review before launch.",
  );
  const confirmation = await deletePreviewConfirmation(
    discovery,
    session,
    `v1/namespaces/${org.slug}/spaces/${space.id}/knowledge/${entry.id}/history`,
  );
  const knowledge = new KnowledgePage(
    session.page,
    org.web ?? discovery.bases.web,
  );
  await knowledge.openLanding(org.slug, space.slug);
  await knowledge.openEntry(name, "launch-checklist");
  const { sheet, typedName, erase } = await knowledge.openErase(name);
  await expect(sheet.getByText("Versions: 1", { exact: true })).toBeVisible();
  await typedName.fill(name);
  if (confirmation !== undefined) {
    await editEntryContent(
      session,
      space,
      entry,
      "Review the updated checklist.",
    );
    await erase.click();
    await expect(
      sheet.getByText("This changed since you opened it."),
    ).toBeVisible();
    await expect(sheet.getByText("Versions: 2", { exact: true })).toBeVisible();
    await expect(typedName).toHaveValue(name);
    expect((await showEntry(session, space, entry.id)).version).toBe(2);
  } else {
    test.info().annotations.push({
      type: "compatibility",
      description: "Tokenless erase preview",
    });
  }
  await erase.click();
  await expect(
    session.page.getByText("Entry erased.", { exact: true }),
  ).toBeVisible();
});
