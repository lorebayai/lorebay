import { chineseSample, world } from "@lorebay/ui/story-data";
import { useContext, useState } from "react";
import { expect, userEvent, waitFor, within } from "storybook/test";
import { sampleNavigation, sharedFrame } from "../../../../sample/frame";
import { SampleRouteScope } from "../../../../sample/sample-destination";
import {
  sampleReader,
  storySpaceMembership,
} from "../../../../sample/story-account";
import { useSpaceStorySession } from "../../../../sample/story-session";
import { contentWritable } from "../../../../sample/space-access";
import { NewGoalView, type GoalDraft } from "./new-goal-view";
import type { Meta, StoryObj } from "@storybook/react-vite";
import { GoalStory } from "../../../../sample/goal-story";
import { launchAssetGoalDraft } from "../../../../sample/goal";

const meta = {
  title: "Spaces/Goals/New goal/Goal form",
  component: GoalStory,
  parameters: { layout: "fullscreen" },
  args: { state: "default" },
} satisfies Meta<typeof GoalStory>;
export default meta;
type Story = StoryObj<typeof meta>;

export const NewGoal: Story = { name: "New goal", args: { state: "new-goal" } };

export const ChineseShortName: Story = {
  args: { state: "new-goal" },
  async play({ canvasElement }) {
    const dialog = within(
      await within(canvasElement.ownerDocument.body).findByRole("dialog", {
        name: "New goal",
      }),
    );
    const outcome = dialog.getByRole("textbox", {
      name: "What should be true?",
    });
    const typed = chineseSample.goalName + chineseSample.goalEnding;
    await userEvent.click(outcome);
    await userEvent.paste(typed);
    await waitFor(() =>
      expect(
        dialog.getByText(chineseSample.goalName, { exact: true }),
      ).toBeVisible(),
    );
    await expect(outcome).toHaveValue(typed);
  },
};

export const NewGoalPhone: Story = {
  name: "New goal on a phone",
  args: { state: "new-goal", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const NewGoalSettings: Story = {
  name: "More goal settings",
  args: { state: "new-goal-settings" },
};

export const NewGoalSettingsPhone: Story = {
  name: "New goal · more settings on a phone",
  args: { state: "new-goal-settings", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const NewGoalErrors: Story = {
  name: "Errors",
  args: { state: "new-goal-errors" },
};

export const NewGoalErrorsPhone: Story = {
  name: "New goal · errors on a phone",
  args: { state: "new-goal-errors", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

function DraftGoal() {
  const scope = useContext(SampleRouteScope);
  const session = useSpaceStorySession();
  const reader = sampleReader(sharedFrame.viewer, undefined, "crew");
  const access = reader && storySpaceMembership(session, reader, "crew");
  const today = new Date().toISOString().slice(0, 10);
  const [saved, setSaved] = useState<GoalDraft>();
  return saved ? (
    <output>
      Created {saved.title} · due {saved.due}
    </output>
  ) : (
    <NewGoalView
      namespace={world.org.slug}
      spaceId="crew"
      spaceSlug="crew"
      space="Crew launch"
      navigation={sampleNavigation(
        { ...sharedFrame, ...scope },
        undefined,
        Boolean(access && contentWritable(access)),
      )}
      phone={false}
      today={today}
      initial={launchAssetGoalDraft()}
      onSave={setSaved}
      onClose={() => undefined}
    />
  );
}

export const DraftNeedsFutureDueDate: Story = {
  name: "A draft needs a future due date",
  render: () => <DraftGoal />,
  async play({ canvasElement }) {
    const page = within(canvasElement.ownerDocument.body);
    const save = await page.findByRole("button", { name: "Save changes" });
    await userEvent.click(save);
    await waitFor(async () => {
      await expect(
        page.getByText("Choose a due date after today."),
      ).toBeVisible();
    });
    await expect(
      page.queryByText(/^Created Verify launch assets/u),
    ).not.toBeInTheDocument();
    await userEvent.click(page.getByRole("button", { name: /^Until when\?/u }));
    await userEvent.click(
      await page.findByRole("button", { name: "Tomorrow" }),
    );
    await userEvent.click(save);
    await expect(
      await page.findByText(/^Created Verify launch assets · due /u),
    ).toBeVisible();
  },
};

export const ChecksOnPhone: Story = {
  name: "New goal · checks and date on a phone",
  args: { state: "new-goal", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
  async play({ canvasElement }) {
    const page = within(canvasElement.ownerDocument.body);
    const dialog = within(
      await page.findByRole("dialog", { name: "New goal" }),
    );
    const draft = launchAssetGoalDraft();
    const outcome = dialog.getByRole("textbox", {
      name: "What should be true?",
    });
    await userEvent.type(outcome, draft.outcome);
    await userEvent.click(dialog.getByRole("button", { name: "Next" }));
    const check = dialog.getByRole("textbox", { name: "Check 1" });
    const wording = draft.checks[0]?.wording ?? draft.title;
    await userEvent.type(check, wording);
    await userEvent.click(dialog.getByRole("button", { name: "Back" }));
    await expect(outcome).toHaveValue(draft.outcome);
    await userEvent.click(dialog.getByRole("button", { name: "Next" }));
    await expect(dialog.getByRole("textbox", { name: "Check 1" })).toHaveValue(
      wording,
    );
  },
};
