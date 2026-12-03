"use client";

import type { Meta, StoryObj } from "@storybook/react-vite";
import { expect, userEvent, within } from "storybook/test";
import {
  CalendarDays,
  CheckCheck,
  Coins,
  History,
  Inbox,
  Settings,
  Target,
  Users,
} from "lucide-react";
import { useState, type ReactNode } from "react";
import { Avatar, AvatarFallback } from "../../primitives/avatar";
import { Button } from "../../primitives/button";
import { Tile } from "../../primitives/tile";
import { cx } from "../../styles/cx";
import { WidgetFrame } from "../widget-frame";
import {
  WidgetGrid,
  promoteWidgetRow,
  type WidgetGridDefinition,
  type WidgetGridGallery,
  type WidgetGridItemInput,
  type WidgetGridProps,
  type WidgetGridSaveResult,
  type WidgetGridTemplate,
  type WidgetGridValue,
} from "./index";
import styles from "./widget-grid.stories.module.css";

const meta = {
  title: "Patterns/Widgets/WidgetGrid",
  component: WidgetGrid,
  parameters: { layout: "fullscreen" },
} satisfies Meta<typeof WidgetGrid>;

export default meta;
type Story = StoryObj;

const spaces = [
  { id: "research", label: "Customer research" },
  { id: "crew", label: "Crew launch" },
  { id: "ops", label: "Ops & support" },
  { id: "annual", label: "Müller GmbH Crew launch and operating budgets" },
];

function preview(
  title: string,
  icon: WidgetGridDefinition["icon"],
  summary: ReactNode,
  rows: readonly { name: string; detail: string }[],
  link?: string,
  sizes?: WidgetGridDefinition["sizes"],
): WidgetGridDefinition {
  return {
    title,
    icon,
    sizes,
    render(item, { size, frameProps }) {
      return (
        <WidgetFrame
          {...frameProps}
          seeAll={link ? { label: link, href: "#saved-layout" } : undefined}
        >
          <p className={styles.summary}>{summary}</p>
          {rows.length > 0 && (
            <ul
              className={styles.rows}
              data-columns={
                (title === "Goals" || title === "My goals") && size === "L"
                  ? "2"
                  : undefined
              }
            >
              {rows.map(({ name, detail }) => (
                <li key={name}>
                  <strong>{name}</strong>
                  <span>{detail}</span>
                </li>
              ))}
            </ul>
          )}
          {item.scope?.length ? (
            <p className={styles.detail}>Showing the selected spaces</p>
          ) : null}
        </WidgetFrame>
      );
    },
  };
}

const goals = [
  {
    name: "Crew launch",
    detail: "Crew launch · C-1 failed · Nov 20",
  },
  {
    name: "Customer interview round",
    detail: "Customer research · due Nov 30",
  },
];

const requests = [
  {
    name: "Refund order #4821 in full?",
    detail: "Harbor · Ops & support · Question",
  },
  {
    name: "Pay Tidewater Print for October?",
    detail: "Scout · Ops & support · Approval",
  },
  {
    name: "Merge the two discount rules into one",
    detail: "Quill · Crew launch · Review",
  },
  {
    name: "Move Customer interview round’s deadline to Dec 4?",
    detail: "Tide · Customer research · Goal decision",
  },
  {
    name: "Pay Northwind Freight for November?",
    detail: "Scout · Ops & support · Approval",
  },
];

