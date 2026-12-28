import type { Meta, StoryObj } from "@storybook/react-vite";
import { expect } from "storybook/test";
import { Card } from "../../primitives/card";
import { MarkdownView } from ".";
import {
  partnerRefunds,
  refundEntries,
  refundPolicy,
  unclosedLinkAddress,
} from "./markdown-view.examples";
import styles from "./markdown-view-stories.module.css";

const meta = {
  title: "Patterns/MarkdownView",
  component: MarkdownView,
  args: { markdown: refundPolicy, entries: refundEntries, headingLevel: 1 },
} satisfies Meta<typeof MarkdownView>;

export default meta;
type Story = StoryObj<typeof meta>;

export const ReadingColumn = {} satisfies Story;

export const FoldedCard = {
  args: { variant: "card" },
  render: (args) => (
    <Card className={styles.panel}>
      <MarkdownView {...args} />
    </Card>
  ),
} satisfies Story;

export const ShortCard = {
  ...FoldedCard,
  args: {
    variant: "card",
    markdown: "Count the whole order, shipping included.",
  },
} satisfies Story;

export const UnclosedParenthesis: Story = {
  args: { markdown: `[Refund handbook](${unclosedLinkAddress})` },
  play: async ({ canvas }) => {
    await expect(
      canvas.getByRole("link", { name: /Refund handbook/u }),
    ).toHaveAttribute("href", unclosedLinkAddress);
  },
};

export const LinkAgainstAddress: Story = {
  args: {
    markdown: [
      "https://docs.example/start[Guide](https://help.example/pay)",
      "https://docs.example/start [Guide](https://help.example/pay)",
      "HTTPS://docs.example/start",
      "https://docs.example/search?q=items[0]()",
      "https://docs.example/search?q=items[0](x)",
    ].join("\n\n"),
  },
  play: async ({ canvasElement }) => {
    const drawn = Array.from(canvasElement.querySelectorAll("p"), (line) =>
      Array.from(line.querySelectorAll("a"), (a) => a.getAttribute("href")),
    );
    const both = ["https://docs.example/start", "https://help.example/pay"];
    await expect(drawn).toEqual([
      both,
      both,
      ["https://docs.example/start"],
      ["https://docs.example/search?q=items[0]()"],
      ["https://docs.example/search?q=items[0](x)"],
    ]);
  },
};

export const HiddenInEmphasis: Story = {
  args: { variant: "review", markdown: "**\u00AD**" },
  play: async ({ canvas }) => {
    await expect(canvas.getByText("**[U+00AD]**")).toBeVisible();
  },
};

export const TrailingLiteralCode: Story = {
  args: { variant: "review", markdown: "See https://example.org/א/[U+200E]" },
  play: async ({ canvasElement }) => {
    await expect(
      canvasElement.querySelector('bdi[dir="ltr"]')?.textContent,
    ).toBe("https://example.org/א/\\[U+200E");
  },
};

export const LinkAfterUppercaseText: Story = {
  args: {
    variant: "review",
    markdown: "HTTPS://example.org[1](entry:Help Desk/א/ב)",
  },
  play: async ({ canvasElement }) => {
    const addresses = canvasElement.querySelectorAll('bdi[dir="ltr"]');
    await expect(Array.from(addresses, (node) => node.textContent)).toEqual([
      "HTTPS://example.org",
      "entry:Help[U+0020]Desk/א/ב",
    ]);
  },
};

export const CompactPreview = {
  args: { variant: "compact" },
} satisfies Story;

export const WorstCaseOnPhone = {
  args: { markdown: partnerRefunds },
  globals: { viewport: { value: "phone", isRotated: false } },
} satisfies Story;

export const MarkdownSyntax = {
  args: {
    headingLevel: 1,
    markdown: `# Returns window

We handle refunds **in full** or *in part*. Keep the \`order-note\` with each refund.

1. Check the [returns terms](https://example.com/returns).
2. Open [Refund caps](entry:refund-caps).
3. Review [Partner refunds](entry:partner-refunds).`,
  },
} satisfies Story;

const mixedDocument = `## مراجعة سياسة الاسترداد

راجعت ليلى الطلب #4821 وأعادت $640 إلى العميل. ما زالت موافقة واحدة مطلوبة.

Dana approved the $640 refund for #4821.

- راجع المهمة T-41.
- Check the returns terms.

A list that opens in English:

1. Open the refund policy.
2. راجع المبلغ مع الفريق.

> نحتاج إلى مراجعة المبلغ مع الفريق قبل الموافقة.

| الطلب | المبلغ |
| --- | --- |
| #4821 | $640 |

\`\`\`
refund --order 4821 --amount 640
\`\`\``;

export const RightToLeft = {
  tags: ["rtl"],
  args: { markdown: mixedDocument },
} satisfies Story;

export const RightToLeftPhone = {
  ...RightToLeft,
  tags: ["rtl"],
  globals: { viewport: { value: "phone", isRotated: false } },
} satisfies Story;
