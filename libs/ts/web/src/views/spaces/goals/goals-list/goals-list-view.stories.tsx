import { EnlargedText } from "@lorebay/ui/story-data";
import type { Meta, StoryObj } from "@storybook/react-vite";
import { userEvent, within } from "storybook/test";
import { GoalsListStory } from "../../../../sample/goals-list-story";

const meta = {
  title: "Spaces/Goals/Goals list",
  component: GoalsListStory,
  parameters: { layout: "fullscreen" },
  args: { state: "default" },
} satisfies Meta<typeof GoalsListStory>;
export default meta;
type Story = StoryObj<typeof meta>;

export const Default: Story = {
  tags: ["rtl"],
  name: "Goals list",
  args: { state: "default" },
};

export const DefaultPhone: Story = {
  tags: ["rtl"],
  name: "Goals list on a phone",
  args: { state: "default", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const DisplayOpen: Story = {
  name: "Display open",
  args: { state: "default" },
  async play({ canvasElement }) {
    const page = within(canvasElement.ownerDocument.body);
    await userEvent.click(await page.findByRole("button", { name: "Display" }));
  },
};

export const DisplayOpenPhone: Story = {
  name: "Display open on a phone",
  args: { state: "default", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
  async play({ canvasElement }) {
    const page = within(canvasElement.ownerDocument.body);
    await userEvent.click(
      await page.findByRole("button", { name: "List options" }),
    );
    await userEvent.click(await page.findByRole("button", { name: "Display" }));
  },
};

export const OwnerAndLastChange: Story = {
  name: "Owner and Last change",
  args: { state: "default" },
  async play({ canvasElement }) {
    const page = within(canvasElement.ownerDocument.body);
    await userEvent.click(await page.findByRole("button", { name: "Display" }));
    await userEvent.click(
      await page.findByRole("menuitemcheckbox", { name: "Owner" }),
    );
    await userEvent.click(
      await page.findByRole("menuitemcheckbox", { name: "Last change" }),
    );
    await userEvent.keyboard("{Escape}");
  },
};

export const OwnerAndLastChangePhone: Story = {
  name: "Owner and Last change on a phone",
  args: { state: "default", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
  async play({ canvasElement }) {
    const page = within(canvasElement.ownerDocument.body);
    await userEvent.click(
      await page.findByRole("button", { name: "List options" }),
    );
    await userEvent.click(await page.findByRole("button", { name: "Display" }));
    await userEvent.click(await page.findByRole("radio", { name: "Owner" }));
    await userEvent.click(await page.findByRole("button", { name: "Done" }));
  },
};

export const AchievedAndStopped: Story = {
  name: "Achieved and stopped",
  args: { state: "finished" },
};

export const AchievedAndStoppedPhone: Story = {
  name: "Achieved and stopped on a phone",
  args: { state: "finished", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const OnlyFinished: Story = {
  name: "Only finished",
  args: { state: "only-finished" },
};

export const OnlyFinishedPhone: Story = {
  name: "Only finished on a phone",
  args: { state: "only-finished", phone: true },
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

export const Timeline: Story = {
  tags: ["rtl"],
  name: "Goals timeline",
  args: { state: "timeline" },
};

export const TimelinePhone: Story = {
  tags: ["rtl"],
  name: "Goals timeline on a phone",
  args: { state: "timeline", phone: true },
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

export const Empty: Story = {
  name: "Goals, empty",
  args: { state: "empty" },
};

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

export const LoadError: Story = {
  name: "Goals, can't load",
  args: { state: "error" },
};

export const LoadErrorPhone: Story = {
  name: "Goals, can't load on a phone",
  args: { state: "error", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Loading: Story = {
  name: "Loading",
  args: { state: "loading" },
};

export const LoadingPhone: Story = {
  name: "Loading on a phone",
  args: { state: "loading", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Offline: Story = {
  name: "Offline",
  args: { state: "offline" },
};

export const OfflinePhone: Story = {
  name: "Offline on a phone",
  args: { state: "offline", phone: true },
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

export const WorstCase: Story = {
  name: "Worst case",
  args: { state: "worst-case" },
};

export const WorstCasePhone: Story = {
  name: "Worst case on a phone",
  args: { state: "worst-case", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const ManyOwners: Story = {
  name: "Owner search in a large space",
  tags: ["rtl"],
  args: { state: "many-owners" },
  async play({ canvasElement }) {
    const page = within(canvasElement.ownerDocument.body);
    await userEvent.click(
      await page.findByRole("button", { name: "Owner", exact: true }),
    );
    await page.findByRole("combobox", { name: "Find an owner" });
  },
};

export const ManyOwnersPhone: Story = {
  name: "Owner search in a large space on a phone",
  tags: ["rtl"],
  args: { state: "many-owners", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
  async play({ canvasElement }) {
    const page = within(canvasElement.ownerDocument.body);
    await userEvent.click(await page.findByRole("button", { name: "Filters" }));
    await page.findByRole("searchbox", { name: "Find an owner" });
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
