"use client";

import { Button as UiButton } from "@ui-sdk/react/button";
import {
  Collapsible as UiCollapsible,
  CollapsiblePanel as UiCollapsiblePanel,
  CollapsibleTrigger as UiCollapsibleTrigger,
} from "@ui-sdk/react/collapsible";
import { mergeProps } from "@ui-sdk/react/primitive";
import { ChevronDown, Landmark, User } from "lucide-react";
import type { MouseEvent, ReactNode } from "react";
import { Icon } from "../../../icon";
import { Avatar, AvatarFallback } from "../../../primitives/avatar";
import { Tile } from "../../../primitives/tile";
import { cx } from "../../../styles/cx";
import { nativeFocusOriginProps } from "../../../styles/focus-origin";
import { HarnessLogo } from "../../agents/harness-logo";
import styles from "./audit-row.module.css";

export type AuditIdentity = {
  name: string;
  initials: string;
  agent?: boolean;
  /** A removed person, shown on a pale avatar. */
  former?: boolean;
  harness?: string;
  system?: boolean;
};

export type AuditDetail = {
  label: string;
  value: ReactNode;
};

export type AuditRowGroupProps = {
  phone?: boolean;
  listLabel?: string;
  className?: string;
  children: ReactNode;
};

export function AuditRowGroup({
  phone,
  listLabel,
  className,
  children,
}: AuditRowGroupProps) {
  const Group = listLabel === undefined ? "div" : "ul";
  return (
    <Group
      className={cx(styles.group, className)}
      data-phone={phone || undefined}
      role={listLabel === undefined ? undefined : "list"}
      aria-label={listLabel}
    >
      {children}
    </Group>
  );
}

export type AuditRowProps = {
  actor: AuditIdentity;
  sentence: ReactNode;
  time: string;
  dateTime?: string;
  details?: readonly AuditDetail[];
  open?: boolean;
  defaultOpen?: boolean;
  onOpenChange?: (open: boolean) => void;
  phone?: boolean;
  onOpen?: () => void;
  listItem?: boolean;
  "data-event-id"?: string;
  className?: string;
};

function ActorMark({ actor }: { actor: AuditIdentity }) {
  if (actor.system) {
    return (
      <span className={styles.systemMark} aria-hidden="true">
        <Icon icon={Landmark} size="sm" />
      </span>
    );
  }
  if (actor.agent || actor.harness) {
    return (
      <span className={styles.agentMark} aria-hidden="true">
        <Tile
          className={styles.agentTile}
          size="md"
          letter={actor.initials || "?"}
        />
        {actor.harness && (
          <span className={styles.harnessBadge}>
            <HarnessLogo
              harness={actor.harness}
              namedBy={actor.name}
              presentation="nested"
            />
          </span>
        )}
      </span>
    );
  }
  return (
    <Avatar
      aria-hidden="true"
      size="md"
      variant={actor.former ? "pale" : "default"}
    >
      <AvatarFallback>{actor.initials || <Icon icon={User} />}</AvatarFallback>
    </Avatar>
  );
}

function skipKeyboardMotion(event: MouseEvent<HTMLButtonElement>) {
  const trigger = event.currentTarget;
  const root = trigger.closest('[data-slot="collapsible"]');
  if (!root) return;

  root.toggleAttribute("data-instant", event.detail === 0);
  if (event.detail !== 0) return;

  function restoreMotion() {
    if (!root?.isConnected || !root.hasAttribute("data-instant")) return;

    const panelId = trigger.getAttribute("aria-controls");
    const panel = panelId
      ? trigger.ownerDocument.getElementById(panelId)
      : null;

    // ui-sdk removes the starting style asynchronously after the first paint.
    if (panel?.hasAttribute("data-starting-style")) {
      requestAnimationFrame(restoreMotion);
      return;
    }

    root.removeAttribute("data-instant");
  }

  requestAnimationFrame(restoreMotion);
}

export function AuditRow({
  actor,
  sentence,
  time,
  dateTime,
  details,
  open,
  defaultOpen,
  onOpenChange,
  phone,
  onOpen,
  listItem,
  "data-event-id": eventId,
  className,
}: AuditRowProps) {
  const Row = listItem ? "li" : "div";
  const timeNode = dateTime ? (
    <time className={styles.time} dateTime={dateTime}>
      {time}
    </time>
  ) : (
    <span className={styles.time}>{time}</span>
  );
  const summary = (showChevron: boolean) => (
    <>
      <span className={styles.mark}>
        <ActorMark actor={actor} />
      </span>
      <span className={styles.sentence} dir="auto">
        {sentence}
      </span>
      {timeNode}
      {showChevron && (
        <span className={styles.chevronWrap} aria-hidden="true">
          <Icon icon={ChevronDown} className={styles.chevron} />
        </span>
      )}
    </>
  );

  if (phone) {
    return (
      <Row
        className={cx(styles.row, className)}
        data-phone=""
        data-event-id={eventId}
      >
        {onOpen ? (
          <UiButton
            {...nativeFocusOriginProps}
            type="button"
            className={styles.trigger}
            data-event-id={eventId}
            onClick={onOpen}
          >
            {summary(false)}
          </UiButton>
        ) : (
          <div className={styles.trigger}>{summary(false)}</div>
        )}
      </Row>
    );
  }

  const hasDetails = Boolean(details && details.length > 0);
  if (!hasDetails) {
    return (
      <Row className={cx(styles.row, className)} data-event-id={eventId}>
        <div className={styles.staticRow}>{summary(false)}</div>
      </Row>
    );
  }

  return (
    <Row className={cx(styles.row, className)} data-event-id={eventId}>
      <UiCollapsible
        className={styles.collapsible}
        open={open}
        defaultOpen={defaultOpen}
        onOpenChange={onOpenChange}
      >
        <UiCollapsibleTrigger
          {...mergeProps(nativeFocusOriginProps, {
            onClickCapture: skipKeyboardMotion,
          })}
          className={styles.trigger}
        >
          {summary(true)}
        </UiCollapsibleTrigger>
        <UiCollapsiblePanel className={styles.panel}>
          <dl className={styles.details}>
            {details?.map((detail, index) => (
              <div className={styles.detailRow} key={index}>
                <dt className={styles.detailLabel}>{detail.label}</dt>
                <dd className={styles.detailValue}>{detail.value}</dd>
              </div>
            ))}
          </dl>
        </UiCollapsiblePanel>
      </UiCollapsible>
    </Row>
  );
}
