"use client";

import { useTranslations } from "#translator";
import { Button as UiButton } from "@ui-sdk/react/button";
import { ChevronRight } from "lucide-react";
import type { ReactNode } from "react";
import { Avatar, AvatarFallback } from "../../../primitives/avatar";
import { Tile } from "../../../primitives/tile";
import { cx } from "../../../styles/cx";
import {
  HarnessLogo,
  harnessNamedBy,
  resolveHarness,
} from "../../agents/harness-logo";
import { personInitials } from "../../shared/person-initials";
import css from "./space-list.module.css";

export type Tone = "attention" | "risk" | "off" | "good" | "quiet";

export function Header({
  title,
  detail,
  actions,
  menu,
  reflowTitle,
  detailFullWidth,
  headingLevel = 1,
}: {
  title: ReactNode;
  detail?: ReactNode;
  actions?: ReactNode;
  menu?: ReactNode;
  reflowTitle?: boolean;
  detailFullWidth?: boolean;
  headingLevel?: 1 | 2;
}) {
  const Heading = headingLevel === 2 ? "h2" : "h1";
  return (
    <header
      className={css.header}
      data-title-reflow={reflowTitle || undefined}
      data-full-detail={detailFullWidth || undefined}
    >
      <div>
        <Heading>{title}</Heading>
        {detail && <div className={css.headerDetail}>{detail}</div>}
      </div>
      {(actions || menu) && (
        <div className={css.headerActions}>
          {actions}
          {menu}
        </div>
      )}
    </header>
  );
}

export function Dot({
  word,
  tone = "quiet",
  age,
}: {
  word: string;
  tone?: Tone;
  age?: string;
}) {
  return (
    <span className={css.mark} data-tone={tone}>
      <i aria-hidden="true" />
      <span>{word}</span>
      {age && (
        <span className={css.markAge}>
          <bdi>{age}</bdi>
        </span>
      )}
    </span>
  );
}

export function Face({
  name,
  size = "md",
  initial,
  pale,
}: {
  name: string;
  size?: "sm" | "md";
  initial?: string;
  pale?: boolean;
}) {
  return (
    <Avatar
      size={size}
      variant={pale ? "pale" : undefined}
      className={css.face}
      role="img"
      aria-label={name}
      title={name}
    >
      <AvatarFallback>{initial ?? personInitials(name)}</AvatarFallback>
    </Avatar>
  );
}

export function AgentName({
  name,
  bareName = name,
  harness,
  children,
}: {
  name: string;
  bareName?: string;
  harness?: string;
  children?: ReactNode;
}) {
  return (
    <span className={css.agentName}>
      <bdi>{children ?? name}</bdi>
      {harness && (
        <HarnessLogo
          harness={harness}
          namedBy={bareName}
          presentation="nested"
        />
      )}
    </span>
  );
}

export function Agent({
  name,
  bareName = name,
  label = false,
  small = false,
  tileSize,
  labelContent,
  suffix,
  harness,
  tint,
}: {
  name: string;
  bareName?: string;
  label?: boolean;
  small?: boolean;
  tileSize?: "sm" | "md" | "lg";
  labelContent?: ReactNode;
  suffix?: ReactNode;
  harness?: string;
  tint?: 1 | 2 | 3;
}) {
  const t = useTranslations();
  const tone = tint === 2 ? "tint-2" : tint === 3 ? "tint-3" : "tint-1";
  const tool =
    !small && harness && !harnessNamedBy(bareName, harness)
      ? resolveHarness(harness).name
      : undefined;
  return (
    <span className={css.identity}>
      <span
        className={css.agentTile}
        data-tile-size={tileSize ?? (small ? "sm" : "md")}
        title={name}
        role={label ? undefined : "img"}
        aria-label={
          label
            ? undefined
            : tool
              ? t("ui.spaceParts.rows.agentToolLabel", {
                  name: `\u2068${name}\u2069`,
                  tool: `\u2068${tool}\u2069`,
                })
              : name
        }
      >
        <Tile
          tone={tone}
          size={tileSize ?? (small ? "sm" : "md")}
          letter={(Array.from(bareName.trim())[0] ?? "?").toUpperCase()}
          aria-hidden="true"
        />
        {!small && harness && (
          <HarnessLogo
            className={css.tileHarness}
            harness={harness}
            namedBy={bareName}
            presentation="nested"
          />
        )}
      </span>
      {label && (
        <span className={css.agentLabel}>
          {labelContent !== undefined ? (
            labelContent
          ) : (
            <>
              {small ? (
                <AgentName name={name} bareName={bareName} harness={harness} />
              ) : (
                name
              )}
              {suffix && <> {suffix}</>}
            </>
          )}
        </span>
      )}
    </span>
  );
}

