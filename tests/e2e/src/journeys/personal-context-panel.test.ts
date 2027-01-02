import type { Cli } from "../cli";
import { expect, test } from "../fixtures";
import {
  agentNeeds,
  cliRecord,
  confirmCli,
  joinSpace,
  needsWithRefusals,
  personAt,
  signInNeeds,
  spaceWith,
  toolRecord,
  toolWrite,
} from "../flows";
import { at } from "../address";
import { expectLinkNotice } from "../pages/notices";
import { PersonalContextPage } from "../pages/personal-context";
import { Shell } from "../pages/shell";
import { SpaceMembersPage } from "../pages/space-members";

test("web/spaces/knowledge: Compare, decline and approve a private change, race an edit, share lines and clear the last line", async ({
  target,
  discovery,
  page,
  signIn,
  connect,
}) => {
  const org = await target.makeOrg(1);
  const web = org.web ?? discovery.bases.web;
  const surfaces = { discovery, page, org };
  if (
    !(await needsWithRefusals(
      surfaces,
      ...signInNeeds,
      "surface.web_api",
      ...agentNeeds,
    ))
  ) {
    return;
  }
  const person = personAt(org, 0);
  const session = await signIn(org, person);
  const space = await spaceWith(session, `Context panel ${person.username}`);
  const contextPage = new PersonalContextPage(session.page, web);
  const landing = contextPage.address(org.slug, space.slug);
  if (!test.needs("surface.space_pages")) {
    await test.step("the unreleased space page shows the link notice", async () => {
      await session.page.goto(landing.href);
      await expectLinkNotice(session.page);
    });
    return;
  }
  const tool = await connect(org, person, "Quill");
  await joinSpace(session, tool, space, "Quill");
  const endpoint = at(web, "web/personal-context");
  endpoint.searchParams.set("namespace", org.slug);
  endpoint.searchParams.set("space", space.slug);

  const lineA = "Keep replies to two short paragraphs before the numbers.";
  const lineB = "Check the rollout checklist before every partner call.";
  const lineC = "Flag blocked partners in the weekly note.";
  const proposed = `${lineA}\n${lineB}`;
  const secondProposal = `${lineA}\n${lineB}\n${lineC}`;
  const draftText = [
    "Keep replies to two short paragraphs after the numbers.",
    "Call the field app Crew in every note.",
    "Review partner terms before sharing the weekly note.",
  ].join("\n");
  const freshText = [
    "Keep replies to two short paragraphs before the numbers.",
    "Call the field app Crew in every shared note.",
    "Review partner terms before sharing the weekly note.",
  ].join("\n");
  const freshLines = freshText.split("\n");
  const freshLine = freshLines[1] ?? "";
  const keptLine = freshLines[2] ?? "";

  const savedRevision =
    await test.step("save a marker line and have an agent suggest another", async () => {
      await contextPage.openLanding(org.slug, space.slug);
      await contextPage.open();
      await contextPage.expectText("No Personal context in this space.");
      await contextPage.edit(lineA);
      await contextPage.expectText(lineA);
      const response = await session.page.request.get(endpoint.href);
      expect(response.status()).toBe(200);
      const document = (await response.json()) as { revision: string };
      toolRecord(
        await toolWrite(tool, "propose_personal_context", {
          space_id: space.id,
          revision: document.revision,
          text: proposed,
        }),
      );
      return document.revision;
    });

  await test.step("the landing page and its payloads carry no Personal context bytes", async () => {
    const headerSets: Record<string, string>[] = [
      {},
      { RSC: "1" },
      { RSC: "1", "Next-Router-Prefetch": "1" },
    ];
    for (const headers of headerSets) {
      const response = await session.page.request.get(landing.href, {
        headers,
      });
      expect(response.status()).toBe(200);
      const body = await response.text();
      expect(body).not.toContain(lineA);
      expect(body).not.toContain(lineB);
    }
    const response = await session.page.request.get(endpoint.href);
    expect(response.status()).toBe(200);
    expect(response.headers()["cache-control"]).toContain("private, no-store");
    const body = await response.text();
    expect(body).toContain(lineA);
    expect(body).toContain(lineB);
    const extraParams: readonly [string, string][] = [
      ["person", "x"],
      ["foo", "1"],
    ];
    for (const [key, value] of extraParams) {
      const bad = new URL(endpoint.href);
      bad.searchParams.set(key, value);
      const refused = await session.page.request.get(bad.href);
      expect(refused.status()).toBe(422);
      expect(await refused.text()).toContain(
        "Choose a space. Personal context always belongs to you.",
      );
    }
  });

  await test.step("compare the suggestion, close it undecided and decline it", async () => {
    await contextPage.close();
    await contextPage.open();
    await contextPage.expectText("Current text");
    await contextPage.expectText("Proposed text");
    await contextPage.expectText(lineB);
    await contextPage.close();
    await contextPage.open();
    await contextPage.expectText("Proposed text");
    await contextPage.decline();
    await contextPage.expectNoText("Proposed text");
    await contextPage.expectText(lineA);
  });

  await test.step("approve the next suggestion", async () => {
    toolRecord(
      await toolWrite(tool, "propose_personal_context", {
        space_id: space.id,
        revision: savedRevision,
        text: secondProposal,
      }),
    );
    await contextPage.close();
    await contextPage.open();
    await contextPage.expectText("Proposed text");
    await contextPage.approve();
    await contextPage.expectNoText("Proposed text");
    await contextPage.expectText(lineC);
  });

  await test.step("an edit keeps its draft and shows the text an agent saved", async () => {
    await contextPage.startEdit();
    await contextPage.fillDraft(draftText);
    const response = await session.page.request.get(endpoint.href);
    const document = (await response.json()) as { revision: string };
    toolRecord(
      await toolWrite(tool, "set_personal_context", {
        space_id: space.id,
        revision: document.revision,
        text: freshText,
      }),
    );
    await contextPage.save();
    await contextPage.expectText("Latest saved text");
    await contextPage.expectText(freshLine);
    expect(await contextPage.draftValue()).toBe(draftText);
    await contextPage.press("Cancel");
    await contextPage.expectText(keptLine);
  });

  await test.step("preview sharing two lines, send, and remove only those lines", async () => {
    await contextPage.previewShare({
      first: 1,
      last: 2,
      path: "notes/partner-review",
      summary: "How we write partner notes.",
    });
    await contextPage.sendShare();
    await contextPage.expectText("What stays");
    await contextPage.removeLines();
    await contextPage.expectNoText(freshLine);
    await contextPage.expectText(keptLine);
  });

  await test.step("share the last line on a phone and clear it through the deletion confirmation", async () => {
    try {
      await contextPage.close();
      await new Shell(session.page, web).usePhone();
      await contextPage.openLanding(org.slug, space.slug);
      await contextPage.open();
      await contextPage.expectText(keptLine);
      await contextPage.previewShare({
        first: 1,
        last: 1,
        path: "notes/partner-terms",
        summary: "Review partner terms before sharing a note.",
      });
      await contextPage.sendShare();
      const dialog = await contextPage.openDeleteConfirmation();
      await expect(dialog).toContainText("Delete your Personal context");
      await contextPage.confirmDelete(dialog);
      await contextPage.expectText("No Personal context in this space.");
    } finally {
      await session.page.setViewportSize({ width: 1280, height: 720 });
    }
  });
});

