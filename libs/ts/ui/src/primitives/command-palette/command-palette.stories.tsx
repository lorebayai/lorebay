import type { Meta, StoryObj } from "@storybook/react-vite";
import {
  ArrowRight,
  BookOpen,
  Inbox,
  Link,
  ListTodo,
  Search,
  Target,
  Wrench,
} from "lucide-react";
import { useState } from "react";
import { Button } from "../button";
import { Tag } from "../tag";
import { VisuallyHidden } from "../visually-hidden";
import { CommandPalette, type CommandPaletteGroup } from "./command-palette";

const commands: CommandPaletteGroup = {
  id: "commands",
  label: "Commands",
  commands: true,
  items: [
    {
      id: "join",
      icon: Link,
      title: "Copy the join prompt",
      description: "For Customer research",
    },
  ],
};

const groups: CommandPaletteGroup[] = [
  {
    id: "goals",
    label: "Goals",
    items: [
      {
        id: "vendor-payments",
        key: "G-1",
        icon: Target,
        title: "Vendor payments",
        description: "Dana Brooks · due Dec 5",
        trailing: <Tag truncate={false}>Ops & support</Tag>,
      },
    ],
  },
  {
    id: "tasks",
    label: "Tasks",
    items: [
      {
        id: "refunds",
        key: "T-41",
        icon: ListTodo,
        title: "Refunds batch 3",
        description: "Task in Customer research · Harbor",
        current: true,
      },
      {
        id: "supplier-calls",
        key: "T-12",
        icon: ListTodo,
        title: "Supplier calls",
        description: "Task in Customer research · Scout",
        current: true,
      },
      {
        id: "launch-checklist",
        key: "T-12",
        icon: ListTodo,
        title: "Launch checklist",
        description: "Task in Launch",
        archived: true,
      },
      {
        id: "tidewater",
        key: "T-38",
        icon: ListTodo,
        title: "Tidewater invoice",
        description: "Task in Ops & support · Scout",
      },
    ],
  },
  {
    id: "knowledge",
    label: "Knowledge",
    items: [
      {
        id: "vendor-list",
        icon: BookOpen,
        title: "Vendor list",
        description: "Dana Brooks · updated Nov 14",
        trailing: <Tag truncate={false}>Ops & support</Tag>,
      },
    ],
  },
  commands,
];

const meta = {
  title: "Primitives/CommandPalette",
  component: CommandPalette,
  tags: ["autodocs"],
  parameters: { layout: "padded" },
  args: {
    defaultOpen: true,
    presentation: "desktop",
    trigger: <Button leadingIcon={Search}>Search</Button>,
    placeholder: "Type a key, like T-41",
    keyHint: "Type the whole key, like T-41",
    emptyMessage: "No matches in Rowanfield",
    groups,
    recent: [
      {
        id: "recent-goal",
        icon: Target,
        title: "Vendor payments",
        description: "Goal in Ops & support · updated 2h ago",
      },
      {
        id: "recent-space",
        icon: Wrench,
        title: "Customer research",
        description: "Space · 12 people, 4 agents",
      },
      {
        id: "recent-request",
        icon: Inbox,
        title: "Refund order #4821",
        description: "Harbor asks you · 1d ago",
      },
    ],
  },
} satisfies Meta<typeof CommandPalette>;
export default meta;
type Story = StoryObj<typeof meta>;

export const RecentlyVisited: Story = {};
export const ExactKey: Story = { args: { initialQuery: "T-12" } };
export const WholeKeyHint: Story = { args: { initialQuery: "T-4" } };
export const NoMatches: Story = {
  args: {
    initialQuery: "T-99",
    sectionSearch: {
      label: "Search tasks in Customer research",
      onSelect: () => {},
    },
  },
};
export const Named: Story = {
  args: {
    mode: "named",
    placeholder: "Search goals, tasks, people and spaces",
    initialQuery: "vendor",
  },
};
export const Commands: Story = {
  args: {
    mode: "named",
    placeholder: "Search goals, tasks, people and spaces",
  },
};
export const DisabledCommand: Story = {
  args: {
    ...Commands.args,
    groups: [
      {
        ...commands,
        items: commands.items.map((item) =>
          item.id === "join" ? { ...item, disabled: true } : item,
        ),
      },
    ],
  },
};
const found: CommandPaletteGroup[] = [
  {
    id: "found-tasks",
    label: "Tasks",
    items: [
      {
        id: "record:task:1",
        key: "T-41",
        icon: ListTodo,
        title: "Refunds batch 3",
        description: "Customer research",
        current: true,
      },
      {
        id: "record:task:2",
        key: "T-41",
        icon: ListTodo,
        title: "Renewal notices for annual customers",
        description: "Ops & support",
        archived: true,
      },
      {
        id: "more:tasks",
        icon: ArrowRight,
        title: "More Tasks",
        more: true,
      },
    ],
  },
];

const searched = {
  mode: "named",
  placeholder: "Search by name or key",
  groups: [],
  recent: [],
} as const;

export const Found: Story = {
  args: { ...searched, initialQuery: "re", found },
};
export const Pending: Story = {
  args: { ...searched, initialQuery: "refunds", found: [], pending: true },
};
export const SearchFailed: Story = {
  args: {
    ...searched,
    initialQuery: "refunds",
    found: [],
    emptyMessage: "Couldn't search. Try again.",
    onRetry: () => {},
  },
};
export const SearchFailedBesidePages: Story = {
  args: {
    ...searched,
    initialQuery: "re",
    found: [],
    groups: [
      {
        id: "pages",
        label: "Pages",
        items: [{ id: "reports", title: "Reports" }],
      },
    ],
    emptyMessage: "Couldn't search. Try again.",
    onRetry: () => {},
  },
};
export const LongAndRightToLeftNames: Story = {
  args: {
    ...searched,
    initialQuery: "20",
    found: [
      {
        id: "found-knowledge",
        label: "Knowledge",
        items: [
          {
            id: "record:knowledge:1",
            icon: BookOpen,
            title:
              "Refunds, chargebacks and goodwill credits for annual plans bought through a reseller before 2026",
            description: "Customer research and partner escalations",
          },
          {
            id: "record:knowledge:2",
            icon: BookOpen,
            title: "מדיניות החזרים ללקוחות 2026",
            description: "תמיכה בלקוחות",
          },
          {
            id: "record:knowledge:3",
            icon: BookOpen,
            title: "دليل استرداد المبالغ 2026",
            description: "Ops & support",
          },
        ],
      },
    ],
  },
};
export const FoundOnPhone: Story = {
  args: { ...Found.args, presentation: "phone" },
  globals: { viewport: { value: "phone", isRotated: false } },
};
export const OpenOnPhone: Story = {
  args: { presentation: "phone" },
  globals: { viewport: { value: "phone", isRotated: false } },
};
export const OpenFromTrigger: Story = {
  args: { defaultOpen: false, presentation: "auto" },
  render: function ControlledPalette(args) {
    const [open, setOpen] = useState(false);
    return (
      <main>
        <VisuallyHidden render={<h1 />}>Search</VisuallyHidden>
        <CommandPalette {...args} open={open} onOpenChange={setOpen} />
      </main>
    );
  },
};
