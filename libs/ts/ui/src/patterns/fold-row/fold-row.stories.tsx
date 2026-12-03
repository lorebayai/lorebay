import type { Meta, StoryObj } from "@storybook/react-vite";
import { FileText } from "lucide-react";
import { Icon } from "../../icon";
import { Button } from "../../primitives/button";
import { Card } from "../../primitives/card";
import { Tray } from "../../primitives/tray";
import { FoldRow } from "./fold-row";
import styles from "./fold-row-stories.module.css";

const meta = {
  title: "Patterns/FoldRow",
  component: FoldRow,
  parameters: { layout: "padded", controls: { disable: true } },
} satisfies Meta<typeof FoldRow>;

export default meta;
type Story = StoryObj;

const files = ["orders-nov.csv", "store-export.csv", "cap-exceptions.md"];

function Files({ names }: { names: readonly string[] }) {
  return (
    <ul className={styles.items} role="list">
      {names.map((name) => (
        <li key={name}>
          <span className={styles.file}>
            <Icon icon={FileText} className={styles.fileIcon} />
            <span>{name}</span>
          </span>
        </li>
      ))}
    </ul>
  );
}

export const Inline: Story = {
  render: () => (
    <Tray>
      <Card size="tight" className={styles.stack}>
        <FoldRow label="3 supporting files">
          <Files names={files} />
        </FoldRow>
        <FoldRow label="3 supporting files" defaultOpen>
          <Files names={files} />
        </FoldRow>
        <FoldRow label="1 supporting file">
          <Files names={files.slice(0, 1)} />
        </FoldRow>
        <FoldRow label="0 supporting files" disabled />
        <p className={styles.empty}>No supporting files yet.</p>
      </Card>
    </Tray>
  ),
};

export const Header: Story = {
  render: () => (
    <Tray>
      <Card size="tight">
        <FoldRow
          variant="header"
          label={<strong>Supporting files</strong>}
          count={3}
          action={
            <Button size="sm" variant="secondary" render={<a href="/files" />}>
              Open files
            </Button>
          }
        >
          <ul className={styles.items} role="list">
            {files.map((name) => (
              <li key={name}>
                <a href={`/files/${name}`}>{name}</a>
              </li>
            ))}
          </ul>
        </FoldRow>
      </Card>
    </Tray>
  ),
};

export const Panel: Story = {
  render: () => (
    <Tray>
      <Card size="tight">
        <FoldRow
          variant="panel"
          label={<strong>Supporting files</strong>}
          count={3}
          defaultOpen
        >
          <div className={styles.panelItems}>
            <Files names={files} />
          </div>
        </FoldRow>
      </Card>
    </Tray>
  ),
};

export const WorstCaseOnPhone: Story = {
  globals: { viewport: { value: "phone", isRotated: false } },
  render: () => (
    <Tray>
      <Card size="tight">
        <FoldRow
          label="99+ supporting files for Überweisung an Müller GmbH, Rechnungsprüfung für November"
          defaultOpen
        >
          <Files
            names={[
              "Überweisung-an-Müller-GmbH-$1,240,000.00-請求書の確認.csv",
            ]}
          />
        </FoldRow>
      </Card>
    </Tray>
  ),
};
