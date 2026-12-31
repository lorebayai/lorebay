"use client";

import { useTranslations } from "#translator";
import { CopyButton, type CopyButtonState } from "@lorebay/ui/copy-button";
import { Fragment, useRef } from "react";
import styles from "./join-view.module.css";

/** A name or address as plain text (or a labeled sunken box) with its copy control. */
export function CopyValue({
  value,
  label,
  boxLabel,
  phone = false,
  offline = false,
  defaultState,
  onCopied,
}: {
  value: string;
  label: string;
  boxLabel?: string;
  phone?: boolean;
  offline?: boolean;
  defaultState?: CopyButtonState;
  onCopied?: () => void;
}) {
  const t = useTranslations();
  const text = useRef<HTMLSpanElement>(null);
  const content = (
    <span ref={text} dir="ltr">
      {value.split(/(?<=\/)(?!\/)/u).map((part, index) => (
        <Fragment key={index}>
          {index > 0 && <wbr />}
          {part}
        </Fragment>
      ))}
    </span>
  );
  if (boxLabel) {
    return (
      <div className={styles.copyBox}>
        <span className={styles.copyBoxText}>
          <small>{boxLabel}</small>
          {content}
        </span>
        <CopyButton
          className={styles.copyBoxButton}
          text={value}
          label={t("web.connectAi.join.copyShort")}
          idleAccessibleLabel={label}
          variant="secondary"
          size={phone ? "touch" : "md"}
          defaultState={defaultState}
          selectionRef={text}
          persistFailure
          disabled={offline}
          onResult={(result) => {
            if (result === "copied") onCopied?.();
          }}
        />
      </div>
    );
  }
  return (
    <span className={styles.value}>
      {content}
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
