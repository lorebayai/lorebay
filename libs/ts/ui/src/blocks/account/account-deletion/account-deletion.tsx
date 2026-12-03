import {
  mergeProps,
  renderElement,
  type PartProps,
} from "@ui-sdk/react/primitive";
import type { ReactNode } from "react";
import {
  AlertDialog,
  AlertDialogBackdrop,
  AlertDialogClose,
  AlertDialogContent,
  AlertDialogDescription,
  AlertDialogHeader,
  AlertDialogTitle,
  AlertDialogTrigger,
  type AlertDialogCloseProps,
} from "../../../primitives/alert-dialog";
import { Button } from "../../../primitives/button";
import { DialogFooter } from "../../../primitives/dialog";
import { Notice } from "../../../primitives/notice";
import { partClassName } from "../../../styles/part-class-name";
import styles from "./account-deletion.module.css";

export type AccountDeletionProps = Omit<
  PartProps<"div">,
  "title" | "children"
> & {
  deleteLabel: string;
  cancelLabel: string;
  confirmTitle: ReactNode;
  confirmDescription: ReactNode;
  pendingAnnouncement: string;
  onDelete?: AlertDialogCloseProps["action"];
  defaultOpen?: boolean;
  blockingOrgs?: readonly string[];
  blockedTitle: string;
  blockedMessage: ReactNode;
};

export function AccountDeletion({
  deleteLabel,
  cancelLabel,
  confirmTitle,
  confirmDescription,
  pendingAnnouncement,
  onDelete,
  defaultOpen,
  blockingOrgs,
  blockedTitle,
  blockedMessage,
  render,
  className,
  ...props
}: AccountDeletionProps) {
  const orgOccurrences = new Map<string, number>();
  const own = {
    className: partClassName(styles.deletion, className),
    children: blockingOrgs?.length ? (
      <>
        <Notice variant="tinted" tone="warning" title={blockedTitle}>
          {blockedMessage}
          <ul className={styles.orgs}>
            {blockingOrgs.map((org) => {
              const occurrence = (orgOccurrences.get(org) ?? 0) + 1;
              orgOccurrences.set(org, occurrence);
              return <li key={`${org}:${String(occurrence)}`}>{org}</li>;
            })}
          </ul>
        </Notice>
        <Button disabled focusableWhenDisabled>
          {deleteLabel}
        </Button>
      </>
    ) : (
      <AlertDialog
        defaultOpen={defaultOpen}
        pendingAnnouncement={pendingAnnouncement}
      >
        <AlertDialogTrigger render={<Button />}>
          {deleteLabel}
        </AlertDialogTrigger>
        <AlertDialogBackdrop />
        <AlertDialogContent initialFocus="[data-account-delete-cancel]">
          <AlertDialogHeader>
            <AlertDialogTitle>{confirmTitle}</AlertDialogTitle>
            <AlertDialogDescription>
              {confirmDescription}
            </AlertDialogDescription>
          </AlertDialogHeader>
          <DialogFooter>
            <AlertDialogClose
              value="confirm"
              action={onDelete}
              render={<Button variant="danger" />}
            >
              {deleteLabel}
            </AlertDialogClose>
            <AlertDialogClose data-account-delete-cancel="" render={<Button />}>
              {cancelLabel}
            </AlertDialogClose>
          </DialogFooter>
        </AlertDialogContent>
      </AlertDialog>
    ),
  };

  return renderElement("div", mergeProps(own, props), render);
}
