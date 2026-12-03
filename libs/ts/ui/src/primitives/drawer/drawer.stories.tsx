import type { Meta, StoryObj } from "@storybook/react-vite";
import { Button } from "../button";
import { DialogFooter } from "../dialog";
import {
  Drawer,
  DrawerTrigger,
  DrawerBackdrop,
  DrawerContent,
  DrawerHandle,
  DrawerTitle,
  DrawerDescription,
  DrawerClose,
} from "./drawer";
import styles from "./drawer.module.css";

const meta = {
  title: "Primitives/Drawer",
  component: Drawer,
  tags: ["autodocs"],
} satisfies Meta<typeof Drawer>;
export default meta;
type Story = StoryObj<typeof meta>;

export const Start: Story = {
  render: (args) => (
    <Drawer {...args}>
      <DrawerTrigger render={<Button />}>Rowanfield pages</DrawerTrigger>
      <DrawerBackdrop />
      <DrawerContent>
        <DrawerTitle>Rowanfield</DrawerTitle>
        <DrawerDescription>Pages ready for your review.</DrawerDescription>
        <div className={styles.scroll}>
          <p>Crew release checklist</p>
          <p>Incident review: dispatch outage</p>
          <p>Crew setup for dispatchers</p>
        </div>
        <DialogFooter>
          <DrawerClose render={<Button variant="primary" />}>
            Review Crew release checklist
          </DrawerClose>
        </DialogFooter>
        <DrawerClose />
      </DrawerContent>
    </Drawer>
  ),
};

export const Bottom: Story = {
  args: { side: "bottom" },
  render: (args) => (
    <Drawer {...args}>
      <DrawerTrigger render={<Button />}>Review request</DrawerTrigger>
      <DrawerBackdrop />
      <DrawerContent>
        <DrawerHandle aria-label="Resize review drawer" />
        <DrawerTitle>Crew release checklist</DrawerTitle>
        <DrawerDescription>
          Miles Carter requested changes on Crew release checklist. Elena Ortiz
          and Priya Ruiz are reviewing Incident review: dispatch outage and
          Onboarding for new teammates before the next Rowanfield deploy.
        </DrawerDescription>
        <DialogFooter>
          <DrawerClose render={<Button />}>Request changes</DrawerClose>
          <DrawerClose render={<Button variant="primary" />}>
            Approve page
          </DrawerClose>
        </DialogFooter>
        <DrawerClose />
      </DrawerContent>
    </Drawer>
  ),
};

export const End: Story = { ...Start, args: { side: "end" } };

export const OpenOnPhone: Story = {
  ...Bottom,
  args: { side: "bottom", defaultOpen: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Disabled: Story = {
  render: (args) => (
    <Drawer {...args}>
      <DrawerTrigger disabled render={<Button />}>
        Rowanfield pages
      </DrawerTrigger>
      <DrawerContent>
        <DrawerTitle>Rowanfield</DrawerTitle>
        <DrawerClose />
      </DrawerContent>
    </Drawer>
  ),
};
