import type { Meta, StoryObj } from "@storybook/react-vite";
import { HardDrive } from "lucide-react";
import { Figure } from "../../../patterns/figure";
import { FigureTray } from "../../../patterns/figure/figure-tray-story";
import { world } from "../../story-data/world";
import { StorageBar, type StorageBarProps } from "./storage-bar";
import styles from "./storage-bar-stories.module.css";

function Sample({
  owner = world.org.name,
  ...props
}: StorageBarProps & { owner?: string }) {
  const name = `Storage in ${owner}`;

  return (
    <FigureTray title={`Storage · ${owner}`} icon={HardDrive}>
      <Figure name={name}>
        <StorageBar name={name} {...props} />
      </Figure>
    </FigureTray>
  );
}

const meta = {
  title: "Product/Files/StorageBar",
  component: StorageBar,
  args: { usedGb: world.storage.usedGb, limitGb: world.storage.limitGb },
  render: (args) => (
    <div className={styles.stage}>
      <Sample {...args} />
    </div>
  ),
} satisfies Meta<typeof StorageBar>;

export default meta;
type Story = StoryObj<typeof meta>;

export const UnderTheLimit: Story = {
  args: { parts: world.storage.parts, updated: "2 min" },
};

export const OpenBreakdownOnPhone: Story = {
  ...UnderTheLimit,
  globals: { viewport: { value: "phone", isRotated: false } },
  play: async ({ canvas, userEvent }) => {
    if (!window.matchMedia("(pointer: coarse)").matches) return;
    const [group] = await canvas.findAllByRole("button", {
      name: /^Show details for /,
    });
    if (group) await userEvent.click(group);
  },
};

export const AtEightyPercent: Story = {
  args: { usedGb: 412, updated: "2 min" },
};

export const PastTheLimit: Story = {
  args: {
    usedGb: 523.4,
    parts: world.storage.parts.map((part, index) => ({
      ...part,
      gb: [300, 136.4, 45, 42][index] ?? 0,
    })),
    updated: "2 min",
  },
};

export const JustPastTheLimit: Story = { args: { usedGb: 500.04 } };

export const UnderOnePercent: Story = { args: { usedGb: 0.42 } };

export const LargeAmounts: Story = {
  args: { usedGb: 99_812.4, limitGb: 100_000 },
};

export const NoLimit: Story = { args: { limitGb: undefined } };

export const NoLimitWithParts: Story = {
  args: {
    usedGb: 185,
    limitGb: undefined,
    parts: world.storage.parts.filter(({ id }) => id !== "other"),
  },
};

export const NothingStored: Story = {
  args: { usedGb: 0 },
};

export const NothingStoredWithNoLimit: Story = {
  args: { usedGb: 0, limitGb: undefined },
};

export const Stale: Story = {
  args: { stale: true, updated: "2 h" },
};

export const LongNamesOnPhone: Story = {
  args: {
    parts: world.storage.longNameParts,
  },
  globals: { viewport: { value: "phone", isRotated: false } },
  render: (args) => (
    <div className={styles.stage} data-phone>
      <Sample {...args} owner={world.worstCase.org.name} />
    </div>
  ),
};
