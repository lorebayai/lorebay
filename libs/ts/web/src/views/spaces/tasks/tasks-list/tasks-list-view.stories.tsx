import { expect, userEvent, waitFor, within } from "storybook/test";
import { refuseClipboard } from "../../../../sample/story-clipboard";
import { SpaceOverviewStory } from "../../../../sample/space-overview-story";
import type { Meta, StoryObj } from "@storybook/react-vite";
import { TasksListStory } from "../../../../sample/tasks-list-story";

const meta = {
  title: "Spaces/Tasks/Tasks list",
  component: TasksListStory,
  parameters: { layout: "fullscreen" },
  args: { state: "default" },
} satisfies Meta<typeof TasksListStory>;
export default meta;
type Story = StoryObj<typeof meta>;

export const EveryGroup: Story = {
  name: "Every group",
  args: { state: "default" },
};

export const EveryGroupPhone: Story = {
  name: "Every group on a phone",
  args: { state: "default", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Default: Story = {
  name: "Tasks list",
  args: { state: "default" },
};

export const DefaultPhone: Story = {
  name: "Tasks list on a phone",
  args: { state: "default", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const OneGroup: Story = {
  name: "One group",
  args: { state: "one-group" },
};

export const OneGroupPhone: Story = {
  name: "One group on a phone",
  args: { state: "one-group", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Burst: Story = { name: "Burst line", args: { state: "burst" } };

export const BurstPhone: Story = {
  name: "Burst line on a phone",
  args: { state: "burst", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Fold: Story = { name: "Fold", args: { state: "fold" } };

export const FoldPhone: Story = {
  name: "Fold on a phone",
  args: { state: "fold", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Empty: Story = {
  name: "Tasks list, empty",
  args: { state: "empty" },
};

export const EmptyPhone: Story = {
  name: "Tasks list, empty on a phone",
  args: { state: "empty", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const EmptyConnect: Story = {
  name: "Empty Connect",
  args: { state: "empty-connect" },
};

export const EmptyConnectPhone: Story = {
  name: "Empty · Connect your tool on a phone",
  args: { state: "empty-connect", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const EmptyViewer: Story = {
  name: "Empty · Viewer",
  args: { state: "empty-viewer" },
};

export const EmptyViewerPhone: Story = {
  name: "Empty · Viewer on a phone",
  args: { state: "empty-viewer", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const NoMatch: Story = {
  name: "No matching tasks",
  args: { state: "no-match" },
};

export const NoMatchPhone: Story = {
  name: "No matching tasks on a phone",
  args: { state: "no-match", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Panel: Story = {
  name: "In the side panel",
  args: { state: "panel" },
};

export const PanelPhone: Story = {
  name: "In the side panel on a phone",
  args: { state: "panel", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const WaitingPanel: Story = {
  name: "Answer a question",
  args: { state: "waiting-panel" },
};

export const WaitingPanelPhone: Story = {
  name: "Answer a question on a phone",
  args: { state: "waiting-panel", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const OtherPanel: Story = {
  name: "Waiting on someone else",
  args: { state: "other-panel" },
};

export const OtherPanelPhone: Story = {
  name: "Waiting on someone else on a phone",
  args: { state: "other-panel", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const WorkingPanel: Story = {
  name: "Working task",
  args: { state: "working-panel" },
};

export const WorkingPanelPhone: Story = {
  name: "Working task on a phone",
  args: { state: "working-panel", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const OpsWorking: Story = {
  name: "Working task · Ops & support",
  args: { state: "ops-working" },
};

export const OpsWorkingPhone: Story = {
  name: "Working task · Ops & support on a phone",
  args: { state: "ops-working", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const FailedPanel: Story = {
  name: "Failed task · Space owner",
  args: { state: "failed-panel" },
};

export const FailedPanelPhone: Story = {
  name: "Failed task · Space owner on a phone",
  args: { state: "failed-panel", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const FailedSponsor: Story = {
  name: "Failed task · Sponsor",
  args: { state: "failed-sponsor" },
};

export const FailedSponsorPhone: Story = {
  name: "Failed task · Sponsor on a phone",
  args: { state: "failed-sponsor", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const QuietPanel: Story = {
  name: "Quiet task",
  args: { state: "quiet-panel" },
};

export const QuietPanelPhone: Story = {
  name: "Quiet task on a phone",
  args: { state: "quiet-panel", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const PlannedPanel: Story = {
  name: "Planned task",
  args: { state: "planned-panel" },
};

export const PlannedPanelPhone: Story = {
  name: "Planned task on a phone",
  args: { state: "planned-panel", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const DeliveredPanel: Story = {
  name: "Delivered task",
  args: { state: "delivered-panel" },
};

export const DeliveredPanelPhone: Story = {
  name: "Delivered task on a phone",
  args: { state: "delivered-panel", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const CanceledPanel: Story = {
  name: "Canceled task",
  args: { state: "canceled-panel" },
};

export const CanceledPanelPhone: Story = {
  name: "Canceled task on a phone",
  args: { state: "canceled-panel", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Returned: Story = {
  name: "Returned task",
  args: { state: "returned" },
};

export const ReturnedPhone: Story = {
  name: "Returned task on a phone",
  args: { state: "returned", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const ReturnedSponsor: Story = {
  name: "Returned task · Sponsor",
  args: { state: "returned-sponsor" },
};

export const ReturnedSponsorPhone: Story = {
  name: "Returned task · Sponsor on a phone",
  args: { state: "returned-sponsor", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const OtherReview: Story = {
  name: "Review · waiting on Priya",
  args: { state: "other-review" },
};

export const OtherReviewPhone: Story = {
  name: "Review · waiting on Priya on a phone",
  args: { state: "other-review", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const MilesReview: Story = {
  name: "Review · waiting on Miles",
  args: { state: "miles-review" },
};

export const MilesReviewPhone: Story = {
  name: "Review · waiting on Miles on a phone",
  args: { state: "miles-review", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const OwnAgentReview: Story = {
  name: "Review · Elena’s own agent",
  args: { state: "own-agent-review" },
};

export const OwnAgentReviewPhone: Story = {
  name: "Review · Elena’s own agent on a phone",
  args: { state: "own-agent-review", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const ReviewRefused: Story = {
  name: "Review · Contributor’s own agent",
  args: { state: "review-refused" },
};

export const ReviewRefusedPhone: Story = {
  name: "Review · Contributor’s own agent on a phone",
  args: { state: "review-refused", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const ResultFold: Story = {
  name: "Review · One agent’s results",
  args: { state: "result-fold" },
};

export const ResultFoldPhone: Story = {
  name: "Review · One agent’s results on a phone",
  args: { state: "result-fold", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const ChangeRequest: Story = {
  name: "Request changes",
  args: { state: "change-request" },
};

export const ChangeRequestPhone: Story = {
  name: "Request changes on a phone",
  args: { state: "change-request", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const DeclineResult: Story = {
  name: "Decline result",
  args: { state: "decline-result" },
};

export const DeclineResultPhone: Story = {
  name: "Decline result on a phone",
  args: { state: "decline-result", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Changes: Story = {
  name: "Queued changes",
  args: { state: "changes" },
};

export const ChangesPhone: Story = {
  name: "Queued changes on a phone",
  args: { state: "changes", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const PhoneView: Story = { name: "Phone", args: { state: "phone" } };

export const PhoneViewPhone: Story = {
  name: "Phone",
  args: { state: "phone", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Loading: Story = { name: "Loading", args: { state: "loading" } };

export const LoadingPhone: Story = {
  name: "Loading on a phone",
  args: { state: "loading", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const NotFound: Story = {
  name: "Not found",
  args: { state: "not-found" },
};

export const NotFoundPhone: Story = {
  name: "Not found on a phone",
  args: { state: "not-found", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const NoAccess: Story = {
  name: "No access",
  args: { state: "no-access" },
};

export const NoAccessPhone: Story = {
  name: "No access on a phone",
  args: { state: "no-access", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Offline: Story = { name: "Offline", args: { state: "offline" } };

export const OfflinePhone: Story = {
  name: "Offline on a phone",
  args: { state: "offline", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const ReadOnly: Story = {
  name: "Read-only space",
  args: { state: "read-only" },
};

export const ReadOnlyPhone: Story = {
  name: "Read-only space on a phone",
  args: { state: "read-only", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const WorstCase: Story = {
  name: "Worst case",
  args: { state: "worst-case" },
  play: async ({ canvas, userEvent }) => {
    await userEvent.click(await canvas.findByRole("button", { name: "Next" }));
    await expect(
      await canvas.findByText("Couldn’t load more tasks."),
    ).toBeVisible();
  },
};

export const WorstCasePhone: Story = {
  ...WorstCase,
  name: "Worst case on a phone",
  args: { state: "worst-case", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const TwoWaitingRequests: Story = {
  name: "Two waiting requests",
  args: { state: "two-waiters" },
};

export const TwoWaitingRequestsPhone: Story = {
  name: "Two waiting requests on a phone",
  args: { state: "two-waiters", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const LiveNowTasksPanel: Story = {
  name: "Live now Tasks panel",
  render: () => <SpaceOverviewStory state="live-tasks-panel" />,
};

export const LiveNowTasksPanelPhone: Story = {
  name: "Live now Tasks panel on a phone",
  render: () => <SpaceOverviewStory state="live-tasks-panel" phone />,
  globals: { viewport: { value: "phone", isRotated: false } },
};

function copyListPrompt(
  fallback: string,
  expected: RegExp,
): NonNullable<Story["play"]> {
  return async ({ canvasElement }) => {
    const page = within(canvasElement.ownerDocument.body);
    await userEvent.click(
      await page.findByRole("button", { name: /Copy a prompt/u }),
    );
    await expect(await page.findByLabelText(fallback)).toHaveTextContent(
      expected,
    );
  };
}

export const ListPromptCopyRefused: Story = {
  name: "Tasks list prompt copy refused",
  args: { state: "default" },
  beforeEach: refuseClipboard,
  play: copyListPrompt(
    "Task prompt to copy by hand",
    /Start a task in Crew launch/u,
  ),
};

export const EmptyListPromptCopyRefused: Story = {
  name: "Empty Tasks list prompt copy refused",
  args: { state: "empty" },
  beforeEach: refuseClipboard,
  play: copyListPrompt(
    "Task prompt to copy by hand",
    /Start a task in Crew launch/u,
  ),
};

export const SelectedTaskPromptCopyRefused: Story = {
  name: "Selected task prompt copy refused",
  args: { state: "failed-sponsor" },
  beforeEach: refuseClipboard,
  async play({ canvasElement }) {
    const page = within(canvasElement.ownerDocument.body);
    await userEvent.click(
      await page.findByRole("button", { name: "Copy a prompt to retry" }),
    );
    await expect(
      await page.findByLabelText("Selected task prompt to copy by hand"),
    ).toHaveTextContent(/Start a new task linked to/u);
  },
};

export const ToReviewAndReturned: Story = {
  name: "To review and Returned",
  args: { state: "reviews-returned" },
  play: async ({ canvas, userEvent }) => {
    await expect(await canvas.findByText(/oldest 5 days/u)).toBeVisible();
    await expect(
      await canvas.findByText("Link to the Crew plan sheet before sharing."),
    ).toBeVisible();
    await userEvent.click(
      await canvas.findByRole("button", { name: "+ 4 more" }),
    );
    await expect(
      await canvas.findByRole("button", { name: "Show fewer" }),
    ).toBeVisible();
    await userEvent.click(
      await canvas.findByRole("button", { name: "Show fewer" }),
    );
    await expect(
      await canvas.findByRole("button", { name: "+ 4 more" }),
    ).toBeVisible();
  },
};

export const ToReviewAndReturnedPhone: Story = {
  ...ToReviewAndReturned,
  name: "To review and Returned on a phone",
  args: { state: "reviews-returned", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const ToReviewSingleQueue: Story = {
  name: "To review, single queue",
  args: { state: "reviews-single" },
  play: async ({ canvas }) => {
    await expect(
      await canvas.findByRole("button", { name: "+ 4 more, oldest first" }),
    ).toBeVisible();
  },
};

export const ToReviewSingleQueuePhone: Story = {
  ...ToReviewSingleQueue,
  name: "To review, single queue on a phone",
  args: { state: "reviews-single", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const MoreThanTwentyReviews: Story = {
  name: "More than twenty reviews",
  args: { state: "reviews-41" },
  play: async ({ canvas }) => {
    await expect(
      await canvas.findByText(/oldest 5 days or more/u),
    ).toBeVisible();
    await expect(await canvas.findByText("1–20 of 41")).toBeVisible();
  },
};

export const MoreThanTwentyReviewsPhone: Story = {
  ...MoreThanTwentyReviews,
  name: "More than twenty reviews on a phone",
  args: { state: "reviews-41", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const MoreThanTwentyReviewsPaging: Story = {
  name: "More than twenty reviews · paging",
  args: { state: "reviews-41-paging" },
  play: async ({ canvas, userEvent }) => {
    await expect(
      await canvas.findByText(/oldest 5 days or more/u),
    ).toBeVisible();
    await userEvent.click(
      await canvas.findByRole("button", { name: "+ 39 more" }),
    );
    await waitFor(async () => {
      await expect(canvas.getByText("1–20 of 41")).toBeVisible();
    });
    await userEvent.click(await canvas.findByRole("button", { name: "Next" }));
    await expect(
      await canvas.findByText("Couldn’t load more tasks."),
    ).toBeVisible();
    await userEvent.click(
      await canvas.findByRole("button", { name: "Try again" }),
    );
    await expect(await canvas.findByText("21–40 of 41")).toBeVisible();
    await userEvent.click(await canvas.findByRole("button", { name: "Next" }));
    await expect(await canvas.findByText("41–41 of 41")).toBeVisible();
    await expect(await canvas.findByText(/oldest 9 days$/u)).toBeVisible();
    await userEvent.click(
      await canvas.findByRole("button", { name: "Previous" }),
    );
    await expect(await canvas.findByText("21–40 of 41")).toBeVisible();
    await userEvent.click(
      await canvas.findByRole("button", { name: "Show fewer" }),
    );
    await expect(
      await canvas.findByRole("button", { name: "+ 39 more" }),
    ).toBeVisible();
  },
};

export const TwentyTwoReviewsPaging: Story = {
  name: "Twenty-two reviews · paging",
  args: { state: "reviews-22-paging" },
  play: async ({ canvas, userEvent }) => {
    await userEvent.click(
      await canvas.findByRole("button", { name: "+ 20 more" }),
    );
    await waitFor(async () => {
      await expect(canvas.getByText("1–20 of 22")).toBeVisible();
    });
    await userEvent.click(await canvas.findByRole("button", { name: "Next" }));
    await expect(
      await canvas.findByText("Couldn’t load more tasks."),
    ).toBeVisible();
    await userEvent.click(
      await canvas.findByRole("button", { name: "Try again" }),
    );
    await expect(await canvas.findByText("21–22 of 22")).toBeVisible();
    await expect(await canvas.findByText(/oldest 7 days$/u)).toBeVisible();
  },
};

export const ToReviewGroup: Story = {
  name: "To review group",
  args: { state: "reviews-group" },
  play: async ({ canvas }) => {
    await expect(await canvas.findByText("1–20 of 41")).toBeVisible();
  },
};

export const ToReviewGroupPhone: Story = {
  ...ToReviewGroup,
  name: "To review group on a phone",
  args: { state: "reviews-group", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};
