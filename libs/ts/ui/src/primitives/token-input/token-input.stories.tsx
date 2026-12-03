import type { Meta, StoryObj } from "@storybook/react-vite";
import { useState } from "react";
import { TokenInput, type TokenInputValue } from "./index";
import {
  acceptedDraft,
  draftStart,
  KeyboardHelp,
  MentionComposer,
  phoneGlobals,
  typeMention,
  worstPerson,
  worstSpace,
  type MentionPerson,
} from "./token-input.examples";
import styles from "./token-input.stories.module.css";

const meta = {
  title: "Primitives/TokenInput",
  component: TokenInput,
  tags: ["autodocs"],
} satisfies Meta<typeof TokenInput>;
export default meta;
type Story = StoryObj<typeof meta>;

const people: MentionPerson[] = [
  { value: "miles", label: "Miles Carter" },
  { value: "dana", label: "Dana Brooks" },
  { value: "priya", label: "Priya Nair" },
  { value: "alex", label: "Alex Novak" },
  {
    value: "remy",
    label: "Remy Vale",
    disabled: true,
    detail: "Joins when she accepts",
  },
];

const exclusions = [
  {
    name: "Harbor",
    content: (
      <span>
        <b>Harbor</b> is an agent. Comments never go to agents.
      </span>
    ),
  },
];

function Example({
  phone = false,
  worst = false,
  disabled = false,
  defaultValue,
}: {
  phone?: boolean;
  worst?: boolean;
  disabled?: boolean;
  defaultValue?: TokenInputValue;
}) {
  const [posts, setPosts] = useState<string[]>([]);
  const space = worst ? worstSpace : "Customer research";
  const members = worst
    ? [{ value: "miles", label: worstPerson }, ...people.slice(1)]
    : people;
  return (
    <main className={phone ? styles.phoneStage : styles.stage}>
      <section className={styles.standIn} aria-label="Refund policy">
        <header className={styles.entry}>
          <h1 className={styles.heading}>Refund policy</h1>
          <p>
            Harbor asks before any refund over $500, and waits for Dana or Miles
            to answer.
          </p>
          <small>Knowledge · {space} · by Harbor · 2 h</small>
        </header>
        <p>Does the $500 cap cover partial refunds too?</p>
        <p>Yes, any refund over $500 needs one of us.</p>
        {posts.map((text, index) => (
          <p className={styles.threadStandIn} key={index}>
            {text}
          </p>
        ))}
        <div className={phone ? styles.standInPhone : undefined}>
          <MentionComposer
            people={members}
            exclusions={exclusions}
            space={space}
            phone={phone}
            disabled={disabled}
            defaultValue={defaultValue}
            onSend={(text) => {
              setPosts((current) => [...current, text]);
            }}
          />
        </div>
      </section>
      {!phone && <KeyboardHelp />}
    </main>
  );
}

export const Empty: Story = { render: () => <Example /> };
export const Mention: Story = {
  render: () => <Example />,
  play: typeMention("", draftStart),
};
export const Filtered: Story = {
  render: () => <Example />,
  play: typeMention("da", draftStart),
};
export const Agent: Story = {
  render: () => <Example />,
  play: typeMention("harb"),
};
export const NoMatches: Story = {
  render: () => <Example />,
  play: typeMention("zed"),
};
export const Pill: Story = {
  render: () => <Example defaultValue={acceptedDraft} />,
};
export const Disabled: Story = {
  render: () => <Example defaultValue={acceptedDraft} disabled />,
};
export const WorstCase: Story = {
  render: () => <Example worst />,
  play: typeMention("", draftStart),
};
export const OpenOnPhone: Story = {
  globals: phoneGlobals,
  render: () => <Example phone />,
  play: typeMention("", draftStart),
};
