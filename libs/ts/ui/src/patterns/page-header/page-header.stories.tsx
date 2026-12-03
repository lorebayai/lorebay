import type { Meta, StoryObj } from "@storybook/react-vite";
import { Button } from "../../primitives/button";
import { SlotPlaceholder } from "../../primitives/slot-placeholder";
import styles from "./page-header.module.css";
import { PageHeader } from "./page-header";
import { ListExample, RecordExample } from "./page-header.examples";

const meta = {
  title: "Patterns/PageHeader",
  component: PageHeader,
  tags: ["autodocs"],
  parameters: { layout: "fullscreen" },
  args: {
    className: styles.story,
    title: "Members",
    description: "People and agents in Rowanfield.",
  },
} satisfies Meta<typeof PageHeader>;

export default meta;
type Story = StoryObj<typeof meta>;

export const Record: Story = { render: () => <RecordExample /> };

export const Default: Story = {};

export const WithActions: Story = {
  args: {
    title: "Members",
    description: "Manage who has access to Rowanfield.",
    actions: <SlotPlaceholder name="membersHeader" />,
  },
};

export const TitleOnly: Story = {
  args: { title: "Pages", description: undefined },
};

export const LongContent: Story = {
  args: {
    title: "Email notifications for Elena Ortiz at Rowanfield",
    description:
      "Choose which updates reach you when teammates review, comment on or approve pages.",
    actions: (
      <>
        <Button variant="secondary">Reset preferences</Button>
        <Button variant="primary">Save preferences</Button>
      </>
    ),
  },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const LongNameOnPhone: Story = {
  args: {
    title: "Alexandria-Cassandra Montemayor-Worthington",
    description: "Обсуждение результатов исследования",
    actions: <Button variant="ghost">Agent options</Button>,
  },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const RecordWorstCase: Story = {
  render: () => <RecordExample state="worst" />,
};
export const RecordViewer: Story = {
  render: () => <RecordExample state="viewer" />,
};
export const RecordLoading: Story = {
  render: () => <RecordExample state="loading" />,
};
export const RecordMenu: Story = {
  render: () => <RecordExample open="popover" />,
};
export const RecordMenuOnPhone: Story = {
  globals: { viewport: { value: "phone", isRotated: false } },
  render: () => <RecordExample open="sheet" />,
};
export const List: Story = { render: () => <ListExample /> };
export const ListWithPreset: Story = {
  render: () => <ListExample initialPreset="failed" />,
};
export const ListWithCount: Story = {
  args: { variant: "list", title: "My agents", metadata: "5 agents" },
};
export const LongListCountOnPhone: Story = {
  args: {
    variant: "list",
    title: "International research · ملفات الإطلاق",
    metadata: "123,456 agents",
  },
  globals: { viewport: { value: "phone", isRotated: false } },
};