const registry = {
  goals: preview(
    "Goals",
    Target,
    <>
      <strong>2 of 3 on track.</strong> One is off track.
    </>,
    [...goals, { name: "Q4 customer stories", detail: "due Nov 27" }],
    "See all goals",
  ),
  "my-goals": preview(
    "My goals",
    Target,
    <>
      <strong>1 of 2 on track.</strong> One is off track.
    </>,
    goals,
    "See all 2 goals",
  ),
  waiting: preview(
    "Waiting on you",
    Inbox,
    <strong>8 wait on you.</strong>,
    requests,
    "See all in Inbox",
  ),
  people: preview(
    "Waiting on people",
    Users,
    <>
      <strong>4 wait on people.</strong> One is blocking.
    </>,
    [
      {
        name: "Refund order #4790 for $210?",
        detail: "Harbor asks Dana · blocking",
      },
      {
        name: "Add two support agents for December?",
        detail: "Tide asks Dana",
      },
      { name: "Which customers go first?", detail: "Harbor asks Miles" },
      { name: "Review the new support macros", detail: "Tide asks Miles" },
    ],
    "See all",
    ["S", "M"],
  ),
  changes: preview(
    "Since you looked",
    History,
    <>
      <strong>19 changes</strong> in 3 spaces.
    </>,
    [
      { name: "Customer research", detail: "11 changes" },
      { name: "Crew launch", detail: "5 changes" },
      { name: "Ops & support", detail: "3 changes" },
    ],
    "See all in Feed",
  ),
  spend: preview(
    "Agent spend",
    Coins,
    <>
      <strong>$38.10</strong> today
    </>,
    [
      { name: "Scout", detail: "$16.40 · 12 min ago" },
      { name: "Harbor", detail: "$12.20 · 8 min ago" },
    ],
  ),
  done: preview(
    "Done lately",
    CheckCheck,
    <>
      <strong>1</strong> goal achieved · <strong>4</strong> results accepted
    </>,
    [
      { name: "Holiday support rota", detail: "Ops & support · Nov 19" },
      {
        name: "Second interview notes",
        detail: "Customer interview round · Nov 21",
      },
    ],
  ),
  deadlines: preview(
    "Deadlines",
    CalendarDays,
    <>
      <strong>3</strong> in the next 30 days
    </>,
    goals,
  ),
  results: preview(
    "Latest results",
    CheckCheck,
    <strong>2 results delivered</strong>,
    [
      { name: "Holiday support rota", detail: "Elena · Nov 19" },
      { name: "Crew launch brief", detail: "Harbor · Nov 21" },
    ],
    "See all in Files",
  ),
};

const leadGoals: WidgetGridTemplate = {
  id: "lead-goals",
  name: "Lead goals",
  items: [
    { id: "my-goals", size: "L" },
    { id: "waiting", size: "M" },
    { id: "changes", size: "S" },
    { id: "spend", size: "M" },
    { id: "done", size: "S" },
  ],
};
const goalPush: WidgetGridTemplate = {
  id: "goal-push",
  name: "Goal push",
  items: [
    { id: "goals", size: "L" },
    { id: "people", size: "M" },
    { id: "changes", size: "S" },
    { id: "deadlines", size: "M" },
    { id: "spend", size: "S" },
    { id: "results", size: "L" },
  ],
};

function layout(template: WidgetGridTemplate): WidgetGridValue {
  return {
    templateId: template.id,
    items: template.items.map((item) => ({ ...item, key: item.id })),
  };
}

const homeLayout = layout(leadGoals);
const overviewLayout = layout(goalPush);
const priyaLayout: WidgetGridValue = {
  templateId: goalPush.id,
  items: [
    { key: "goals", id: "goals", size: "L" },
    { key: "deadlines", id: "deadlines", size: "M" },
    { key: "changes", id: "changes", size: "S" },
    { key: "people", id: "people", size: "M" },
    { key: "results", id: "results", size: "S" },
  ],
};

function GalleryStandIn({ add, applyTemplate, close }: WidgetGridGallery) {
  const candidate: WidgetGridItemInput = { id: "results", size: "S" };
  return (
    <div className={styles.gallery}>
      <h2>Add a widget</h2>
      <Button
        size="sm"
        onClick={() => {
          add(candidate);
          close();
        }}
      >
        Add Latest results
      </Button>
      <Button
        size="sm"
        onClick={() => {
          applyTemplate(leadGoals.id);
          close();
        }}
      >
        Use Lead goals
      </Button>
      <Button size="sm" variant="ghost" onClick={close}>
        Close gallery
      </Button>
    </div>
  );
}

