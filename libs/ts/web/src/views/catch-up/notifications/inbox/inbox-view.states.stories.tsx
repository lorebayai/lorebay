import type { Meta, StoryObj } from "@storybook/react-vite";
import { expect, userEvent, within } from "storybook/test";
import { focusedRecoverySample } from "../../../../sample/focused-request";
import { requests } from "../../../../sample/inbox";
import { InboxStatesStory } from "../../../../sample/inbox-states";
import { reviseInStory } from "../../../../sample/story-revision";

const meta = {
  title: "Catch-up/Notifications/Inbox/States",
  component: InboxStatesStory,
  parameters: { layout: "fullscreen" },
} satisfies Meta<typeof InboxStatesStory>;
export default meta;
type Story = StoryObj<typeof meta>;

function onPhone({ args }: Story): Story {
  return {
    args: { ...args, phone: true },
    globals: { viewport: { value: "phone", isRotated: false } },
  };
}

export const StaleRequestAddress: Story = {
  name: "The request address no longer applies",
  args: { staleAddress: true },
  async play({ canvas }) {
    await expect(
      await canvas.findByText("The request you opened no longer applies."),
    ).toBeVisible();
    await expect(
      canvas.queryByRole("region", { name: "Selected record" }),
    ).not.toBeInTheDocument();
  },
};

export const StaleRequestAddressPhone: Story = {
  name: "The request address no longer applies · phone",
  ...onPhone(StaleRequestAddress),
  async play(context) {
    await StaleRequestAddress.play?.(context);
    const tabs = context.canvas.getByRole("tablist");
    const all = within(tabs).getByRole("tab", { name: /^All$/u });
    await expect(tabs.closest('[data-page-column="record"]')).toHaveAttribute(
      "data-phone",
      "true",
    );
    await expect(all).toBeVisible();
    await expect(
      Math.floor(all.getBoundingClientRect().right),
    ).toBeLessThanOrEqual(Math.ceil(tabs.getBoundingClientRect().right));
  },
};

export const StaleRequestAddressAll: Story = {
  name: "The request address no longer applies · All",
  args: { ...StaleRequestAddress.args, tab: "all" },
  async play(context) {
    await StaleRequestAddress.play?.(context);
    await expect(
      context.canvas.getByRole("tab", { name: "All", selected: true }),
    ).toBeVisible();
    const list = context.canvasElement.querySelector("[data-no-pane]");
    await expect(list).toBeVisible();
  },
};

export const LongFilter: Story = {
  name: "A long filter label and many values",
  args: { filters: { space: ["field-operations"], kind: ["Question"] } },
};
export const LongFilterPhone: Story = {
  name: "A long filter label and many values · phone",
  ...onPhone(LongFilter),
};

export const LargeCounts: Story = {
  name: "Counts past 99",
  args: { count: 148, blocking: 104 },
};
export const LargeCountsPhone: Story = {
  name: "Counts past 99 · phone",
  ...onPhone(LargeCounts),
};

export const NoneBlocking: Story = {
  name: "None blocking",
  args: { blocking: 0 },
};
export const NoneBlockingPhone: Story = {
  name: "None blocking · phone",
  ...onPhone(NoneBlocking),
};

export const MoreRequests: Story = {
  name: "More requests",
  args: { older: "idle", olderFailures: 1 },
};
export const MoreRequestsPhone: Story = {
  name: "More requests · phone",
  ...onPhone(MoreRequests),
};

export const MoreRequestsFailed: Story = {
  name: "More requests didn’t load",
  args: { older: "error" },
};
export const MoreRequestsFailedPhone: Story = {
  name: "More requests didn’t load · phone",
  ...onPhone(MoreRequestsFailed),
};

export const AllEnd: Story = {
  name: "All · the end",
  args: { tab: "all", older: "done" },
};
export const AllEndPhone: Story = {
  name: "All · the end · phone",
  ...onPhone(AllEnd),
};

export const FailedWrite: Story = {
  name: "One write got no answer",
  args: { failedWrites: 1 },
};
export const FailedWritePhone: Story = {
  name: "One write got no answer · phone",
  ...onPhone(FailedWrite),
};

