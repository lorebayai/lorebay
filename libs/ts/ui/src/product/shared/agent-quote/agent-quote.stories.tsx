import type { Meta, StoryObj } from "@storybook/react-vite";
import { Check } from "lucide-react";
import { Card } from "../../../primitives/card";
import { Tray, TrayHeader } from "../../../primitives/tray";
import { storyDecision } from "../../story-data/decision-examples";
import { EnlargedText } from "../../story-data/enlarged-text";
import { rightToLeft } from "../../story-data/right-to-left";
import { PhoneStoryShell } from "../../story-data/phone-story-shell";
import { agent, world } from "../../story-data/world";
import { AgentQuote, type AgentQuoteProps } from "./agent-quote";
import styles from "./agent-quote-stories.module.css";

function fixture<T>(value: T | undefined): T {
  if (value === undefined)
    throw new Error(
      "An agent quote needs the speaker and the work it came from.",
    );
  return value;
}

const quill = fixture(agent("quill"));
const harbor = fixture(agent("harbor"));
const refunds = fixture(world.tasks.find(({ key }) => key === "T-41"));
const refundQuestion = fixture(world.requests.find(({ id }) => id === "r2"));
const tones = { 1: "tint-1", 2: "tint-2", 3: "tint-3" } as const;
const short = {
  agent: { name: quill.name, tone: tones[quill.tint] },
  label: "Quill's rationale",
  text: "Two coupons belong to the merged rule, so they stay.",
} as const satisfies AgentQuoteProps;
const summary = {
  agent: { name: harbor.name, tone: tones[harbor.tint] },
  label: "Harbor's summary",
  text: "I matched 18 of the 24 orders against the store export and found six over the $500 cap, including #4821 at $640. I stopped there because refunds over the cap need a person to decide, and the policy does not say whether a partial refund counts. I would rather ask once than guess on six customers.",
} as const satisfies AgentQuoteProps;
const worst = {
  agent: { name: "Reconciliation helper for EMEA" },
  label: "Summary for the whole month's close",
  text: "Überweisung an Müller GmbH, 請求書の確認: $1,240,000.00 wartet auf Freigabe, und 99+ Posten warten darauf, dass jemand die Summe bestätigt, bevor ich weitermache mit der Abstimmung der Konten.",
} as const satisfies AgentQuoteProps;

const meta = {
  title: "Product/Shared/AgentQuote",
  component: AgentQuote,
  args: short,
  render: (args, { name }) => (
    <Card size="tight" className={styles.sheet}>
      <div className={styles.sample}>
        <p>{name}</p>
        <AgentQuote {...args} />
      </div>
    </Card>
  ),
} satisfies Meta<typeof AgentQuote>;

export default meta;
type Story = StoryObj<typeof meta>;

export const Short: Story = {};
export const Cut: Story = {
  name: "300 characters, cut at 80",
  args: summary,
};
export const Expanded: Story = {
  args: { ...summary, defaultExpanded: true },
};
export const Relayed: Story = {
  name: "A chat reply, relayed",
  args: {
    agent: { name: "Lark" },
    label: "Your reply in Claude",
    text: "Yes, go ahead and move it to Dec 4.",
  },
};
export const WorstCase: Story = { name: "Worst case", args: worst };
export const NoWords: Story = {
  name: "No words",
  args: { label: undefined, text: "" },
};
export const Reason: Story = {
  args: {
    agent: { name: harbor.name, tone: tones[harbor.tint] },
    label: "says why",
    text: refundQuestion.why,
    variant: "reason",
  },
};
export const Inline: Story = {
  render: () => (
    <Card size="tight" className={styles.sheet}>
      <div className={styles.rows}>
        <AgentQuote variant="inline" agent={short.agent} text={short.text} />
        <AgentQuote
          variant="inline"
          agent={summary.agent}
          text={summary.text}
        />
        <AgentQuote
          variant="inline"
          agent={worst.agent}
          text="Überweisung an Müller GmbH, 請求書の確認: $1,240,000.00 wartet auf Freigabe, und 99+ Posten warten darauf, dass jemand die Summe bestätigt."
        />
      </div>
    </Card>
  ),
};
export const OnPhone: Story = {
  globals: { viewport: { value: "phone", isRotated: false } },
  render: () => (
    <PhoneStoryShell space="research" section="Tasks">
      <Tray>
        <TrayHeader
          icon={Check}
          heading={
            <h2>
              {refunds.key} {refunds.title}
            </h2>
          }
        />
        <Card size="tight">
          <div className={styles.sample}>
            <p>300 characters, cut at 80</p>
            <AgentQuote {...summary} />
          </div>
        </Card>
      </Tray>
    </PhoneStoryShell>
  ),
};

export const Display: Story = {
  tags: ["rtl"],
  render: () => (
    <AgentQuote
      variant="display"
      text={storyDecision.recorded.quote}
      attribution={storyDecision.recorded.attribution}
    />
  ),
};
export const DisplayEnlargedPhone: Story = {
  tags: ["rtl"],
  globals: { viewport: { value: "phone", isRotated: false } },
  render: () => (
    <EnlargedText>
      <AgentQuote
        variant="display"
        text={refundQuestion.why ?? ""}
        agent={summary.agent}
      />
    </EnlargedText>
  ),
};
export const DisplayArabicPhone: Story = {
  globals: { direction: "rtl", viewport: { value: "phone", isRotated: false } },
  render: () => (
    <AgentQuote
      variant="display"
      lang="ar"
      text={rightToLeft.quotes[0] ?? ""}
    />
  ),
};
