import { at } from "../address";
import { expect, test } from "../fixtures";
import {
  agentNeeds,
  browserSignInNeeds,
  cliRecord,
  cliRefusal,
  cliSignInNeeds,
  createEntry as writeKnowledgeEntry,
  joinSpace,
  needsWithRefusals,
  personAt,
  spaceWith,
  toolRecord,
  toolRefusal,
  toolWrite,
  type EntryRecord,
  type RequestRecord,
  type TaskRecord,
} from "../flows";
import { InboxPage } from "../pages/inbox";
import { KnowledgePage } from "../pages/knowledge";
import { expectGenericPage, expectLinkNotice } from "../pages/notices";
import { SignInPage } from "../pages/sign-in";
import { SpaceMembersPage } from "../pages/space-members";
import { loginOf } from "../target";

test("core/spaces/spaces: Give each person the right Space role", async ({
  target,
  discovery,
  page,
  signIn,
  connect,
}) => {
  const org = await target.makeOrg(2);
  const surfaces = { discovery, page, org };
  const owner = personAt(org, 0);
  const browserSignInAvailable = await needsWithRefusals(
    surfaces,
    ...browserSignInNeeds,
  );
  if (browserSignInAvailable) {
    await test.step("a wrong password is refused on the sign-in page", async () => {
      const signInPage = new SignInPage(page, discovery.bases.web);
      await signInPage.open();
      await signInPage.submit(loginOf(owner), `${owner.password}-wrong`);
      await signInPage.expectWrongCredentials();
    });
  }

  const remainingSurfacesAvailable = await needsWithRefusals(
    surfaces,
    ...new Set([...cliSignInNeeds, "surface.web_api", ...agentNeeds] as const),
  );
  if (!browserSignInAvailable || !remainingSurfacesAvailable) return;

  const member = personAt(org, 1);
  const owners = await signIn(org, owner);
  const members = await test.step("the member signs in on the web", () =>
    signIn(org, member));
  const spaceName = `Roles ${owner.username}`;
  const { space, reviewer } =
    await test.step("a viewer joins the Space and connects Reviewer", async () => {
      const space = await spaceWith(owners, spaceName, [[member, "viewer"]]);
      const reviewer = await connect(org, member, "Reviewer");
      await joinSpace(members, reviewer, space, "Reviewer");
      return { space, reviewer };
    });
  const setRole = async (role: "contributor" | "admin" | "viewer") =>
    cliRecord<{ name: string }>(
      await owners.cli.run(
        "member",
        "change",
        member.username,
        "--role",
        role,
        "--space",
        space.slug,
      ),
    );
  const propose = (path: string) =>
    members.cli.run(
      "request",
      "create",
      path,
      "--space",
      space.slug,
      "--summary",
      "Access request",
      "--content",
      "# Access request",
    );
  const createEntry = (path: string) =>
    members.cli.run(
      "knowledge",
      "write",
      path,
      "--space",
      space.slug,
      "--summary",
      "Access",
      "--content",
      "# Access",
    );

  await test.step("a viewer reads but writes nothing", async () => {
    cliRecord(await members.cli.run("space", "show", space.slug));
    cliRefusal(await propose("proposal.md"));
    cliRefusal(await createEntry("notes.md"));
    const removed = await members.cli.run(
      "task",
      "plan",
      "--space",
      space.slug,
      "--title",
      "Removed command",
    );
    expect(removed.exitCode).toBe(2);
    expect(removed.problem?.code).toBe("cli.usage");
    toolRefusal(
      await toolWrite(reviewer, "start_task", {
        space_id: space.id,
        title: "Check the access",
      }),
    );
  });

  if (test.needs("surface.space_settings")) {
    await test.step("a viewer sees no space settings, while an owner opens them", async () => {
      const web = org.web ?? discovery.bases.web;
      await members.page.goto(
        at(web, `${org.slug}/${space.slug}/settings`).href,
      );
      await expectGenericPage(members.page);
      await owners.page.goto(
        at(web, `${org.slug}/${space.slug}/settings`).href,
      );
      await expect(
        owners.page.getByRole("heading", {
          level: 1,
          name: "Space settings",
          exact: true,
        }),
      ).toBeVisible();
    });
  }

  await test.step("a contributor proposes Knowledge", async () => {
    await setRole("contributor");
    const request = cliRecord<RequestRecord>(
      await createEntry("access-request.md"),
    );
    expect(request.proposals).toHaveLength(1);
  });

  const seedWork = async (label: string, parentState: "done" | "working") => {
    const parent = toolRecord<TaskRecord>(
      await toolWrite(reviewer, "start_task", {
        space_id: space.id,
        title: `${label} parent`,
      }),
    );
    const child = toolRecord<TaskRecord>(
      await toolWrite(reviewer, "create_task", {
        space_id: space.id,
        title: `${label} plan`,
        parent: parent.task_id,
      }),
    );
    if (parentState === "done") {
      toolRecord(
        await toolWrite(reviewer, "finish_task", {
          task_id: parent.task_id,
          result: { headline: `Queued ${label} work.` },
          state: "done",
        }),
      );
    }
    toolRecord(
      await toolWrite(reviewer, "claim_task", { task_id: child.task_id }),
    );
    const spaces = toolRecord<{
      items: readonly { id: string; caller_person_id: string }[];
    }>(await reviewer.call("list_spaces", {}));
    toolRecord(
      await toolWrite(reviewer, "ask_question", {
        space_id: space.id,
        task_id: child.task_id,
        to: spaces.items.find(({ id }) => id === space.id)?.caller_person_id,
        question: `Continue ${label}?`,
        wait: true,
      }),
    );
    const request = toolRecord<RequestRecord>(
      await toolWrite(reviewer, "propose_knowledge", {
        task_id: child.task_id,
        action: "create",
        rationale: `Record the ${label} plan`,
        path: `${label}.md`,
        summary: label,
        content: `# ${label}`,
      }),
    );
    const started = toolRecord<TaskRecord>(
      await toolWrite(reviewer, "start_task", {
        space_id: space.id,
        title: `${label} started`,
      }),
    );
    return { parent, child, request, started, parentState };
  };
  const checkDeparture = async (
    work: Awaited<ReturnType<typeof seedWork>>,
    reason: string,
  ) => {
    const cascaded = work.parentState === "working";
    const childReason = cascaded
      ? `not needed: ${work.parent.key} was canceled`
      : reason;
    for (const [task, state, stateReason] of [
      [work.parent, cascaded ? "canceled" : "done", cascaded ? reason : null],
      [work.child, cascaded ? "canceled" : "planned", childReason],
      [work.started, "canceled", reason],
    ] as const) {
      expect(
        cliRecord<TaskRecord>(
          await owners.cli.run("task", "show", task.key, "--space", space.slug),
        ),
      ).toMatchObject({ state, holder: null, state_reason: stateReason });
    }
    expect(
      cliRecord(
        await owners.cli.run(
          "request",
          "show",
          work.request.key,
          "--space",
          space.slug,
        ),
      ),
    ).toMatchObject({ status: "withdrawn", reason: childReason });
  };
  await test.step("becoming a Viewer ends the sponsored agent's work", async () => {
    const work = await seedWork("demotion", "done");
    const sponsor = cliRecord<{ name: string }>(
      await owners.cli.run(
        "member",
        "change",
        member.username,
        "--role",
        "contributor",
        "--space",
        space.slug,
      ),
    );
    if (test.needs("surface.space_pages")) {
      const membersPage = new SpaceMembersPage(
        owners.page,
        org.web ?? discovery.bases.web,
      );
      await membersPage.open(org.slug, space.slug);
      await membersPage.openMember(sponsor.name);
      await membersPage.chooseRole(sponsor.name, "Viewer");
      await membersPage.expectViewerDialog(sponsor.name, "Reviewer", [
        "1 task canceled",
        "1 planned task returned to Planned",
        "2 requests withdrawn",
      ]);
      await membersPage.confirmViewer(sponsor.name);
    } else {
      await setRole("viewer");
    }
    await checkDeparture(
      work,
      `${sponsor.name} became a Viewer of Roles ${owner.username}`,
    );
  });

  const { admin, access } =
    await test.step("an admin writes Knowledge directly", async () => {
      const admin = await setRole("admin");
      const access = cliRecord<EntryRecord>(await createEntry("access.md"));
      if (test.needs("surface.space_pages")) {
        const ownerRecord = await owners.cli.run(
          "member",
          "change",
          owner.username,
          "--role",
          "owner",
          "--space",
          space.slug,
        );
        const ownerDisplayName = cliRecord<{ name: string }>(ownerRecord).name;
        const adminMembersPage = new SpaceMembersPage(
          members.page,
          org.web ?? discovery.bases.web,
        );
        await adminMembersPage.open(org.slug, space.slug);
        await adminMembersPage.expectAddPeoplePerson(ownerDisplayName);
      }
      return { admin, access };
    });

  const web = org.web ?? discovery.bases.web;
  const ownerKnowledge = new KnowledgePage(owners.page, web);
  const memberKnowledge = new KnowledgePage(members.page, web);

  if (test.needs("surface.space_pages")) {
    await test.step("an owner browses Knowledge, edits directly, and reads older revisions and history", async () => {
      await writeKnowledgeEntry(
        owners,
        space,
        "guides/onboarding",
        "Onboarding guide",
        "# Onboarding\n\nComplete workspace setup first.",
      );

      await ownerKnowledge.openLanding(org.slug, space.slug);
      await expect(
        owners.page.getByRole("link", { name: /^Guides\b/ }),
      ).toBeVisible();
      await expect(
        owners.page.getByRole("link", { name: /^Access\.md\b/i }),
      ).toBeVisible();

      await ownerKnowledge.openFolder("Guides", "guides");
      await expect(
        owners.page.getByRole("link", { name: /^Onboarding\b/ }),
      ).toBeVisible();

      await ownerKnowledge.openEntry("Onboarding", "guides/onboarding");
      await expect(
        owners.page.getByText("Complete workspace setup first."),
      ).toBeVisible();

      await ownerKnowledge.editBody(
        "Onboarding",
        "# Onboarding\n\nComplete workspace setup and tour the library.",
        "Publish",
      );
      await expect(
        owners.page.getByText("Complete workspace setup and tour the library."),
      ).toBeVisible();

      await ownerKnowledge.openEntryVersion(
        org.slug,
        space.slug,
        "guides/onboarding",
        1,
      );
      await expect(
        owners.page.getByText("Version 1. Version 2 is in force."),
      ).toBeVisible();
      await expect(
        owners.page.getByText("Complete workspace setup first."),
      ).toBeVisible();
      await ownerKnowledge.expectNoEdit("Onboarding");

      await owners.page
        .getByRole("link", { name: "View current version", exact: true })
        .click();
      await expect(owners.page).toHaveURL(/\/guides\/onboarding$/);
      await expect(
        owners.page.getByText("Complete workspace setup and tour the library."),
      ).toBeVisible();
      await ownerKnowledge.openHistory("Onboarding");
      await expect(
        owners.page.getByRole("button", { name: /^v2\b/ }),
      ).toBeVisible();
      await owners.page.getByRole("button", { name: /^v1\b/ }).click();
      await expect(owners.page).toHaveURL(/\/history\?r=1$/);

      await writeKnowledgeEntry(
        owners,
        space,
        "guides/history",
        "Release history notes",
        "# Release history notes\n\nEarlier workspace changes live here.",
      );
      await owners.page.goto(
        ownerKnowledge.address(org.slug, space.slug, "guides", "history").href,
      );
      await expect(
        owners.page.getByText("Earlier workspace changes live here."),
      ).toBeVisible();

      const ruleEntry = await writeKnowledgeEntry(
        owners,
        space,
        "guides/session-rule",
        "Session rule",
        "# Session rule\n\nCheck space guidelines before writing.",
      );
      cliRecord(
        await owners.cli.run(
          "knowledge",
          "rule",
          ruleEntry.key,
          "--space",
          space.slug,
          "--version",
          "1",
          "--rule",
          "true",
        ),
      );
      await owners.page.goto(
        ownerKnowledge.address(org.slug, space.slug, "guides", "session-rule")
          .href,
      );
      await expect(
        owners.page.getByText(
          `Agents read this in full at the start of every session in ${spaceName}.`,
        ),
      ).toHaveCount(1);
      await ownerKnowledge.editBody(
        "Session rule",
        "# Session rule\n\nCheck space guidelines and confirm formatting before writing.",
        "Publish",
      );
      await expect(
        owners.page.getByText(
          "Check space guidelines and confirm formatting before writing.",
        ),
      ).toBeVisible();

      const movable = await writeKnowledgeEntry(
        owners,
        space,
        "guides/movable",
        "Movable notes",
        "# Movable notes\n\nInitial location text.",
      );
      await owners.page.goto(
        ownerKnowledge.address(org.slug, space.slug, "guides", "movable").href,
      );
      await ownerKnowledge.openEntryAction("Movable", "Edit entry");
      await owners.page
        .getByRole("radio", { name: "Write", exact: true })
        .click();
      await owners.page
        .getByRole("textbox", { name: "Body", exact: true })
        .fill("# Movable notes\n\nDraft edited before move.");
      cliRecord(
        await owners.cli.run(
          "knowledge",
          "move",
          movable.id,
          "--space",
          space.slug,
          "--to",
          "guides/moved-archive",
        ),
      );
      await writeKnowledgeEntry(
        owners,
        space,
        "guides/movable",
        "Replacement notes",
        "# Replacement notes\n\nFresh entry at old path.",
      );
      await owners.page
        .getByRole("button", { name: "Publish", exact: true })
        .click();
      await owners.page
        .getByRole("region", { name: "Publish this change?", exact: true })
        .getByRole("button", { name: "Publish", exact: true })
        .click();
      await expect(
        owners.page.getByRole("heading", {
          name: "Entry changed since you opened it",
          exact: true,
        }),
      ).toBeVisible();
      await owners.page.goto(
        ownerKnowledge.address(org.slug, space.slug, "guides", "movable").href,
      );
      await expect(
        owners.page.getByText("Fresh entry at old path."),
      ).toBeVisible();
    });

    await test.step("a contributor proposes an edit on Knowledge and a viewer sees no edit", async () => {
      await setRole("contributor");
      await members.page.goto(
        memberKnowledge.address(org.slug, space.slug, "guides", "onboarding")
          .href,
      );
      await expect(
        members.page.getByText(
          "Complete workspace setup and tour the library.",
        ),
      ).toBeVisible();
      await memberKnowledge.editBody(
        "Onboarding",
        "# Onboarding\n\nComplete workspace setup and check space policies.",
        "Ask for approval",
      );
      await expect(
        members.page
          .getByRole("status")
          .filter({ hasText: /sent for approval/i }),
      ).toBeVisible();

      await setRole("viewer");
      await members.page.goto(
        memberKnowledge.address(org.slug, space.slug, "guides", "onboarding")
          .href,
      );
      await expect(
        members.page.getByText(
          "Complete workspace setup and tour the library.",
        ),
      ).toBeVisible();
      await memberKnowledge.expectNoEdit("Onboarding");

      await setRole("admin");
    });

    await test.step("an owner moves, restores and removes an entry", async () => {
      await owners.page.goto(
        ownerKnowledge.address(org.slug, space.slug, "guides", "onboarding")
          .href,
      );
      await ownerKnowledge.moveToNewFolder("Onboarding", "Playbooks");
      await expect(owners.page).toHaveURL(
        /\/knowledge\/playbooks\/onboarding$/,
      );
      await expect(
        owners.page.getByText("Complete workspace setup and tour the library."),
      ).toBeVisible();

      await ownerKnowledge.restoreFromHistory("Onboarding", 1);
      await expect(owners.page).toHaveURL(
        /\/knowledge\/playbooks\/onboarding$/,
      );
      await expect(
        owners.page.getByText("Complete workspace setup first."),
      ).toBeVisible();

      await ownerKnowledge.removeEntry("Onboarding");
      await expect(owners.page.getByText(/Removed by /i)).toBeVisible();
      await owners.page
        .getByRole("button", { name: "History", exact: true })
        .click();
      await expect(owners.page).toHaveURL(/\/playbooks\/onboarding\/history$/);
    });
  } else {
    await test.step("the unreleased Knowledge page shows the link notice", async () => {
      await owners.page.goto(ownerKnowledge.address(org.slug, space.slug).href);
      await expectLinkNotice(owners.page);
    });
  }

  await test.step("the owner approves a gated agent join in the Inbox", async () => {
    if (!test.needs("surface.inbox")) return;
    await setRole("contributor");
    const applicant = await connect(org, member, "Applicant");
    cliRecord(
      await owners.cli.run("space", "change", space.slug, "--agent-ok", "true"),
    );
    await joinSpace(members, applicant, space, "Applicant");
    const requested = "Applicant";
    const inbox = new InboxPage(owners.page, web);
    await inbox.open(org.slug);
    await inbox.select(requested);
    await inbox.decide("Approve");
    await expect(
      owners.page.locator("[data-queue-row]").filter({ hasText: requested }),
    ).toBeHidden();
    await inbox.expectInAll(requested, "Approved");
    await setRole("admin");
  });

  await test.step("a removed person can't read or write the space", async () => {
    const work = await seedWork("removal", "working");
    if (test.needs("surface.space_pages")) {
      const membersPage = new SpaceMembersPage(
        owners.page,
        org.web ?? discovery.bases.web,
      );
      await membersPage.open(org.slug, space.slug);
      await membersPage.openMember(admin.name);
      await membersPage.startRemove(admin.name, spaceName);
      await membersPage.expectRemoveDialog(admin.name, "Reviewer");
      await membersPage.keepMember(admin.name);
      await membersPage.expectMemberListed(admin.name);
      await membersPage.startRemove(admin.name, spaceName);
      await membersPage.expectRemoveDialog(admin.name, "Reviewer");
      await membersPage.confirmRemove(admin.name);
      await membersPage.expectRemovedReceipt(admin.name, spaceName);
      await membersPage.filterFormer();
      await membersPage.expectMemberListed(admin.name);
      await membersPage.expectFormerAgent("Reviewer");
    } else {
      cliRecord(
        await owners.cli.run(
          "member",
          "remove",
          member.username,
          "--yes",
          "--space",
          space.slug,
        ),
      );
    }
    await checkDeparture(work, "disconnected by Lorebay");
    // TODO(#566): Check that a removed member can still find the Open Space.
    cliRefusal(
      await members.cli.run(
        "knowledge",
        "show",
        access.key,
        "--space",
        space.slug,
      ),
    );
    cliRefusal(await propose("later.md"));
  });
});
