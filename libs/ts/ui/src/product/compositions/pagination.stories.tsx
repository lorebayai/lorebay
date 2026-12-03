import type { Meta, StoryObj } from "@storybook/react-vite";
import { BookOpen, Newspaper } from "lucide-react";
import { useState, type ReactNode } from "react";
import { Avatar, AvatarFallback } from "../../primitives/avatar";
import { Card } from "../../primitives/card";
import { Pagination, type PaginationLabels } from "../../primitives/pagination";
import { Tile } from "../../primitives/tile";
import { Tray, TrayHeader } from "../../primitives/tray";
import { cx } from "../../styles/cx";
import { PhoneStoryShell } from "../story-data/phone-story-shell";
import { agent, person } from "../story-data/world";
import styles from "./pagination-stories.module.css";

const pageSize = 20;
const labels: PaginationLabels = {
  previous: "Previous",
  previousPage: "Previous page",
  next: "Next",
  nextPage: "Next page",
  page: (page) => `Page ${page}`,
  range: (range, total) => (
    <>
      {range} of {total}
    </>
  ),
};
const sku = [
  "Starter",
  "Crew",
  "Fleet",
  "Crew annual",
  "Fleet annual",
] as const;
const feedAgents = ["Scout", "Harbor", "Quill", "Tide"] as const;
const auditPeople = ["Alex Novak", "Elena Ortiz", "Dana Brooks"] as const;
const tones = { 1: "tint-1", 2: "tint-2", 3: "tint-3" } as const;
const longName = "Maximiliana Oyelaran-Featherstonehaugh";
const date = new Intl.DateTimeFormat("en-US", {
  month: "short",
  day: "numeric",
  hour: "numeric",
  minute: "2-digit",
});

function lastThreeRows(page: number, total: number) {
  const end = Math.min(page * pageSize, total);
  const start = Math.max((page - 1) * pageSize + 1, end - 2);
  return Array.from(
    { length: Math.max(0, end - start + 1) },
    (_, i) => start + i,
  );
}

function age(index: number) {
  const minutes = index * 23;
  if (minutes < 60) return `${String(minutes)} min`;
  if (minutes < 1440) return `${String(Math.floor(minutes / 60))} h`;
  return `${String(Math.floor(minutes / 1440))} d`;
}

function PreviewRows({
  indexes,
  children,
  phone = false,
}: {
  indexes: number[];
  children: (index: number) => ReactNode;
  phone?: boolean;
}) {
  return (
    <ul className={styles.rows} data-size={phone ? "phone" : undefined}>
      {indexes.map((index) => (
        <li key={index} className={styles.row}>
          {children(index)}
        </li>
      ))}
    </ul>
  );
}

function FeedRow({ index, worst }: { index: number; worst: boolean }) {
  const [scout, harbor, quill, tide] = [
    `matched invoice INV-${String(20400 - index)}`,
    `replied to ticket #${String(60200 - index)}${
      worst
        ? " about a refund for the October invoice and a late delivery to Rotterdam"
        : ""
    }`,
    `updated the ${sku[index % sku.length] ?? sku[0]} price`,
    "screened a candidate for Support lead",
  ];
  const position = index % feedAgents.length;
  const name = feedAgents[position] ?? feedAgents[0];
  const identity = agent(name);
  return (
    <>
      <Tile
        letter={name.charAt(0)}
        size="sm"
        tone={identity && tones[identity.tint]}
      />
      <span className={cx(styles.copy, styles.clamp)}>
        <b className={styles.name}>{name}</b>{" "}
        {[scout, harbor, quill, tide][position]}
      </span>
      <span className={styles.age}>{age(index)}</span>
    </>
  );
}

