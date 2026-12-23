import { world } from "@lorebay/ui/story-data";
import type { Meta, StoryObj } from "@storybook/react-vite";
import { expect, userEvent, within } from "storybook/test";
import { surfaces } from "../../../../api/discovery";
import { routePath } from "../../../../routes";
import {
  SpaceStoryDestination,
  useSpaceStoryNavigation,
  useSpaceStorySession,
} from "../../../../sample/space-story-route";
import { TasksListStory } from "../../../../sample/tasks-list-story";

const meta = {
  title: "Spaces/Tasks/Tasks board",
  component: TasksListStory,
  parameters: { layout: "fullscreen" },
  args: { state: "default" },
} satisfies Meta<typeof TasksListStory>;
export default meta;
type Story = StoryObj<typeof meta>;

export const Board: Story = {
  name: "Tasks board",
  tags: ["rtl"],
  args: { state: "board" },
};

export const BoardPhone: Story = {
  name: "Tasks board on a phone",
  tags: ["rtl"],
  args: { state: "board", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const BoardRightToLeft: Story = {
  name: "Board · Right to left",
  globals: { direction: "rtl" },
  args: { state: "board-busy" },
  play: async ({ canvas, userEvent }) => {
    const card = await canvas.findByRole("button", {
      name: /Help center publication order/,
    });
    card.focus();
    await userEvent.keyboard("{ArrowLeft}");
    await expect(
      canvas.getByRole("button", { name: /Crew launch macros/ }),
    ).toHaveFocus();
  },
};

export const BoardPanel: Story = {
  name: "Board · To review",
  args: { state: "board-panel" },
};

export const BoardPanelPhone: Story = {
  name: "Board · To review on a phone",
  args: { state: "board-panel", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const BoardWaitingPanel: Story = {
  name: "Board · Waiting on you",
  args: { state: "board-waiting-panel" },
};

export const BoardWaitingPanelPhone: Story = {
  name: "Board Waiting Panel Phone",
  args: { state: "board-waiting-panel", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const BoardFailedPanel: Story = {
  name: "Board · Failed",
  args: { state: "board-failed-panel" },
};

export const BoardFailedPanelPhone: Story = {
  name: "Board · Failed on a phone",
  args: { state: "board-failed-panel", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const BoardDoneOnly: Story = {
  name: "Board · Only Done",
  args: { state: "board-done-only" },
};

export const BoardDoneOnlyPhone: Story = {
  name: "Board · Only Done on a phone",
  args: { state: "board-done-only", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const BoardEmptyColumn: Story = {
  name: "Board · Empty column",
  args: { state: "board-empty-column" },
};

export const BoardEmptyColumnPhone: Story = {
  name: "Board · Empty column on a phone",
  args: { state: "board-empty-column", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const BoardEmpty: Story = {
  name: "Board · Nothing yet",
  args: { state: "board-empty" },
};

export const BoardEmptyPhone: Story = {
  name: "Board · Nothing yet on a phone",
  args: { state: "board-empty", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const BoardBusy: Story = {
  name: "Board · 40 tasks",
  args: { state: "board-busy" },
};

export const BoardBusyPhone: Story = {
  name: "Board · 40 tasks on a phone",
  args: { state: "board-busy", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const BoardChanges: Story = {
  name: "Board · Queued changes",
  args: { state: "board-changes" },
};

export const BoardChangesPhone: Story = {
  name: "Board · Queued changes on a phone",
  args: { state: "board-changes", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const BoardChangeRequest: Story = {
  name: "Board · Request changes",
  args: { state: "board-change-request" },
};

export const BoardChangeRequestPhone: Story = {
  name: "Board · Request changes on a phone",
  args: { state: "board-change-request", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const BoardDeclineResult: Story = {
  name: "Board · Decline",
  args: { state: "board-decline-result" },
};

export const BoardDeclineResultPhone: Story = {
  name: "Board · Decline on a phone",
  args: { state: "board-decline-result", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const BoardDragDone: Story = {
  name: "Board Drag Done",
  args: { state: "board-drag-done" },
};

export const BoardDragDonePhone: Story = {
  name: "Board · Dragging over Done on a phone",
  args: { state: "board-drag-done", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const BoardDragReturned: Story = {
  name: "Board Drag Returned",
  args: { state: "board-drag-returned" },
};

export const BoardDragReturnedPhone: Story = {
  name: "Board · Dragging over With agents on a phone",
  args: { state: "board-drag-returned", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const BoardAccept: Story = {
  name: "Board · After Accept",
  args: { state: "board-accept" },
};

export const BoardAcceptPhone: Story = {
  name: "Board · After Accept on a phone",
  args: { state: "board-accept", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const BoardAgent: Story = {
  name: "Board Agent",
  args: { state: "board-agent" },
};

export const BoardAgentPhone: Story = {
  name: "Board · Grouped by agent on a phone",
  args: { state: "board-agent", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const BoardGoal: Story = {
  name: "Board · Grouped by goal",
  args: { state: "board-goal" },
};

export const BoardGoalPhone: Story = {
  name: "Board · Grouped by goal on a phone",
  args: { state: "board-goal", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const BoardFolded: Story = {
  name: "Board · Folded columns",
  args: { state: "board-folded" },
};

export const BoardFoldedPhone: Story = {
  name: "Board · Folded columns on a phone",
  args: { state: "board-folded", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const BoardViewer: Story = {
  name: "Board · Viewer",
  args: { state: "board-viewer" },
};

export const BoardViewerPhone: Story = {
  name: "Board · Viewer on a phone",
  args: { state: "board-viewer", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const BoardReadOnly: Story = {
  name: "Board · Read-only space",
  args: { state: "board-read-only" },
};

export const BoardReadOnlyPhone: Story = {
  name: "Board · Read-only space on a phone",
  args: { state: "board-read-only", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const BoardWorstCase: Story = {
  name: "Board · Long words",
  args: { state: "board-worst-case" },
};

export const BoardWorstCasePhone: Story = {
  name: "Board · Long words on a phone",
  args: { state: "board-worst-case", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const PhoneBoard: Story = {
  name: "Tasks board with shelves",
  args: { state: "phone-board" },
};

export const PhoneBoardPhone: Story = {
  name: "Phone Board Phone",
  args: { state: "phone-board", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const PhoneTasksBoard: Story = {
  ...PhoneBoardPhone,
  name: "Phone, the Tasks board",
};

export const GoalMap: Story = { name: "A goal's map", args: { state: "map" } };

export const GoalMapPhone: Story = {
  name: "A goal's map on a phone",
  args: { state: "map", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const GoalMapNoAgent: Story = {
  name: "A goal's map with no agent",
  args: { state: "map-none" },
};

export const BoardRejectsOtherSpaceTask: Story = {
  name: "Tasks board clears a selection from another space",
  args: {
    state: "board",
    restoredAddress: {
      mode: "board",
      groupBy: "status",
      query: "",
      filters: {},
      sort: "priority",
      record: world.searchExamples.forecastTask.key,
    },
  },
  async play({ canvasElement }) {
    const page = within(canvasElement.ownerDocument.body);
    const board = within(await page.findByLabelText("Tasks board"));
    await expect(
      page.queryByRole("heading", {
        name: world.searchExamples.forecastTask.title,
      }),
    ).not.toBeInTheDocument();
    await userEvent.click(
      await board.findByRole("button", {
        name: /^Help center publication order/u,
      }),
    );
    await expect(
      await page.findByRole("heading", {
        name: "Help center publication order",
      }),
    ).toBeVisible();
  },
};

function TasksWithBoardWithheld() {
  const href =
    routePath("tasks", { namespace: "rowanfield", space: "crew" }) +
    "?view=board";
  const [destination, navigate] = useSpaceStoryNavigation(href);
  return (
    <SpaceStoryDestination
      href={destination ?? href}
      released={new Set(surfaces.filter((surface) => surface !== "board"))}
      phone={false}
      session={useSpaceStorySession()}
      navigate={navigate}
      onBack={() => {
        navigate(href);
      }}
    />
  );
}

export const BoardWithheldFallsBackToList: Story = {
  name: "Tasks list opens when Tasks board is withheld",
  render: () => <TasksWithBoardWithheld />,
  async play({ canvasElement }) {
    const page = within(canvasElement.ownerDocument.body);
    await expect(
      await page.findByRole("heading", { name: "Tasks" }),
    ).toBeVisible();
    await expect(
      await page.findByRole("link", { name: /Crew FAQ and emails/u }),
    ).toBeVisible();
    await expect(page.queryByLabelText("Tasks board")).not.toBeInTheDocument();
    await expect(page.queryByLabelText("Task view")).not.toBeInTheDocument();
  },
};
