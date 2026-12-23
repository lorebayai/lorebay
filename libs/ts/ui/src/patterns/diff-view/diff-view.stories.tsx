import type { Meta, StoryObj } from "@storybook/react-vite";
import { Tag } from "../../primitives/tag";
import { Card } from "../../primitives/card";
import {
  partnerRefundsTitle,
  refundEntries,
} from "../markdown-view/markdown-view.examples";
import { DiffView } from "./diff-view";
import { PlainTextDiff } from "./plain-text-diff";
import {
  capsEdits,
  discountsEdit,
  policyEdit,
  worstAgent,
  worstEdit,
  worstName,
} from "./diff-view.examples";
import styles from "./diff-view-stories.module.css";

const meta = {
  title: "Patterns/DiffView",
  component: DiffView,
  parameters: { layout: "fullscreen" },
  decorators: [
    (Story) => (
      <div className={styles.stage}>
        <Story />
      </div>
    ),
  ],
  args: {
    path: "Policies › Refunds",
    title: "Refund caps",
    labels: <Tag>Rule</Tag>,
    notice:
      "A Rule's change opens whole. Every agent in the space reads it at the start of a session.",
    changes: [
      {
        ...capsEdits[0],
        byline: (
          <>
            <strong>Dana Brooks</strong>
            <span>Oct 12</span>
          </>
        ),
      },
      {
        ...capsEdits[1],
        byline: (
          <>
            <strong>Elena Ortiz</strong>
            <span>Nov 20</span>
          </>
        ),
      },
    ],
    context: "full",
  },
} satisfies Meta<typeof DiffView>;

export default meta;
type Story = StoryObj<typeof meta>;

export const InlineRule = {} satisfies Story;

export const SideBySide = { args: { layout: "side-by-side" } } satisfies Story;

export const EarlierVersion = {
  play: async ({ canvas, userEvent }) => {
    await userEvent.click(
      canvas.getByRole("button", { name: "Earlier change" }),
    );
  },
} satisfies Story;

export const FoldedEntry = {
  args: {
    path: "Policies",
    title: "Refund policy",
    labels: <Tag>Change waiting</Tag>,
    notice: undefined,
    context: "folded",
    entries: refundEntries,
    changes: [
      {
        body: policyEdit,
        byline: (
          <>
            <strong>Harbor</strong>
            <span>for Elena · T-41 · 2 h</span>
          </>
        ),
      },
    ],
  },
} satisfies Story;

export const ExpandedContext = {
  ...FoldedEntry,
  play: async ({ canvas, userEvent }) => {
    const [first] = canvas.getAllByRole("button", {
      name: "7 unchanged lines",
    });
    if (first) await userEvent.click(first);
  },
} satisfies Story;

export const SummaryOnly = {
  args: {
    path: "Crew launch › Plans",
    title: "Discounts",
    labels: (
      <>
        <Tag>Rule</Tag>
        <Tag>Change waiting</Tag>
      </>
    ),
    changes: [
      {
        summary: discountsEdit,
        byline: (
          <>
            <strong>Quill</strong>
            <span>for Priya · 1 d</span>
          </>
        ),
      },
    ],
  },
} satisfies Story;

export const Phone = {
  ...FoldedEntry,
  globals: { viewport: { value: "phone", isRotated: false } },
} satisfies Story;

export const WorstCase = {
  ...FoldedEntry,
  args: {
    ...FoldedEntry.args,
    path: "Policies › Refunds",
    title: partnerRefundsTitle,
    changes: [
      {
        body: worstEdit,
        byline: (
          <>
            <strong>{worstAgent}</strong>
            <span>for {worstName} · T-1284 · 41 d</span>
          </>
        ),
      },
    ],
  },
} satisfies Story;

export const HeaderLegend = {
  args: {
    header: "legend",
    notice: undefined,
    changes: [meta.args.changes[0]],
  },
  render: (args) => (
    <section>
      <h2>{args.title}</h2>
      <DiffView {...args} />
    </section>
  ),
} satisfies Story;

export const ChangedFields = {
  tags: ["rtl"],
  args: {
    header: "legend",
    notice: undefined,
    changes: [
      {
        fields: [
          {
            label: "Path",
            before: "policies/refunds/partner-refund-caps",
            after: "support/escalations/partner-refund-caps",
            ltr: true,
          },
          {
            label: "Title",
            before: "سياسة استرداد الشركاء لعام 2025.",
            after: "مهلة الاسترداد 30 يومًا قبل التجديد!",
          },
          {
            label: "Summary",
            before: "Partner refund caps",
            after: "Partner refund caps for annual orders and renewals",
          },
          { label: "Kind", before: "Reference", after: "Rule" },
        ],
        byline: <strong>Dana Brooks</strong>,
      },
    ],
  },
} satisfies Story;

const plainBefore = [
  "Keep replies to three bullets, then the numbers.",
  "Quote prices in euros, without cents.",
  "Old reminder that no longer applies.",
  "I review anything about partner pricing before it goes out.",
].join("\n");

const plainAfter = [
  "Keep replies to three bullets, numbers first.",
  "Quote prices in euros, without cents.",
  "",
  "Send signed quotes before Friday at noon.",
  "I review anything about partner pricing before it goes out.",
].join("\n");

export const PlainTextBefore: Story = {
  name: "Plain text, before",
  render: () => (
    <Card className={styles.plainSample}>
      <p className={styles.plainParagraph}>
        <PlainTextDiff before={plainBefore} after={plainAfter} side="before" />
      </p>
    </Card>
  ),
};

export const PlainTextAfter: Story = {
  name: "Plain text, after",
  render: () => (
    <Card className={styles.plainSample}>
      <p className={styles.plainParagraph}>
        <PlainTextDiff before={plainBefore} after={plainAfter} side="after" />
      </p>
    </Card>
  ),
};

const arabicRule = [
  "## مراجعة سياسة الاسترداد",
  "تحتاج المبالغ فوق $250 إلى موافقة قائد الفريق.",
  "Splitting a refund does not get around the cap.",
  "- اكتب اسم القائد في ملاحظة الطلب #4821.\n- Store credit counts toward the cap.",
  "> نحتاج إلى مراجعة المبلغ مع الفريق قبل الموافقة.",
].join("\n\n");

export const RightToLeft = {
  tags: ["rtl"],
  args: {
    notice: undefined,
    changes: [
      {
        body: {
          before: arabicRule,
          after: arabicRule.replace("$250", "$640"),
        },
        byline: <strong>ليلى منصور</strong>,
      },
    ],
  },
} satisfies Story;

export const RightToLeftPhone = {
  ...RightToLeft,
  tags: ["rtl"],
  globals: { viewport: { value: "phone", isRotated: false } },
} satisfies Story;
