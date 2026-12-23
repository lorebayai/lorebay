import type { Meta, StoryObj } from "@storybook/react-vite";
import { Button } from "../../primitives/button";
import { SidePanel, SidePanelActions } from "./side-panel";
import { PanelExample, PinnedExample } from "./side-panel.examples";

const meta = {
  title: "Patterns/SidePanel",
  component: PanelExample,
  tags: ["autodocs"],
  parameters: { layout: "fullscreen" },
} satisfies Meta<typeof PanelExample>;

export default meta;
type Story = StoryObj<typeof meta>;

export const Push: Story = {};
export const WorstCase: Story = { args: { initial: "worst" } };
export const Loading: Story = { args: { initial: "loading" } };
export const Back: Story = { tags: ["rtl"], args: { initial: "back" } };
export const Expanded: Story = { args: { initial: "expanded" } };
export const PhoneList: Story = {
  args: { initial: "back" },
  globals: { viewport: { value: "phone", isRotated: false } },
};
export const PhoneDetail: Story = {
  tags: ["rtl"],
  globals: { viewport: { value: "phone", isRotated: false } },
};
export const Pinned: Story = { render: () => <PinnedExample /> };
export const PinnedPhone: Story = {
  ...Pinned,
  globals: { viewport: { value: "phone", isRotated: false } },
};
export const Overlay: Story = { args: { variant: "overlay" } };
export const Footer: Story = { args: { footer: true } };
export const OverlayFooter: Story = {
  args: { variant: "overlay", footer: true },
};
export const PhoneFooter: Story = {
  args: { footer: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const OverlayStepActions: Story = {
  render: () => (
    <SidePanel
      variant="overlay"
      open
      onOpenChange={() => undefined}
      label="Answer Harbor"
    >
      <p>Refund order #4821 in full? The customer returned both items.</p>
      <SidePanelActions
        other={<Button size="page-action">Cancel</Button>}
        main={
          <Button size="page-action" variant="primary">
            Send answer
          </Button>
        }
      />
    </SidePanel>
  ),
};

export const PhoneStepActions: Story = {
  ...OverlayStepActions,
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const PhoneInlineStepActions: Story = {
  globals: { viewport: { value: "phone", isRotated: false } },
  render: () => (
    <SidePanel
      variant="overlay"
      open
      onOpenChange={() => undefined}
      label="Review change"
    >
      <p>
        Keep replies to three bullets, numbers first. Quote prices in euros,
        without cents.
      </p>
      <p>
        This suggestion replaces the current text for every tool that posts only
        to you in this space.
      </p>
      <SidePanelActions
        onPhone="inline"
        other={<Button size="page-action">Decline</Button>}
        main={
          <Button size="page-action" variant="primary">
            Approve
          </Button>
        }
      />
    </SidePanel>
  ),
};

export const RecordDrawer: Story = {
  tags: ["rtl"],
  args: { variant: "record", footer: true },
};

export const RecordDrawerOnPhone: Story = {
  ...RecordDrawer,
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const RecordDrawerOnLandscapePhone: Story = {
  ...RecordDrawer,
  globals: { viewport: { value: "phone", isRotated: true } },
};

export const RecordDrawerWithPhoneActions: Story = {
  args: { variant: "record", footer: true, recordTools: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const RecordBesideList: Story = {
  args: { variant: "record", keepList: true, footer: true },
};

export const LongRecordBesideList: Story = {
  args: { variant: "record", keepList: true, initial: "worst", footer: true },
};

export const RecordWithHeader: Story = {
  args: { variant: "record", keepList: true, footer: true, customHeader: true },
};

export const LongRecordHeaderOnPhone: Story = {
  args: {
    variant: "record",
    initial: "worst",
    footer: true,
    customHeader: true,
  },
  globals: { viewport: { value: "phone", isRotated: false } },
};
