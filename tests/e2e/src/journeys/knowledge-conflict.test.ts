import { expect, test, type Session } from "../fixtures";
import {
  cliRecord,
  createEntry,
  needsWithRefusals,
  personAt,
  signInNeeds,
  spaceWith,
} from "../flows";
import { KnowledgePage } from "../pages/knowledge";
import { expectLinkNotice } from "../pages/notices";

const title = "Launch handoff";
const first = "The launch lead writes the handoff.";
const last = "Send the handoff by email.";
const revisedFirst = "The support lead writes the handoff.";
const revisedLast = "Send the handoff in the team channel.";

const conflictTest = test.extend<{
  stale: (draft: string) => Promise<
    | {
        knowledge: KnowledgePage;
        writer: Session["page"];
      }
    | undefined
  >;
}>({
  stale: async ({ target, discovery, page, signIn }, use) => {
    await use(async (draft) => {
      const org = await target.makeOrg(1);
      if (
        !(await needsWithRefusals(
          { discovery, page, org },
          ...signInNeeds,
          "surface.web_api",
        ))
      )
        return;
      const owner = personAt(org, 0);
      const session = await signIn(org, owner);
      const space = await spaceWith(session, `Handoffs ${owner.username}`);
      const writer = session.page;
      const knowledge = new KnowledgePage(
        writer,
        org.web ?? discovery.bases.web,
      );
      const entry = await createEntry(
        session,
        space,
        title,
        title,
        `${first}\n\n${last}`,
      );
      await writer.goto(knowledge.address(org.slug, space.slug, title).href);
      if (!test.needs("surface.space_pages")) {
        await expectLinkNotice(writer);
        return;
      }
      await knowledge.openEntryAction(title, "Edit entry");
      await (await knowledge.write()).fill(draft);
      cliRecord(
        await session.cli.run(
          "knowledge",
          "edit",
          entry.id,
          "--space",
          space.slug,
          "--version",
          String(entry.version),
          "--content",
          `${revisedFirst}\n\n${last}`,
        ),
      );
      await knowledge.submit("Publish");
      return { knowledge, writer };
    });
  },
});

conflictTest(
  "core/spaces/knowledge: Publish a draft that merges different lines",
  async ({ stale }) => {
    const opened = await stale(`${first}\n\n${revisedLast}`);
    if (!opened) return;
    const { knowledge, writer } = opened;
    const changes = writer.getByRole("region", {
      name: "The latest changes were merged into your draft",
    });
    await expect(
      changes.getByRole("insertion").filter({ hasText: "support" }),
    ).toBeVisible();
    await expect(
      writer.getByRole("button", { name: "Use latest version" }),
    ).toHaveCount(0);
    await expect(await knowledge.write()).toHaveValue(
      `${revisedFirst}\n\n${revisedLast}`,
    );
    await knowledge.submit("Publish");
    await knowledge.expectEntryText(revisedFirst);
    await knowledge.expectEntryText(revisedLast);
  },
);

conflictTest(
  "core/spaces/knowledge: Copy typed text after choosing the latest version",
  async ({ stale }) => {
    const draft = `The account owner writes the handoff.\n\n${last}`;
    const opened = await stale(draft);
    if (!opened) return;
    const { knowledge, writer } = opened;
    await writer.getByRole("button", { name: "Use latest version" }).click();
    const saved = writer.getByRole("textbox", { name: "Your text" });
    await (await knowledge.write()).fill(`${revisedFirst}\n\n${revisedLast}`);
    await expect(saved).toHaveValue(draft);
    await writer
      .context()
      .grantPermissions(["clipboard-read", "clipboard-write"]);
    await writer.getByRole("button", { name: "Copy", exact: true }).click();
    await expect
      .poll(() => writer.evaluate(() => navigator.clipboard.readText()))
      .toBe(draft);
    await writer.getByRole("button", { name: "Dismiss your text" }).click();
    await expect(saved).toHaveCount(0);
  },
);
