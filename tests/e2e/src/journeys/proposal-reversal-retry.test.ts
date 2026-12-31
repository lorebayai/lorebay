import type { Page, Route } from "@playwright/test";
import { at } from "../address";
import { expect, test } from "../fixtures";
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
  type RequestRecord,
} from "../flows";
import { newIdempotencyKey } from "../idempotency";

test("web/requests: Replay a proposal reversal after its reply is lost", async ({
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
  const hasRequest =
    test.needs("surface.focused_view") || test.needs("surface.space_pages");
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
  const { task_id } = toolRecord<{ task_id: string }>(
    await toolWrite(proposer, "start_task", {
      space_id: space.id,
      title: "Refine the crew guide",
    }),
  );
  const entries = [];
  for (const title of ["Shift checklist", "Weekend agenda", "Contact guide"]) {
    const entry = await createEntry(
      session,
      space,
      `crew/${title.toLowerCase().replaceAll(" ", "-")}`,
      title,
      `# ${title}\n\nFirst draft.`,
    );
    entries.push({ entry, title });
  }
  const response = await fetch(
    at(
      web,
      `api/v1/namespaces/${org.slug}/spaces/${space.slug}/knowledge/propose`,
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
        proposals: entries.map(({ entry, title }) => ({
          action: "change",
          target_key: entry.key,
          version: entry.version,
          content: `# ${title}\n\nUpdated for the next shift.`,
          rationale: "Refresh the crew guides",
        })),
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
  const { id, proposals } = cliRecord<RequestRecord>(
    await session.cli.run("request", "show", key, "--space", space.slug),
  );
  expect(proposals).toHaveLength(3);
  const [approval, decline] = proposals;
  if (!approval || !decline)
    throw new Error("Propose did not return the approval and decline targets");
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

  const inbox = at(web, `inbox?namespace=${org.slug}&request=${id}`);
  const review = at(web, `${org.slug}/${space.slug}/requests/${key}`);
  const tab = session.page;
  const control = (proposalId: string) =>
    tab.locator(`button[data-not-me-proposal="${proposalId}"]`);
  const undoAfterLostResponse = async (url: URL) => {
    await tab.goto(url.href);
    const row = tab.getByRole("button", { name: /Weekend agenda/i }).first();
    if ((await row.getAttribute("aria-expanded")) === "false")
      await row.click();
    const action = control(decline.id);
    await action.click();
    await expect(action).toHaveText("Undo");
    const { replies, stop } = await loseWriteReply(tab, '"state":"taken_back"');
    await action.click();
    await expect.poll(() => replies.length).toBe(2);
    expect(replies).toEqual(["write", "write"]);
    await expect(action).toHaveText("Not me");
    await stop();
  };

  if (hasInbox)
    await test.step("Inbox retries Undo after the write commits", () =>
      undoAfterLostResponse(inbox));
  if (hasRequest) {
    await test.step("the linked request retries Undo after the write commits", () =>
      undoAfterLostResponse(review));
    await test.step("the linked request replays a committed confirmation", async () => {
      await tab.goto(review.href);
      const approvalRow = tab
        .getByRole("button", { name: /Shift checklist/i })
        .first();
      if ((await approvalRow.getAttribute("aria-expanded")) === "false")
        await approvalRow.click();
      await control(approval.id).click();
      const confirm = tab.getByRole("button", {
        name: "Take it back",
        exact: true,
      });
      const { replies, stop } = await loseWriteReply(tab, "", true);
      await confirm.click();
      await expect.poll(() => replies.length).toBe(2);
      expect(replies).toEqual(["write", "write"]);
      await expect(confirm).toBeHidden();
      await expect(tab.getByText(/Taken back by.*Not me/u)).toBeVisible();
      await stop();
    });
  }
});

function resultOf(text: string) {
  if (text.includes('"kind":"write"')) return "write";
  return /"code":"([^"]+)"/u.exec(text)?.[1] ?? "unexpected";
}

async function loseWriteReply(
  page: Page,
  responseFragment: string,
  replay = false,
) {
  const replies: string[] = [];
  let action: string | undefined;
  const path = new URL(page.url()).pathname;
  const onPage = (url: URL) => url.pathname === path;
  const intercept = async (route: Route) => {
    const request = route.request();
    const currentAction = request.headers()["next-action"];
    if (!currentAction || (action && currentAction !== action)) {
      await route.continue();
      return;
    }
    const response = await route.fetch();
    const text = await response.text();
    if (
      action === undefined &&
      text.includes('"kind":"write"') &&
      text.includes(responseFragment)
    ) {
      action = currentAction;
      replies.push(resultOf(text));
      if (replay) {
        const repeat = await route.fetch();
        replies.push(resultOf(await repeat.text()));
        await route.fulfill({ response: repeat });
      } else {
        await route.abort("internetdisconnected");
      }
    } else {
      if (action === currentAction && replies.length === 1)
        replies.push(resultOf(text));
      await route.fulfill({ response });
    }
  };
  await page.route(onPage, intercept);
  return { replies, stop: () => page.unroute(onPage, intercept) };
}
