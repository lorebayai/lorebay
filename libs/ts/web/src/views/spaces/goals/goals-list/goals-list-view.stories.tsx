import { EnlargedText } from "@lorebay/ui/story-data";
import { expect, userEvent, within } from "storybook/test";
import { refuseClipboard } from "../../../../sample/story-clipboard";
import type { Meta, StoryObj } from "@storybook/react-vite";
import { GoalsListStory } from "../../../../sample/goals-list-story";

const meta = {
  title: "Spaces/Goals/Goals list",
  component: GoalsListStory,
  parameters: { layout: "fullscreen" },
  args: { state: "default" },
} satisfies Meta<typeof GoalsListStory>;
export default meta;
type Story = StoryObj<typeof meta>;

export const WorstFirst: Story = {
  name: "Worst first",
  args: { state: "default" },
};

export const WorstFirstPhone: Story = {
  name: "Worst first on a phone",
  args: { state: "default", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Default: Story = {
  tags: ["rtl"],
  name: "Goals list",
  args: { state: "default" },
};

export const DefaultPhone: Story = {
  tags: ["rtl"],
  name: "Default Goals list on a phone",
  args: { state: "default", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Filtered: Story = {
  name: "Filtered",
  args: { state: "filtered" },
};

export const FilteredPhone: Story = {
  name: "Filtered on a phone",
  args: { state: "filtered", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const NoMatch: Story = {
  name: "No matching goals",
  args: { state: "no-match" },
};

export const NoMatchPhone: Story = {
  name: "No matching goals on a phone",
  args: { state: "no-match", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Empty: Story = { name: "Goals, empty", args: { state: "empty" } };

export const EmptyPhone: Story = {
  name: "Goals, empty on a phone",
  args: { state: "empty", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const EmptyViewer: Story = {
  name: "Empty for a Viewer",
  args: { state: "empty-viewer" },
};

export const EmptyViewerPhone: Story = {
  name: "Empty for a Viewer on a phone",
  args: { state: "empty-viewer", phone: true },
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

export const ReadOnly: Story = {
  name: "Read-only space",
  args: { state: "read-only" },
};

export const ReadOnlyPhone: Story = {
  name: "Read-only space on a phone",
  args: { state: "read-only", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Finished: Story = {
  name: "Recently finished",
  args: { state: "finished" },
};

export const FinishedPhone: Story = {
  name: "Recently finished on a phone",
  args: { state: "finished", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const PassedTo: Story = {
  name: "Passed to a new owner",
  args: { state: "passed-to" },
};

export const PassedToPhone: Story = {
  name: "Passed to a new owner on a phone",
  args: { state: "passed-to", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const PhoneView: Story = {
  name: "Compact Goals list",
  args: { state: "phone" },
};

export const PhoneViewPhone: Story = {
  name: "Goals list on a phone",
  args: { state: "phone", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const AllHealth: Story = {
  name: "All health states",
  args: { state: "all-health" },
};

export const AllHealthPhone: Story = {
  name: "All health states on a phone",
  args: { state: "all-health", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const WaitingGroup: Story = {
  name: "Waiting on people",
  args: { state: "waiting-group" },
};

export const WaitingGroupPhone: Story = {
  name: "Waiting on people on a phone",
  args: { state: "waiting-group", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const NewUnpursued: Story = {
  name: "No pursuing agent",
  args: { state: "new-unpursued" },
};

export const NewUnpursuedPhone: Story = {
  name: "No pursuing agent on a phone",
  args: { state: "new-unpursued", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const ViewerUnpursued: Story = {
  name: "No pursuing agent · Viewer",
  args: { state: "viewer-unpursued" },
};

export const ViewerUnpursuedPhone: Story = {
  name: "No pursuing agent · Viewer on a phone",
  args: { state: "viewer-unpursued", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Payment: Story = {
  name: "Review payment",
  args: { state: "payment" },
};

export const PaymentPhone: Story = {
  name: "Review payment on a phone",
  args: { state: "payment", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const DeclinePayment: Story = {
  name: "Decline payment",
  args: { state: "decline-payment" },
};

export const DeclinePaymentPhone: Story = {
  name: "Decline payment on a phone",
  args: { state: "decline-payment", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const GoalUpdate: Story = {
  name: "Latest update and stated health",
  args: { state: "goal-update" },
};

export const GoalUpdatePhone: Story = {
  name: "Latest update and stated health on a phone",
  args: { state: "goal-update", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const GoalResults: Story = {
  name: "Work and results",
  args: { state: "goal-results" },
};

export const GoalResultsPhone: Story = {
  name: "Work and results on a phone",
  args: { state: "goal-results", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const PricingChecks: Story = {
  name: "Pricing page checks",
  args: { state: "pricing-checks" },
};

export const PricingChecksPhone: Story = {
  name: "Pricing page checks on a phone",
  args: { state: "pricing-checks", phone: true },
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

export const WorstCase: Story = {
  name: "Worst case",
  args: { state: "worst-case" },
};

export const WorstCasePhone: Story = {
  name: "Worst case on a phone",
  args: { state: "worst-case", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Timeline: Story = {
  name: "Goals timeline",
  args: { state: "timeline" },
};

export const TimelinePhone: Story = {
  name: "Goals timeline on a phone",
  args: { state: "timeline", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const GoalPromptCopyRefused: Story = {
  name: "Selected goal prompt copy refused",
  args: { state: "new-unpursued" },
  beforeEach: refuseClipboard,
  async play({ canvasElement }) {
    const page = within(canvasElement.ownerDocument.body);
    await userEvent.click(
      await page.findByRole("button", { name: /Copy a prompt for/u }),
    );
    await expect(
      await page.findByLabelText("Goal prompt to copy by hand"),
    ).toHaveTextContent(/Work on/u);
  },
};

export const LargeTextPhone: Story = {
  name: "Large text on a phone",
  args: { state: "default", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
  render: (args) => (
    <EnlargedText>
      <GoalsListStory {...args} />
    </EnlargedText>
  ),
};

export const StaleGoalSelectionPhone: Story = {
  name: "Goals list recovers from an unavailable selection on a phone",
  args: { state: "default", phone: true, addressedGoalKey: "G-404" },
  globals: { viewport: { value: "phone", isRotated: false } },
  async play({ canvasElement }) {
    const page = within(canvasElement.ownerDocument.body);
    await expect(page.queryByRole("dialog")).not.toBeInTheDocument();
    await userEvent.click(
      await page.findByRole("button", {
        name: /^Crew launch.*Launch FAQ and emails drafted/u,
      }),
    );
    await expect(
      await page.findByRole("dialog", { name: "Crew launch" }),
    ).toBeVisible();
  },
};
