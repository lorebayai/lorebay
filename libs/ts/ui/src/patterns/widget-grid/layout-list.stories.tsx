import type { Meta, StoryObj } from "@storybook/react-vite";
import { LayoutGrid } from "lucide-react";
import { useState } from "react";
import { expect, fn, userEvent, within } from "storybook/test";
import { Button } from "../../primitives/button";
import { Notice } from "../../primitives/notice";
import {
  LayoutList,
  type LayoutListEntry,
  type LayoutListProps,
  type LayoutListSet,
} from "./layout-list";

const spaces = [
  { id: "crew", name: "Crew launch" },
  { id: "ops", name: "Ops & support" },
  { id: "research", name: "Customer research" },
];

const baseEntries: readonly LayoutListEntry[] = [
  {
    id: "waiting",
    kind: "waiting",
    label: "Waiting on you",
    on: true,
    lockedOn: true,
  },
  {
    id: "goals",
    kind: "goals",
    label: "My goals",
    on: true,
    spaces,
    selectedSpaceIds: [],
  },
  {
    id: "agents",
    kind: "agents",
    label: "At work now",
    on: true,
    spaces,
    selectedSpaceIds: [spaces[0]?.id ?? "crew"],
  },
  {
    id: "results",
    kind: "results",
    label: "Latest results",
    on: true,
    spaces,
    selectedSpaceIds: [],
  },
  {
    id: "done",
    kind: "done",
    label: "Done lately",
    on: false,
  },
  {
    id: "week",
    kind: "week",
    label: "This week",
    on: false,
  },
  {
    id: "feed",
    kind: "feed",
    label: "Feed",
    on: false,
  },
  {
    id: "knowledge",
    kind: "knowledge",
    label: "Knowledge to review",
    on: false,
  },
];

const sets: readonly LayoutListSet[] = [
  {
    id: "balanced",
    name: "Balanced",
    description: "A bit of everything",
    changes: 0,
    active: true,
  },
  {
    id: "decide",
    name: "Decide",
    description: "Focus on answers",
    changes: 2,
  },
  {
    id: "lead",
    name: "Lead goals",
    description: "Track goals and budget",
    changes: 3,
  },
];

function StatefulLayoutList({
  initialEntries = baseEntries,
  withScope = true,
  ...props
}: Omit<
  LayoutListProps,
  "entries" | "onToggle" | "onReorder" | "onApplySet" | "onReset"
> & {
  initialEntries?: readonly LayoutListEntry[];
  withScope?: boolean;
}) {
  const [entries, setEntries] = useState<readonly LayoutListEntry[]>(() =>
    initialEntries.map((entry) =>
      withScope
        ? entry
        : {
            ...entry,
            spaces: undefined,
            selectedSpaceIds: undefined,
          },
    ),
  );
  const [activeSet, setActiveSet] = useState("balanced");
  const [open, setOpen] = useState(props.open ?? true);

  return (
    <LayoutList
      {...props}
      open={open}
      onOpenChange={setOpen}
      trigger={
        props.phone ? undefined : (
          <Button
            variant="secondary"
            size="page-action"
            leadingIcon={LayoutGrid}
          >
            Edit layout
          </Button>
        )
      }
      entries={entries.map((entry) => ({
        ...entry,
        onScopeChange: withScope
          ? (id, spaceIds) => {
              setEntries((current) =>
                current.map((item) =>
                  item.id === id
                    ? { ...item, selectedSpaceIds: spaceIds }
                    : item,
                ),
              );
            }
          : undefined,
      }))}
      sets={props.sets?.map((set) => ({
        ...set,
        active: set.id === activeSet,
      }))}
      onToggle={(id, on, index) => {
        setEntries((current) => {
          const item = current.find((item) => item.id === id);
          if (!item) return current;
          const others = current.filter((other) => other.id !== id);
          others.splice(index ?? current.indexOf(item), 0, { ...item, on });
          return others;
        });
      }}
      onReorder={(onIds) => {
        setEntries((current) => {
          const byId = new Map(current.map((item) => [item.id, item]));
          const reordered = onIds.flatMap((id) => {
            const found = byId.get(id);
            return found ? [found] : [];
          });
          const off = current.filter((item) => !item.on);
          return [...reordered, ...off];
        });
      }}
      onApplySet={(id) => {
        setActiveSet(id);
      }}
      onReset={() => {
        setActiveSet("balanced");
        setEntries(initialEntries);
      }}
    />
  );
}

const meta = {
  title: "Patterns/Widgets/LayoutList",
  component: LayoutList,
  args: {
    entries: baseEntries,
    mode: "instant",
    sets,
    onToggle: fn(),
    onReorder: fn(),
    onCancel: fn(),
    onSave: fn(),
  },
  parameters: { layout: "padded" },
} satisfies Meta<typeof LayoutList>;

