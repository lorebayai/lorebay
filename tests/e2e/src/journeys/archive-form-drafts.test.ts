import type { Locator, Page } from "@playwright/test";

import { at } from "../address";
import { expect, test } from "../fixtures";
import {
  agentNeeds,
  confirmCli,
  createEntry,
  joinSpace,
  needsWithRefusals,
  personAt,
  proposeEntryChange,
  signInNeeds,
  spaceWith,
  toolRecord,
  toolWrite,
  type Space,
  type TaskRecord,
} from "../flows";
import type { Agent } from "../mcp";
import { KnowledgePage } from "../pages/knowledge";
import { FocusedRequestPage } from "../pages/request";
import { TaskPage } from "../pages/tasks";

async function writeDecline(scope: Page | Locator, words: string) {
  await scope.getByRole("button", { name: /^Decline(?:…)?$/u }).click();
  const reason = scope.getByRole("textbox", { name: /Why decline/u });
  await reason.fill(words);
  return reason;
}

async function expectReadOnlyDraft(field: Locator, words: string) {
  await expect(field).toHaveValue(words);
  await expect(field).not.toBeEditable();
}

async function startTask(agent: Agent, space: Space, title: string) {
  return toolRecord<TaskRecord>(
    await toolWrite(agent, "start_task", { space_id: space.id, title }),
  );
}

async function askToPrint(agent: Agent, space: Space, task: TaskRecord) {
  const { items } = toolRecord<{ items: { caller_person_id: string }[] }>(
    await agent.call("list_spaces", {}),
  );
  return toolRecord<{ key: string }>(
    await toolWrite(agent, "ask_approval", {
      task_id: task.task_id,
      space_id: space.id,
      to: items[0]?.caller_person_id,
      action: "Print the workshop handouts",
      values: [{ name: "Quantity", value: "30" }],
    }),
  );
}

async function failDecline(page: Page, words: string) {
  const path = new URL(page.url()).pathname;
  let lost = false;
  await page.route(
    (url) => url.pathname === path,
    (route) => {
      // Only the decline is lost: the page then asks the server whether it arrived.
      if (lost || !route.request().postData()?.includes(words))
        return route.continue();
      lost = true;
      return route.abort("connectionreset");
    },
  );
  const drawer = page.getByRole("dialog");
  const reason = await writeDecline(drawer, words);
  const decline = drawer.getByRole("button", { name: "Decline", exact: true });
  await decline.click();
  await expect(
    drawer.getByText("Your decision didn’t arrive. Choose again."),
  ).toBeVisible();
  await expect(reason).toHaveValue(words);
  await expect(decline).toBeEnabled();
}

test("web/spaces/spaces: Keep an Add people draft when the space is archived", async ({
  target,
  discovery,
  page,
  signIn,
}) => {
  const org = await target.makeOrg(2);
  if (
    !(await needsWithRefusals(
      { discovery, page, org },
      ...signInNeeds,
      "surface.web_api",
      "surface.live",
      "surface.space_pages",
    ))
  )
    return;

  const owner = await signIn(org, personAt(org, 0));
  const space = await spaceWith(owner, "Workshop helpers");
  const web = org.web ?? discovery.bases.web;
  await owner.page.goto(at(web, `${org.slug}/${space.slug}/members`).href);
  const opener = owner.page.getByRole("button", { name: "Add people" });
  await opener.click();
  const dialog = owner.page.getByRole("dialog");
  const name = dialog.getByRole("searchbox");
  const draft = personAt(org, 1).username;
  await name.fill(draft);
  const personChoice = dialog.getByRole("combobox", {
    name: "Person",
    exact: true,
  });
  if (await personChoice.isVisible()) {
    await personChoice.click();
    await owner.page.getByRole("option", { name: draft, exact: true }).click();
  }
  const add = dialog.getByRole("button", { name: "Add", exact: true });
  await expect(add).toBeEnabled();

  await confirmCli(owner, "space", "archive", space.id);
  await expectReadOnlyDraft(name, draft);
  await expect(add).toBeDisabled();
  await dialog.getByRole("button", { name: "Cancel", exact: true }).click();
  await expect(dialog).toHaveCount(0);
  await expect(opener).toHaveCount(0);
});

