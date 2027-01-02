"use client";

import { useTranslations } from "#translator";
import { useFormats } from "../../../format";
import { ToolBadge } from "../../../brand/vendor-mark";
import { Button } from "../../../primitives/button";
import { Avatar, AvatarFallback } from "../../../primitives/avatar";
import { Tile } from "../../../primitives/tile";
import { isolateValues } from "../../../primitives/ltr-value";
import { VisuallyHidden } from "../../../primitives/visually-hidden";
import { Icon } from "../../../icon";
import {
  mergeProps,
  renderElement,
  type PartProps,
} from "@ui-sdk/react/primitive";
import { partClassName } from "../../../styles/part-class-name";
import { KindMark, type ActivityKind, type KindActor } from "../kind-mark";
import { personInitials } from "../../shared/person-initials";
import { CircleAlert, ChevronRight } from "lucide-react";
import { useRef, type MouseEvent, type ReactNode } from "react";
import { useQueuePreview } from "./queue-preview";
import css from "./queue-row.module.css";

export type QueueRowProps = Omit<PartProps<"div">, "children" | "id"> & {
  id: string;
  kind: ActivityKind;
  when: string;
  words: string;
  waitingWords?: readonly string[];
  detail: ReactNode;
  detailError?: boolean;
  detailSuffix?: ReactNode;
  pressed: boolean;
  choose: (keyboard: boolean) => void;
  onUndo?: () => void;
  outcomeCue?: boolean;
  href?: string;
  onLinkClick?: (event: MouseEvent<HTMLAnchorElement>) => void;
  actor: KindActor;
  phone?: boolean;
  variant?: "compact";
  /** Compact rows only: keeps the detail line in sight on a phone. */
  showDetailOnPhone?: boolean;
  /** Compact rows only: cuts the words at one line instead of two. */
  singleLine?: boolean;
  /** Compact rows only: the row is words, with nothing to open. */
  readOnly?: boolean;
  unread?: boolean;
  unreadLabel?: string;
  waiting?: boolean;
  waitingLabel?: string;
  phoneOutcome?: ReactNode;
  accessibleSuffix?: ReactNode;
  read?: boolean;
  reserveDot?: boolean;
  allRow?: boolean;
  /** Numeric wait age in minutes; waits under 24h hide unless showAge is on. */
  minutes?: number;
  space?: string;
  showSpace?: boolean;
  showKind?: boolean;
  showAge?: boolean;
};

const activityKindKeys = {
  Question: "ui.requests.activityKind.question",
  Approval: "ui.requests.activityKind.approval",
  Review: "ui.requests.activityKind.review",
  Result: "ui.requests.activityKind.result",
  Task: "ui.requests.activityKind.task",
  Goal: "ui.requests.activityKind.goal",
  "Goal decision": "ui.requests.activityKind.goalDecision",
  Space: "ui.requests.activityKind.space",
  Org: "ui.requests.activityKind.org",
  Knowledge: "ui.requests.activityKind.knowledge",
  Comment: "ui.requests.activityKind.comment",
  Reply: "ui.requests.activityKind.reply",
  Security: "ui.requests.activityKind.security",
} as const satisfies Record<ActivityKind, string>;

const tones = { 1: "tint-1", 2: "tint-2", 3: "tint-3" } as const;

