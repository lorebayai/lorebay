import type { Meta, StoryObj } from "@storybook/react-vite";
import {
  enlargedFrame,
  LibraryDemo,
  longName,
  narrowFrame,
  narrowOptions,
  narrowViewport,
  sharedFrame,
} from "../library.story-harness";
import { PathBar, Spine } from "./spine";

const meta = {
  title: "Product/Knowledge/Spine",
  component: Spine,
  decorators: [sharedFrame],
} satisfies Meta<typeof Spine>;
export default meta;

type Story = StoryObj<typeof meta>;

const root = { id: "knowledge", name: "Knowledge", hue: "rules" } as const;
const folder = { id: "pricing", name: "Pricing", hue: "pricing" } as const;

export const Folded: Story = {
  args: { folder, depth: 2, onOpen: () => undefined },
  render: (args) => (
    <LibraryDemo
      render={(_, open) => (
        <Spine
          {...args}
          onOpen={() => {
            open(args.folder.name);
          }}
        />
      )}
    />
  ),
};

export const PhonePath: Story = {
  args: Folded.args,
  parameters: narrowOptions,
  globals: narrowViewport,
  decorators: [narrowFrame],
  render: () => (
    <LibraryDemo
      render={(_, open) => (
        <PathBar
          levels={[
            root,
            folder,
            { id: "regional", name: "Regional", hue: "sales" },
          ]}
          count={4}
          onStep={(depth) => {
            open([root, folder][depth]?.name ?? "");
          }}
        />
      )}
    />
  ),
};

export const WorstCase: Story = {
  ...PhonePath,
  decorators: [narrowFrame, enlargedFrame],
  render: () => (
    <LibraryDemo
      render={(_, open) => (
        <PathBar
          levels={[
            root,
            { ...folder, name: longName },
            { id: "regional", name: "Regional", hue: "sales" },
          ]}
          count={412}
          onStep={(depth) => {
            open(depth ? longName : root.name);
          }}
        />
      )}
    />
  ),
};
