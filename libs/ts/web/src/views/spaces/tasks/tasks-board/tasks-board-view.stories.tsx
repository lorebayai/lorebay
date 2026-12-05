import type { Meta, StoryObj } from "@storybook/react-vite";
import { TasksListStory } from "../../../../sample/tasks-list-story";

const meta = {
  title: "Spaces/Tasks/Tasks board",
  component: TasksListStory,
  parameters: { layout: "fullscreen" },
  args: { state: "default" },
} satisfies Meta<typeof TasksListStory>;
export default meta;
type Story = StoryObj<typeof meta>;

export const Board: Story = { name: "Tasks board", args: { state: "board" } };

export const BoardPhone: Story = {
  name: "Tasks board on a phone",
  args: { state: "board", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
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
  name: "Phone, the Tasks board",
  args: { state: "phone-board" },
};

export const PhoneBoardPhone: Story = {
  name: "Phone Board Phone",
  args: { state: "phone-board", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};
