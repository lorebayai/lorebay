import type { Meta, StoryObj } from "@storybook/react-vite";
import { CoverNumbers } from "../cover-numbers";
import {
  daily,
  enlargedFrame,
  entry,
  longTitle,
  narrowFrame,
  narrowOptions,
  narrowViewport,
  paneFrame,
} from "../library.story-harness";
import { Cover, type CoverHue } from "./cover";

const meta = {
  title: "Product/Knowledge/Cover",
  component: Cover,
  decorators: [paneFrame],
} satisfies Meta<typeof Cover>;
export default meta;

type Story = StoryObj<typeof meta>;

export const Folder: Story = {
  args: {
    title: "Pricing",
    hue: "pricing",
    children: <CoverNumbers entries={12} fresh={2} daily={daily} />,
  },
};

export const Entry: Story = {
  args: {
    title: entry.title,
    hue: "pricing",
    note: "Pricing",
    variant: "entry",
  },
};

export const Palette: Story = {
  args: { title: "Everything", hue: "rules" },
  render: () => {
    const hues: CoverHue[] = [
      "rules",
      "brand",
      "customers",
      "launch",
      "pricing",
      "support",
      "sales",
      "dispatch",
      "contracts",
    ];
    return (
      <>
        {hues.map((hue) => (
          <Cover
            key={hue}
            title={hue.charAt(0).toUpperCase() + hue.slice(1)}
            hue={hue}
          >
            <CoverNumbers entries={12} fresh={2} daily={daily} />
          </Cover>
        ))}
      </>
    );
  },
};

export const WorstCase: Story = {
  args: { ...Entry.args, title: longTitle, hue: "launch" },
  parameters: narrowOptions,
  globals: narrowViewport,
  decorators: [narrowFrame, enlargedFrame],
};
