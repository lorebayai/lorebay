import type { Meta, StoryObj } from "@storybook/react-vite";
import { world } from "../../story-data/world";
import { CheckPipsTrack } from "../../goals/check-pips";
import {
  coverFrame,
  enlargedFrame,
  entry,
  fixture,
  goal,
  longName,
  longWord,
  phoneViewport,
  sharedFrame,
  task,
} from "../shared-parts.story-harness";
import { FactList, FactMeter, type Fact } from "./fact-list";

const meta = {
  title: "Product/Shared/FactList",
  component: FactList,
  decorators: [sharedFrame],
} satisfies Meta<typeof FactList>;
export default meta;

type Story = StoryObj<typeof meta>;

const budget = fixture(goal.budget);
const goalFacts: readonly Fact[] = [
  {
    label: "Checks",
    value: `${String(goal.passed)} of ${String(goal.total)} passed`,
    figure: (
      <CheckPipsTrack
        states={goal.checks.map(({ state }) => state)}
        variant="compact"
      />
    ),
  },
  {
    label: "Spend",
    value: `$${String(budget.used)} of $${String(budget.cap)}`,
    figure: <FactMeter share={budget.used / budget.cap} />,
  },
  { label: "Due", value: goal.due, detail: "19 days left", desktopOnly: true },
];

export const Goal: Story = {
  args: { facts: goalFacts },
};

export const GoalPhone: Story = {
  globals: phoneViewport,
  args: { facts: goalFacts, phone: true },
};

export const Task: Story = {
  args: {
    facts: [
      { label: "Task", value: task.key },
      { label: "Agent", value: task.agent },
      { label: "Updated", value: task.age },
    ],
  },
};

export const Library: Story = {
  decorators: [coverFrame],
  args: {
    variant: "columns",
    facts: [
      { label: "To review", value: "1" },
      { label: "Latest update", value: entry.updated },
    ],
  },
};

export const LibraryPhone: Story = {
  ...Library,
  globals: phoneViewport,
  args: { ...Library.args, phone: true },
};

export const WorstCase: Story = {
  globals: phoneViewport,
  decorators: [enlargedFrame],
  args: {
    phone: true,
    facts: [
      {
        label: longWord,
        value: longName,
        figure: <FactMeter share={0} />,
      },
      {
        label: "Checks",
        value: "2 of 8 passed",
        figure: (
          <CheckPipsTrack
            variant="compact"
            states={[
              "passed",
              "failed",
              "says",
              "unchecked",
              "passed",
              "cleared",
              "frozen",
              "proposed",
            ]}
          />
        ),
      },
      {
        label: "Over budget",
        value: "$400 of $350",
        figure: <FactMeter share={400 / 350} />,
      },
    ],
  },
};

export const DetailPhone: Story = {
  globals: phoneViewport,
  args: {
    variant: "detail",
    facts: [
      { label: "Working on", value: task.title },
      { label: "Reported", value: task.age, detail: " · by its agent" },
      { label: "Assigned", value: longName },
    ],
  },
};

export const PhoneRecordRows: Story = {
  ...DetailPhone,
  args: { ...DetailPhone.args, phone: true },
};

export const EnlargedPhoneRecordRows: Story = {
  ...PhoneRecordRows,
  decorators: [enlargedFrame],
};

export const MemberDetailOnPhone: Story = {
  globals: phoneViewport,
  args: {
    variant: "detail",
    valueStyle: "plain",
    facts: [
      { label: "Name", value: world.worstCase.longNonLatinName },
      { label: "Email", value: world.worstCase.long.email },
      { label: "Role", value: world.worstCase.nonLatin.role },
    ],
  },
};

export const StackedRecord: Story = {
  args: {
    variant: "record",
    valueStyle: "plain",
    facts: [
      { label: "When", value: task.age },
      { label: "Target", value: world.worstCase.longNonLatinName },
    ],
  },
};

export const StackedRecordLargeText: Story = {
  ...StackedRecord,
  decorators: [enlargedFrame],
  globals: phoneViewport,
};

export const ParticipantRecord: Story = {
  args: {
    variant: "participant",
    valueStyle: "plain",
    facts: [
      { label: "Sponsor", value: world.worstCase.longNonLatinName },
      { label: "Joined in", value: "A private space" },
    ],
  },
};

export const ParticipantRecordLargeText: Story = {
  ...ParticipantRecord,
  decorators: [enlargedFrame],
  globals: phoneViewport,
};

export const Credential: Story = {
  args: {
    variant: "credential",
    valueStyle: "plain",
    facts: [
      { label: "Name", value: "weekly-report" },
      { label: "Acts in", value: world.org.name },
      { label: "Space", value: "All your spaces" },
      { label: "Can", value: "Read" },
      { label: "Expires", value: "Dec 25" },
    ],
  },
};

export const EnlargedDetailOnPhone: Story = {
  ...DetailPhone,
  decorators: [enlargedFrame],
  args: {
    variant: "detail",
    facts: [
      { label: "Last change", value: "4 min" },
      {
        label: "Superseded by",
        value: "Partner launch kit",
        detail: "Working",
      },
      { label: "Assigned", value: world.worstCase.longNonLatinName },
    ],
  },
};

export const Sheet: Story = {
  args: {
    variant: "sheet",
    facts: [
      { label: "Task", value: task.title },
      { label: "Agent", value: task.agent },
      { label: longWord, value: longName },
    ],
  },
};

export const SheetPhoneEnlarged: Story = {
  ...Sheet,
  globals: phoneViewport,
  decorators: [enlargedFrame],
};
