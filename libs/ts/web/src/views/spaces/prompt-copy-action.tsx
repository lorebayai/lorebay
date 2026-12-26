"use client";

import { CopyButton, type CopyButtonProps } from "@lorebay/ui/copy-button";
import { ManualCopy } from "@lorebay/ui/manual-copy";
import { useState, type ReactNode } from "react";

type PromptCopyActionProps = Pick<
  Extract<CopyButtonProps, { iconOnly?: false }>,
  "label" | "hideIcon" | "size" | "variant" | "disabled"
> & {
  text?: string;
  testId?: string;
  otherAction?: ReactNode;
  fallbackLabel: string;
  fallbackClassName?: string;
  hidden?: boolean;
  render?: (action: ReactNode, fallback: ReactNode) => ReactNode;
};

export function PromptCopyAction({
  fallbackLabel,
  fallbackClassName,
  disabled,
  hidden,
  otherAction,
  render,
  text,
  testId,
  ...button
}: PromptCopyActionProps) {
  const [manual, setManual] = useState<{ text: string; attempt: number }>();
  if (manual && manual.text !== text) setManual(undefined);
  const action =
    !hidden &&
    (text === undefined ? (
      otherAction
    ) : (
      <CopyButton
        key={text}
        {...button}
        data-testid={testId}
        text={text}
        disabled={disabled}
        failureAnnouncement={text ? "" : undefined}
        onResult={(result) => {
          if (result === "failed" && text) {
            setManual((current) => ({
              text,
              attempt: (current?.attempt ?? 0) + 1,
            }));
          } else {
            setManual(undefined);
          }
        }}
      />
    ));
  const fallback = manual && manual.text === text && (
    <ManualCopy
      key={manual.attempt}
      data-testid={testId ? testId + "-fallback" : undefined}
      className={fallbackClassName}
      hidden={disabled || hidden}
      label={fallbackLabel}
      value={manual.text}
    />
  );
  return render ? (
    render(action, fallback)
  ) : (
    <>
      {action}
      {fallback}
    </>
  );
}
