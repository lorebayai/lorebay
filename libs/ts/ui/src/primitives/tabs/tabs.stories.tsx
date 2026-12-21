import type { Meta, StoryObj } from "@storybook/react-vite";
import { Inbox, Target, Users } from "lucide-react";
import { useState } from "react";
import { Badge } from "../badge";
import { Card } from "../card";
import { Tray, TrayHeader } from "../tray";
import { VisuallyHidden } from "../visually-hidden";
import { Tabs, TabsIndicator, TabsList, TabsPanel, TabsTab } from "./index";
import styles from "./tabs.stories.module.css";

const meta = {
  title: "Primitives/Tabs",
  component: Tabs,
  tags: ["autodocs", "rtl"],
} satisfies Meta<typeof Tabs>;
export default meta;

type Story = StoryObj<typeof meta>;

const phoneViewport = { viewport: { value: "phone", isRotated: false } };
const number = new Intl.NumberFormat("en-US");

const inbox = [
  {
    value: "mine",
    label: "Waiting on you",
    rows: [
      "Pay Tidewater Print for October?",
      "Refund order #4821 in full?",
      "Merge the two discount rules into one",
    ],
    empty: "Nothing waits on you",
    count: 3,
  },
  {
    value: "others",
    label: "Waiting on people",
    rows: [
      "Refund order #4790 for $210?",
      "Add two support agents for December?",
      "Which customers go first?",
      "Show yearly prices first?",
      "Review the new support macros",
    ],
    empty: "Nothing waits on others",
    count: 5,
  },
  {
    value: "asked",
    label: "Asked by you",
    rows: ["Approve the Q4 forecast?", "Check the supplier list?"],
    empty: "Nothing you asked is open",
    count: 2,
  },
] as const;

function InboxTabs({
  state = "filled",
}: {
  state?: "filled" | "empty" | "large";
}) {
  const counts =
    state === "large" ? [1284, 1284, 37] : inbox.map(({ count }) => count);

  return (
    <main className={styles.stage}>
      <Tray>
        <TrayHeader icon={Inbox} heading={<h2>Inbox</h2>} />
        <Card className={styles.sheet}>
          <Tabs className={styles.inboxTabs} defaultValue="mine">
            <TabsList aria-label="Inbox">
              {inbox.map(({ value, label }, index) => {
                const count = state === "empty" ? 0 : counts[index];
                return (
                  <TabsTab key={value} value={value}>
                    {label}
                    {!!count && (
                      <>
                        <VisuallyHidden>
                          , {number.format(count)}
                        </VisuallyHidden>
                        <Badge
                          aria-hidden="true"
                          variant={value === "mine" ? "count" : "total"}
                          size="sm"
                          count={value === "mine" ? count : undefined}
                        >
                          {value === "mine" ? undefined : number.format(count)}
                        </Badge>
                      </>
                    )}
                  </TabsTab>
                );
              })}
              <TabsIndicator />
            </TabsList>
            {inbox.map(({ value, rows, empty }) => (
              <TabsPanel key={value} value={value} keepMounted>
                {state === "empty" ? (
                  <p className={styles.empty}>{empty}</p>
                ) : (
                  <ul role="list" className={styles.rows}>
                    {(state === "large" && value === "mine"
                      ? [
                          "Pay Rowanfield Holdings International Research & Development for the October consulting retainer and travel?",
                          "Refund order #4821 in full? The customer wrote three times about q4-vendor-payments-reconciliation-final-final-v7-signed.pdf.",
                          "割引ルールを一つにまとめる",
                        ]
                      : rows
                    ).map((row) => (
                      <li className={styles.row} key={row}>
                        <span className={styles.clip} title={row}>
                          {row}
                        </span>
                      </li>
                    ))}
                  </ul>
                )}
              </TabsPanel>
            ))}
          </Tabs>
        </Card>
      </Tray>
    </main>
  );
}

