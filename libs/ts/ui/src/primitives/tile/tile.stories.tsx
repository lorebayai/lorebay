import type { Meta, StoryObj } from "@storybook/react-vite";
import { Wrench } from "lucide-react";
import { brokenStoryLogo, storyLogos } from "./story-logos";
import { Tile } from "./tile";
import styles from "./tile.stories.module.css";

const meta = {
  title: "Primitives/Tile",
  component: Tile,
  tags: ["autodocs"],
  args: { letter: "S", tone: "tint-2", label: "Scout" },
} satisfies Meta<typeof Tile>;
export default meta;
type Story = StoryObj<typeof meta>;

export const Tones: Story = {
  render: () => (
    <div className={styles.row}>
      <Tile letter="S" tone="tint-2" label="Scout" />
      <Tile letter="H" tone="tint-3" label="Harbor" />
      <Tile letter="Q" size="sm" label="Quill" />
      <Tile letter="R" tone="inverse" variant="label" label="Rowanfield" />
      <Tile icon={Wrench} variant="label" label="Customer research" />
    </div>
  ),
};

export const Sizes: Story = {
  render: (args) => (
    <div className={styles.row}>
      <Tile {...args} size="xs" />
      <Tile {...args} size="sm" />
      <Tile {...args} size="md" />
      <Tile {...args} size="phone" />
      <Tile {...args} size="lg" />
    </div>
  ),
};

export const OnAPhone: Story = {
  globals: { viewport: { value: "phone", isRotated: false } },
  render: () => (
    <div className={styles.row}>
      <span className={styles.identity}>
        <Tile letter="R" tone="inverse" variant="label" size="phone" />
        Rowanfield
      </span>
      <span className={styles.identity}>
        <Tile icon={Wrench} variant="label" size="phone" />
        Ops &amp; support
      </span>
    </div>
  ),
};

export const LongName: Story = {
  render: () => (
    <span className={styles.identity}>
      <Tile letter="M" tone="inverse" variant="label" />
      <span>Müller GmbH · International Finance and Vendor Operations</span>
    </span>
  ),
};

const imageSizes = ["sm", "md", "phone", "lg"] as const;

export const WithImage: Story = {
  render: () => (
    <div className={styles.grid}>
      {Object.entries(storyLogos).map(([fixture, src]) => (
        <div key={fixture} className={styles.row}>
          {imageSizes.map((size) => (
            <Tile
              key={size}
              image={{ src, fallbackLetter: "R" }}
              tone="inverse"
              variant="label"
              size={size}
              label={`Rowanfield, ${fixture} logo`}
            />
          ))}
        </div>
      ))}
    </div>
  ),
};

export const ImageFails: Story = {
  render: () => (
    <div className={styles.row}>
      {imageSizes.map((size) => (
        <Tile
          key={size}
          image={{ src: brokenStoryLogo, fallbackLetter: "R" }}
          tone="inverse"
          variant="label"
          size={size}
          label="Rowanfield"
        />
      ))}
    </div>
  ),
};
