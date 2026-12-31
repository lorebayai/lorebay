"use client";

import { useTranslations } from "#translator";
import { Button } from "@ui-sdk/react/button";
import { FileText, History, ListChecks, Quote, Trash, X } from "lucide-react";
import { useRef, useState, type ReactNode } from "react";
import { Icon } from "../../../icon";
import { Link } from "../../../primitives/link";
import { VisuallyHidden } from "../../../primitives/visually-hidden";
import { cx } from "../../../styles/cx";
import styles from "./anchor-chip.module.css";

export type AnchorVersion = { id: string; label: string };

type AnchorIdentity = {
  /** Identifies this anchor selection. */
  id: string;
  objectId: string;
  title: string;
};

type VersionedAnchor = AnchorIdentity & {
  version: AnchorVersion;
  latestVersion?: AnchorVersion & { href: string };
};

export type SelectionAnchor = VersionedAnchor & {
  kind: "selection";
  text: string;
  textStyle?: "code" | "prose";
};

export type SuggestionAnchor =
  | (AnchorIdentity & {
      kind: "record";
      recordKey: string;
      deleted?: boolean;
    })
  | (VersionedAnchor & { kind: "file" })
  | SelectionAnchor;

type AnchorListPresentation =
  | { variant?: "chip"; anchors: readonly SuggestionAnchor[] }
  | { variant: "quote"; anchors: readonly SelectionAnchor[] };

export type AnchorChipLabels = {
  selectedIn: (version: string, latest: string) => string;
  lookAt: (latest: string) => string;
  remove: (name: string) => string;
  removeQuote: string;
  removeSelection: string;
  quoteRemoved: string;
  anchorRemoved: string;
  deleted: string;
};

export type AnchorChipListProps = AnchorListPresentation & {
  className?: string;
  size?: "regular" | "phone";
  disabled?: boolean;
  /** Remove this selection ID from the controlled anchors immediately. */
  onRemove: (id: string) => void;
  /** Focus the host's fallback when the last focused remove control disappears. */
  focusFallback: () => void;
  labels?: Partial<AnchorChipLabels>;
};

type DisplayedAnchor = { anchor: SuggestionAnchor; generation?: number };
type LeavingAnchor = DisplayedAnchor & { index: number; generation: number };

function newerVersion(anchor: SuggestionAnchor) {
  if (anchor.kind === "record") return undefined;
  const latest = anchor.latestVersion;
  return latest && latest.id !== anchor.version.id ? latest : undefined;
}

function versionNotice(
  anchor: VersionedAnchor,
  disabled: boolean,
  labels: AnchorChipLabels,
) {
  const latest = anchor.latestVersion;
  if (!latest || latest.id === anchor.version.id) return null;

  const label = labels.lookAt(latest.label);
  return (
    <>
      <span className={styles.note}>
        {labels.selectedIn(anchor.version.label, latest.label)}
      </span>
      {disabled ? (
        <span className={styles.versionLink} aria-disabled="true">
          {label}
        </span>
      ) : (
        <Link href={latest.href}>{label}</Link>
      )}
    </>
  );
}

function removeName(
  anchor: SuggestionAnchor,
  variant: "chip" | "quote",
  labels: AnchorChipLabels,
) {
  if (variant === "quote") return labels.removeQuote;
  if (anchor.kind === "record") return labels.remove(anchor.title);
  if (anchor.kind === "selection") return labels.removeSelection;
  return labels.remove(
    newerVersion(anchor)
      ? anchor.title
      : `${anchor.title} ${anchor.version.label}`,
  );
}

function AnchorChip({
  anchor,
  disabled,
  remove,
  labels,
}: {
  anchor: SuggestionAnchor;
  disabled: boolean;
  remove: ReactNode;
  labels: AnchorChipLabels;
}) {
  const outdated = anchor.kind !== "record" && newerVersion(anchor);
  const deleted = anchor.kind === "record" && anchor.deleted;
  const icon = deleted
    ? Trash
    : outdated
      ? History
      : anchor.kind === "record"
        ? ListChecks
        : anchor.kind === "file"
          ? FileText
          : Quote;

  return (
    <div
      className={styles.chip}
      data-variant={anchor.kind}
      data-state={deleted ? "deleted" : outdated ? "outdated" : undefined}
    >
      <Icon icon={icon} className={styles.kindIcon} />
      {outdated ? (
        <span className={styles.versionDetails}>
          <span className={styles.label}>{anchor.title}</span>
          {versionNotice(anchor, disabled, labels)}
        </span>
      ) : (
        <>
          {deleted ? (
            <s className={styles.label}>{anchor.title}</s>
          ) : (
            <span
              className={styles.label}
              data-code={
                anchor.kind === "selection" && anchor.textStyle === "code"
                  ? ""
                  : undefined
              }
            >
              {anchor.kind === "selection" ? anchor.text : anchor.title}
            </span>
          )}
          {deleted ? (
            <span className={styles.note}>{labels.deleted}</span>
          ) : (
            <span className={styles.version}>
              {anchor.kind === "record"
                ? anchor.recordKey
                : anchor.version.label}
            </span>
          )}
        </>
      )}
      {remove}
    </div>
  );
}

