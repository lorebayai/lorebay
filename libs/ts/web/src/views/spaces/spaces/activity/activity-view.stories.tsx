import { expect, userEvent, within } from "storybook/test";
import type { Meta, StoryObj } from "@storybook/react-vite";
import { FeedStory } from "../../../../sample/feed-story";

const meta = {
  title: "Spaces/Spaces/Activity",
  component: FeedStory,
  parameters: { layout: "fullscreen" },
} satisfies Meta<typeof FeedStory>;
export default meta;
type Story = StoryObj<typeof meta>;

export const CaughtUp: Story = {
  name: "Caught up",
  args: { state: "caught-up", activity: true },
};

export const CaughtUpPhone: Story = {
  name: "Caught up on a phone",
  args: { state: "caught-up", phone: true, activity: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Default: Story = {
  tags: ["rtl"],
  name: "Unseen in this space",
  args: { state: "default", activity: true },
};

export const DefaultPhone: Story = {
  tags: ["rtl"],
  name: "Unseen in this space on a phone",
  args: { state: "default", phone: true, activity: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Earlier: Story = {
  name: "Earlier",
  args: { state: "earlier", activity: true },
};

export const Empty: Story = {
  name: "Nothing happened yet",
  args: { state: "empty", activity: true },
};

export const EmptyPhone: Story = {
  name: "Nothing happened yet on a phone",
  args: { state: "empty", phone: true, activity: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Filtered: Story = {
  name: "Filtered",
  args: { state: "filtered", activity: true },
};

export const FilteredPhone: Story = {
  name: "Filtered on a phone",
  args: { state: "filtered", phone: true, activity: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Loading: Story = {
  name: "Loading",
  args: { state: "loading", activity: true },
};

export const LoadingPhone: Story = {
  name: "Loading on a phone",
  args: { state: "loading", phone: true, activity: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Muted: Story = {
  name: "Muted",
  args: { state: "muted", activity: true },
};

export const MutedPhone: Story = {
  name: "Muted on a phone",
  args: { state: "muted", phone: true, activity: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const NoAccess: Story = {
  name: "No access",
  args: { state: "no-access", activity: true },
};

export const NoAccessPhone: Story = {
  name: "No access on a phone",
  args: { state: "no-access", phone: true, activity: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const NotFound: Story = {
  name: "Not found",
  args: { state: "not-found", activity: true },
};

export const NotFoundPhone: Story = {
  name: "Not found on a phone",
  args: { state: "not-found", phone: true, activity: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Offline: Story = {
  name: "Offline",
  args: { state: "offline", activity: true },
};

export const OfflinePhone: Story = {
  name: "Offline on a phone",
  args: { state: "offline", phone: true, activity: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Phone: Story = {
  name: "Phone",
  args: { state: "phone", phone: true, activity: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const PhoneFilters: Story = {
  name: "Filters and mutes",
  args: { state: "phone-filters", activity: true },
};

export const PhoneFiltersPhone: Story = {
  name: "Phone filters and mutes",
  args: { state: "phone-filters", phone: true, activity: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const ReadOnly: Story = {
  name: "Read-only hold",
  args: { state: "read-only", activity: true },
};

export const ReadOnlyPhone: Story = {
  name: "Read-only hold on a phone",
  args: { state: "read-only", phone: true, activity: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Record: Story = {
  name: "Opened change",
  args: { state: "record", activity: true },
};

export const RecordPhone: Story = {
  name: "Opened change on a phone",
  args: { state: "record", phone: true, activity: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const WorstCase: Story = {
  name: "Worst case",
  args: { state: "worst-case", activity: true },
};

export const WorstCasePhone: Story = {
  name: "Worst case on a phone",
  args: { state: "worst-case", phone: true, activity: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Activity: Story = {
  name: "Activity",
  args: { state: "default", activity: true },
};

export const NewWhileReading: Story = {
  name: "New while reading",
  args: { state: "new-while-reading", activity: true },
};

export const NewWhileReadingPhone: Story = {
  ...NewWhileReading,
  name: "New while reading on a phone",
  args: { ...NewWhileReading.args, phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const CachedActivityRetry: Story = {
  name: "Retry cached activity",
  args: { state: "offline", activity: true },
  async play({ canvasElement }) {
    const page = within(canvasElement.ownerDocument.body);
    await expect(
      await page.findByText("You’re offline. This is the last saved copy."),
    ).toBeVisible();
    await userEvent.click(page.getByRole("button", { name: "Try again" }));
    await expect(
      page.queryByText("You’re offline. This is the last saved copy."),
    ).not.toBeInTheDocument();
  },
};