export default meta;
type Story = StoryObj<typeof meta>;

const desktopDecorator: Story["decorators"] = [
  (Story) => (
    <div style={{ display: "flex", justifyContent: "flex-end" }}>
      <Story />
    </div>
  ),
];

const keepsRemovedRow: NonNullable<Story["play"]> = async ({
  canvasElement,
}) => {
  const page = within(canvasElement.ownerDocument.body);
  const waiting = await page.findByRole("switch", { name: "Waiting on you" });
  await expect(waiting).toBeChecked();
  await expect(waiting).toBeDisabled();
  const getCards = () =>
    page
      .getAllByRole("switch")
      .map((control) => control.getAttribute("aria-label"));
  const position = getCards();
  const agents = page.getByRole("switch", { name: "At work now" });
  const scope = page.queryByRole("button", {
    name: /Crew launch.*spaces for At work now/i,
  });
  await userEvent.click(agents);
  await expect(agents).not.toBeChecked();
  await expect(getCards()).toEqual(position);
  await expect(
    page.queryByRole("button", { name: /Reorder.*At work now/ }),
  ).toBeNull();
  await userEvent.click(agents);
  await expect(agents).toBeChecked();
  await expect(getCards()).toEqual(position);
  if (scope) await expect(scope).toHaveTextContent("Crew launch");
};

export const InstantDesktop: Story = {
  play: keepsRemovedRow,
  name: "Instant popover with space scope",
  tags: ["rtl"],
  decorators: desktopDecorator,
  render: (args) => (
    <StatefulLayoutList
      mode="instant"
      sets={args.sets}
      beforeSets={
        <Notice tone="info">Pinned items appear above ready-made sets.</Notice>
      }
    />
  ),
};

export const ManualDesktop: Story = {
  play: keepsRemovedRow,
  name: "Manual popover with Cancel and Save",
  tags: ["rtl"],
  decorators: desktopDecorator,
  render: (args) => (
    <StatefulLayoutList
      mode="manual"
      withScope={false}
      sets={args.sets}
      footerNotice="Saving updates the layout for everyone in this space."
      onCancel={args.onCancel}
      onSave={args.onSave}
    />
  ),
};

export const InstantPhone: Story = {
  play: keepsRemovedRow,
  name: "Instant phone sheet with collapsed cards",
  globals: { viewport: { value: "phone", isRotated: false } },
  tags: ["rtl"],
  render: (args) => (
    <StatefulLayoutList phone mode="instant" sets={args.sets} />
  ),
};

export const InstantPhoneExpanded: Story = {
  name: "Instant phone sheet expanded",
  globals: { viewport: { value: "phone", isRotated: false } },
  render: (args) => (
    <StatefulLayoutList phone mode="instant" sets={args.sets} />
  ),
  play: async ({ canvasElement }) => {
    const page = within(canvasElement.ownerDocument.body);
    const more = await page.findByRole("button", { name: "2 more cards" });
    await userEvent.click(more);
    await expect(await page.findByText("Feed")).toBeVisible();
  },
};

export const ManualPhone: Story = {
  play: keepsRemovedRow,
  name: "Manual phone sheet with Cancel and Save",
  tags: ["rtl"],
  globals: { viewport: { value: "phone", isRotated: false } },
  render: (args) => (
    <StatefulLayoutList
      phone
      mode="manual"
      withScope={false}
      sets={args.sets}
      footerNotice="Saving updates the layout for everyone in this space."
      onCancel={args.onCancel}
      onSave={args.onSave}
    />
  ),
};

export const ReadyMadeSetsPreview: Story = {
  name: "Ready-made sets preview and reset",
  decorators: desktopDecorator,
  render: (args) => <StatefulLayoutList mode="instant" sets={args.sets} />,
  play: async ({ canvasElement }) => {
    const page = within(canvasElement.ownerDocument.body);
    await userEvent.click(
      await page.findByRole("button", { name: "Ready-made sets" }),
    );
    const useButtons = await page.findAllByRole("button", { name: "Use" });
    if (!useButtons[0]) throw new Error("Expected a Use button");
    await userEvent.click(useButtons[0]);
    await expect(await page.findByText("2 cards change.")).toBeVisible();
  },
};

export const LimitReached: Story = {
  name: "Card limit reached",
  decorators: desktopDecorator,
  render: (args) => (
    <StatefulLayoutList
      mode="instant"
      sets={args.sets}
      limitReached="Home holds up to 8 cards. Remove one to add another."
    />
  ),
};
