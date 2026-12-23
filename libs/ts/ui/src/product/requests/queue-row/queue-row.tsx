"use client";

import { Button } from "../../../primitives/button";
import { Avatar, AvatarFallback } from "../../../primitives/avatar";
import { Tile } from "../../../primitives/tile";
import { isolateValues, LtrValue } from "../../../primitives/ltr-value";
import { Icon } from "../../../icon";
import {
  mergeProps,
  renderElement,
  type PartProps,
} from "@ui-sdk/react/primitive";
import { partClassName } from "../../../styles/part-class-name";
import { KindMark, type ActivityKind, type KindActor } from "../kind-mark";
import { personInitials } from "../../shared/person-initials";
import { CircleAlert } from "lucide-react";
import type { ReactNode } from "react";
import css from "./queue-row.module.css";

export type QueueRowProps = Omit<PartProps<"div">, "children" | "id"> & {
  id: string;
  kind: ActivityKind;
  when: string;
  words: string;
  detail: ReactNode;
  detailError?: boolean;
  detailSuffix?: string;
  pressed: boolean;
  choose: (keyboard: boolean) => void;
  onUndo?: () => void;
  outcomeCue?: boolean;
  href?: string;
  actor: KindActor;
  phone?: boolean;
  variant?: "compact";
};

export function QueueRow({
  id,
  kind,
  when,
  words,
  detail,
  detailError,
  detailSuffix,
  pressed,
  choose,
  onUndo,
  outcomeCue,
  href,
  actor,
  phone,
  variant,
  className,
  render,
  ...props
}: QueueRowProps) {
  const content =
    variant === "compact" ? (
      <>
        {actor.type === "person" ? (
          <Avatar size="sm" aria-hidden="true">
            <AvatarFallback>{personInitials(actor.name)}</AvatarFallback>
          </Avatar>
        ) : (
          <Tile
            size="sm"
            tone="tint-1"
            letter={Array.from(actor.name)[0] ?? ""}
            aria-hidden="true"
          />
        )}
        <span className={css.indexInside}>
          <strong className={css.indexWords} dir="auto">
            {isolateValues(words)}
          </strong>
          <span className={css.indexAttribution}>{detail}</span>
        </span>
        <span className={css.indexAge}>
          <LtrValue>{when}</LtrValue>
        </span>
      </>
    ) : (
      <>
        <KindMark actor={actor} kind={kind} className={css.mark} />
        <span className={css.indexInside}>
          <span className={css.indexMeta}>
            {kind}
            <span>
              <LtrValue>{when}</LtrValue>
            </span>
          </span>
          <strong className={css.indexWords} dir="auto">
            {isolateValues(words)}
          </strong>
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
        "data-variant": variant,
        children: (
          <>
            {href ? (
              <a
                href={href}
                data-queue-row={id}
                className={css.indexItem}
                onClick={() => {
                  choose(false);
                }}
              >
                {content}
              </a>
            ) : (
              <button
                type="button"
                data-queue-row={id}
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
                aria-label={`Undo ${id}`}
                onClick={onUndo}
              >
                Undo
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
