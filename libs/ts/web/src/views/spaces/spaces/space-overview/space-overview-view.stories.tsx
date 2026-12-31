import { expect, userEvent, waitFor, within } from "storybook/test";
import { personalFirstSpaceStory } from "../../../../sample/personal-first-space-story";
import type { Meta, StoryObj } from "@storybook/react-vite";
import { SpaceOverviewStory } from "../../../../sample/space-overview-story";
import { SpaceDataStory } from "../../../../sample/space-overview-space-story";

const meta = {
  title: "Spaces/Spaces/Space overview",
  component: SpaceOverviewStory,
  parameters: { layout: "fullscreen" },
} satisfies Meta<typeof SpaceOverviewStory>;
export default meta;
type Story = StoryObj<typeof meta>;

export const Balanced: Story = {
  name: "Balanced",
  args: { state: "balanced" },
};

export const BalancedPhone: Story = {
  name: "Balanced on a phone",
  args: { state: "balanced", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const AnswerableWithFailed: Story = {
  name: "Answerable question with failed tasks",
  args: { state: "answerable" },
};

export const AnswerableWithFailedPhone: Story = {
  name: "Answerable question with failed tasks on a phone",
  args: { state: "answerable", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Conflict: Story = {
  name: "Layout changed",
  args: { state: "conflict" },
};

export const ConflictPhone: Story = {
  name: "Layout changed on a phone",
  args: { state: "conflict", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Contributor: Story = {
  name: "Contributor",
  args: { state: "contributor" },
};

export const ContributorPhone: Story = {
  name: "Contributor on a phone",
  args: { state: "contributor", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Default: Story = {
  name: "Shared layout",
  args: { state: "default" },
};

export const DefaultPhone: Story = {
  name: "Shared layout on a phone",
  args: { state: "default", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Direct: Story = {
  name: "Default address",
  args: { state: "direct" },
};

export const DirectPhone: Story = {
  name: "Default address on a phone",
  args: { state: "direct", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Editing: Story = { name: "Editing", args: { state: "editing" } };

export const EditingPhone: Story = {
  name: "Editing on a phone",
  args: { state: "editing", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const EditMovedPhone: Story = {
  name: "Editing · a widget moved on a phone",
  args: { state: "editing", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
  async play({ canvasElement }) {
    const page = within(canvasElement.ownerDocument.body);
    const dialog = await page.findByRole("dialog", { name: "Edit layout" });
    const grip = await within(dialog).findByRole("button", {
      name: "Reorder \u2068Goals\u2069",
    });
    // The sheet moves focus in after it opens and would take it off the grip.
    await waitFor(() =>
      expect(dialog.contains(dialog.ownerDocument.activeElement)).toBe(true),
    );
    grip.focus();
    await userEvent.keyboard(" {ArrowDown} ");
    await expect(dialog).toBeVisible();
  },
};

export const Failed: Story = {
  name: "Widget failed",
  args: { state: "failed" },
};

export const FailedPhone: Story = {
  name: "Widget failed on a phone",
  args: { state: "failed", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Gallery: Story = {
  name: "Widget gallery",
  args: { state: "gallery" },
};

export const GalleryPhone: Story = {
  name: "Widget gallery on a phone",
  args: { state: "gallery", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const GoalPush: Story = {
  name: "Goal push · deadlines timeline",
  args: { state: "goal-push" },
};

export const GoalPushPhone: Story = {
  name: "Goal push · deadlines timeline on a phone",
  args: { state: "goal-push", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Loading: Story = { name: "Loading", args: { state: "loading" } };

export const LoadingPhone: Story = {
  name: "Loading on a phone",
  args: { state: "loading", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const NewSpace: Story = {
  name: "New space",
  args: { state: "new-space" },
};

export const NewSpacePhone: Story = {
  name: "New space on a phone",
  args: { state: "new-space", phone: true },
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

export const NotFound: Story = {
  name: "Not found",
  args: { state: "not-found" },
};

export const NotFoundPhone: Story = {
  name: "Not found on a phone",
  args: { state: "not-found", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Offline: Story = { name: "Offline", args: { state: "offline" } };

export const OfflinePhone: Story = {
  name: "Offline on a phone",
  args: { state: "offline", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Phone: Story = {
  name: "Phone",
  args: { state: "phone", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const PhoneNewSpace: Story = {
  name: "Phone · new space on a phone",
  args: { state: "phone-new-space", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const PhoneNewSpacePhone: Story = {
  name: "Phone · new space on a phone",
  args: { state: "phone-new-space", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const ReadOnly: Story = {
  name: "Read-only hold",
  args: { state: "read-only" },
};

export const ReadOnlyPhone: Story = {
  name: "Read-only hold on a phone",
  args: { state: "read-only", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const EmptySpaceViewer: Story = {
  args: { state: "empty-space-viewer" },
};

export const EmptySpaceViewerPhone: Story = {
  args: { state: "empty-space-viewer", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const EmptySpaceOffline: Story = {
  args: { state: "empty-space-offline" },
};

export const EmptySpaceOfflinePhone: Story = {
  args: { state: "empty-space-offline", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Viewer: Story = {
  name: "Viewer Overview",
  args: { state: "viewer" },
};

export const ViewerPhone: Story = {
  name: "Viewer on a phone",
  args: { state: "viewer", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const WidgetSuggestion: Story = {
  name: "Deadline suggestion",
  args: { state: "widget-suggestion" },
};

export const WidgetSuggestionPhone: Story = {
  name: "Deadline suggestion on a phone",
  args: { state: "widget-suggestion", phone: true },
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

export const Overview: Story = { name: "Overview", args: { state: "default" } };

export const OverviewOnAPhone: Story = {
  name: "Overview on a phone",
  args: { state: "phone", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const ANewSpacesOverview: Story = {
  name: "A new space's Overview",
  args: { state: "new-space" },
};

export const ANewSpacesOverviewOnAPhone: Story = {
  name: "A new space's Overview on a phone",
  args: { state: "phone-new-space", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const EditLayout: Story = {
  name: "Edit layout",
  args: { state: "editing" },
};

export const GoalsWidget: Story = {
  name: "Goals widget",
  args: { state: "default" },
};

export const Operations: Story = {
  name: "Operations template",
  args: { state: "operations" },
};

export const OperationsPhone: Story = {
  name: "Operations template on a phone",
  args: { state: "operations", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const KnowledgeHub: Story = {
  name: "Knowledge hub template",
  args: { state: "knowledge-hub" },
};

export const KnowledgeHubPhone: Story = {
  name: "Knowledge hub template on a phone",
  args: { state: "knowledge-hub", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const KnowledgeHubTwoEntries: Story = {
  name: "Knowledge hub · two flagged entries",
  args: { state: "knowledge-hub-two" },
};

export const KnowledgeHubOneEntry: Story = {
  name: "Knowledge hub · one flagged entry",
  args: { state: "knowledge-hub-one" },
};

export const KnowledgeHubViewer: Story = {
  name: "Knowledge hub · Viewer",
  args: { state: "knowledge-hub-viewer" },
};

export const KnowledgeHubEmpty: Story = {
  name: "Knowledge hub · no flags",
  args: { state: "knowledge-hub-empty" },
};

export const KnowledgeHubFailedThenRetry: Story = {
  name: "Knowledge hub · failed then retry",
  args: { state: "knowledge-hub-failed" },
};

export const EveryWidget: Story = {
  name: "All Overview widgets",
  args: { state: "all-widgets" },
};

export const EveryWidgetPhone: Story = {
  name: "All Overview widgets on a phone",
  args: { state: "all-widgets", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const OpsOverview: Story = {
  name: "Ops & support Overview",
  args: { state: "ops" },
};

export const OpsOverviewPhone: Story = {
  name: "Ops & support Overview on a phone",
  args: { state: "ops", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const ResearchOverview: Story = {
  name: "Customer research Overview",
  args: { state: "research" },
};

export const ResearchOverviewPhone: Story = {
  name: "Customer research Overview on a phone",
  args: { state: "research", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const OverviewWidgetsSmall: Story = {
  name: "Live now, Latest results and Pinned at S",
  args: { widgetSize: "S" },
};

export const OverviewWidgetsMedium: Story = {
  name: "M",
  args: { widgetSize: "M" },
};

export const OverviewWidgetsLarge: Story = {
  name: "L",
  args: { widgetSize: "L" },
};

export const OverviewWidgetsPhone: Story = {
  name: "Live now, Latest results and Pinned on a phone",
  args: { state: "default", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const EmptyOverviewWidgets: Story = {
  name: "Empty",
  args: { widgetSize: "M", state: "empty-widgets" },
};

export const EmptyOverviewWidgetsPhone: Story = {
  name: "Empty on a phone",
  args: { state: "empty-widgets", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const OverviewWidgetsAsViewer: Story = {
  name: "Viewer",
  args: { widgetSize: "M", state: "viewer" },
};

export const OverviewWidgetsReadOnly: Story = {
  name: "Read-only",
  args: { widgetSize: "M", state: "read-only-viewer" },
};

export const MixedPins: Story = {
  name: "Mixed space pins",
  args: { state: "mixed-pins" },
};

export const MixedPinsPhone: Story = {
  name: "Mixed space pins on a phone",
  args: { state: "mixed-pins", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const MixedPinsViewer: Story = {
  name: "Space pins as a Viewer",
  args: { state: "mixed-pins-viewer" },
};

export const MixedPinsViewerPhone: Story = {
  name: "Space pins as a Viewer on a phone",
  args: { state: "mixed-pins-viewer", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const EditPinned: Story = {
  name: "Manage pins in Edit layout",
  args: { state: "edit-pinned" },
};

export const ManagePinsPhone: Story = {
  name: "Manage pins in Edit layout on a phone",
  args: { state: "edit-pinned", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const HomePinLimit: Story = {
  name: "Home already has 100 pins",
  args: { state: "home-pin-limit" },
};

export const HomePinLimitPhone: Story = {
  name: "Home already has 100 pins on a phone",
  args: { state: "home-pin-limit", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const LiveTasksPanel: Story = {
  name: "Live now · Tasks panel",
  args: { state: "live-tasks-panel" },
};

export const LiveTasksPanelPhone: Story = {
  name: "Live now · Tasks panel on a phone",
  args: { state: "live-tasks-panel", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const PersonalFirstSpace: Story = {
  ...personalFirstSpaceStory("overview", "A personal namespace’s first space"),
  name: "A personal namespace’s first space",
};

export const PersonalFirstSpacePhone: Story = {
  ...personalFirstSpaceStory(
    "overview",
    "A personal namespace’s first space",
    true,
  ),
  name: "A personal namespace’s first space on a phone",
};

export const WithoutGoals: Story = {
  name: "One space without goals",
  render: () => <SpaceDataStory />,
  tags: ["rtl"],
};

export const WithoutGoalsPhone: Story = {
  name: "One space without goals on a phone",
  render: () => <SpaceDataStory phone />,
  tags: ["rtl"],
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const WaitingPanel: Story = {
  name: "One space, waiting on people open",
  render: () => <SpaceDataStory panel />,
  tags: ["rtl"],
};

export const WaitingPanelPhone: Story = {
  name: "One space, waiting on people open on a phone",
  render: () => <SpaceDataStory panel phone />,
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const WidgetsLoading: Story = {
  name: "One space loading",
  render: () => <SpaceDataStory state="loading" />,
};

export const WidgetsLoadingPhone: Story = {
  name: "One space loading on a phone",
  render: () => <SpaceDataStory state="loading" phone />,
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const WidgetsFailed: Story = {
  name: "One space failed",
  render: () => <SpaceDataStory state="failed" />,
};

export const WidgetsFailedPhone: Story = {
  name: "One space failed on a phone",
  render: () => <SpaceDataStory state="failed" phone />,
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const SpaceViewer: Story = {
  name: "One space for a Viewer",
  render: () => <SpaceDataStory state="viewer" />,
};

export const SpaceViewerPhone: Story = {
  name: "One space for a Viewer on a phone",
  render: () => <SpaceDataStory state="viewer" phone />,
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const SpaceArchived: Story = {
  name: "One space archived",
  render: () => <SpaceDataStory state="archived" />,
};

export const SpaceArchivedPhone: Story = {
  name: "One space archived on a phone",
  render: () => <SpaceDataStory state="archived" phone />,
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const LongNames: Story = {
  name: "One space with 20 long names",
  render: () => <SpaceDataStory people="long-names" panel />,
  tags: ["rtl"],
};

export const LongNamesPhone: Story = {
  name: "One space with 20 long names on a phone",
  render: () => <SpaceDataStory people="long-names" panel phone />,
  globals: { viewport: { value: "phone", isRotated: false } },
  tags: ["rtl"],
};

export const SameName: Story = {
  name: "One space, two people with one name",
  render: () => <SpaceDataStory people="same-name" />,
};

export const SameNamePhone: Story = {
  name: "One space, two people with one name on a phone",
  render: () => <SpaceDataStory people="same-name" phone />,
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const SameNamePanel: Story = {
  name: "One space, two people with one name in the panel",
  render: () => <SpaceDataStory people="same-name" panel />,
};

export const SameNamePanelPhone: Story = {
  name: "One space, two people with one name in the panel on a phone",
  render: () => <SpaceDataStory people="same-name" panel phone />,
  globals: { viewport: { value: "phone", isRotated: false } },
};