export function QueueRow({
  id,
  kind,
  when,
  words,
  waitingWords,
  detail,
  detailError,
  detailSuffix,
  pressed,
  choose,
  onUndo,
  outcomeCue,
  href,
  onLinkClick,
  actor,
  phone,
  showDetailOnPhone,
  singleLine,
  readOnly,
  variant,
  unread,
  unreadLabel,
  waiting,
  waitingLabel,
  phoneOutcome,
  accessibleSuffix,
  read,
  reserveDot,
  allRow,
  minutes,
  space,
  showSpace,
  showKind,
  showAge,
  className,
  render,
  ...props
}: QueueRowProps) {
  const t = useTranslations();
  const fmt = useFormats();
  const original = useRef<HTMLSpanElement>(null);
  const preview = useQueuePreview(
    original,
    words,
    variant === "compact" ? undefined : waitingWords,
  );
  const showWait =
    variant === "compact"
      ? Boolean(showAge) || minutes === undefined || minutes >= 1440
      : true;
  const shownWhen =
    variant === "compact" && minutes !== undefined && minutes >= 1440
      ? fmt.age(minutes, "words")
      : when;
  const hideDetail = phone && !showDetailOnPhone;
  const tileLetter = actor.initial ?? personInitials(actor.name, 1);
  const content =
    variant === "compact" ? (
      <>
        {(unread || reserveDot) && (
          <span
            className={unread ? css.unreadDot : css.dotSpacer}
            aria-hidden="true"
          />
        )}
        <span className={css.compactMark} aria-hidden="true">
          {actor.type === "person" ? (
            <Avatar size="md" className={css.compactTile}>
              <AvatarFallback>{personInitials(actor.name)}</AvatarFallback>
            </Avatar>
          ) : (
            <Tile
              size="md"
              tone={tones[actor.tint ?? 1]}
              letter={tileLetter}
              className={css.compactTile}
            />
          )}
          {actor.type !== "person" && actor.harness && (
            <ToolBadge
              vendor={actor.harness}
              className={css.compactToolBadge}
              glyphClassName={css.compactToolGlyph}
            />
          )}
        </span>
        <span className={css.indexInside}>
          <span
            className={css.wordPreview}
            data-shortened={preview ? "" : undefined}
          >
            <strong className={css.indexWords} dir="auto" ref={original}>
              {isolateValues(words)}
            </strong>
            {hideDetail && actor.name && (
              <VisuallyHidden> · {actor.name}</VisuallyHidden>
            )}
            {hideDetail &&
              !phoneOutcome &&
              (accessibleSuffix ?? detailSuffix) && (
                <VisuallyHidden>
                  {" · "}
                  {accessibleSuffix ?? detailSuffix}
                </VisuallyHidden>
              )}
            {unread && unreadLabel && (
              <VisuallyHidden> · {unreadLabel}</VisuallyHidden>
            )}
            {preview && (
              <strong
                className={css.shortenedWords}
                dir="auto"
                aria-hidden="true"
              >
                {isolateValues(preview)}
              </strong>
            )}
          </span>
          {(!hideDetail ||
            detailError ||
            outcomeCue ||
            (showSpace && space) ||
            showKind ||
            showAge) && (
            <span
              className={css.indexAttribution}
              data-error={detailError || undefined}
              role={detailError ? "alert" : undefined}
            >
              {detailError && <Icon icon={CircleAlert} />}
              {(!hideDetail || detailError || outcomeCue) && (
                <span className={css.detailText}>{detail}</span>
              )}
              {!hideDetail && detailSuffix && (
                <span className={css.quietSuffix}>
                  <span aria-hidden="true"> · </span>
                  <span data-row-status="">{detailSuffix}</span>
                </span>
              )}
              {hideDetail && (detailError || outcomeCue) && detailSuffix && (
                <span className={css.quietSuffix}>
                  <span aria-hidden="true"> · </span>
                  <span data-row-status="">{detailSuffix}</span>
                </span>
              )}
              {!detailError && !outcomeCue && showSpace && space && (
                <span className={css.quietSuffix}>
                  {!hideDetail && " · "}
                  <bdi>{space}</bdi>
                </span>
              )}
              {phone && !detailError && !outcomeCue && showKind && (
                <span className={css.quietSuffix}>
                  {(!hideDetail || (showSpace && space)) && " · "}
                  {t(activityKindKeys[kind])}
                </span>
              )}
              {phone && !detailError && !outcomeCue && showAge && shownWhen && (
                <span className={css.quietSuffix}>
                  {(!hideDetail || (showSpace && space) || showKind) && " · "}
                  <bdi>{shownWhen}</bdi>
                </span>
              )}
            </span>
          )}
        </span>
        <span className={css.compactEnd}>
          {phone && waiting && (
            <span
              className={css.waitingDot}
              role="img"
              aria-label={waitingLabel}
              data-row-status=""
            />
          )}
          {phone && !waiting && phoneOutcome && (
            <span className={css.phoneOutcome} data-row-status="">
              {phoneOutcome}
            </span>
          )}
          {!phone && showKind && (
            <span className={css.compactKind}>{t(activityKindKeys[kind])}</span>
          )}
          {showWait && shownWhen && !(phone && showAge) && (
            <span className={css.indexAge}>
              <bdi>{shownWhen}</bdi>
            </span>
          )}
          {phone && !readOnly && (
            <Icon
              icon={ChevronRight}
              size="sm"
              className={css.compactChevron}
            />
          )}
        </span>
      </>
    ) : (
      <>
        <KindMark actor={actor} kind={kind} className={css.mark} />
        <span className={css.indexInside}>
          {!phone && (
            <span className={css.indexMeta}>
              {t(activityKindKeys[kind])}
              <span>
                <bdi>{when}</bdi>
              </span>
            </span>
          )}
          <span
            className={css.wordPreview}
            data-shortened={preview ? "" : undefined}
          >
            {phone && (
              <VisuallyHidden>{t(activityKindKeys[kind])} · </VisuallyHidden>
            )}
            <strong className={css.indexWords} dir="auto" ref={original}>
              {isolateValues(words)}
            </strong>
            {phone && actor.name && (
              <VisuallyHidden> · {actor.name}</VisuallyHidden>
            )}
            {phone && !phoneOutcome && (accessibleSuffix ?? detailSuffix) && (
              <VisuallyHidden>
                {" · "}
                {accessibleSuffix ?? detailSuffix}
              </VisuallyHidden>
            )}
            {unread && unreadLabel && (
              <VisuallyHidden> · {unreadLabel}</VisuallyHidden>
            )}
            {preview && (
              <strong
                className={css.shortenedWords}
                dir="auto"
                aria-hidden="true"
              >
                {isolateValues(preview)}
              </strong>
            )}
          </span>
          <span
            className={css.indexTarget}
            data-has-suffix={detailSuffix ? "" : undefined}
            data-outcome-cue={outcomeCue || undefined}
            data-error={detailError || undefined}
            role={detailError ? "alert" : undefined}
          >
            {detailError && <Icon icon={CircleAlert} />}
            <span>{detail}</span>
            {detailSuffix && (
              <span className={css.quietSuffix}> · {detailSuffix}</span>
            )}
            {phone && (
              <span className={css.inlineAge}>
                {" · "}
                <bdi>{when}</bdi>
              </span>
            )}
          </span>
        </span>
      </>
    );
  return renderElement(
    "div",
    mergeProps(
      {
        className: partClassName(css.indexEntry, className),
        "data-queue-entry": "",
        "data-has-undo": onUndo ? "" : undefined,
        "data-phone": phone || undefined,
        "data-unread": unread || undefined,
        "data-read": read || undefined,
        "data-reserve-dot": reserveDot || undefined,
        "data-variant": variant,
        "data-single-line": singleLine || undefined,
        children: (
          <>
            {readOnly ? (
              <div className={css.indexItem} data-read-only="">
                {content}
              </div>
            ) : href ? (
              <a
                href={href}
                data-queue-row={id}
                data-all-row={allRow ? id : undefined}
                className={css.indexItem}
                onClick={(event) => {
                  onLinkClick?.(event);
                  choose(false);
                }}
              >
                {content}
              </a>
            ) : (
              <button
                type="button"
                data-queue-row={id}
                data-all-row={allRow ? id : undefined}
                aria-pressed={pressed}
                className={css.indexItem}
                onClick={() => {
                  choose(false);
                }}
                onKeyDown={(event) => {
                  if (event.key === "Enter") {
                    event.preventDefault();
                    choose(true);
                  }
                }}
              >
                {content}
              </button>
            )}
            {onUndo && (
              <Button
                variant="ghost"
                className={css.queueUndo}
                size="sm"
                aria-label={
                  words.trim()
                    ? t("ui.requests.queueRow.undoItem", { item: words })
                    : t("ui.requests.queueRow.undo")
                }
                onClick={onUndo}
              >
                {t("ui.requests.queueRow.undo")}
              </Button>
            )}
          </>
        ),
      },
      props,
    ),
    render,
  );
}
