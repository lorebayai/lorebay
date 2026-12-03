import type { Meta, StoryObj } from "@storybook/react-vite";
import { Card } from "../../primitives/card";
import { MarkdownView } from ".";
import {
  partnerRefunds,
  refundEntries,
  refundPolicy,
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