type RowProps = {
  title: ReactNode;
  reason: ReactNode;
  leading: ReactNode;
  status?: string;
  age?: string;
  tone?: Tone;
  figure?: ReactNode;
  onOpen?: () => void;
  /** The record's address. A plain press still runs `onOpen`; a modified one opens the link. */
  href?: string;
  controls?: ReactNode;
  role?: ReactNode;
  selected?: boolean;
  kept?: boolean;
  keepEnd?: boolean;
  wrapTitle?: boolean;
  wrapReason?: boolean;
  /** The reason shows in full, and runs to the arrow on a row without a status. */
  wholeReason?: boolean;
  openLabel?: string;
  "data-member"?: string;
};

export function Row(props: RowProps) {
  return <RowRecord {...props} />;
}

export function AttachmentRow(
  props: Pick<RowProps, "title" | "reason" | "leading" | "onOpen" | "controls">,
) {
  return <RowRecord {...props} attachment />;
}

function RowRecord({
  title,
  reason,
  leading,
  status,
  age,
  tone,
  figure,
  onOpen,
  href,
  controls,
  role,
  selected,
  kept,
  keepEnd,
  wrapTitle,
  wrapReason,
  wholeReason,
  openLabel,
  "data-member": member,
  attachment,
}: RowProps & { attachment?: boolean }) {
  const marker = status && <Dot word={status} tone={tone} age={age} />;
  const hasReason =
    reason !== undefined &&
    reason !== null &&
    reason !== false &&
    reason !== "";
  const content = (
    <>
      {leading != null && (
        <span className={css.leading} aria-hidden="true">
          {leading}
        </span>
      )}
      <span className={css.rowText}>
        <span className={css.rowTitle}>{title}</span>
        {hasReason && (
          <span className={css.reason} dir="auto">
            {reason}
          </span>
        )}
      </span>
      {!role && marker}
      {figure && <span className={css.rowFigure}>{figure}</span>}
      {role && (
        <span className={css.rowRole}>
          {marker}
          {role}
        </span>
      )}
      {onOpen && <ChevronRight className={css.chevron} aria-hidden="true" />}
    </>
  );
  const open = {
    className: css.rowButton,
    "aria-current": selected || undefined,
    "aria-label": openLabel,
    "data-member": member,
    title: typeof title === "string" ? title : undefined,
  };
  return (
    <div
      className={cx(css.row, attachment && css.attachmentRow)}
      data-space-list-row
      data-selected={selected || undefined}
      data-kept={(!selected && kept) || undefined}
      data-keep-end={keepEnd || undefined}
      data-no-leading={leading == null || undefined}
      data-has-figure={!!figure || undefined}
      data-wrap-title={wrapTitle || undefined}
      data-wrap-reason={wrapReason || undefined}
      data-whole-reason={wholeReason || undefined}
      data-row-role={!!role || undefined}
    >
      {onOpen && href ? (
        <a
          {...open}
          href={href}
          onClick={(event) => {
            if (
              event.defaultPrevented ||
              event.button !== 0 ||
              event.altKey ||
              event.ctrlKey ||
              event.metaKey ||
              event.shiftKey
            )
              return;
            event.preventDefault();
            onOpen();
          }}
        >
          {content}
        </a>
      ) : onOpen ? (
        <UiButton {...open} type="button" onClick={onOpen}>
          {content}
        </UiButton>
      ) : (
        <div className={css.rowButton}>{content}</div>
      )}
      {controls && (
        <div className={css.rowControls}>
          <div className={css.rowActions}>{controls}</div>
        </div>
      )}
    </div>
  );
}

export function Group({
  title,
  count,
  headingDetail,
  detail,
  children,
}: {
  title: string;
  count?: number;
  headingDetail?: ReactNode;
  detail?: ReactNode;
  children: ReactNode;
}) {
  return (
    <section className={css.group}>
      <h2>
        {title}
        {count !== undefined && <span className={css.count}>{count}</span>}
        {headingDetail && (
          <span className={css.headingDetail}>· {headingDetail}</span>
        )}
      </h2>
      {detail && <div className={css.groupDetail}>{detail}</div>}
      <div className={css.rows}>{children}</div>
    </section>
  );
}

export function RowGroup({
  children,
  className,
}: {
  children: ReactNode;
  className?: string;
}) {
  return <div className={cx(css.listSheet, className)}>{children}</div>;
}
