import { FeedStory } from "../../../../sample/feed-story";
import type { Meta, StoryObj } from "@storybook/react-vite";

const meta = {
  title: "Catch-up/Catch up/Feed",
  component: FeedStory,
  parameters: { layout: "fullscreen" },
} satisfies Meta<typeof FeedStory>;
export default meta;
type Story = StoryObj<typeof meta>;

function story(state: string, name: string, phone = false): Story {
  return {
    name,
    args: { state, phone },
    globals: phone
      ? { viewport: { value: "phone", isRotated: false } }
      : undefined,
  };
}
export const CaughtUp: Story = {
  ...story("caught-up", "Caught up"),
  name: "Caught up",
};
export const CaughtUpPhone: Story = {
  ...story("caught-up", "Caught up · phone", true),
  name: "Caught up · phone",
};
export const Default: Story = {
  ...story("default", "Unseen first"),
  name: "Unseen first",
};
export const DefaultPhone: Story = {
  ...story("default", "Unseen first · phone", true),
  name: "Unseen first · phone",
};
export const Earlier: Story = {
  ...story("earlier", "Earlier"),
  name: "Earlier",
};
export const EarlierPhone: Story = {
  ...story("earlier", "Earlier · phone", true),
  name: "Earlier · phone",
};
export const Empty: Story = {
  ...story("empty", "No activity"),
  name: "No activity",
};
export const EmptyPhone: Story = {
  ...story("empty", "No activity · phone", true),
  name: "No activity · phone",
};
export const Filtered: Story = {
  ...story("filtered", "Filtered"),
  name: "Filtered",
};
export const FilteredPhone: Story = {
  ...story("filtered", "Filtered · phone", true),
  name: "Filtered · phone",
};
export const Loading: Story = {
  ...story("loading", "Loading"),
  name: "Loading",
};
export const LoadingPhone: Story = {
  ...story("loading", "Loading · phone", true),
  name: "Loading · phone",
};
export const Muted: Story = { ...story("muted", "Muted"), name: "Muted" };
export const MutedPhone: Story = {
  ...story("muted", "Muted · phone", true),
  name: "Muted · phone",
};
export const NewWhileReading: Story = {
  ...story("new-while-reading", "New while reading"),
  name: "New while reading",
};
export const NewWhileReadingPhone: Story = {
  ...story("new-while-reading", "New while reading · phone", true),
  name: "New while reading · phone",
};
export const NoAccess: Story = {
  ...story("no-access", "No access"),
  name: "No access",
};
export const NoAccessPhone: Story = {
  ...story("no-access", "No access · phone", true),
  name: "No access · phone",
};
export const NotFound: Story = {
  ...story("not-found", "Not found"),
  name: "Not found",
};
export const NotFoundPhone: Story = {
  ...story("not-found", "Not found · phone", true),
  name: "Not found · phone",
};
export const Offline: Story = {
  ...story("offline", "Offline"),
  name: "Offline",
};
export const OfflinePhone: Story = {
  ...story("offline", "Offline · phone", true),
  name: "Offline · phone",
};
export const OneSpace: Story = {
  ...story("one-space", "One space"),
  name: "One space",
};
export const OneSpacePhone: Story = {
  ...story("one-space", "One space · phone", true),
  name: "One space · phone",
};
export const Phone: Story = { ...story("phone", "Phone", true), name: "Phone" };
export const PhoneFilters: Story = {
  ...story("phone-filters", "Phone filters and mutes", true),
  name: "Phone filters and mutes",
};
export const PhoneFiltersPhone: Story = {
  ...story("phone-filters", "Phone filters and mutes · phone", true),
  name: "Phone filters and mutes · phone",
};
export const ReadOnly: Story = {
  ...story("read-only", "Read-only hold"),
  name: "Read-only hold",
};
export const ReadOnlyPhone: Story = {
  ...story("read-only", "Read-only hold · phone", true),
  name: "Read-only hold · phone",
};
export const Record: Story = {
  ...story("record", "Opened change"),
  name: "Opened change",
};
export const RecordPhone: Story = {
  ...story("record", "Opened change · phone", true),
  name: "Opened change · phone",
};
export const WorstCase: Story = {
  ...story("worst-case", "Worst case"),
  name: "Worst case",
};
export const WorstCasePhone: Story = {
  ...story("worst-case", "Worst case · phone", true),
  name: "Worst case · phone",
};
export const Feed: Story = { ...story("default", "Feed"), name: "Feed" };
export const MoreThanFiftyUnseenCards: Story = {
  ...story("unseen-cap", "More than 50 unseen cards"),
  name: "More than 50 unseen cards",
};
export const MoreThanFiftyUnseenCardsPhone: Story = {
  ...story("unseen-cap", "More than 50 unseen cards on a phone", true),
  name: "More than 50 unseen cards on a phone",
};
export const FiftyUnseenCards: Story = {
  ...story("fifty-unseen", "50 unseen cards"),
  name: "50 unseen cards",
};
export const FiftyUnseenCardsPhone: Story = {
  ...story("fifty-unseen", "50 unseen cards on a phone", true),
  name: "50 unseen cards on a phone",
};
