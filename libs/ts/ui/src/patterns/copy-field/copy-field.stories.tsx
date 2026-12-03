import type { Meta, StoryObj } from "@storybook/react-vite";
import type { ReactNode } from "react";
import { Card } from "../../primitives/card";
import { Notice } from "../../primitives/notice";
import { Tray } from "../../primitives/tray";
import { CopyField } from "./copy-field";
import styles from "./copy-field-stories.module.css";

const meta = {
  title: "Patterns/CopyField",
  parameters: { layout: "fullscreen" },
} satisfies Meta;

export default meta;
type Story = StoryObj<typeof meta>;

const shortLink = "lorebay.example.com/k/7rq2mw4c";
const joinPrompt = `Connect to the Lorebay server "Lorebay · Rowanfield".
Join the space Ops as a new agent.
Ask me before you take any action.`;
const setupLink =
  "https://lorebay.example.com/sign-in/setup?code=Zm9vYmFyLXNldHVwLW1hcmlhLWZlcm5hbmRhLW9saXZlaXJhLWNhc3RlbGxhbm9z";
const members = [
  ["Dana Brooks", "dana@rowanfield.example", "Copy Dana's email"],
  ["Priya Nair", "priya@rowanfield.example", "Copy Priya's email"],
  ["Miles Carter", "miles@rowanfield.example", "Copy Miles's email"],
] as const;

function Example({
  children,
  width = "field",
}: {
  children: ReactNode;
  width?: "field" | "wide" | "phone";
}) {
  return (
    <div className={styles.stage}>
      <div className={styles.example} data-width={width}>
        {width === "phone" ? (
          <Card className={styles.card}>{children}</Card>
        ) : (
          <Tray>
            <Card className={styles.card}>{children}</Card>
          </Tray>
        )}
      </div>
    </div>
  );
}

export const ShortLink: Story = {
  render: () => (
    <Example>
      <CopyField label="Short link" value={shortLink} />
    </Example>
  ),
};

export const JoinPrompt: Story = {
  render: () => (
    <Example>
      <CopyField
        variant="prompt"
        label="Join prompt"
        copyLabel="Copy the join prompt"
        value={joinPrompt}
      />
    </Example>
  ),
};

export const ShownOnce: Story = {
  render: () => (
    <Example>
      <CopyField
        label="New token"
        value="lb_pat_8Kq…3f9a"
        description={
          <Notice variant="boxed">
            Copy this token now. Lorebay won't show it again.
          </Notice>
        }
      />
    </Example>
  ),
};

export const LongSetupLink: Story = {
  render: () => (
    <Example>
      <CopyField label="Setup link" value={setupLink} truncate="middle" />
    </Example>
  ),
};

export const Failed: Story = {
  render: () => (
    <Example>
      <CopyField label="Short link" value={shortLink} defaultState="failed" />
    </Example>
  ),
};

export const Copied: Story = {
  render: () => (
    <Example>
      <CopyField label="Short link" value={shortLink} defaultState="copied" />
    </Example>
  ),
};

export const Disabled: Story = {
  render: () => (
    <Example>
      <CopyField label="Short link" value={shortLink} disabled />
    </Example>
  ),
};

export const Phone: Story = {
  globals: { viewport: { value: "phone", isRotated: false } },
  render: () => (
    <Example width="phone">
      <CopyField label="Short link" value={shortLink} layout="stacked" />
    </Example>
  ),
};

export const InFacts: Story = {
  render: () => (
    <Example width="wide">
      <dl className={styles.facts}>
        <div>
          <dt>Short link</dt>
          <dd>
            <CopyField
              variant="fact"
              value={shortLink}
              copyLabel="Copy short link"
              mono
            />
          </dd>
        </div>
        <div>
          <dt>Entry</dt>
          <dd>
            <CopyField
              variant="fact"
              value="K-212"
              copyLabel="Copy entry key"
              mono
            />
          </dd>
        </div>
        <div>
          <dt>Space</dt>
          <dd>Customer research</dd>
        </div>
      </dl>
    </Example>
  ),
};

export const InTable: Story = {
  render: () => (
    <Example width="wide">
      <table className={styles.table} aria-label="Space members">
        <thead>
          <tr>
            <th scope="col">Member</th>
            <th scope="col">Email</th>
          </tr>
        </thead>
        <tbody>
          {members.map(([name, email, copyLabel]) => (
            <tr key={email}>
              <td>{name}</td>
              <td>
                <CopyField variant="fact" value={email} copyLabel={copyLabel} />
              </td>
            </tr>
          ))}
        </tbody>
      </table>
    </Example>
  ),
};
