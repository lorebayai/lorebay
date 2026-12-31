"use client";

import { useTranslations } from "#translator";
import { Button as UiButton } from "@ui-sdk/react/button";
import { ChevronRight } from "lucide-react";
import type { MouseEvent, ReactNode } from "react";
import { Icon } from "../../../icon";
import { VisuallyHidden } from "../../../primitives/visually-hidden";
import { cx } from "../../../styles/cx";
import { nativeFocusOriginProps } from "../../../styles/focus-origin";
import { Dot, type Tone } from "../../spaces/space-list/rows";
import styles from "./space-member-row.module.css";

export type SpaceMemberRowGroupProps = {
  phone?: boolean;
  inset?: boolean;
  children: ReactNode;
  className?: string;
  listLabel?: string;
};

export function SpaceMemberRowGroup({
  phone,
  inset,
  children,
  className,
  listLabel,
}: SpaceMemberRowGroupProps) {
  const Group = listLabel === undefined ? "div" : "ul";
  return (
    <Group
      className={cx(styles.group, className)}
      data-phone={phone || undefined}
      data-inset={inset || undefined}
      role={listLabel === undefined ? undefined : "list"}
      aria-label={listLabel}
    >
      {children}
    </Group>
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
  onOpen?: () => void;
  href?: string;
  onNavigate?: (event: MouseEvent<HTMLAnchorElement>) => void;
  listItem?: boolean;
  accessory?: ReactNode;
  columns?: readonly { id: string; content: ReactNode }[];
  "data-member"?: string;
  "data-member-id"?: string;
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
  href,
  onNavigate,
  listItem,
  accessory,
  columns,
  "data-member": member,
  "data-member-id": memberId,
  className,
}: SpaceMemberRowProps) {
  const t = useTranslations();
  const hasWork =
    work !== undefined && work !== null && work !== false && work !== "";
  const hasEnd =
    end !== undefined && end !== null && end !== false && end !== "";
  const hasAccessory =
    accessory !== undefined &&
    accessory !== null &&
    accessory !== false &&
    accessory !== "";
  const endContent =
    hasEnd && tone && typeof end === "string" ? (
      <Dot word={end} tone={tone} />
    ) : (
      end
    );

  const Row = listItem ? "li" : "div";
  const words = (
    <>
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
      {!phone &&
        columns?.map(({ id, content }) => (
          <span className={styles.column} key={id} dir="auto">
            {content}
          </span>
        ))}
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
      {(href || onOpen) && (
        <Icon icon={ChevronRight} className={styles.chevron} />
      )}
    </>
  );
  const props = {
    className: styles.button,
    title: name,
    "data-member": member,
    "data-member-id": memberId,
  };
  return (
    <Row
      className={cx(styles.row, className)}
      data-former={former || undefined}
      data-phone={phone || undefined}
      data-selected={selected || undefined}
      data-has-work={hasWork || undefined}
      data-accessory={hasAccessory || undefined}
    >
      {href ? (
        <a
          {...props}
          href={href}
          onClick={onNavigate}
          aria-current={selected ? "page" : undefined}
        >
          {words}
        </a>
      ) : onOpen ? (
        <UiButton
          {...props}
          {...nativeFocusOriginProps}
          type="button"
          onClick={onOpen}
          aria-current={selected || undefined}
        >
          {words}
        </UiButton>
      ) : (
        <span {...props}>{words}</span>
      )}
      {accessory}
    </Row>
  );
}
