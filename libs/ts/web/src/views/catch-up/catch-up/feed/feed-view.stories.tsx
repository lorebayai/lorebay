import { rightToLeft } from "@lorebay/ui/story-data";
import { expect, waitFor, within } from "storybook/test";
import { routePath, type RouteId } from "../../../../routes";
import { SampleRouteScope } from "../../../../sample/sample-destination";
import { FrameWebBase } from "../../../../shell/app-frame";
import { FeedStory } from "../../../../sample/feed-story";
import type { Meta, StoryObj } from "@storybook/react-vite";

const meta = {
  title: "Catch-up/Catch up/Feed",
  component: FeedStory,
  parameters: { layout: "fullscreen" },
} satisfies Meta<typeof FeedStory>;
export default meta;
type Story = StoryObj<typeof meta>;

function story(state: string, phone = false): Story {
  return {
    args: { state, phone },
    globals: phone
      ? { viewport: { value: "phone", isRotated: false } }
      : undefined,
  };
}
export const CaughtUp: Story = {
  ...story("caught-up"),
  name: "Caught up",
};
export const CaughtUpPhone: Story = {
  ...story("caught-up", true),
  name: "Caught up · phone",
};
export const Default: Story = {
  tags: ["rtl"],
  ...story("default"),
  name: "Unseen first",
};
export const DefaultPhone: Story = {
  tags: ["rtl"],
  ...story("default", true),
  name: "Unseen first · phone",
};
const arabicNames = {
  space: rightToLeft.titles.short,
  agent: rightToLeft.people[0] ?? "",
};
export const ArabicNames: Story = {
  tags: ["rtl"],
  args: { state: "default", names: arabicNames },
  name: "Arabic names",
};
export const ArabicNamesPhone: Story = {
  tags: ["rtl"],
  args: { state: "default", phone: true, names: arabicNames },
  name: "Arabic names · phone",
  globals: { viewport: { value: "phone", isRotated: false } },
};
export const CardMenu: Story = {
  ...story("default"),
  name: "Card menu",
  async play({ canvasElement, userEvent }) {
    const page = within(canvasElement.ownerDocument.body);
    const [menu] = await page.findAllByRole("button", { name: /^More for / });
    if (!menu) throw new Error("The unseen card needs its actions menu.");
    await userEvent.click(menu);
    await waitFor(async () => {
      await expect(
        page.getByRole("menuitem", { name: "Mark this card seen" }),
      ).toBeVisible();
    });
  },
};
export const Earlier: Story = {
  ...story("earlier"),
  name: "Earlier",
};
export const EarlierLoading: Story = {
  ...story("earlier-loading"),
  name: "Earlier loading",
};
export const EarlierFailed: Story = {
  ...story("earlier-failed"),
  name: "Earlier failed",
};
export const EarlierEnd: Story = {
  ...story("earlier-end"),
  name: "The end of Earlier",
};
export const Empty: Story = {
  ...story("empty"),
  name: "No activity",
};
export const EmptyPhone: Story = {
  ...story("empty", true),
  name: "No activity · phone",
};
export const Filtered: Story = {
  ...story("filtered"),
  name: "Filtered",
};
export const FilteredPhone: Story = {
  ...story("filtered", true),
  name: "Filtered · phone",
};
export const LateVerdict: Story = {
  ...story("late-verdict"),
  name: "Late verdict",
};
export const LateVerdictPhone: Story = {
  ...story("late-verdict", true),
  name: "Late verdict · phone",
};
export const Loading: Story = {
  ...story("loading"),
  name: "Loading",
};
export const LoadingPhone: Story = {
  ...story("loading", true),
  name: "Loading · phone",
};
export const Muted: Story = { ...story("muted"), name: "Muted" };
export const MutedPhone: Story = {
  ...story("muted", true),
  name: "Muted · phone",
};
export const NewWhileReading: Story = {
  ...story("new-while-reading"),
  name: "New while reading",
};
export const NewWhileReadingPhone: Story = {
  ...story("new-while-reading", true),
  name: "New while reading · phone",
};
export const NoAccess: Story = {
  ...story("no-access"),
  name: "No access",
};
export const NoAccessPhone: Story = {
  ...story("no-access", true),
  name: "No access · phone",
};
export const NotFound: Story = {
  ...story("not-found"),
  name: "Not found",
};
export const NotFoundPhone: Story = {
  ...story("not-found", true),
  name: "Not found · phone",
};
export const Offline: Story = {
  ...story("offline"),
  name: "Offline",
};
export const OfflinePhone: Story = {
  ...story("offline", true),
  name: "Offline · phone",
};
export const OneSpace: Story = {
  ...story("one-space"),
  name: "One space",
};
export const OneSpacePhone: Story = {
  ...story("one-space", true),
  name: "One space · phone",
};
export const Phone: Story = { ...story("phone", true), name: "Phone" };
export const PhoneFilters: Story = {
  ...story("phone-filters", true),
  name: "Phone filters and mutes",
};
export const PhoneFiltersPhone: Story = {
  ...story("phone-filters", true),
  name: "Phone filters and mutes · phone",
};
export const ReadOnly: Story = {
  ...story("read-only"),
  name: "Read-only hold",
};
export const ReadOnlyPhone: Story = {
  ...story("read-only", true),
  name: "Read-only hold · phone",
};
export const Record: Story = {
  ...story("record"),
  name: "Opened change",
};
export const RecordPhone: Story = {
  ...story("record", true),
  name: "Opened change · phone",
};
export const WorstCase: Story = {
  ...story("worst-case"),
  name: "Worst case",
};
export const WorstCasePhone: Story = {
  ...story("worst-case", true),
  name: "Worst case · phone",
};
export const Feed: Story = { ...story("default"), name: "Feed" };
export const MoreThanFiftyUnseenCards: Story = {
  ...story("unseen-cap"),
  name: "More than 50 unseen cards",
};
export const MoreThanFiftyUnseenCardsPhone: Story = {
  ...story("unseen-cap", true),
  name: "More than 50 unseen cards on a phone",
};
export const FiftyUnseenCards: Story = {
  ...story("fifty-unseen"),
  name: "50 unseen cards",
};
export const FiftyUnseenCardsPhone: Story = {
  ...story("fifty-unseen", true),
  name: "50 unseen cards on a phone",
};

