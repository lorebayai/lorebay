"use client";

import { CopyButton, type CopyButtonState } from "@lorebay/ui/copy-button";
import { useRef } from "react";
import styles from "./join-view.module.css";

/** A name or address as plain text with its copy icon right after it. */
export function CopyValue({
  value,
  label,
  phone = false,
  offline = false,
  defaultState,
  onCopied,
}: {
  value: string;
  label: string;
  phone?: boolean;
  offline?: boolean;
  defaultState?: CopyButtonState;
  onCopied?: () => void;
}) {
  const text = useRef<HTMLSpanElement>(null);
  return (
    <span className={styles.value}>
      <span ref={text} dir="ltr">
        {value}
      </span>
      <CopyButton
        iconOnly
        label={label}
        text={value}
        defaultState={defaultState}
        size={phone ? "touch" : "sm"}
        selectionRef={text}
        persistFailure
        disabled={offline}
        onResult={(result) => {
          if (result === "copied") onCopied?.();
        }}
      />
    </span>
  );
}
