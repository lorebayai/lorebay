import type { Meta, StoryObj } from "@storybook/react-vite";
import { Tile } from "../tile";
import { CopyButton } from "./copy-button";
import {
  ExampleAgentRow,
  InlineCopyExample,
  PromptCopyExample,
} from "./copy-button.examples";

const meta = {
  title: "Primitives/CopyButton",
  component: CopyButton,
  tags: ["autodocs"],
  args: { text: "ops-7KX2-QM" },
  render: () => <InlineCopyExample />,
} satisfies Meta<typeof CopyButton>;
export default meta;
type Story = StoryObj<typeof meta>;

function ExampleRows() {
  return (
    <>
      <ExampleAgentRow
        tile={<Tile letter="H" size="md" tone="tint-3" />}
        identity="Harbor"
        sponsor="Run by you"
        status="Working"
      />
      <ExampleAgentRow
        tile={<Tile letter="T" size="md" tone="tint-3" />}
        identity="Tide"
        sponsor="Run by you"
        status="Quiet for 6 h"
      />
    </>
  );
}

export const ConfirmsInPlace: Story = {};
export const Copied: Story = {
  render: () => <InlineCopyExample state="copied" />,
};
export const CouldNotCopy: Story = {
  render: () => <InlineCopyExample state="failed" />,
};
export const Disabled: Story = { render: () => <InlineCopyExample disabled /> };
export const WorstCase: Story = { render: () => <InlineCopyExample worst /> };
export const WithAToast: Story = {
  render: () => (
    <PromptCopyExample>
      <ExampleRows />
    </PromptCopyExample>
  ),
};
export const OnPhone: Story = {
  globals: { viewport: { value: "phone", isRotated: false } },
  render: () => (
    <PromptCopyExample phone specimen="copied">
      <ExampleRows />
    </PromptCopyExample>
  ),
};

export const TextOnly: Story = {
  render: () => (
    <CopyButton text="ops-7KX2-QM" hideIcon label="Copy the join prompt" />
  ),
};
