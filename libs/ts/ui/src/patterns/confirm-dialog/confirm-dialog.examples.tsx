import { type ReactNode, useState } from "react";
import { Button } from "../../primitives/button";
import { Card } from "../../primitives/card";
import { Notice } from "../../primitives/notice";
import { Tray } from "../../primitives/tray";
import {
  ReasonField,
  resolveReasonField,
  type ReasonFieldValue,
} from "../reason-field";
import { ConfirmDialog, type ConfirmDialogProps } from "./confirm-dialog";
import styles from "./confirm-dialog.stories.module.css";

export const eraseVersion = {
  trigger: <Button>Open again</Button>,
  defaultOpen: true,
  variant: "required-reason",
  title: "Erase v2 of Refund policy for good?",
  confirmLabel: "Erase v2 for good",
  cancelLabel: "Keep v2",
  tone: "danger",
  blockedLabel: "Choose or write a reason",
  reason: null,
  reasonFilled: false,
} satisfies ConfirmDialogProps;

const reasonOptions = [
  { id: "old-draft", label: "Old draft", value: "old drafts" },
  { id: "wrong-content", label: "Wrong content", value: "wrong content" },
  {
    id: "private-information",
    label: "Private information",
    value: "private information",
  },
];

const emptyReason: ReasonFieldValue = { selectedId: null, text: "" };

export function ReasonStory({
  args,
  initialValue = emptyReason,
  status,
  historyLabel,
  record,
  renderHistory,
  renderErasedVersion = (reason) => `v2 · erased by Elena · Nov 21 · ${reason}`,
}: {
  args: ConfirmDialogProps;
  initialValue?: ReasonFieldValue;
  status?: ReactNode;
  historyLabel?: string;
  record?: { title: string; summary: string };
  renderHistory?: (savedReason: string) => ReactNode;
  renderErasedVersion?: (reason: string) => ReactNode;
}) {
  const [reason, setReason] = useState(initialValue);
  const [savedReason, setSavedReason] = useState("");
  const resolved = resolveReasonField(reason, reasonOptions);

  const history = renderHistory?.(savedReason) ?? (
    <div className={styles.history} role="status">
      <p>
        <b>v3</b> · Nov 12 · written by Miles
      </p>
      <p>
        {savedReason ? (
          renderErasedVersion(savedReason)
        ) : (
          <>
            <b>v2</b> · Oct 24 · written by Miles
          </>
        )}
      </p>
      <p>
        <b>v1</b> · Oct 2 · written by Miles
      </p>
    </div>
  );

  return (
    <div className={styles.stage}>
      <ConfirmDialog
        {...eraseVersion}
        presentation={args.presentation}
        title={record ? args.title : eraseVersion.title}
        confirmLabel={record ? args.confirmLabel : eraseVersion.confirmLabel}
        cancelLabel={record ? args.cancelLabel : eraseVersion.cancelLabel}
        consequences={
          <Notice tone="danger">This happens now and cannot be undone.</Notice>
        }
        reasonFilled={resolved.filled}
        reason={
          <ReasonField
            variant="required"
            label="Reason (shown in its tombstone)"
            options={reasonOptions}
            placeholder="Add your own words"
            value={reason}
            onValueChange={setReason}
          />
        }
        onOpenChange={(open) => {
          if (open) {
            setReason(initialValue);
            setSavedReason("");
          }
        }}
        onConfirm={() => {
          setSavedReason(resolved.value);
        }}
      />
      <div className={styles.historyHeading}>
        <h3>{record?.title ?? "Refund policy"}</h3>
        {status && <div>{status}</div>}
        <p>
          {record?.summary ?? "When we refund in full, in part, or not at all."}
        </p>
      </div>
      {historyLabel ? (
        <div className={styles.historyPreview}>
          <p>{historyLabel}</p>
          <Tray>
            <Card>{history}</Card>
          </Tray>
        </div>
      ) : (
        history
      )}
    </div>
  );
}