const overlappingBase = "/rowanfield/crew/files";
const feedGoal = routePath("goal", {
  namespace: "rowanfield",
  space: "crew",
  key: "G-1",
});

function MountedFeed({ routes }: { routes?: readonly RouteId[] }) {
  return (
    <FrameWebBase.Provider value={overlappingBase}>
      <SampleRouteScope.Provider value={{ restrictedTo: routes }}>
        <FeedStory state="record" />
      </SampleRouteScope.Provider>
    </FrameWebBase.Provider>
  );
}

export const FeedOpensGoalAtMountedBase: Story = {
  name: "Open the selected Feed Goal at a mounted address",
  render: () => <MountedFeed />,
  async play({ canvasElement, userEvent }) {
    const page = within(canvasElement.ownerDocument.body);
    const goal = await page.findByRole("link", { name: "View goal" });
    await expect(goal).toHaveAttribute("href", overlappingBase + feedGoal);
    await userEvent.click(goal);
    await expect(
      await page.findByRole("heading", { name: "Crew launch" }),
    ).toBeVisible();
    await expect(goal).not.toBeInTheDocument();
  },
};

export const FeedWithholdsGoal: Story = {
  name: "The selected Feed change keeps its facts without Goal links",
  render: () => <MountedFeed routes={["feed", "file"]} />,
  async play({ canvasElement }) {
    const page = within(canvasElement.ownerDocument.body);
    const facts = await page.findAllByText(
      /The FAQ matches the new user limit/u,
    );
    await expect(facts.some((fact) => fact.getClientRects().length > 0)).toBe(
      true,
    );
    await expect(
      page.queryByRole("link", { name: "View goal" }),
    ).not.toBeInTheDocument();
    await expect(
      page.queryByRole("link", { name: "Goal history" }),
    ).not.toBeInTheDocument();
  },
};
