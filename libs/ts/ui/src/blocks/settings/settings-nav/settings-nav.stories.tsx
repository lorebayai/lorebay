import type { Meta, StoryObj } from "@storybook/react-vite";
import { Puzzle } from "lucide-react";
import { useEffect, useState } from "react";
import { Tag } from "../../../primitives/tag";
import {
  Toast,
  ToastRegion,
  ToastTitle,
  createToaster,
} from "../../../primitives/toast";
import {
  SettingsNav,
  type SettingsNavExternal,
  type SettingsNavProps,
} from "./index";
import styles from "./settings-nav-stories.module.css";

const meta = {
  title: "Blocks/Settings/SettingsNav",
  component: SettingsNav,
  parameters: { layout: "padded" },
  tags: ["autodocs"],
} satisfies Meta<typeof SettingsNav>;

export default meta;
type Story = StoryObj;

type ColumnProps = Pick<
  SettingsNavProps,
  "account" | "sections" | "entries" | "externals"
> & {
  label: string;
  initialSection: string;
};

const serverEntry = {
  id: "server-entry",
  label: "‹settingsNavItems›",
  icon: Puzzle,
};
const personColumn = {
  label: "Settings",
  account: { kind: "person", name: "Elena Ortiz", initial: "E" },
  initialSection: "profile",
  sections: [
    "profile",
    "sign-in-and-security",
    "notifications",
    "appearance",
    "tokens",
    "webhooks",
  ],
  entries: [],
  externals: ["api-reference", "plugin-commands"],
} satisfies ColumnProps;
const namespaceColumn = {
  label: "Rowanfield settings",
  account: {
    kind: "namespace",
    name: "Rowanfield",
    initial: "R",
    caption: "You're an admin",
  },
  initialSection: "members",
  sections: ["members", "audit-log", "agents"],
} satisfies ColumnProps;
const personalColumn = {
  label: "Elena Ortiz's org settings",
  account: {
    kind: "namespace",
    name: "Elena Ortiz's org",
    initial: "E",
    caption: "Org",
  },
  initialSection: serverEntry.id,
  sections: [],
  entries: [serverEntry],
} satisfies ColumnProps;

const externalMessages: Record<SettingsNavExternal, string> = {
  "api-reference": "Opens the API reference.",
  "plugin-commands": "Opens the plugin's commands.",
};

function Column({
  label,
  account,
  initialSection,
  sections,
  entries,
  externals,
  onOpenExternal,
}: ColumnProps & Pick<SettingsNavProps, "onOpenExternal">) {
  const [current, setCurrent] = useState(initialSection);

  return (
    <div className={styles.column}>
      <p className={styles.caption}>{label}</p>
      <div className={styles.panel}>
        <SettingsNav
          account={account}
          sections={sections}
          entries={entries}
          externals={externals}
          current={current}
          onSelect={setCurrent}
          onOpenExternal={onOpenExternal}
          webhooksTag={
            sections.includes("webhooks") ? (
              <Tag className={styles.webhooksTag}>v2</Tag>
            ) : undefined
          }
        />
      </div>
    </div>
  );
}

function SidebarExample({ columns }: { columns: readonly ColumnProps[] }) {
  const [toaster] = useState(() => createToaster({ duration: 10_000 }));
  useEffect(
    () => () => {
      toaster.dismiss();
    },
    [toaster],
  );
  function openExternal(destination: SettingsNavExternal) {
    toaster(externalMessages[destination], { id: "settings-destination" });
  }

  return (
    <div className={styles.stage}>
      <div className={styles.columns}>
        {columns.map((column) => (
          <Column
            key={column.label}
            {...column}
            onOpenExternal={openExternal}
          />
        ))}
      </div>
      <ToastRegion
        align="center"
        className={styles.feedbackRegion}
        shortcut={null}
        maxVisible={1}
        toaster={toaster}
      >
        {() => (
          <Toast className={styles.feedback}>
            <ToastTitle className={styles.feedbackTitle} />
          </Toast>
        )}
      </ToastRegion>
    </div>
  );
}

export const Person: Story = {
  render: () => <SidebarExample columns={[personColumn]} />,
};

export const PersonWithServerEntries: Story = {
  render: () => (
    <SidebarExample columns={[{ ...personColumn, entries: [serverEntry] }]} />
  ),
};

export const Namespace: Story = {
  render: () => <SidebarExample columns={[namespaceColumn]} />,
};

export const NamespaceMember: Story = {
  render: () => (
    <SidebarExample
      columns={[
        {
          ...namespaceColumn,
          account: { ...namespaceColumn.account, caption: "You're a member" },
          sections: ["members"],
        },
      ]}
    />
  ),
};

export const PersonalNamespace: Story = {
  render: () => <SidebarExample columns={[personalColumn]} />,
};

export const LongNamesOnPhone: Story = {
  globals: { viewport: { value: "phone", isRotated: false } },
  render: () => (
    <SidebarExample
      columns={[
        {
          ...personColumn,
          account: {
            ...personColumn.account,
            name: "Aleksandra Wiśniewska-Kowalczyk",
            initial: "A",
          },
        },
        {
          ...namespaceColumn,
          account: {
            ...namespaceColumn.account,
            name: "Northwind Industries Holdings International",
            initial: "N",
          },
        },
        {
          ...personalColumn,
          account: {
            ...personalColumn.account,
            name: "Aleksandra Wiśniewska-Kowalczyk's org",
            initial: "A",
          },
        },
      ]}
    />
  ),
};
