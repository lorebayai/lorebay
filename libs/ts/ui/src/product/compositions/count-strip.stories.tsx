import type { Meta, StoryObj } from "@storybook/react-vite";
import { ChevronRight, Inbox } from "lucide-react";
import { useState } from "react";
import { Icon } from "../../icon";
import { CountStrip, type CountStripItem } from "../../patterns/count-strip";
import { FigureTray } from "../../patterns/figure/figure-tray-story";
import { Card } from "../../primitives/card";
import { Link } from "../../primitives/link";
import { VisuallyHidden } from "../../primitives/visually-hidden";
import { RequestRow } from "../requests/request-row";
import { storyRequest } from "../requests/request-row/request-row.fixtures";
import { PhoneStoryShell } from "../story-data/phone-story-shell";
import { world } from "../story-data/world";
import styles from "./count-strip-stories.module.css";

const title = "Waiting on you";
const inboxStory = "product-compositions-countstrip--page-header-tiles";
const verbs = {
  Question: "answer",
  Approval: "approve",
  Review: "review",
  "Goal decision": "decide",
} as const;

const requests = world.requests
  .map(({ id }) => storyRequest(id))
  .sort(
    (a, b) =>
      Number(b.data.blocking ?? false) - Number(a.data.blocking ?? false),
  );

function minutes(age: string) {
  const [value, unit] = age.split(" ");
  return Number(value) * (unit === "d" ? 1440 : unit === "h" ? 60 : 1);
}

const byAge = requests.toSorted(
  (a, b) => minutes(b.data.age) - minutes(a.data.age),
);
const oldest = byAge[0]?.data.age;
const blocking: CountStripItem = {
  id: "blocking",
  label: "blocking",
  count: requests.filter(({ data }) => data.blocking).length,
  segment: false,
  loud: true,
  filter: true,
};
const byVerb = Object.values(verbs).map((verb): CountStripItem => ({
  id: verb,
  label: `to ${verb}`,
  count: requests.filter(({ data }) => verbs[data.kind] === verb).length,
  filter: true,
}));

function inboxHref(theme: string, oldestFirst = false) {
  const query = new URLSearchParams({
    id: inboxStory,
    viewMode: "story",
    globals: `theme:${theme}`,
  });
  if (oldestFirst) query.set("args", "oldestFirst:!true");
  return `?${query.toString()}`;
}

type CompositionProps = {
  form?: "thin" | "tiles" | "words";
  initialKey?: string;
  oldestFirst?: boolean;
  theme?: string;
};

function WaitingOnYou({
  form = "thin",
  initialKey,
  oldestFirst = false,
  theme = "system",
}: CompositionProps) {
  const [key, setKey] = useState<string | null>(initialKey ?? null);
  const tiles = form === "tiles";
  const phone = form === "words";
  const visible = phone
    ? requests
    : (oldestFirst ? byAge : requests).filter(({ data }) =>
        key === "blocking" ? data.blocking : !key || verbs[data.kind] === key,
      );
  const limit = tiles ? visible.length : phone ? 2 : 3;
  const allHref = inboxHref(theme);
  const age: CountStripItem = {
    id: "oldest",
    label: `${tiles ? "Oldest" : "oldest"} ${oldest ?? ""}`,
    href: tiles ? undefined : inboxHref(theme, true),
  };
  const items = phone
    ? [
        {
          id: "waiting",
          label: "waiting",
          count: requests.length,
          href: allHref,
        },
        blocking,
      ]
    : tiles
      ? [
          ...byVerb.map((item) => ({
            ...item,
            label: `T${item.label.slice(1)}`,
          })),
          { ...blocking, label: "Blocking" },
        ]
      : [...byVerb, blocking];
  const strip = (
    <>
      <CountStrip
        name={title}
        variant={form}
        items={[...items, age]}
        selectedKey={key}
        onSelectionChange={setKey}
      />
      {!phone && (
        <VisuallyHidden role="status">
          {key
            ? `Showing ${String(visible.length)} ${key === "blocking" ? key : `to ${key}`}`
            : `Showing all ${String(visible.length)}`}
        </VisuallyHidden>
      )}
    </>
  );
  const rows = (
    <ul className={styles.rows} aria-label="Requests" role="list">
      {visible.slice(0, limit).map(({ id, data }) => (
        <li key={id}>
          <RequestRow request={data} />
        </li>
      ))}
    </ul>
  );

  return (
    <div className={styles.stage} data-form={form}>
      {tiles ? (
        <>
          {strip}
          <Card className={styles.listCard}>{rows}</Card>
        </>
      ) : (
        <FigureTray title={title} icon={Inbox} cardClassName={styles.trayCard}>
          {strip}
          {rows}
          {form === "thin" && visible.length > limit && (
            <Link className={styles.all} href={allHref}>
              See all {visible.length}
              <Icon icon={ChevronRight} size="sm" />
            </Link>
          )}
        </FigureTray>
      )}
    </div>
  );
}

const meta = {
  title: "Product/Compositions/CountStrip",
  component: WaitingOnYou,
  args: { oldestFirst: false },
  render: (args, { globals }) => (
    <WaitingOnYou
      {...args}
      theme={typeof globals.theme === "string" ? globals.theme : undefined}
    />
  ),
} satisfies Meta<CompositionProps>;

export default meta;
type Story = StoryObj<typeof meta>;

export const Ready: Story = {};
export const Selected: Story = { args: { initialKey: "approve" } };
export const PageHeaderTiles: Story = { args: { form: "tiles" } };
export const PhoneWords: Story = {
  args: { form: "words" },
  globals: { viewport: { value: "phone", isRotated: false } },
  decorators: [
    (Story) => (
      <div className={styles.phone}>
        <PhoneStoryShell tab="Home" inbox={requests.length}>
          <Story />
        </PhoneStoryShell>
      </div>
    ),
  ],
};
