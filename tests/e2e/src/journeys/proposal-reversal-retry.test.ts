import type { Page, Route } from "@playwright/test";
import { at } from "../address";
import { expect, test, type Session } from "../fixtures";
import {
  agentNeeds,
  cliRecord,
  createEntry,
  joinSpace,
  needsWithRefusals,
  personAt,
  signInNeeds,
  spaceWith,
  toolRecord,
  toolWrite,
  type ProposalRecord,
  type RequestRecord,
  type Space,
} from "../flows";
import { newIdempotencyKey } from "../idempotency";
import type { Agent } from "../mcp";

test("web/requests: Check a proposal reversal after its reply is lost", async ({
  target,
  discovery,
  page,
  signIn,
  connect,
}) => {
  const org = await target.makeOrg(2);
  if (
    !(await needsWithRefusals(
      { discovery, page, org },
      ...signInNeeds,
      "surface.web_api",
      ...agentNeeds,
    ))
  )
    return;
  const hasInbox = test.needs("surface.inbox");
  const hasSpacePages = test.needs("surface.space_pages");
  const hasFocusedView = test.needs("surface.focused_view");
  const hasRequest = hasSpacePages && hasFocusedView;
  if (!hasInbox && !hasRequest) return;
  const owner = personAt(org, 0);
  const writer = personAt(org, 1);
  const session = await signIn(org, owner);
  const web = org.web ?? discovery.bases.web;
  const space = await spaceWith(session, `Crew replay ${owner.username}`, [
    [writer, "contributor"],
  ]);
  const [proposer, relayer] = await Promise.all([
    connect(org, writer, "Guide writer"),
    connect(org, owner, "Crew relay"),
  ]);
  await joinSpace(await signIn(org, writer), proposer, space, "Guide writer");
  await joinSpace(session, relayer, space, "Crew relay");
  const { id, key, approval, decline } = await relayCrewBatch({
    api: discovery.bases.api,
    namespace: org.slug,
    session,
    space,
    proposer,
    relayer,
  });
  const inbox = at(web, `inbox?namespace=${org.slug}&request=${id}`);
  const review = at(web, `${org.slug}/${space.slug}/requests/${key}`);
  if (hasInbox)
    await test.step("Inbox checks Undo after the write commits", () =>
      undoAfterLostResponse(session.page, inbox, decline));
  if (hasRequest) {
    await test.step("the linked request checks Undo after the write commits", () =>
      undoAfterLostResponse(session.page, review, decline));
    await test.step("the linked request checks a committed confirmation", () =>
      confirmAfterLostResponse(session.page, review, approval));
  }
});

async function createCrewEntry(session: Session, space: Space, title: string) {
  const entry = await createEntry(
    session,
    space,
    `crew/${title.toLowerCase().replaceAll(" ", "-")}`,
    title,
    `# ${title}\n\nFirst draft.`,
  );
  return { ...entry, title };
}

type CrewProposal = ProposalRecord & {
  readonly target: { readonly id: string };
};
type ProposalControl = { id: string; title: string };

async function relayCrewBatch({
  api,
  namespace,
  session,
  space,
  proposer,
  relayer,
}: {
  api: string;
  namespace: string;
  session: Session;
  space: Space;
  proposer: Agent;
  relayer: Agent;
}) {
  const { task_id } = toolRecord<{ task_id: string }>(
    await toolWrite(proposer, "start_task", {
      space_id: space.id,
      title: "Refine the crew guide",
    }),
  );
  const checklist = await createCrewEntry(session, space, "Shift checklist");
  const agenda = await createCrewEntry(session, space, "Weekend agenda");
  const waiting = await createCrewEntry(session, space, "Contact guide");
  const response = await fetch(
    at(
      api,
      `v1/namespaces/${namespace}/spaces/${space.slug}/knowledge/propose`,
    ),
    {
      method: "POST",
      headers: {
        "Content-Type": "application/json",
        Authorization: `Bearer ${proposer.token}`,
        "Idempotency-Key": newIdempotencyKey(),
      },
      body: JSON.stringify({
        task_id,
        proposals: [checklist, agenda, waiting].map(
          ({ key, version, title }) => ({
            action: "change",
            target_key: key,
            version,
            content: `# ${title}\n\nUpdated for the next shift.`,
            rationale: "Refresh the crew guides",
          }),
        ),
      }),
    },
  );
  expect(
    response.ok,
    response.ok ? "" : await response.clone().text(),
  ).toBeTruthy();
  const result = (await response.json()) as { requests: { key: string }[] };
  const key = result.requests[0]?.key;
  if (!key) throw new Error("Propose did not return the batch's request key");
  const { id, proposals } = cliRecord<
    Omit<RequestRecord, "proposals"> & { proposals: readonly CrewProposal[] }
  >(await session.cli.run("request", "show", key, "--space", space.slug));
  expect(proposals).toHaveLength(3);
  const approval = proposals.find(({ target }) => target.id === checklist.id);
  const decline = proposals.find(({ target }) => target.id === agenda.id);
  if (!approval || !decline)
    throw new Error("Propose did not return the checklist and agenda targets");
  const approveQuote = "Yes, use the updated checklist for the next shift.";
  const declineQuote = "Keep the weekend agenda as it is.";
  toolRecord(
    await toolWrite(relayer, "approve_knowledge", {
      proposal_id: approval.id,
      hash: approval.hash,
      quote: approveQuote,
    }),
  );
  toolRecord(
    await toolWrite(relayer, "decline_knowledge", {
      proposal_id: decline.id,
      hash: decline.hash,
      reason: "not_needed",
      quote: declineQuote,
    }),
  );

  return {
    id,
    key,
    approval: { id: approval.id, title: checklist.title },
    decline: { id: decline.id, title: agenda.title },
  };
}