function AuditRow({ index, worst }: { index: number; worst: boolean }) {
  const name = auditPeople[index % auditPeople.length] ?? auditPeople[0];
  const personName = worst && name === "Elena Ortiz" ? longName : name;
  const other = worst ? longName : "Priya Nair";
  const actions = [
    `changed ${other}'s role to Member`,
    `added ${other}`,
    "turned on audit",
    "added Scout to Ops & support",
    "removed a key from Quill",
  ];
  const at = new Date(2026, 10, 21, 9, 14 - index * 47);
  return (
    <>
      <Avatar size="sm" aria-hidden="true">
        <AvatarFallback>
          {person(name)?.initial ?? name.charAt(0)}
        </AvatarFallback>
      </Avatar>
      <span className={styles.copy}>
        <b className={styles.name}>{personName}</b>{" "}
        {actions[index % actions.length]}
        <time dateTime={at.toISOString()} className={styles.time}>
          {date.format(at)}
        </time>
      </span>
    </>
  );
}

function DesktopTray({
  audit = false,
  children,
}: {
  audit?: boolean;
  children: ReactNode;
}) {
  return (
    <section aria-label={audit ? "Audit log" : "Feed"} className={styles.stage}>
      <Tray>
        <TrayHeader
          icon={audit ? BookOpen : Newspaper}
          heading={<h2>{audit ? "Audit log" : "Feed"}</h2>}
        />
        <Card className={styles.card}>{children}</Card>
      </Tray>
    </section>
  );
}

function PaginationComposition({
  initialRange = 2,
  initialNumbered = 3,
  total = 86,
  rangeTotal = total,
  worst = false,
  phoneOnly = false,
}: {
  initialRange?: number;
  initialNumbered?: number;
  total?: number;
  rangeTotal?: number;
  worst?: boolean;
  phoneOnly?: boolean;
}) {
  const [rangePage, setRangePage] = useState(initialRange);
  const [auditPage, setAuditPage] = useState(initialNumbered);
  const range = {
    labels,
    total: rangeTotal,
    pageSize,
    page: rangePage,
    onPageChange: setRangePage,
  };
  const rows = lastThreeRows(rangePage, rangeTotal);
  const phoneFeed = (
    <PhoneStoryShell
      tab="Feed"
      push={{ back: "Customer research", title: "Feed" }}
    >
      <div className={styles.phoneBody}>
        <Card className={styles.card}>
          <PreviewRows indexes={rows} phone>
            {(index) => <FeedRow index={index} worst={worst} />}
          </PreviewRows>
          <Pagination {...range} size="compact" aria-label="Phone feed pages" />
        </Card>
      </div>
    </PhoneStoryShell>
  );

  if (phoneOnly) return phoneFeed;

  return (
    <div className={styles.grid}>
      <DesktopTray>
        <PreviewRows indexes={rows}>
          {(index) => <FeedRow index={index} worst={worst} />}
        </PreviewRows>
        <Pagination {...range} size="regular" aria-label="Feed pages" />
      </DesktopTray>
      <DesktopTray audit>
        <PreviewRows indexes={lastThreeRows(auditPage, total)}>
          {(index) => <AuditRow index={index} worst={worst} />}
        </PreviewRows>
        <Pagination
          variant="numbered"
          labels={labels}
          aria-label="Audit log pages"
          itemLabel="events"
          total={total}
          pageSize={pageSize}
          page={auditPage}
          onPageChange={setAuditPage}
        />
      </DesktopTray>
      {phoneFeed}
    </div>
  );
}

const meta = {
  title: "Product/Compositions/Pagination",
  component: PaginationComposition,
  parameters: { layout: "padded" },
} satisfies Meta<typeof PaginationComposition>;
export default meta;
type Story = StoryObj<typeof meta>;

export const Middle: Story = {};
export const First: Story = { args: { initialRange: 1, initialNumbered: 1 } };
export const Last: Story = { args: { initialRange: 5, initialNumbered: 5 } };
export const OnePage: Story = { args: { initialRange: 1, rangeTotal: 14 } };
export const WorstCase: Story = {
  args: { total: 12840, initialRange: 321, initialNumbered: 321, worst: true },
};
export const Phone: Story = {
  args: { phoneOnly: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};
