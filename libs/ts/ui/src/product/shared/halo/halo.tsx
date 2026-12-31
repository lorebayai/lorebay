"use client";

import { useTranslations } from "#translator";
import type { Translate } from "../../../../messages";
import {
  mergeProps,
  renderElement,
  type PartProps,
} from "@ui-sdk/react/primitive";
import { useId, useRef, useState } from "react";
import { useFormats } from "../../../format";
import { partClassName } from "../../../styles/part-class-name";
import {
  resolveStatusLabel,
  StatusLabel,
  type StatusLabelValue,
} from "../status-label/status-label";
import styles from "./halo.module.css";

export type HaloChange = {
  id: string;
  actor: string;
  time: string;
} & ({ status: StatusLabelValue; previousStatus: string } | { text: string });

export type HaloProps = Omit<PartProps<"div">, "children"> & {
  name: string;
  detail: string;
  /** Supply unseen changes in display order, with the lead change first. */
  changes: readonly HaloChange[];
  onOpen: () => void;
  /** Called with the newly seen IDs when the object is encountered. */
  onSeen?: (ids: readonly string[]) => void;
};

function describeChange(t: Translate, change: HaloChange) {
  if ("status" in change) {
    const status = resolveStatusLabel(t, change.status)?.label;
    return status
      ? t("ui.compositions.halo.statusChanged", {
          status,
          previous: change.previousStatus,
          actor: change.actor,
          time: change.time,
        })
      : t("ui.compositions.halo.statusWas", {
          previous: change.previousStatus,
          actor: change.actor,
          time: change.time,
        });
  }
  return t("ui.compositions.halo.textChange", {
    text: change.text,
    actor: change.actor,
    time: change.time,
  });
}

function ChangeLine({ change }: { change: HaloChange }) {
  const t = useTranslations();
  return (
    <span className={styles.line}>
      {"status" in change ? (
        <>
          <StatusLabel {...change.status} />
          <span>
            {t.rich("ui.compositions.halo.was", {
              status: change.previousStatus,
              strong: (chunks) => <strong>{chunks}</strong>,
            })}
          </span>
        </>
      ) : (
        <strong>{change.text}</strong>
      )}
      <span>{change.actor}</span>
      <span className={styles.time}>{change.time}</span>
    </span>
  );
}

export function Halo({
  name,
  detail,
  changes,
  onOpen,
  onSeen,
  className,
  render,
  ...props
}: HaloProps) {
  const t = useTranslations();
  const formats = useFormats();
  const id = useId();
  const more = useRef<HTMLButtonElement>(null);
  const seen = useRef<ReadonlySet<string>>(new Set());
  const [seenIds, setSeenIds] = useState<ReadonlySet<string>>(() => new Set());
  const [expanded, setExpanded] = useState(false);
  const [focusedChanges, setFocusedChanges] = useState<readonly HaloChange[]>(
    [],
  );
  const unseen = changes.filter(({ id }) => !seenIds.has(id));
  const [first, ...rest] = unseen;
  const description = [...focusedChanges, ...unseen];

  function markSeen(keepDescription: boolean) {
    const newlySeen = unseen.filter(({ id }) => !seen.current.has(id));
    if (!newlySeen.length) return;

    if (keepDescription) {
      // The focused opener still describes changes after its visible lines clear.
      setFocusedChanges((previous) => [...previous, ...newlySeen]);
    }
    const ids = newlySeen.map(({ id }) => id);
    seen.current = new Set([...seen.current, ...ids]);
    setSeenIds(seen.current);
    setExpanded(false);
    onSeen?.(ids);
  }

  const restCount = formats.number(rest.length);
  const moreLabel = expanded
    ? t("ui.compositions.halo.fewer")
    : t("ui.compositions.halo.more", { number: rest.length, count: restCount });
  const moreAriaLabel = expanded
    ? t("ui.compositions.halo.fewerFor", { name })
    : t("ui.compositions.halo.moreFor", {
        number: rest.length,
        count: restCount,
        name,
      });
  const own = {
    className: partClassName(styles.row, className),
    "data-seen": first ? undefined : "",
    children: (
      <>
        {rest.length > 0 && (
          <button
            ref={more}
            type="button"
            className={styles.more}
            aria-label={moreAriaLabel}
            aria-expanded={expanded}
            aria-controls={`${id}-more`}
            onClick={() => {
              setExpanded(!expanded);
            }}
          >
            {moreLabel}
          </button>
        )}
        <button
          type="button"
          className={styles.open}
          aria-describedby={description.length ? `${id}-changes` : undefined}
          onPointerEnter={(event) => {
            if (
              event.pointerType === "mouse" &&
              !more.current?.matches(":focus")
            ) {
              markSeen(event.currentTarget.matches(":focus"));
            }
          }}
          onFocus={() => {
            markSeen(true);
          }}
          onBlur={() => {
            setFocusedChanges([]);
          }}
          onClick={(event) => {
            markSeen(event.currentTarget.matches(":focus"));
            onOpen();
          }}
        >
          <span>{name}</span>
          <small className={styles.detail}>{detail}</small>
        </button>
        {first && (
          <div className={styles.first}>
            <ChangeLine change={first} />
          </div>
        )}
        {rest.length > 0 && (
          <div id={`${id}-more`} className={styles.extra} hidden={!expanded}>
            {rest.map((change) => (
              <ChangeLine key={change.id} change={change} />
            ))}
          </div>
        )}
        <span id={`${id}-changes`} hidden>
          {description.map((change) => describeChange(t, change)).join(" ")}
        </span>
      </>
    ),
  };
  return renderElement("div", mergeProps(own, props), render);
}