async function openProposal(
  page: Page,
  url: URL,
  { id, title }: ProposalControl,
) {
  await page.goto(url.href);
  const row = page.getByRole("button", { name: title }).first();
  if ((await row.getAttribute("aria-expanded")) === "false") await row.click();
  return page.locator(`button[data-not-me-proposal="${id}"]`);
}

async function undoAfterLostResponse(
  page: Page,
  url: URL,
  decline: ProposalControl,
) {
  const action = await openProposal(page, url, decline);
  await action.click();
  await expect(action).toHaveText("Undo");
  const wire = await loseWriteReply(page, "undo");
  try {
    await action.click();
    await expect.poll(wire.checks).toBe(1);
    await expect(action).toHaveText("Not me");
    expect(wire.writes()).toBe(1);
  } finally {
    await wire.stop();
  }
}

async function confirmAfterLostResponse(
  page: Page,
  url: URL,
  approval: ProposalControl,
) {
  const action = await openProposal(page, url, approval);
  await action.click();
  const confirm = page.getByRole("button", {
    name: "Take it back",
    exact: true,
  });
  const wire = await loseWriteReply(page, "confirm");
  try {
    await confirm.click();
    await expect.poll(wire.checks).toBe(1);
    await expect(confirm).toBeHidden();
    await expect(page.getByText(/Taken back by.*Not me/u)).toBeVisible();
    expect(wire.writes()).toBe(1);
  } finally {
    await wire.stop();
  }
}

async function loseWriteReply(page: Page, phase: "undo" | "confirm") {
  let key: string | undefined;
  let writeAction: string | undefined;
  let writes = 0;
  let checks = 0;
  const path = new URL(page.url()).pathname;
  const onPage = (url: URL) => url.pathname === path;
  const intercept = async (route: Route) => {
    const request = route.request();
    const action = request.headers()["next-action"];
    if (!action) return route.fallback();
    const body = request.postData() ?? "";
    if (body.includes(`"phase":"${phase}"`)) {
      // The focused request names the key in its input. Inbox passes it after the intent.
      key ??=
        /"idempotencyKey":"([^"]+)"/u.exec(body)?.[1] ??
        Array.from(body.matchAll(/"([0-9a-f-]{36})"\]/gu)).at(-1)?.[1];
    }
    if (!key) return route.fallback();
    const isCheck = body.includes(`"key":"${key}"`);
    if (writeAction && action !== writeAction && !isCheck)
      return route.fallback();
    if (action === writeAction) writes++;
    const response = await route.fetch();
    const text = await response.text();
    if (
      !writeAction &&
      text.includes('"kind":"write"') &&
      (phase === "confirm" || text.includes('"state":"taken_back"'))
    ) {
      writeAction = action;
      writes++;
      return route.abort("connectionreset");
    }
    if (writeAction && isCheck && text.includes('"value":"accepted"')) checks++;
    return route.fulfill({ response });
  };
  await page.route(onPage, intercept);
  return {
    writes: () => writes,
    checks: () => checks,
    stop: () => page.unrouteAll({ behavior: "wait" }),
  };
}
