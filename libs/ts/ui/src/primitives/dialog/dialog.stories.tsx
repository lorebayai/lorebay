"use client";

import type { Meta, StoryObj } from "@storybook/react-vite";
import { useState } from "react";
import { Button } from "../button";
import { Field, FieldLabel } from "../field";
import { Input } from "../input";
import {
  Dialog,
  DialogTrigger,
  DialogBackdrop,
  DialogBody,
  DialogContent,
  DialogHeader,
  DialogTitle,
  DialogDescription,
  DialogClose,
  DialogFooter,
  type DialogProps,
} from "./dialog";
import { releaseSteps } from "./dialog.examples";

const meta = {
  title: "Primitives/Dialog",
  component: Dialog,
  tags: ["autodocs"],
} satisfies Meta<typeof Dialog>;
export default meta;
type Story = StoryObj<typeof meta>;

export const Default: Story = {
  render: (args) => (
    <Dialog {...args}>
      <DialogTrigger render={<Button />}>Review request</DialogTrigger>
      <DialogBackdrop />
      <DialogContent initialFocus="[data-review-request-changes]">
        <DialogHeader>
          <DialogTitle>Crew release checklist</DialogTitle>
          <DialogDescription>
            Miles Carter requested changes on Crew release checklist.
          </DialogDescription>
        </DialogHeader>
        <DialogFooter>
          <DialogClose data-review-request-changes="" render={<Button />}>
            Request changes
          </DialogClose>
          <DialogClose render={<Button variant="primary" />}>
            Approve page
          </DialogClose>
        </DialogFooter>
        <DialogClose />
      </DialogContent>
    </Dialog>
  ),
};

function FormExample(args: DialogProps) {
  const [open, setOpen] = useState(false);
  return (
    <Dialog {...args} open={open} onOpenChange={setOpen}>
      <DialogTrigger render={<Button />}>Add a person</DialogTrigger>
      <DialogBackdrop />
      <DialogContent>
        <DialogHeader>
          <DialogTitle>Add a person</DialogTitle>
          <DialogDescription>
            Add a teammate to Rowanfield. They finish signing up from a setup
            link.
          </DialogDescription>
        </DialogHeader>
        <form
          id="add-person"
          onSubmit={(event) => {
            event.preventDefault();
            setOpen(false);
          }}
        >
          <Field>
            <FieldLabel>Email address</FieldLabel>
            <Input
              name="email"
              type="email"
              required
              defaultValue="priya@rowanfield.example"
            />
          </Field>
        </form>
        <DialogFooter>
          <DialogClose render={<Button />}>Cancel</DialogClose>
          <Button variant="primary" type="submit" form="add-person">
            Add a person
          </Button>
        </DialogFooter>
        <DialogClose />
      </DialogContent>
    </Dialog>
  );
}

export const WithForm: Story = { render: (args) => <FormExample {...args} /> };

/** A label wider than its half stacks the pair, main action first. */
export const LongActionLabel: Story = {
  args: { defaultOpen: true },
  tags: ["rtl"],
  render: (args) => (
    <Dialog {...args}>
      <DialogBackdrop />
      <DialogContent>
        <DialogHeader>
          <DialogTitle>Crew release checklist</DialogTitle>
          <DialogDescription>
            Miles Carter requested changes on Crew release checklist.
          </DialogDescription>
        </DialogHeader>
        <DialogFooter>
          <DialogClose render={<Button variant="ghost" />}>Not yet</DialogClose>
          <DialogClose render={<Button variant="primary" />}>
            Approve the page and tell the whole crew
          </DialogClose>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  ),
};

export const OneAction: Story = {
  args: { defaultOpen: true },
  tags: ["rtl"],
  render: (args) => (
    <Dialog {...args}>
      <DialogBackdrop />
      <DialogContent>
        <DialogHeader>
          <DialogTitle>Crew release checklist</DialogTitle>
          <DialogDescription>
            Priya Nair approved the page. The crew can use it now.
          </DialogDescription>
        </DialogHeader>
        <DialogFooter>
          <DialogClose render={<Button variant="primary" />}>Done</DialogClose>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  ),
};

export const LongContent: Story = {
  globals: { viewport: { value: "phone", isRotated: false } },
  render: (args) => (
    <Dialog {...args}>
      <DialogTrigger render={<Button />}>
        Review Crew release checklist
      </DialogTrigger>
      <DialogBackdrop />
      <DialogContent
        initialFocus="[data-review-request-changes]"
        render={<div aria-describedby="deploy-release-context" />}
      >
        <DialogHeader>
          <DialogTitle>Crew release checklist</DialogTitle>
          <p id="deploy-release-context">
            Review the release steps for Rowanfield.
          </p>
        </DialogHeader>
        <DialogDescription
          render={<div />}
          role="region"
          aria-label="Crew release checklist release steps"
        >
          {releaseSteps.map((paragraph) => (
            <p key={paragraph}>{paragraph}</p>
          ))}
        </DialogDescription>
        <DialogFooter>
          <DialogClose data-review-request-changes="" render={<Button />}>
            Request changes
          </DialogClose>
          <DialogClose render={<Button variant="primary" />}>
            Approve page
          </DialogClose>
        </DialogFooter>
        <DialogClose />
      </DialogContent>
    </Dialog>
  ),
};

export const OpenOnPhone: Story = {
  ...LongContent,
  args: { presentation: "sheet", defaultOpen: true },
};

export const Disabled: Story = {
  render: (args) => (
    <Dialog {...args}>
      <DialogTrigger disabled render={<Button />}>
        Review request
      </DialogTrigger>
      <DialogBackdrop />
      <DialogContent>
        <DialogTitle>Crew release checklist</DialogTitle>
        <DialogClose />
      </DialogContent>
    </Dialog>
  ),
};

function AccountFormExample({ phone = false }: { phone?: boolean }) {
  const confirm = (
    <DialogClose render={<Button size="page-action" variant="primary" />}>
      Turn on and view codes
    </DialogClose>
  );
  const cancel = (
    <DialogClose render={<Button size="page-action" variant="ghost" />}>
      Cancel
    </DialogClose>
  );
  return (
    <Dialog defaultOpen presentation={phone ? "sheet" : "dialog"}>
      <DialogBackdrop />
      <DialogContent layout="form" initialFocus="content">
        <DialogHeader>
          <DialogTitle>Set up two-step sign-in</DialogTitle>
          <DialogClose />
        </DialogHeader>
        <DialogBody>
          <DialogDescription>
            Step 1 of 2 · Connect your authenticator
          </DialogDescription>
          <Field>
            <FieldLabel>Code from your authenticator app</FieldLabel>
            <Input inputMode="numeric" autoComplete="one-time-code" />
          </Field>
        </DialogBody>
        <DialogFooter>
          {phone ? (
            <>
              {confirm}
              {cancel}
            </>
          ) : (
            <>
              {cancel}
              {confirm}
            </>
          )}
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}

export const AccountForm: Story = { render: () => <AccountFormExample /> };
export const AccountFormOnPhone: Story = {
  render: () => <AccountFormExample phone />,
  globals: { viewport: { value: "phone", isRotated: false } },
};
