import type { Meta, StoryObj } from "@storybook/react-vite";
import { expect } from "storybook/test";
import { Tag } from "../../primitives/tag";
import { Card } from "../../primitives/card";
import { MarkdownView } from "../markdown-view";
import {
  partnerRefundsTitle,
  refundEntries,
} from "../markdown-view/markdown-view.examples";
import { DiffView } from "./diff-view";
import { PlainTextDiff } from "./plain-text-diff";
import {
  capsEdits,
  discountsEdit,
  longChanges,
  policyEdit,
  reviewAddresses,
  reviewTextExamples,
  wideTable,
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

export const ChangedOnly = {
  args: {
    ...FoldedEntry.args,
    context: "changedOnly",
    surface: "embedded",
    header: "legend",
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

function reviewBody(before: string, after: string): Story {
  return {
    args: {
      notice: undefined,
      changes: [
        { byline: meta.args.changes[0].byline, body: { before, after } },
      ],
    },
  };
}

const handbook = (address: string) => `[Refund handbook](${address})`;

export const AddressOnly: Story = {
  ...reviewBody(
    handbook(reviewAddresses.old),
    handbook(reviewAddresses.parenthesized),
  ),
  play: async ({ canvas, canvasElement }) => {
    await expect(canvas.getAllByText("Refund handbook")).toHaveLength(1);
    await expect(
      canvasElement.querySelector('del bdi[dir="ltr"]'),
    ).toHaveTextContent(reviewAddresses.old);
    await expect(
      canvasElement.querySelector('ins bdi[dir="ltr"]'),
    ).toHaveTextContent(reviewAddresses.parenthesized);
    await expect(
      canvas.getByRole("link", { name: /Refund handbook/u }),
    ).toHaveAttribute("href", reviewAddresses.parenthesized);
  },
};

export const UnclosedAddressChange: Story = {
  ...reviewBody(
    handbook(reviewAddresses.unclosed),
    handbook(reviewAddresses.unclosedNext),
  ),
  play: async ({ canvas, canvasElement }) => {
    await expect(canvas.getAllByText("Refund handbook")).toHaveLength(1);
    await expect(canvasElement.querySelector("del bdi")?.textContent).toBe(
      reviewAddresses.unclosed,
    );
    await expect(canvasElement.querySelector("ins bdi")?.textContent).toBe(
      reviewAddresses.unclosedNext,
    );
  },
};

export const NewLink: Story = {
  ...reviewBody(
    "Ask a lead.",
    `Ask a lead and check ${handbook(reviewAddresses.next)}.`,
  ),
  play: async ({ canvas }) => {
    await expect(canvas.getByText(reviewAddresses.next)).toBeVisible();
    await expect(
      canvas.queryByRole("link", { name: reviewAddresses.next }),
    ).toBeNull();
  },
};

export const ImageAddress: Story = {
  ...reviewBody("", `![Refund approval flow](${reviewAddresses.image})`),
  play: async ({ canvas }) => {
    await expect(canvas.getByText(reviewAddresses.image)).toBeVisible();
  },
};

const source = reviewTextExamples.comment;
export const MarkdownSource: Story = {
  ...reviewBody("", source),
  play: async ({ canvas }) => {
    await expect(
      canvas.getByRole("region", { name: "Markdown source" }),
    ).toHaveTextContent(source);
    await expect(canvas.queryByText("No changes")).toBeNull();
  },
};

export const LongAddressPhone: Story = {
  ...reviewBody(handbook(reviewAddresses.old), handbook(reviewAddresses.long)),
  globals: Phone.globals,
  play: async ({ canvasElement }) => {
    const address = canvasElement.querySelector('ins bdi[dir="ltr"]');
    await expect(address).toHaveTextContent(reviewAddresses.long);
    await expect(address?.getClientRects().length).toBeGreaterThan(1);
  },
};

export const RightToLeftAddress: Story = {
  ...reviewBody(
    `راجع ${handbook(reviewAddresses.old)}.`,
    `راجع ${handbook(reviewAddresses.rtl)}.`,
  ),
  globals: { direction: "rtl" },
  play: async ({ canvasElement }) => {
    await expect(
      canvasElement.querySelector('ins bdi[dir="ltr"]'),
    ).toHaveTextContent("[U+202E]");
  },
};

async function expectFits(card: Element) {
  const bounds = card.getBoundingClientRect();
  for (const node of card.querySelectorAll("*")) {
    const rect = node.getBoundingClientRect();
    if (!rect.width || getComputedStyle(node).clipPath === "inset(50%)")
      continue;
    await expect(rect.left).toBeGreaterThanOrEqual(bounds.left - 1);
    await expect(rect.right).toBeLessThanOrEqual(bounds.right + 1);
    if (node.clientWidth) {
      await expect(node.scrollWidth).toBeLessThanOrEqual(node.clientWidth + 1);
    }
  }
}

export const LongChanges: Story = {
  ...reviewBody(longChanges.before, longChanges.after),
  play: async ({ canvas, canvasElement }) => {
    const code = canvas.getByRole("region", {
      name: "Code block",
    }).firstElementChild;
    await expect(code && getComputedStyle(code).whiteSpace).toBe("pre-wrap");
    await expect(canvas.getAllByRole("table").at(-1)).toBeVisible();
    await expectFits(
      canvasElement.querySelector("[data-prose]") ?? canvasElement,
    );
  },
};

export const LongChangesPhone: Story = {
  ...LongChanges,
  globals: Phone.globals,
};

export const NewEntryReview: Story = {
  render: () => (
    <MarkdownView variant="review" markdown={handbook(reviewAddresses.next)} />
  ),
  play: async ({ canvas }) => {
    await expect(canvas.getByText(reviewAddresses.next)).toBeVisible();
  },
};

export const InvisibleAddress: Story = {
  ...reviewBody(
    handbook(reviewAddresses.literalCode),
    handbook(reviewAddresses.hiddenCode),
  ),
  play: async ({ canvasElement }) => {
    await expect(canvasElement.querySelector("del bdi")).toHaveTextContent(
      "\\[U+200E]",
    );
    await expect(canvasElement.querySelector("ins bdi")).toHaveTextContent(
      "[U+200E][U+2800]",
    );
  },
};

export const InvisibleProse: Story = {
  ...reviewBody(
    reviewTextExamples.instruction,
    `${reviewTextExamples.instruction}\u200E`,
  ),
  play: async ({ canvasElement }) => {
    await expect(canvasElement.querySelector("ins")).toHaveTextContent(
      "[U+200E]",
    );
  },
};

export const ChangedFence: Story = {
  ...reviewBody(reviewTextExamples.codeBefore, reviewTextExamples.codeAfter),
  play: async ({ canvas }) => {
    const source = canvas.getByRole("region", { name: "Markdown source" });
    await expect(source).toHaveTextContent("keep backups");
    await expect(source).toHaveTextContent("[U+200E]");
  },
};

export const AddedFence: Story = {
  ...reviewBody("", reviewTextExamples.codeBefore),
  play: async ({ canvas }) => {
    await expect(
      canvas.getByRole("region", { name: "Markdown source" }),
    ).toHaveTextContent("python");
  },
};

export const TableSpacing: Story = {
  ...reviewBody(reviewTextExamples.table, reviewTextExamples.paddedTable),
  play: async ({ canvas }) => {
    const source = canvas.getByRole("region", { name: "Markdown source" });
    await expect(source.querySelector("ins")).toBeVisible();
    await expect(canvas.queryByRole("table")).toBeNull();
  },
};

export const EscapedPipeTable: Story = {
  ...reviewBody(
    reviewTextExamples.escapedPipe,
    reviewTextExamples.escapedPipe.replace("Combine", "Join"),
  ),
  play: async ({ canvas }) => {
    await expect(
      canvas.getByRole("region", { name: "Markdown source" }),
    ).toHaveTextContent("a \\| b");
    await expect(canvas.queryByRole("table")).toBeNull();
  },
};

export const HiddenJoiner: Story = {
  ...reviewBody(
    `${reviewTextExamples.joined}\n\npaypal`,
    `${reviewTextExamples.joined}\n\n${reviewTextExamples.joiner}`,
  ),
  play: async ({ canvas, canvasElement }) => {
    await expect(canvasElement.querySelector("ins")).toHaveTextContent(
      "pay[U+200C]pal",
    );
    await expect(canvas.getByText(/💻/u, { selector: "p" }).textContent).toBe(
      reviewTextExamples.joined,
    );
  },
};

export const HiddenInEmphasis: Story = {
  ...reviewBody(
    reviewTextExamples.instruction,
    `${reviewTextExamples.instruction} ${reviewTextExamples.hiddenInBold}`,
  ),
  play: async ({ canvasElement }) => {
    await expect(canvasElement.querySelector("ins")).toHaveTextContent(
      "**[U+00AD]**",
    );
  },
};

export const AdjacentHiddenEmphasis: Story = {
  ...reviewBody(
    reviewTextExamples.instruction,
    `${reviewTextExamples.instruction} ${reviewTextExamples.hiddenInBoldPairs}`,
  ),
  play: async ({ canvasElement }) => {
    await expect(canvasElement.querySelector("ins")).toHaveTextContent(
      "**_[U+2800]_****_[U+2800]_**",
    );
  },
};

// Measured, since only the drawn boxes show which piece stands first.
async function expectWrittenOrder(root: Element) {
  const boxes = new Map<string, DOMRect>();
  const texts = document.createTreeWalker(root, NodeFilter.SHOW_TEXT);
  for (let node = texts.nextNode(); node; node = texts.nextNode()) {
    for (const letter of "אב") {
      const at = node.textContent?.indexOf(letter) ?? -1;
      if (at < 0 || boxes.has(letter)) continue;
      const range = document.createRange();
      range.setStart(node, at);
      range.setEnd(node, at + 1);
      boxes.set(letter, range.getBoundingClientRect());
    }
  }
  const first = boxes.get("א");
  const second = boxes.get("ב");
  await expect(first?.top).toBe(second?.top);
  await expect(first?.left).toBeLessThan(second?.left ?? 0);
}

const sourceOrder = (before: string, after: string): Story => ({
  ...reviewBody(`<!-- links -->\n${before}`, `<!-- links -->\n${after}`),
  play: ({ canvasElement }) => expectWrittenOrder(canvasElement),
});

export const SourceDestinationOrder = sourceOrder(
  "[Guide]",
  "[Guide](entry:Help Desk/א/ב)",
);

export const SourceReferenceOrder = sourceOrder(
  "[Guide]",
  "[Guide]: entry:Help Desk/א/ב",
);

export const SourceBareAddressOrder = sourceOrder(
  "See",
  "See HTTPS://example.org/א/ב",
);

export const SourceChangedMarkOrder = sourceOrder("א/ב", "א.ב");

export const SourceTable: Story = {
  ...reviewBody("", reviewTextExamples.sourceTable),
  play: async ({ canvasElement }) => {
    const cells = Array.from(canvasElement.querySelectorAll("ins bdi"));
    const linked = cells.find((cell) => cell.textContent.includes("Guide"));
    await expectWrittenOrder(linked ?? canvasElement);
    const [first, second] = cells;
    await expect(first?.getBoundingClientRect().left).toBeLessThan(
      second?.getBoundingClientRect().left ?? 0,
    );
  },
};

export const RightToLeftSource: Story = {
  ...reviewBody("", reviewTextExamples.reference),
  globals: { direction: "rtl" },
  play: async ({ canvas }) => {
    const source = canvas.getByRole("region", { name: "Markdown source" });
    await expect(getComputedStyle(source).direction).toBe("ltr");
    await expect(source.querySelector("ins")).toHaveTextContent(
      reviewAddresses.reference,
    );
    // The marks that hold the order are drawn, so a copy leaves them out.
    getSelection()?.selectAllChildren(source);
    await expect(String(getSelection())).not.toContain("\u200e");
    getSelection()?.removeAllRanges();
  },
};

export const TableCodeSpacing: Story = {
  ...reviewBody(
    "| Command | Flag |\n|---|---|\n| `A B` | x |",
    "| Command | Flag |\n|---|---|\n| `A  B` | y |",
  ),
  play: async ({ canvasElement }) => {
    const width = (selector: string) =>
      canvasElement.querySelector(selector)?.getBoundingClientRect().width ?? 0;
    await expect(width("ins code")).toBeGreaterThan(width("del code"));
  },
};

export const WideTable: Story = {
  ...reviewBody(wideTable.before, wideTable.after),
  play: async ({ canvas, canvasElement }) => {
    const last = canvas.getAllByRole("cell").at(-1);
    await expect(last && getComputedStyle(last).display).toBe("block");
    await expect(last?.querySelector("ins")).toHaveTextContent(
      wideTable.approval,
    );
    await expectFits(
      canvasElement.querySelector("[data-prose]") ?? canvasElement,
    );
  },
};

export const LongValuePhone: Story = {
  ...reviewBody("", reviewTextExamples.order),
  globals: Phone.globals,
  play: async ({ canvas, canvasElement }) => {
    await expect(canvas.getByText(reviewTextExamples.order)).toBeVisible();
    await expectFits(
      canvasElement.querySelector("[data-prose]") ?? canvasElement,
    );
  },
};