test("web/spaces/knowledge: Check Personal context as a Viewer and a Contributor, decline the suggestion and delete saved text", async ({
  target,
  discovery,
  page,
  signIn,
  connect,
}) => {
  const org = await target.makeOrg(3);
  const web = org.web ?? discovery.bases.web;
  const surfaces = { discovery, page, org };
  if (
    !(await needsWithRefusals(
      surfaces,
      ...signInNeeds,
      "surface.web_api",
      ...agentNeeds,
    ))
  ) {
    return;
  }
  const ownerPerson = personAt(org, 0);
  const contributorPerson = personAt(org, 1);
  const viewerPerson = personAt(org, 2);
  const owner = await signIn(org, ownerPerson);
  const contributor = await signIn(org, contributorPerson);
  const viewer = await signIn(org, viewerPerson);
  const spaceName = `Context roles ${ownerPerson.username}`;
  const space = await spaceWith(owner, spaceName, [
    [viewerPerson, "contributor"],
    [contributorPerson, "contributor"],
  ]);
  if (!test.needs("surface.space_pages")) {
    await test.step("the unreleased space page shows the link notice", async () => {
      const contextPage = new PersonalContextPage(owner.page, web);
      await owner.page.goto(contextPage.address(org.slug, space.slug).href);
      await expectLinkNotice(owner.page);
    });
    return;
  }

  const viewerText = "Keep replies short and warm.";
  await saveText(viewer.cli, space.slug, viewerText);
  const viewerMember = (await confirmCli(
    owner,
    "member",
    "change",
    viewerPerson.username,
    "--role",
    "viewer",
    "--space",
    space.slug,
  )) as { person_id: string; name: string };

  const viewerContext = new PersonalContextPage(viewer.page, web);
  const contributorContext = new PersonalContextPage(contributor.page, web);
  const viewerReadsOnly = async () => {
    await viewerContext.openLanding(org.slug, space.slug);
    await viewerContext.open();
    await viewerContext.expectText(viewerText);
    await viewerContext.expectText(
      `Viewer in \u2068${spaceName}\u2069 · set by \u2068${spaceName}\u2069. You can only read Personal context.`,
    );
    await expectNoButtons(viewerContext, [
      "Edit",
      "Propose to Knowledge",
      "Delete",
      "Approve",
      "Decline",
    ]);
  };
  await test.step(
    "a Viewer reads the text and the reason, with no write buttons",
    viewerReadsOnly,
  );

  const tool = await connect(org, contributorPerson, "Quill");
  await joinSpace(contributor, tool, space, "Quill");
  const propose = (revision: string, text: string) =>
    toolWrite(tool, "propose_personal_context", {
      space_id: space.id,
      revision,
      text,
    }).then(toolRecord);

  await test.step("a Contributor declines a suggestion, deletes the text and confirms", async () => {
    const initialText = "Keep replies short and clear.";
    const revision = await saveText(contributor.cli, space.slug, initialText);
    await propose(
      revision,
      `${initialText}\nAsk before changing shared files.`,
    );
    await contributorContext.openLanding(org.slug, space.slug);
    await contributorContext.open();
    await contributorContext.expectText("Proposed text");
    await contributorContext.expectText("Ask before changing shared files.");
    await contributorContext.decline();
    await contributorContext.expectNoText("Proposed text");
    await contributorContext.expectText(initialText);
    const dialog = await contributorContext.openDeleteConfirmation();
    await expect(dialog).toContainText(
      `Delete your Personal context and discard any pending proposal in ${spaceName}?`,
    );
    await contributorContext.confirmDelete(dialog);
    await contributorContext.expectText("No Personal context in this space.");
  });

  await test.step("the owner's member-removal preview mentions no Personal context", async () => {
    const members = new SpaceMembersPage(owner.page, web);
    await members.open(org.slug, space.slug);
    await members.openMember(viewerMember.person_id, viewerMember.name);
    await members.startRemove(viewerMember.name, spaceName);
    const dialog = owner.page.getByRole("alertdialog");
    await expect(dialog).toBeVisible();
    await expect(dialog).not.toContainText(/Personal context/iu);
    await members.keepMember();
  });

  const keptText = "Name the owner of each next step.";
  await test.step("the space is archived over saved text and a waiting suggestion", async () => {
    const revision = await saveText(contributor.cli, space.slug, keptText);
    await propose(revision, `${keptText}\nAdd a date to each one.`);
    await confirmCli(owner, "space", "archive", space.slug);
  });

  await test.step(
    "a Viewer of the archived space still reads the text and the reason",
    viewerReadsOnly,
  );

  await test.step("a Contributor of the archived space declines the suggestion", async () => {
    await contributorContext.openLanding(org.slug, space.slug);
    await contributorContext.open();
    await contributorContext.expectText("This space is read-only.");
    await contributorContext.expectText("Add a date to each one.");
    await expectNoButtons(contributorContext, [
      "Edit",
      "Propose to Knowledge",
      "Approve",
    ]);
    await contributorContext.decline();
    await contributorContext.expectNoText("Proposed text");
    await contributorContext.expectText(keptText);
  });

  await test.step("the Contributor deletes the saved text on a phone", async () => {
    await new Shell(contributor.page, web).usePhone();
    await contributorContext.openLanding(org.slug, space.slug);
    await contributorContext.open();
    const dialog = await contributorContext.openDeleteConfirmation();
    await contributorContext.confirmDelete(dialog);
    await contributorContext.expectText("No Personal context in this space.");
  });
});

async function saveText(cli: Cli, space: string, text: string) {
  const { revision } = cliRecord<{ revision: string }>(
    await cli.run("context", "show", "--space", space),
  );
  return cliRecord<{ revision: string }>(
    await cli.run(
      "context",
      "set",
      "--space",
      space,
      "--revision",
      revision,
      "--text",
      text,
    ),
  ).revision;
}

async function expectNoButtons(
  context: PersonalContextPage,
  names: readonly string[],
) {
  for (const name of names) {
    await expect(
      context.panel().getByRole("button", { name, exact: true }),
    ).toHaveCount(0);
  }
  const more = context
    .panel()
    .getByRole("button", { name: "More actions", exact: true });
  if (await more.isVisible()) {
    await more.click();
    const menu = context.panel().page().getByRole("menu");
    await expect(menu).toBeVisible();
    for (const name of names) {
      await expect(
        menu.getByRole("menuitem", { name, exact: true }),
      ).toHaveCount(0);
    }
    await context.panel().page().keyboard.press("Escape");
    await expect(menu).toHaveCount(0);
  }
}
