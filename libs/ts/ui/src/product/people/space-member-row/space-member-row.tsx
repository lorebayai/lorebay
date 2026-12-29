"use client";

import { useTranslations } from "#translator";
import { Button as UiButton } from "@ui-sdk/react/button";
import { ChevronRight } from "lucide-react";
import type { ReactNode } from "react";
import { Icon } from "../../../icon";
import { VisuallyHidden } from "../../../primitives/visually-hidden";
import { cx } from "../../../styles/cx";
import { nativeFocusOriginProps } from "../../../styles/focus-origin";
import { Dot, type Tone } from "../../spaces/space-list/rows";
import styles from "./space-member-row.module.css";

export type SpaceMemberRowGroupProps = {
  phone?: boolean;
  children: ReactNode;
  className?: string;
};

export function SpaceMemberRowGroup({
  phone,
  children,
  className,
}: SpaceMemberRowGroupProps) {
  return (
    <div
      className={cx(styles.group, className)}
      data-phone={phone || undefined}
    >
      {children}
    </div>
  );
}

export type SpaceMemberRowProps = {
  mark: ReactNode;
  name: string;
  screenReaderNote?: string;
  you?: boolean;
  work?: ReactNode;
  end?: ReactNode;
  tone?: Tone;
  since?: string;
  former?: boolean;
  phone?: boolean;
  selected?: boolean;
  onOpen: () => void;
  "data-member"?: string;
  className?: string;
};

export function SpaceMemberRow({
  mark,
  name,
  screenReaderNote,
  you,
  work,
  end,
  tone,
  since,
  former,
  phone,
  selected,
  onOpen,
  "data-member": member,
  className,
}: SpaceMemberRowProps) {
  const t = useTranslations();
  const hasWork =
    work !== undefined && work !== null && work !== false && work !== "";
  const hasEnd =
    end !== undefined && end !== null && end !== false && end !== "";
  const endContent =
    hasEnd && tone && typeof end === "string" ? (
      <Dot word={end} tone={tone} />
    ) : (
      end
    );

  return (
    <div
      className={cx(styles.row, className)}
      data-former={former || undefined}
      data-phone={phone || undefined}
      data-selected={selected || undefined}
      data-has-work={hasWork || undefined}
    >
      <UiButton
        {...nativeFocusOriginProps}
        type="button"
        className={styles.button}
        data-member={member}
        aria-current={selected || undefined}
        title={name}
        onClick={onOpen}
      >
        <span className={styles.mark} aria-hidden="true">
          {mark}
        </span>
        <span className={styles.identity}>
          <span className={styles.name}>
            <bdi>{name}</bdi>
          </span>
          {screenReaderNote && (
            <VisuallyHidden>, {screenReaderNote}</VisuallyHidden>
          )}
          {you && (
            <span className={styles.you}>
              {t("ui.people.spaceMemberRow.you")}
            </span>
          )}
        </span>
        {hasWork && !phone && (
          <span className={styles.work} dir="auto">
            {work}
          </span>
        )}
        {(hasEnd || since) && (
          <span className={styles.end}>
            {hasEnd && <span className={styles.endValue}>{endContent}</span>}
            {since && (
              <span className={styles.since}>
                <bdi>{since}</bdi>
              </span>
            )}
          </span>
        )}
        <Icon icon={ChevronRight} className={styles.chevron} />
      </UiButton>
    </div>
  );
}
