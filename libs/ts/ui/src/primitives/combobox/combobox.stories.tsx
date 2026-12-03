import type { Meta, StoryObj } from "@storybook/react-vite";
import { fireEvent, within } from "storybook/test";
import { Combobox } from "./index";
import {
  filterOwner,
  openOwner,
  openStaged,
  opsCandidates,
  OwnerExample,
  ownerCandidates,
  phoneGlobals,
  StagedExample,
} from "./combobox.examples";
import styles from "./combobox.stories.module.css";

const meta = {
  title: "Primitives/Combobox",
  component: Combobox<string>,
  tags: ["autodocs"],
  decorators: [
    (Story) => (
      <main className={styles.stage}>
        <Story />
      </main>
    ),
  ],
} satisfies Meta<typeof Combobox<string>>;

export default meta;
type Story = StoryObj;

export const Owner: Story = { render: () => <OwnerExample />, play: openOwner };
export const OwnerClosed: Story = { render: () => <OwnerExample /> };
export const OwnerDisabled: Story = { render: () => <OwnerExample disabled /> };
export const OwnerFiltered: Story = {
  render: () => <OwnerExample />,
  play: ({ canvasElement }: { canvasElement: HTMLElement }) =>
    filterOwner(canvasElement, "m"),
};
export const OwnerNoMatch: Story = {
  render: () => <OwnerExample />,
  play: ({ canvasElement }: { canvasElement: HTMLElement }) =>
    filterOwner(canvasElement, "zed"),
};
export const OwnerWorst: Story = {
  render: () => <OwnerExample candidates={ownerCandidates(true)} />,
  play: openOwner,
};
export const Staged: Story = {
  render: () => <StagedExample />,
  play: openStaged,
};
export const StagedEmpty: Story = {
  render: () => <StagedExample selection={[]} />,
  play: openStaged,
};
export const StagedNoMatch: Story = {
  render: () => <StagedExample />,
  play: async ({ canvasElement }: { canvasElement: HTMLElement }) => {
    openStaged({ canvasElement });
    const input = await within(canvasElement).findByRole("combobox", {
      name: "Find people or agents",
    });
    await fireEvent.change(input, { target: { value: "zed" } });
  },
};
export const StagedWorst: Story = {
  render: () => <StagedExample candidates={opsCandidates(true)} />,
  play: openStaged,
};
export const OpenOnPhone: Story = {
  globals: phoneGlobals,
  render: () => <OwnerExample phone />,
  play: openOwner,
};
