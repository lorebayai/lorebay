"use client";

import type { Meta, StoryObj } from "@storybook/react-vite";
import { ArrowLeft } from "lucide-react";
import { Button } from "../../primitives/button";
import {
  Dialog,
  DialogBackdrop,
  DialogBody,
  DialogClose,
  DialogContent,
  DialogFooter,
  DialogHeader,
  DialogTitle,
  DialogTrigger,
} from "../../primitives/dialog";
import { releaseSteps } from "../../primitives/dialog/dialog.examples";
import { IconButton } from "../../primitives/icon-button";
import { world } from "../story-data/world";

const meta = {
  title: "Product/Compositions/Dialog",
  component: Dialog,
} satisfies Meta<typeof Dialog>;
export default meta;

type Story = StoryObj<typeof meta>;

function DividedExample({ phone, full }: { phone?: boolean; full?: boolean }) {
  const size = phone ? "touch" : "lg";
  return (
    <Dialog defaultOpen presentation={phone && !full ? "sheet" : "dialog"}>
      <DialogTrigger render={<Button />}>Open member details</DialogTrigger>
      <DialogBackdrop />
      <DialogContent layout={full ? "full" : "divided"} initialFocus="content">
        <DialogHeader leadingAction={full}>
          {full && (
            <DialogClose render={<IconButton icon={ArrowLeft} label="Back" />}>
              <ArrowLeft aria-hidden="true" />
            </DialogClose>
          )}
          <DialogTitle>
            {phone ? world.worstCase.longNonLatinName : world.me.name}
          </DialogTitle>
          {!full && <DialogClose />}
        </DialogHeader>
        <DialogBody>
          {releaseSteps.map((paragraph) => (
            <p key={paragraph}>{paragraph}</p>
          ))}
        </DialogBody>
        <DialogFooter align="start">
          <DialogClose render={<Button size={size} variant="primary" />}>
            Done
          </DialogClose>
          <DialogClose render={<Button size={size} variant="ghost" />}>
            Cancel
          </DialogClose>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}

export const Divided: Story = { render: () => <DividedExample /> };

export const DividedOnPhone: Story = {
  globals: { viewport: { value: "phone", isRotated: false } },
  render: () => <DividedExample phone />,
};

export const DividedFullPanel: Story = {
  ...DividedOnPhone,
  render: () => <DividedExample phone full />,
};
