import { world } from "@lorebay/ui/story-data";
import { expect, userEvent, within } from "storybook/test";
import { FrameWebBase } from "../../../../shell/app-frame";
import { basedRouteHref } from "../../../../shell/route-navigation";
import { requiredFixture } from "../../../../sample/required-fixture";
import { trackClipboardRefusal } from "../../../../sample/story-clipboard";
import type { Meta, StoryObj } from "@storybook/react-vite";
import { GoalHistoryStory } from "../../../../sample/goal-history-story";

const meta = {
  title: "Spaces/Live views/Outline/Goal history",
  component: GoalHistoryStory,
  parameters: { layout: "fullscreen" },
} satisfies Meta<typeof GoalHistoryStory>;
export default meta;
type Story = StoryObj<typeof meta>;

export const Default: Story = {
  name: "Goal history",
  args: { state: "default" },
};

export const DefaultPhone: Story = {
  name: "Goal history on a phone",
  args: { state: "default", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const DroppedGoal: Story = {
  name: "Dropped goal",
  args: { state: "dropped-goal" },
};

export const DroppedGoalPhone: Story = {
  name: "Dropped goal on a phone",
  args: { state: "dropped-goal", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Finished: Story = {
  name: "Finished goal",
  args: { state: "finished" },
};

export const FinishedPhone: Story = {
  name: "Finished goal on a phone",
  args: { state: "finished", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const LinkedChapter: Story = {
  name: "Chapter link",
  args: { state: "linked-chapter" },
};

export const LinkedChapterPhone: Story = {
  name: "Chapter link on a phone",
  args: { state: "linked-chapter", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Loading: Story = { name: "Loading", args: { state: "loading" } };

export const LoadingPhone: Story = {
  name: "Loading on a phone",
  args: { state: "loading", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Empty: Story = { args: { state: "empty" } };

export const EmptyPhone: Story = {
  args: { state: "empty", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Failed: Story = { args: { state: "failed" } };

export const FailedPhone: Story = {
  args: { state: "failed", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const LongHistory: Story = {
  name: "Thirty chapters",
  args: { state: "long-history" },
};

export const LongHistoryPhone: Story = {
  name: "Thirty chapters on a phone",
  args: { state: "long-history", phone: true },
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

export const OneChapter: Story = {
  name: "One chapter",
  args: { state: "one-chapter" },
};

export const OneChapterPhone: Story = {
  name: "One chapter on a phone",
  args: { state: "one-chapter", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Phone: Story = {
  name: "Phone",
  args: { state: "phone", phone: true },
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

export const StandingGoal: Story = {
  name: "Standing goal · all periods",
  args: { state: "standing-goal" },
};

export const StandingGoalPhone: Story = {
  name: "Standing goal · all periods on a phone",
  args: { state: "standing-goal", phone: true },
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

const chapterClipboard = trackClipboardRefusal();

export const ChapterLinkCopyRefused: Story = {
  name: "Goal history chapter link copy refused",
  args: { state: "linked-chapter" },
  beforeEach: chapterClipboard.beforeEach,
  decorators: [
    (View) => (
      <FrameWebBase.Provider value="/product/team">
        <View />
      </FrameWebBase.Provider>
    ),
  ],
  async play({ canvasElement }) {
    const page = within(canvasElement.ownerDocument.body);
    await userEvent.click(
      await page.findByRole("button", { name: "Copy link" }),
    );
    const fallback = await page.findByLabelText("Chapter link to copy by hand");
    const route = basedRouteHref("/product/team", "goal_live", {
      namespace: world.org.slug,
      space: "crew",
      key: "G-1",
    });
    const copied = new URL(
      fallback.textContent,
      canvasElement.ownerDocument.baseURI,
    );
    await expect(copied.pathname).toBe(route);
    await expect(copied.searchParams.get("at")).toMatch(/^ch\d+$/u);
    await expect(chapterClipboard.writes).toEqual([copied.href]);
  },
};

export const ChapterWithUnavailableEventCopyRefused: Story = {
  ...ChapterLinkCopyRefused,
  name: "Goal history with an unavailable event link copy refused",
  args: { state: "unavailable-event-link" },
  async play({ canvasElement }) {
    const page = within(canvasElement.ownerDocument.body);
    const history = within(
      await page.findByRole("region", { name: "History" }),
    );
    const missingEvent =
      /Checked “Plan limits match the shipped plan sheet” and found a difference/u;
    await expect(history.getByText(missingEvent)).toBeVisible();
    await expect(
      history.queryByRole("link", { name: missingEvent }),
    ).not.toBeInTheDocument();
    await expect(
      history.getByRole("link", {
        name: /Ended the Fleet-only rewrite/u,
      }),
    ).toBeVisible();
    await userEvent.click(history.getByRole("button", { name: "Copy link" }));
    const fallback = await page.findByLabelText("Chapter link to copy by hand");
    const href =
      requiredFixture(
        basedRouteHref("/product/team", "goal_live", {
          namespace: world.org.slug,
          space: "crew",
          key: "G-1",
        }),
        "Crew launch live view",
      ) + "?at=ch3";
    await expect(fallback).toHaveTextContent(href);
    await expect(chapterClipboard.writes).toEqual([
      new URL(href, canvasElement.ownerDocument.baseURI).href,
    ]);
  },
};
