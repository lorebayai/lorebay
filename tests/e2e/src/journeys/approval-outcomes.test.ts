import { expect, test } from "../fixtures";
import { InboxPage } from "../pages/inbox";
import { FocusedRequestPage } from "../pages/request";
import { toolRecord } from "../flows";
import {
  approvalQuestion,
  setupApprovalOutcome,
} from "./approval-outcome-setup";

test("web/requests: keep a decline draft when the reader approves in another tab", async ({
  target,
  discovery,
  page,
  signIn,
  connect,
}) => {
  if (
    !test.needs("surface.inbox") ||
    !test.needs("surface.focused_view") ||
    !test.needs("surface.space_pages")
  )
    return;
  const setup = await setupApprovalOutcome({
    target,
    discovery,
    page,
    signIn,
    connect,
  });
  if (!setup) return;
  const { org, web, space, approval, tab } = setup;
  await new FocusedRequestPage(tab, web).openSpaceRequest(
    org.slug,
    space.slug,
    approval.key,
  );
  const record = tab.getByRole("region", { name: "Selected record" });
  await record.getByRole("button", { name: "Decline", exact: true }).click();
  const draft = "Wait for the facilitator’s edits.";
  await record.getByRole("textbox", { name: /Why decline/u }).fill(draft);

  const other = new InboxPage(await tab.context().newPage(), web);
  await other.open(org.slug);
  await other.select(approvalQuestion);
  await other.decide("Approve");

  await expect(record.getByText(draft, { exact: true })).toBeVisible();
  await expect(
    record.getByRole("button", { name: "Copy", exact: true }),
  ).toBeVisible();
});

test("web/catch-up/inbox: stop promising pickup after the agent reads the decision", async ({
  target,
  discovery,
  page,
  signIn,
  connect,
}) => {
  if (!test.needs("surface.inbox")) return;
  const setup = await setupApprovalOutcome({
    target,
    discovery,
    page,
    signIn,
    connect,
  });
  if (!setup) return;
  const { org, agent, approval, tab, inbox } = setup;
  await inbox.open(org.slug);
  await inbox.select(approvalQuestion);
  await inbox.decide("Decline");
  const record = tab.getByRole("region", { name: "Selected record" });
  await record
    .getByRole("textbox", { name: /Why decline/u })
    .fill("The corrected handouts are still in review.");
  await inbox.decide("Decline");
  const pickup = record.getByText("Finch hears it at its next call.", {
    exact: true,
  });
  await expect(pickup).toBeVisible();

  const read = toolRecord<{ receipts: { picked_up_at: string | null } }>(
    await agent.call("get_request", { request_id: approval.id }),
  );
  expect(read.receipts.picked_up_at).toBeTruthy();
  await tab.getByRole("tab", { name: "All", exact: true }).click();
  await inbox.select(approvalQuestion);
  await expect(
    record.getByRole("heading", { name: "You declined this" }),
  ).toBeVisible();
  await expect(pickup).toHaveCount(0);
});