test("web/spaces/tasks: Keep approval decline reasons on the task and request after archive", async ({
  target,
  discovery,
  page,
  signIn,
  connect,
}) => {
  const org = await target.makeOrg(1);
  if (
    !(await needsWithRefusals(
      { discovery, page, org },
      ...signInNeeds,
      ...agentNeeds,
      "surface.web_api",
      "surface.live",
      "surface.space_pages",
      "surface.focused_view",
    ))
  )
    return;

  const person = personAt(org, 0);
  const owner = await signIn(org, person);
  const space = await spaceWith(owner, `Workshop drafts ${person.username}`);
  const agent = await connect(org, person, "Workshop planner");
  await joinSpace(owner, agent, space, "Workshop planner");
  const task = await startTask(agent, space, "Prepare the workshop");
  const approval = await askToPrint(agent, space, task);
  const web = org.web ?? discovery.bases.web;
  const request = await owner.page.context().newPage();
  const failed = await owner.page.context().newPage();
  await new TaskPage(owner.page, web).open(org.slug, space.slug, task.key);
  await new FocusedRequestPage(request, web).openSpaceRequest(
    org.slug,
    space.slug,
    approval.key,
  );
  await failed.goto(request.url());
  const words = "Wait for the facilitator’s edits.";
  const drawer = request.getByRole("dialog");
  const [taskReason] = await Promise.all([
    writeDecline(owner.page, words),
    writeDecline(drawer, words),
  ]);
  await failDecline(failed, "We also need a larger print size.");

  await confirmCli(owner, "space", "archive", space.id);
  await expect(
    failed.getByRole("button", { name: "Decline", exact: true }),
  ).toHaveCount(0);
  const keptReason = failed.getByText("We also need a larger print size.", {
    exact: true,
  });
  await expect(keptReason).toHaveCount(1);
  await expect(keptReason).toBeVisible();
  await expect(failed.getByText(/Reconnect and try again/u)).toHaveCount(0);

  await owner.page.bringToFront();
  await expectReadOnlyDraft(taskReason, words);
  await expect(
    owner.page.getByRole("button", { name: "Decline approval", exact: true }),
  ).toBeDisabled();
  await request.bringToFront();
  await expect(drawer.getByText(words, { exact: true })).toBeVisible();
  await expect(
    drawer.getByRole("button", { name: "Decline", exact: true }),
  ).toHaveCount(0);
});

test("web/spaces/knowledge: Keep a decline reason when archive withdraws the change", async ({
  target,
  discovery,
  page,
  signIn,
  connect,
}) => {
  const org = await target.makeOrg(1);
  if (
    !(await needsWithRefusals(
      { discovery, page, org },
      ...signInNeeds,
      ...agentNeeds,
      "surface.web_api",
      "surface.live",
      "surface.space_pages",
      "surface.focused_view",
    ))
  )
    return;

  const person = personAt(org, 0);
  const owner = await signIn(org, person);
  const space = await spaceWith(owner, "Workshop guides");
  const entry = await createEntry(
    owner,
    space,
    "checklist.md",
    "Workshop checklist",
    "Bring printed instructions.",
  );
  const agent = await connect(org, person, "Workshop editor");
  await joinSpace(owner, agent, space, "Workshop editor");
  const task = await startTask(agent, space, "Update the checklist");
  const proposal = await proposeEntryChange(
    agent,
    task.task_id,
    entry.id,
    entry.version,
    "Share instructions by email.",
  );
  const web = org.web ?? discovery.bases.web;
  const queue = new KnowledgePage(owner.page, web);
  const focused = await owner.page.context().newPage();
  await queue.openReview(org.slug, space.slug);
  await queue.openReviewRow("Checklist.md");
  await focused.goto(
    queue.requestAddress(org.slug, space.slug, proposal.key).href,
  );
  const words = "Some attendees need a printed copy.";
  const fields = await Promise.all([
    writeDecline(owner.page, words),
    writeDecline(focused, words),
  ]);

  await confirmCli(owner, "space", "archive", space.id);
  for (const field of fields) await expectReadOnlyDraft(field, words);
  for (const surface of [owner.page, focused]) {
    const dialog = surface.getByRole("dialog", {
      name: "Decline this change?",
    });
    await expect(
      dialog.getByRole("button", { name: "Decline", exact: true }),
    ).toBeDisabled();
    await dialog.getByRole("button", { name: "Cancel", exact: true }).click();
    await expect(
      surface.getByRole("textbox", { name: /Why decline/u }),
    ).toHaveCount(0);
  }
});