export const FailedWrites: Story = {
  name: "Several writes got no answer",
  args: { failedWrites: 3 },
};
export const FailedWritesPhone: Story = {
  name: "Several writes got no answer · phone",
  ...onPhone(FailedWrites),
};

export const EarlierView: Story = {
  name: "The last view after a failed read",
  args: { readError: "The Inbox couldn’t load.", status: "stale" },
};
export const EarlierViewPhone: Story = {
  name: "The last view after a failed read · phone",
  ...onPhone(EarlierView),
};

export const TakeBack: Story = {
  name: "Take back a decision with many effects",
  args: { takeBack: 8, takeBackEnds: "refused" },
};
export const TakeBackPhone: Story = {
  name: "Take back a decision with many effects · phone",
  ...onPhone(TakeBack),
};

export const TakeBackOne: Story = {
  name: "Take back a decision with one effect",
  args: { takeBack: 1, takeBackEnds: "failed" },
};
export const TakeBackOnePhone: Story = {
  name: "Take back a decision with one effect · phone",
  ...onPhone(TakeBackOne),
};

export const TakeBackNone: Story = {
  name: "Take back a decision with nothing to undo",
  args: { takeBack: 0 },
};
export const TakeBackNonePhone: Story = {
  name: "Take back a decision with nothing to undo · phone",
  ...onPhone(TakeBackNone),
};

async function typeInInboxThenClose(canvasElement: HTMLElement, phone = false) {
  const body = within(canvasElement.ownerDocument.body);
  if (phone) {
    await userEvent.click(
      await body.findByRole("button", { name: /More answers/i }),
    );
  }
  await userEvent.click(
    await body.findByRole("button", { name: /Write another answer/i }),
  );
  await userEvent.type(
    await body.findByRole("textbox"),
    focusedRecoverySample.unsentText,
  );
  reviseInStory();
}

export const ClosedWithdrawnInInbox: Story = {
  name: "Question closed while open in Inbox · withdrawn",
  args: {
    closeFirstQuestion: {
      reason: "withdrawn",
      asker: requests[0].asker,
    },
  },
  play: async ({ canvasElement, canvas }) => {
    await typeInInboxThenClose(canvasElement);
    await expect(
      await canvas.findByText(/withdrew this question\./i),
    ).toBeVisible();
    await expect(
      canvas.getByText(focusedRecoverySample.unsentText),
    ).toBeVisible();
  },
};

export const ClosedWithdrawnInInboxPhone: Story = {
  name: "Question closed while open in Inbox · withdrawn · phone",
  args: {
    ...ClosedWithdrawnInInbox.args,
    phone: true,
  },
  globals: { viewport: { value: "phone", isRotated: false } },
  play: async ({ canvasElement }) => {
    await typeInInboxThenClose(canvasElement, true);
    const body = within(canvasElement.ownerDocument.body);
    await expect(
      await body.findByText(/withdrew this question\./i),
    ).toBeVisible();
    await expect(
      body.getByText(focusedRecoverySample.unsentText),
    ).toBeVisible();
  },
};

export const ClosedNoAccessInInbox: Story = {
  name: "Question closed while open in Inbox · access refused",
  args: {
    closeFirstQuestion: { reason: "no-access" },
  },
  play: async ({ canvasElement, canvas }) => {
    await typeInInboxThenClose(canvasElement);
    await expect(
      await canvas.findByText(/You don’t have access\./i),
    ).toBeVisible();
    await expect(canvas.queryByText(requests[0].question)).toBeNull();
    await expect(
      canvas.getByText(focusedRecoverySample.unsentText),
    ).toBeVisible();
  },
};

export const ClosedNoAccessInInboxPhone: Story = {
  name: "Question closed while open in Inbox · access refused · phone",
  args: {
    ...ClosedNoAccessInInbox.args,
    phone: true,
  },
  globals: { viewport: { value: "phone", isRotated: false } },
  play: async ({ canvasElement }) => {
    await typeInInboxThenClose(canvasElement, true);
    const body = within(canvasElement.ownerDocument.body);
    await expect(
      await body.findByText(/You don’t have access\./i),
    ).toBeVisible();
    await expect(body.queryByText(requests[0].question)).toBeNull();
    await expect(
      body.getByText(focusedRecoverySample.unsentText),
    ).toBeVisible();
  },
};