function AnchorQuote({
  anchor,
  disabled,
  remove,
  labels,
}: {
  anchor: SelectionAnchor;
  disabled: boolean;
  remove: ReactNode;
  labels: AnchorChipLabels;
}) {
  return (
    <div className={styles.quote} data-variant="quote">
      <div className={styles.quoteHeader}>
        <Icon icon={Quote} className={styles.kindIcon} />
        <span className={styles.label}>{anchor.title}</span>
        <span className={styles.version}>{anchor.version.label}</span>
        {remove}
      </div>
      <blockquote
        className={styles.excerpt}
        data-code={anchor.textStyle === "code" ? "" : undefined}
      >
        {anchor.text}
      </blockquote>
      {newerVersion(anchor) && (
        <div className={styles.versionDetails}>
          {versionNotice(anchor, disabled, labels)}
        </div>
      )}
    </div>
  );
}

export function AnchorChipList({
  anchors,
  className,
  variant = "chip",
  size = "regular",
  disabled = false,
  onRemove,
  focusFallback,
  labels: labelOverrides,
}: AnchorChipListProps) {
  const t = useTranslations();
  const labels: AnchorChipLabels = {
    selectedIn: (version, latest) =>
      t("ui.compositions.anchorChip.selectedIn", { version, latest }),
    lookAt: (latest) => t("ui.compositions.anchorChip.lookAt", { latest }),
    remove: (name) => t("ui.compositions.anchorChip.remove", { name }),
    removeQuote: t("ui.compositions.anchorChip.removeQuote"),
    removeSelection: t("ui.compositions.anchorChip.removeSelection"),
    quoteRemoved: t("ui.compositions.anchorChip.quoteRemoved"),
    anchorRemoved: t("ui.compositions.anchorChip.anchorRemoved"),
    deleted: t("ui.compositions.anchorChip.deleted"),
    ...labelOverrides,
  };
  const [leaving, setLeaving] = useState<LeavingAnchor[]>([]);
  const [announcement, setAnnouncement] = useState(0);
  const buttons = useRef(new Map<string, HTMLButtonElement>());
  const exitGeneration = useRef(0);

  const selected = new Set(anchors.map(({ id }) => id));
  const outgoing = leaving.filter(({ anchor }) => !selected.has(anchor.id));
  if (outgoing.length !== leaving.length) setLeaving(outgoing);

  const displayed: DisplayedAnchor[] = anchors.map((anchor) => ({ anchor }));
  for (const item of outgoing) {
    displayed.splice(item.index, 0, item);
  }

  function remove(anchor: SuggestionAnchor, button: HTMLElement) {
    const doc = button.ownerDocument;
    if (disabled || !selected.has(anchor.id)) return;

    if (doc.activeElement === button) {
      const index = anchors.findIndex(({ id }) => id === anchor.id);
      const next = anchors[index + 1] ?? anchors[index - 1];
      if (next) buttons.current.get(next.id)?.focus({ preventScroll: true });
      else focusFallback();
    }

    const reducedMotion =
      doc.documentElement.dataset.motion === "reduce" ||
      doc.defaultView?.matchMedia("(prefers-reduced-motion: reduce)").matches;
    if (variant === "chip" && !reducedMotion) {
      const index = displayed.findIndex((item) => item.anchor.id === anchor.id);
      // A restored chip can leave again before the browser recalculates styles.
      const generation = ++exitGeneration.current;
      setLeaving((items) =>
        [...items, { anchor, index, generation }].sort(
          (a, b) => a.index - b.index,
        ),
      );
    }
    setAnnouncement((count) => count + 1);
    onRemove(anchor.id);
  }

  return (
    <>
      {displayed.length > 0 && (
        <ul
          role="list"
          className={cx(styles.list, className)}
          data-variant={variant}
          data-size={size}
        >
          {displayed.map(({ anchor, generation }) => {
            const exiting = generation !== undefined;
            const removeControl = (
              <Button
                ref={
                  exiting
                    ? undefined
                    : (button) => {
                        if (button) buttons.current.set(anchor.id, button);
                        else buttons.current.delete(anchor.id);
                      }
                }
                className={styles.remove}
                aria-label={removeName(anchor, variant, labels)}
                disabled={disabled}
                onClick={(event) => {
                  remove(anchor, event.currentTarget);
                }}
              >
                <Icon icon={X} className={styles.kindIcon} />
              </Button>
            );
            return (
              <li
                key={
                  exiting
                    ? `leaving:${String(generation)}`
                    : `anchor:${anchor.id}`
                }
                className={styles.item}
                inert={exiting}
                data-anchor-leaving={exiting ? "" : undefined}
                onAnimationEnd={(event) => {
                  if (event.currentTarget !== event.target || !exiting) return;
                  setLeaving((items) => {
                    const removed = items.find(
                      (item) => item.generation === generation,
                    );
                    if (!removed) return items;
                    return items
                      .filter((item) => item !== removed)
                      .map((item) =>
                        item.index > removed.index
                          ? { ...item, index: item.index - 1 }
                          : item,
                      );
                  });
                }}
              >
                {variant === "quote" && anchor.kind === "selection" ? (
                  <AnchorQuote
                    anchor={anchor}
                    disabled={disabled}
                    remove={removeControl}
                    labels={labels}
                  />
                ) : (
                  <AnchorChip
                    anchor={anchor}
                    disabled={disabled}
                    remove={removeControl}
                    labels={labels}
                  />
                )}
              </li>
            );
          })}
        </ul>
      )}
      <VisuallyHidden
        role="status"
        aria-live="polite"
        aria-atomic="false"
        aria-relevant="additions"
      >
        {announcement > 0 && (
          <span key={announcement}>
            {variant === "quote" ? labels.quoteRemoved : labels.anchorRemoved}
          </span>
        )}
      </VisuallyHidden>
    </>
  );
}
