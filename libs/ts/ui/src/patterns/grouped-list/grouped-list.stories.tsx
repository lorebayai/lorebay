import type { Meta, StoryObj } from "@storybook/react-vite";
import { Button } from "../../primitives/button";
import { GroupedList, GroupedListRow } from "./grouped-list";
import styles from "./grouped-list-stories.module.css";

const meta = {
  title: "Patterns/GroupedList",
  component: GroupedList,
  parameters: { layout: "fullscreen" },
  decorators: [
    (Story) => (
      <main className={styles.pattern}>
        <Story />
      </main>
    ),
  ],
  args: {
    headingLevel: 2,
    columns: <span className={styles.patternColumns}>Task</span>,
    groups: [
      {
        id: "waiting",
        title: "Waiting on people",
        rows: [
          <p className={styles.plainRow} key="T-48">
            Book story review calls
          </p>,
        ],
      },
      {
        id: "working",
        title: "Working",
        rows: [
          "Interview follow-up emails",
          "Refunds batch 3",
          "Holiday returns",
          "Escalation list",
        ].map((title) => (
          <p key={title} className={styles.plainRow}>
            {title}
          </p>
        )),
      },
      {
        id: "planned",
        title: "Planned",
        defaultOpen: false,
        collapsedSummary: "Harbor 1",
        rows: [
          <p className={styles.plainRow} key="T-49">
            Refunds batch 4
          </p>,
        ],
      },
      {
        id: "done",
        title: "Done · last 7 days",
        defaultOpen: false,
        collapsedSummary: "Show 1",
        rows: [
          <p className={styles.plainRow} key="T-50">
            Partner FAQ
          </p>,
        ],
      },
    ],
  },
} satisfies Meta<typeof GroupedList>;

export default meta;
type Story = StoryObj<typeof meta>;

export const StateGroups: Story = {};

export const WorstCase: Story = {
  args: {
    groups: [
      {
        id: "empty",
        title: "Returned",
        rows: [],
      },
      {
        id: "reconciliation",
        title: "Invoice-reconciliation-eu-west",
        defaultOpen: false,
        collapsedSummary: "Invoice-reconciliation-eu-west 103 · Harbor 12",
        rows: [
          <p key="T-55" className={styles.plainRow}>
            Reconcile October refunds for Tidewater Print and three partner
            accounts in the EU
          </p>,
        ],
      },
    ],
  },
};

export const Disabled: Story = {
  args: {
    groups: [
      {
        id: "disabled",
        title: "Waiting on people",
        disabled: true,
        rows: [
          <p className={styles.plainRow} key="T-48">
            Book story review calls
          </p>,
        ],
      },
    ],
  },
};

export const Phone: Story = {
  args: { className: styles.phonePattern },
  globals: { viewport: { value: "phone", isRotated: false } },
};

const sampleSheetTitles = [
  "Launch note",
  "Crew FAQ and answers",
  "Launch FAQ answers",
  "Review partner invoice terms",
  "Escalation list",
];

export const Sheet: Story = {
  args: {
    variant: "sheet",
    columns: undefined,
    groups: [
      {
        id: "waiting",
        title: "Waiting on you",
        band: "header",
        collapsible: false,
        badgeCount: "5+",
        rows: sampleSheetTitles.map((title) => (
          <GroupedListRow key={title} title={title} reason="Asks a question" />
        )),
        footer: (
          <Button variant="ghost" size="sm">
            Show more
          </Button>
        ),
      },
      {
        id: "planned",
        title: "Planned",
        band: "closed",
        defaultOpen: false,
        collapsible: true,
        count: 1,
        rows: [<GroupedListRow key="planned-1" title="Supplier list" />],
      },
    ],
  },
};

export const SheetPhone: Story = {
  ...Sheet,
  args: { ...Sheet.args, phone: true, className: styles.phonePattern },
  globals: { viewport: { value: "phone", isRotated: false } },
};
