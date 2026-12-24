import { expect, test } from "../fixtures";
import {
  createEntry,
  needsWithRefusals,
  personAt,
  signInNeeds,
  spaceWith,
} from "../flows";
import { KnowledgePage } from "../pages/knowledge";
import { openRelay } from "../relay";

const sizes = {
  "on a computer": { width: 1280, height: 720 },
  "on a phone": { width: 390, height: 844 },
};

for (const [size, viewport] of Object.entries(sizes)) {
  test(`web/shell/not-found: Keep the entry I'm writing through a dropped connection ${size}`, async ({
    target,
    discovery,
    page,
    signIn,
    openContext,
  }) => {
    const org = await target.makeOrg(1);
    const web = org.web ?? discovery.bases.web;
    if (
      !(await needsWithRefusals(
        { discovery, page, org },
        ...signInNeeds,
        "surface.web_api",
      )) ||
      !test.needs("surface.space_pages") ||
      !test.needs("surface.live")
    ) {
      return;
    }
    const person = personAt(org, 0);
    const session = await signIn(org, person);
    const space = await spaceWith(session, `Drop ${size} ${person.username}`);
    const relay = await openRelay();

    try {
      const context = await openContext(
        await session.page.context().storageState(),
        { proxy: relay.proxy, viewport },
      );
      const writer = await context.newPage();
      const knowledge = new KnowledgePage(writer, web);
      await knowledge.openLanding(org.slug, space.slug);
      const written = "Written before the connection dropped.";
      const body = await knowledge.startEntry("Drop notes", written);
      const offline = writer.getByText("You’re offline.");

      // Someone else's change makes the page read itself again, and the drop lands in that read.
      const dropped = relay.cutNextRead(new URL(writer.url()).pathname);
      await createEntry(session, space, "about.md", "About", "Added at first.");
      await dropped;
      await expect(offline).toBeVisible();
      // `toBeVisible` passes under a full-screen view; a trial click doesn't.
      await writer
        .getByRole("button", { name: "Try again" })
        .click({ trial: true });
      const confirm = await knowledge.submit("Publish");
      await expect(confirm).toContainText("You appear to be offline.");
      await confirm.getByRole("button", { name: "Cancel" }).click();
      await knowledge.write();
      await expect(body).toHaveValue(written);

      await createEntry(session, space, "away.md", "Away", "Added meanwhile.");
      relay.restore();
      // The live stream backs off while the connection is down, so reconnecting takes a while.
      await expect(offline).toBeHidden({ timeout: 40_000 });
      await expect(
        writer.getByText("After Away.md", { exact: true }),
      ).toBeVisible();
      await expect(body).toHaveValue(written);
      await knowledge.submit("Publish");
      await knowledge.expectEntryText(written);
    } finally {
      relay.close();
    }
  });
}