const members = [
  ["Elena Ortiz (you)", "Ops lead"],
  ["Dana Brooks", "Finance lead"],
  ["Priya Nair", "Crew launch"],
  ["Miles Carter", "Customer research"],
  ["Alex Novak", "Org admin"],
];
const admins = [
  ["Jordan Ellis", "Admin"],
  ["Alex Novak", "Admin"],
];

function MemberRows({ rows }: { rows: string[][] }) {
  return (
    <ul role="list" className={styles.rows}>
      {rows.map(([name, role]) => (
        <li className={styles.row} key={name}>
          <span className={styles.memberCopy}>
            {name}
            <small className={styles.meta}>{role}</small>
          </span>
        </li>
      ))}
    </ul>
  );
}

function MembersTabs() {
  return (
    <main className={styles.stage}>
      <Tray>
        <TrayHeader icon={Users} heading={<h2>Members</h2>} />
        <Card className={styles.sheet} data-layout="members">
          <Tabs defaultValue="all" variant="segmented">
            <TabsList aria-label="Members">
              <TabsTab value="all">
                All <Badge variant="total" count={18} />
              </TabsTab>
              <TabsTab value="admins">
                Admins <Badge variant="total" count={2} />
              </TabsTab>
              <TabsIndicator />
            </TabsList>
            <TabsPanel value="all" keepMounted>
              <MemberRows rows={members} />
            </TabsPanel>
            <TabsPanel value="admins" keepMounted>
              <MemberRows rows={admins} />
            </TabsPanel>
          </Tabs>
        </Card>
      </Tray>
    </main>
  );
}

const sections = [
  ["Overview", "Waiting on you in Customer research"],
  ["Goals", "Crew launch"],
  ["Tasks", "Refunds batch 3"],
  ["Knowledge", "Refund policy"],
  ["Files", "crew-launch-preview.key"],
  ["Feed", "Nothing new in Ops since you looked."],
] as const;

function SectionTabs() {
  return (
    <main className={styles.stage} data-width="phone">
      <Tabs defaultValue="Goals" variant="section">
        <TabsList aria-label="Ops sections">
          {sections.map(([section]) => (
            <TabsTab key={section} value={section}>
              {section}
            </TabsTab>
          ))}
          <TabsIndicator />
        </TabsList>
        {sections.map(([section, text]) => (
          <TabsPanel
            className={styles.sectionPanel}
            key={section}
            value={section}
            keepMounted
          >
            <Tray>
              <TrayHeader
                icon={section === "Goals" ? Target : undefined}
                heading={<h2>{section}</h2>}
              />
              <Card className={styles.sheet}>
                <p className={styles.row}>{text}</p>
              </Card>
            </Tray>
          </TabsPanel>
        ))}
      </Tabs>
    </main>
  );
}

function ControlledTabs() {
  const [value, setValue] = useState<string | null>("all");
  return (
    <main className={styles.stage}>
      <Tabs value={value} onValueChange={setValue} variant="segmented">
        <TabsList aria-label="Member views">
          <TabsTab value="all">All</TabsTab>
          <TabsTab value="admins">Admins</TabsTab>
          <TabsTab value="removed" disabled>
            Removed
          </TabsTab>
          <TabsIndicator />
        </TabsList>
        <TabsPanel value="all" keepMounted>
          <MemberRows rows={members} />
        </TabsPanel>
        <TabsPanel value="admins" keepMounted>
          <MemberRows rows={admins} />
        </TabsPanel>
        <TabsPanel value="removed" keepMounted>
          Removed members
        </TabsPanel>
      </Tabs>
    </main>
  );
}

export const Underline: Story = { render: () => <InboxTabs /> };
export const Empty: Story = { render: () => <InboxTabs state="empty" /> };
export const LargeCounts: Story = { render: () => <InboxTabs state="large" /> };
export const Segmented: Story = { render: () => <MembersTabs /> };
export const OnPhone: Story = {
  globals: phoneViewport,
  render: () => <SectionTabs />,
};
export const ControlledWithDisabledTab: Story = {
  render: () => <ControlledTabs />,
};
