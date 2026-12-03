import type { Meta, StoryObj } from "@storybook/react-vite";
import { Button } from "../button";
import { DialogFooter } from "../dialog";
import {
  AlertDialog,
  AlertDialogTrigger,
  AlertDialogBackdrop,
  AlertDialogContent,
  AlertDialogHeader,
  AlertDialogTitle,
  AlertDialogDescription,
  AlertDialogClose,
} from "./alert-dialog";

const meta = {
  title: "Primitives/AlertDialog",
  component: AlertDialog,
  tags: ["autodocs"],
} satisfies Meta<typeof AlertDialog>;
export default meta;
type Story = StoryObj<typeof meta>;

export const DeleteAccount: Story = {
  render: (args) => (
    <AlertDialog {...args}>
      <AlertDialogTrigger render={<Button />}>
        Delete account
      </AlertDialogTrigger>
      <AlertDialogBackdrop />
      <AlertDialogContent initialFocus="[data-alert-story-cancel]">
        <AlertDialogHeader>
          <AlertDialogTitle>Delete your account?</AlertDialogTitle>
          <AlertDialogDescription>
            Your Rowanfield account and personal settings will be permanently
            deleted. Elena Ortiz and Priya Nair will keep access to the team’s
            shared pages, including Crew release checklist and Incident review:
            search outage.
          </AlertDialogDescription>
        </AlertDialogHeader>
        <DialogFooter>
          <AlertDialogClose data-alert-story-cancel="" render={<Button />}>
            Cancel
          </AlertDialogClose>
          <AlertDialogClose
            value="confirm"
            render={<Button variant="danger" />}
          >
            Delete account
          </AlertDialogClose>
        </DialogFooter>
      </AlertDialogContent>
    </AlertDialog>
  ),
};

export const Default: Story = {
  render: (args) => (
    <AlertDialog {...args}>
      <AlertDialogTrigger render={<Button />}>Approve page</AlertDialogTrigger>
      <AlertDialogBackdrop />
      <AlertDialogContent initialFocus="[data-alert-story-cancel]">
        <AlertDialogHeader>
          <AlertDialogTitle>Approve Crew release checklist?</AlertDialogTitle>
          <AlertDialogDescription>
            Elena Ortiz and Miles Carter will be notified that the page is ready
            for Rowanfield.
          </AlertDialogDescription>
        </AlertDialogHeader>
        <DialogFooter>
          <AlertDialogClose data-alert-story-cancel="" render={<Button />}>
            Cancel
          </AlertDialogClose>
          <AlertDialogClose
            value="confirm"
            render={<Button variant="primary" />}
          >
            Approve page
          </AlertDialogClose>
        </DialogFooter>
      </AlertDialogContent>
    </AlertDialog>
  ),
};

export const OpenOnPhone: Story = {
  ...DeleteAccount,
  args: { defaultOpen: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Disabled: Story = {
  render: (args) => (
    <AlertDialog {...args}>
      <AlertDialogTrigger disabled render={<Button />}>
        Delete account
      </AlertDialogTrigger>
      <AlertDialogContent>
        <AlertDialogTitle>Delete your account?</AlertDialogTitle>
        <AlertDialogClose render={<Button />}>Cancel</AlertDialogClose>
      </AlertDialogContent>
    </AlertDialog>
  ),
};