function Board({
  context = "home",
  initial,
  save,
  width,
  ...props
}: Partial<WidgetGridProps> & {
  initial?: WidgetGridValue;
  save?: WidgetGridProps["onSave"];
  width?: "phone";
}) {
  const home = context === "home";
  const [value, setValue] = useState(
    initial ?? (home ? homeLayout : overviewLayout),
  );
  return (
    <main
      className={cx(styles.stage, width === "phone" && styles.phone)}
      id="saved-layout"
    >
      <WidgetGrid
        title={
          home ? (
            "Good morning, Elena"
          ) : (
            <span className={styles.spaceTitle}>
              <Tile size="phone" icon={Settings} />
              Ops
            </span>
          )
        }
        description={
          home ? (
            <>
              <strong>8 wait on you.</strong> One goal is off track.
            </>
          ) : (
            "12 people · 3 agents"
          )
        }
        context={context}
        spaceName={home ? undefined : "Customer research"}
        value={value}
        widgets={registry}
        templates={[home ? leadGoals : goalPush]}
        spaces={spaces}
        onChange={setValue}
        onSave={save}
        renderGallery={(gallery) => <GalleryStandIn {...gallery} />}
        {...props}
      />
    </main>
  );
}

export const Home: Story = { render: () => <Board /> };
export const EditHome: Story = { render: () => <Board defaultEditing /> };
export const Overview: Story = { render: () => <Board context="overview" /> };

const changedOverview: WidgetGridValue = {
  templateId: goalPush.id,
  items: [
    { key: "goals", id: "goals", size: "L" },
    { key: "people", id: "people", size: "M" },
    { key: "spend", id: "spend", size: "M" },
    { key: "deadlines", id: "deadlines", size: "M" },
    { key: "results", id: "results", size: "L" },
    { key: "changes", id: "changes", size: "S" },
  ],
};

function saveOverview(
  _value: WidgetGridValue,
  { overwrite }: { overwrite?: unknown },
): WidgetGridSaveResult {
  return overwrite
    ? { status: "saved" }
    : {
        status: "conflict",
        conflict: {
          author: "Priya Nair",
          message: "Priya changed the layout 2 minutes ago.",
          seeLabel: "See theirs",
          avatar: (
            <Avatar size="sm" variant="pale" aria-hidden="true">
              <AvatarFallback>P</AvatarFallback>
            </Avatar>
          ),
          latest: priyaLayout,
        },
      };
}

export const OverviewConflict: Story = {
  render: () => (
    <Board
      context="overview"
      initial={changedOverview}
      defaultEditing
      save={saveOverview}
    />
  ),
  play: async ({ canvasElement }) => {
    const board = within(canvasElement);
    await userEvent.click(board.getByRole("button", { name: /^Save$/ }));
    await expect(board.getByRole("alert")).toHaveTextContent(
      "Priya changed the layout 2 minutes ago.",
    );
  },
};

export const ResetTemplate: Story = {
  render: () => (
    <Board
      defaultEditing
      initial={{
        ...homeLayout,
        items: homeLayout.items.filter((item) => item.id !== "spend"),
      }}
    />
  ),
  play: async ({ canvasElement }) => {
    await userEvent.click(
      within(canvasElement).getByRole("button", { name: "Reset to template" }),
    );
  },
};

export const Removed: Story = {
  render: () => <Board defaultEditing />,
  play: async ({ canvasElement }) => {
    await userEvent.click(
      within(canvasElement).getByRole("button", { name: "Remove Agent spend" }),
    );
    canvasElement.ownerDocument.defaultView?.scrollTo(0, 0);
  },
};

export const Phone: Story = {
  render: () => <Board variant="phone" width="phone" />,
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const HiddenPartnerAndPromotedRow: Story = {
  render: () => (
    <Board
      initial={{
        ...homeLayout,
        items: promoteWidgetRow(homeLayout.items, "changes"),
      }}
      widgets={{
        ...registry,
        done: { ...registry.done, isHidden: () => true },
      }}
    />
  ),
};

const longTitle =
  "Waiting on you for the Müller GmbH annual operating plan and procurement review";
export const LongWidgetNames: Story = {
  render: () => (
    <Board
      defaultEditing
      widgets={{
        ...registry,
        waiting: {
          ...registry.waiting,
          title: longTitle,
        },
      }}
      initial={{
        ...homeLayout,
        items: homeLayout.items.map((item) =>
          item.id === "waiting"
            ? { ...item, size: "S", scope: ["annual", "ops"] }
            : item,
        ),
      }}
    />
  ),
};

export const ReadOnlyOverview: Story = {
  render: () => <Board context="overview" editable={false} />,
};
