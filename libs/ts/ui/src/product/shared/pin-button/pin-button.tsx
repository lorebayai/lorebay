"use client";

import { useTranslations } from "#translator";
import type { Translate } from "../../../../messages";
import { Archive, Check, Copy, Ellipsis, Pin } from "lucide-react";
import { useFormats } from "../../../format";
import {
  useId,
  useLayoutEffect,
  useRef,
  type ComponentProps,
  type ReactElement,
  type ReactNode,
  type RefObject,
} from "react";
import { Icon } from "../../../icon";
import { RequestRowHeld } from "../../requests/request-row/request-row-held";
import {
  PhoneSheet,
  PhoneSheetAction,
  PhoneSheetContent,
  PhoneSheetTrigger,
  type PhoneSheetProps,
} from "../../../patterns/phone-sheet";
import { Button } from "../../../primitives/button";
import { Card } from "../../../primitives/card";
import { IconButton } from "../../../primitives/icon-button";
import { Notice } from "../../../primitives/notice";
import {
  Menu,
  MenuCheckboxItem,
  MenuContent,
  MenuGroup,
  MenuGroupLabel,
  MenuItemIndicator,
  MenuTrigger,
  type MenuProps,
} from "../../../primitives/menu";
import {
  Tooltip,
  TooltipContent,
  TooltipTrigger,
} from "../../../primitives/tooltip";
import { Tray, TrayHeader } from "../../../primitives/tray";
import { VisuallyHidden } from "../../../primitives/visually-hidden";
import { cx } from "../../../styles/cx";
import { joinNames } from "../join-names";
import { usePinFeedback, type PinMutationResult } from "./pin-feedback";
import styles from "./pin-button.module.css";

export interface PinButtonProps {
  className?: string;
  objectName: string;
  pinned: boolean;
  onPinnedChange: (pinned: boolean, intent?: "undo") => PinMutationResult;
  disabled?: boolean;
  pending?: boolean;
}

const isolate = (text: string) => `\u2068${text}\u2069`;
const bdi = (value: ReactNode) => <bdi>{value}</bdi>;

function PinNotice({
  kind,
  name,
}: {
  kind: "pinnedName" | "unpinnedName" | "pinnedTo" | "unpinnedFrom";
  name: string;
}) {
  const t = useTranslations();
  if (kind === "pinnedTo")
    return t.rich("ui.shared.pinButton.pinnedTo", { label: name, v: bdi });
  if (kind === "unpinnedFrom")
    return t.rich("ui.shared.pinButton.unpinnedFrom", { label: name, v: bdi });
  if (kind === "pinnedName")
    return t.rich("ui.shared.pinButton.pinnedName", { name, v: bdi });
  return t.rich("ui.shared.pinButton.unpinnedName", { name, v: bdi });
}

export function PinButton({
  className,
  objectName,
  pinned,
  onPinnedChange,
  disabled,
  pending,
}: PinButtonProps) {
  const t = useTranslations();
  const id = useId();
  const button = useRef<HTMLButtonElement>(null);
  const feedback = usePinFeedback();

  function toggle() {
    if (disabled || pending || onPinnedChange(!pinned) === false) return;
    if (pinned) {
      feedback?.unpinned(
        id,
        <PinNotice kind="unpinnedName" name={objectName} />,
        () => {
          if (onPinnedChange(true, "undo") === false) return false;
          button.current?.focus({ preventScroll: true });
          feedback.announce(<PinNotice kind="pinnedName" name={objectName} />);
        },
      );
    } else {
      feedback?.pinned(id, <PinNotice kind="pinnedName" name={objectName} />);
    }
  }

  return (
    <div className={cx(styles.control, className)}>
      <Button
        ref={button}
        className={styles.pin}
        type="button"
        leadingIcon={Pin}
        aria-label={t.markup(
          pinned
            ? "ui.shared.pinButton.pinnedName"
            : "ui.shared.pinButton.pinName",
          { name: objectName, v: isolate },
        )}
        aria-pressed={pinned}
        disabled={disabled}
        loading={pending}
        onClick={toggle}
      >
        {pinned
          ? t("ui.shared.pinButton.pinned")
          : t("ui.shared.pinButton.pin")}
      </Button>
    </div>
  );
}

export interface PinTarget {
  id: string;
  label: string;
  pinned: boolean;
  disabled?: boolean;
  /** Who pinned it here, when that isn't the reader. */
  pinnedBy?: string;
}

export interface RecordPinControls {
  objectName: string;
  targets: readonly PinTarget[];
  /** Absent when the reader can't change the pins. */
  onTargetChange?: (
    id: string,
    pinned: boolean,
    intent?: "undo",
  ) => PinMutationResult;
}

export type PinIconButtonProps = RecordPinControls &
  Pick<MenuProps, "open" | "defaultOpen" | "onOpenChange">;

function pinSummary(
  t: Translate,
  targets: readonly PinTarget[],
  objectName?: string,
) {
  const places = new Map<string | undefined, string[]>([[undefined, []]]);
  for (const { label, pinned, pinnedBy } of targets)
    if (pinned) places.set(pinnedBy, [...(places.get(pinnedBy) ?? []), label]);
  const groups = Array.from(places).filter(([, names]) => names.length > 0);
  if (groups.length === 0) return undefined;

  const isolatePlaces = (names: readonly string[]) =>
    joinNames(
      t,
      names.map((name) => `\u2068${name}\u2069`),
    );

  if (groups.length === 1 && groups[0]) {
    const [by, names] = groups[0];
    const joined = isolatePlaces(names);
    if (objectName !== undefined) {
      return by
        ? t("ui.shared.pinButton.pinnedNameToPlacesBy", {
            name: objectName,
            places: joined,
            by,
          })
        : t("ui.shared.pinButton.pinnedNameToPlaces", {
            name: objectName,
            places: joined,
          });
    }
    return by
      ? t("ui.shared.pinButton.pinnedToPlacesBy", { places: joined, by })
      : t("ui.shared.pinButton.pinnedToPlaces", { places: joined });
  }
  if (groups.length === 2 && groups[0] && groups[1]) {
    const [first, second] = groups;
    const values = {
      firstBy: first[0] ? "yes" : "no",
      firstPlaces: isolatePlaces(first[1]),
      firstAuthor: first[0] ?? "",
      secondPlaces: isolatePlaces(second[1]),
      secondAuthor: second[0] ?? "",
    };
    return objectName !== undefined
      ? t("ui.shared.pinButton.pinnedNameTwoGroups", {
          name: objectName,
          ...values,
        })
      : t("ui.shared.pinButton.pinnedTwoGroups", values);
  }
  const allPlaces = isolatePlaces(groups.flatMap(([, names]) => names));
  return objectName !== undefined
    ? t("ui.shared.pinButton.pinnedNameToPlaces", {
        name: objectName,
        places: allPlaces,
      })
    : t("ui.shared.pinButton.pinnedToPlaces", { places: allPlaces });
}

/** The pins as a reader sees them: only what is pinned, and by whom, when they can't change it. */
export function readerPin(
  pin: RecordPinControls | undefined,
  canChange: boolean,
): RecordPinControls | undefined {
  if (!pin) return undefined;
  if (
    canChange &&
    pin.onTargetChange &&
    pin.targets.some(({ disabled }) => !disabled)
  )
    return pin;
  const pinned = pin.targets
    .filter((target) => target.pinned)
    .map((target) => ({ ...target, disabled: true }));
  return pinned.length
    ? { objectName: pin.objectName, targets: pinned }
    : undefined;
}

function targetAction(t: Translate, { label, pinned, disabled }: PinTarget) {
  if (pinned && disabled)
    return t.markup("ui.shared.pinButton.pinnedTo", { label, v: isolate });
  return t.markup(
    pinned ? "ui.shared.pinButton.unpinFrom" : "ui.shared.pinButton.pinTo",
    { label, v: isolate },
  );
}

function targetActionRich(
  t: Translate,
  { label, pinned, disabled }: PinTarget,
) {
  if (pinned && disabled)
    return t.rich("ui.shared.pinButton.pinnedTo", { label, v: bdi });
  return t.rich(
    pinned ? "ui.shared.pinButton.unpinFrom" : "ui.shared.pinButton.pinTo",
    { label, v: bdi },
  );
}

function useTargetChange(
  onTargetChange: RecordPinControls["onTargetChange"],
  trigger: RefObject<HTMLButtonElement | null>,
) {
  const id = useId();
  const feedback = usePinFeedback();

  return (target: PinTarget, pinned: boolean) => {
    if (!onTargetChange || onTargetChange(target.id, pinned) === false) return;
    const key = `${id}-${target.id}`;
    const message = <PinNotice kind="pinnedTo" name={target.label} />;
    if (pinned) {
      feedback?.pinned(key, message);
      return;
    }
    feedback?.unpinned(
      key,
      <PinNotice kind="unpinnedFrom" name={target.label} />,
      () => {
        if (onTargetChange(target.id, true, "undo") === false) return false;
        trigger.current?.focus({ preventScroll: true });
        feedback.announce(message);
      },
    );
  };
}

type PinTriggerProps = Omit<
  ComponentProps<typeof TooltipTrigger>,
  "children" | "render"
> & {
  name: string;
  tip: string;
  readOnly?: boolean;
  "data-pinned"?: string;
};

function PinTrigger({ name, tip, readOnly, ...props }: PinTriggerProps) {
  return (
    <Tooltip toggleable={readOnly}>
      <TooltipTrigger
        {...props}
        render={(triggerProps) => (
          // The name already holds the tip's words.
          <IconButton
            {...triggerProps}
            className={cx(
              typeof triggerProps.className === "string" &&
                triggerProps.className,
              styles.pinIcon,
            )}
            icon={Pin}
            label={name}
            aria-describedby={undefined}
            aria-disabled={readOnly || undefined}
          />
        )}
      />
      <TooltipContent align="center" sideOffset={6} aria-hidden="true">
        {tip}
      </TooltipContent>
    </Tooltip>
  );
}

export function PinIconButton({
  objectName,
  targets,
  onTargetChange,
  ...openProps
}: PinIconButtonProps) {
  const t = useTranslations();
  const trigger = useRef<HTMLButtonElement>(null);
  const changeTarget = useTargetChange(onTargetChange, trigger);
  const tipSummary = pinSummary(t, targets);
  const nameSummary = pinSummary(t, targets, objectName);
  const tip = tipSummary ?? t("ui.shared.pinButton.pin");
  const name =
    nameSummary ??
    t.markup("ui.shared.pinButton.pinName", { name: objectName, v: isolate });
  const pinObjectLabel = t.markup("ui.shared.pinButton.pinName", {
    name: objectName,
    v: isolate,
  });

  if (!onTargetChange) {
    return <PinTrigger name={name} tip={tip} readOnly data-pinned="" />;
  }

  const [single] = targets.length === 1 ? targets : [];
  if (single) {
    return (
      <PinTrigger
        ref={trigger}
        name={name}
        tip={tip}
        aria-pressed={single.pinned}
        onClick={() => {
          if (!single.disabled) changeTarget(single, !single.pinned);
        }}
      />
    );
  }

  return (
    <Menu presentation="popover" {...openProps}>
      <MenuTrigger
        ref={trigger}
        render={
          <PinTrigger
            name={name}
            tip={tip}
            data-pinned={tipSummary ? "" : undefined}
          />
        }
      />
      <MenuContent aria-label={pinObjectLabel}>
        <MenuGroup>
          <MenuGroupLabel>
            {t.rich("ui.shared.pinButton.pinName", {
              name: objectName,
              v: bdi,
            })}
          </MenuGroupLabel>
          {targets.map((target) => (
            <MenuCheckboxItem
              key={target.id}
              value={target.id}
              label={targetAction(t, target)}
              checked={target.pinned}
              disabled={target.disabled}
              closeOnSelect
              onCheckedChange={(pinned) => {
                changeTarget(target, pinned);
              }}
            >
              <Icon icon={Pin} />
              <span className={styles.targetText}>
                {targetActionRich(t, target)}
                {target.pinned && target.pinnedBy && (
                  <small className={styles.pinnedBy}>
                    {t.rich("ui.shared.pinButton.pinnedBy", {
                      name: target.pinnedBy,
                      v: bdi,
                    })}
                  </small>
                )}
              </span>
              <MenuItemIndicator />
            </MenuCheckboxItem>
          ))}
        </MenuGroup>
      </MenuContent>
    </Menu>
  );
}

export interface PinnedItem {
  id: string;
  name: string;
  kind: string;
  space: string;
  pinnedBy: string;
  pinned: boolean;
  /** The row's control was pressed and waits for its answer. */
  pending?: boolean;
  /** Set on an item unpinned just now: its row offers Undo until then. */
  undoUntil?: number;
  /** Why the last change to this pin didn't happen. */
  error?: string;
}

export interface PinnedListProps {
  /** Supply the items in pin order. */
  items: readonly PinnedItem[];
  onPinnedChange: (
    id: string,
    pinned: boolean,
    intent?: "undo",
  ) => PinMutationResult;
  className?: string;
  phone?: boolean;
}

export function PinnedList({
  items,
  onPinnedChange,
  className,
  phone,
}: PinnedListProps) {
  const id = useId();
  const t = useTranslations();
  const formats = useFormats();
  const feedback = usePinFeedback();
  const heading = useRef<HTMLHeadingElement>(null);
  // Each row's one control, Unpin or Undo.
  const buttons = useRef(new Map<string, HTMLButtonElement>());
  // The rows to try in turn once the items change.
  const nextFocus = useRef<readonly (string | undefined)[]>(undefined);
  const focused = useRef<string>(undefined);
  const shown = items.filter(
    (item) => item.pinned || item.undoUntil !== undefined || item.error,
  );
  const pinned = shown.filter(
    (item) => item.pinned && item.undoUntil === undefined,
  );

  useLayoutEffect(() => {
    // Else follow the focused row, whose control was swapped or which left.
    const lost = focused.current && document.activeElement === document.body;
    const rows = nextFocus.current ?? (lost ? [focused.current] : undefined);
    if (!rows) return;
    const target = rows
      .map((row) => row && buttons.current.get(row))
      .find(Boolean);
    // A removed button fires no blur, so only a new focus may name a row again.
    if (lost) focused.current = undefined;
    (target || heading.current)?.focus({ preventScroll: true });
    nextFocus.current = undefined;
  }, [items]);

  function button(row: string) {
    return (element: HTMLButtonElement | null) => {
      if (element) buttons.current.set(row, element);
      else buttons.current.delete(row);
    };
  }

  function unpin(item: PinnedItem) {
    if (onPinnedChange(item.id, false) === false) return;
    const active = buttons.current.get(item.id);
    if (active && active === active.ownerDocument.activeElement) {
      const index = pinned.indexOf(item);
      nextFocus.current = [
        item.id,
        pinned[index + 1]?.id,
        pinned[index - 1]?.id,
      ];
    }
    feedback?.unpinned(
      `${id}-${item.id}`,
      <PinNotice kind="unpinnedName" name={item.name} />,
      () => {
        if (onPinnedChange(item.id, true, "undo") === false) return false;
        if (heading.current) nextFocus.current = [item.id];
        feedback.announce(<PinNotice kind="pinnedName" name={item.name} />);
      },
    );
  }

  const rows =
    shown.length > 0 ? (
      <ul className={phone ? styles.phoneList : styles.list}>
        {shown.map((item) => (
          <li
            className={phone ? styles.phoneListItem : styles.listItem}
            key={item.id}
            onFocus={() => {
              focused.current = item.id;
            }}
            onBlur={() => {
              focused.current = undefined;
            }}
          >
            {item.undoUntil !== undefined ? (
              <RequestRowHeld
                className={styles.wholeRow}
                variant="line"
                size="sm"
                verb={t("ui.shared.pinnedList.unpinned")}
                detail={<bdi>{item.name}</bdi>}
                until={item.undoUntil}
                undoRef={button(item.id)}
                undoPending={item.pending}
                undoLabel={t("ui.shared.pinnedList.undo")}
                undoHint={t("ui.shared.pinnedList.undoHint")}
                silent
                paused={item.pending || Boolean(item.error)}
                onUndo={() => {
                  onPinnedChange(item.id, true, "undo");
                }}
              />
            ) : (
              <>
                <span className={styles.listName}>
                  <bdi>{item.name}</bdi>
                  <small className={styles.summary}>
                    {item.kind} · <bdi>{item.space}</bdi> ·{" "}
                    {item.pinned
                      ? t.rich("ui.shared.pinnedList.pinnedBy", {
                          name: item.pinnedBy,
                          v: bdi,
                        })
                      : t("ui.shared.pinnedList.unpinned")}
                  </small>
                </span>
                {item.pinned && (
                  <Button
                    size="sm"
                    variant="ghost"
                    type="button"
                    ref={button(item.id)}
                    loading={item.pending}
                    aria-label={t("ui.shared.pinnedList.unpinName", {
                      name: item.name,
                    })}
                    data-pin-id={item.id}
                    onClick={() => {
                      unpin(item);
                    }}
                  >
                    {t("ui.shared.pinnedList.unpin")}
                  </Button>
                )}
              </>
            )}
            {item.error && (
              <Notice tone="danger" role="alert" className={styles.wholeRow}>
                <bdi>{item.error}</bdi>
              </Notice>
            )}
          </li>
        ))}
      </ul>
    ) : (
      <p className={styles.empty}>{t("ui.shared.pinnedList.empty")}</p>
    );

  return (
    <Tray
      render={<div />}
      className={className}
      data-phone={phone || undefined}
    >
      <TrayHeader
        icon={Pin}
        heading={
          <h2 ref={heading} tabIndex={-1}>
            {t("ui.shared.pinnedList.heading")}
          </h2>
        }
        actions={
          <span className={styles.count}>{formats.number(pinned.length)}</span>
        }
      />
      {phone ? rows : <Card size="tight">{rows}</Card>}
      {/* A region that was there before the row, or screen readers miss it. */}
      <VisuallyHidden role="status" aria-atomic={false}>
        {shown.map(
          (item) =>
            item.undoUntil !== undefined && (
              <span key={item.id}>
                {t.rich("ui.shared.pinnedList.removed", {
                  name: item.name,
                  v: bdi,
                })}{" "}
              </span>
            ),
        )}
      </VisuallyHidden>
    </Tray>
  );
}

export type PinMenuItemsProps = Pick<
  RecordPinControls,
  "targets" | "onTargetChange"
> & {
  origin: RefObject<HTMLButtonElement | null>;
};

export function PinMenuItems({
  targets,
  onTargetChange,
  origin,
}: PinMenuItemsProps) {
  const t = useTranslations();
  const changeTarget = useTargetChange(onTargetChange, origin);
  if (!targets.length) return null;
  return (
    <MenuGroup>
      <MenuGroupLabel>{t("ui.shared.pinMoreSheet.pin")}</MenuGroupLabel>
      {targets.map((target) => (
        <MenuCheckboxItem
          key={target.id}
          value={target.id}
          checked={target.pinned}
          disabled={target.disabled}
          onCheckedChange={(checked) => {
            changeTarget(target, checked);
          }}
        >
          <span className={styles.targetText}>
            {targetActionRich(t, target)}
            {target.pinned && target.pinnedBy && (
              <small className={styles.pinnedBy}>
                {t.rich("ui.shared.pinButton.pinnedBy", {
                  name: target.pinnedBy,
                  v: bdi,
                })}
              </small>
            )}
          </span>
          <MenuItemIndicator />
        </MenuCheckboxItem>
      ))}
    </MenuGroup>
  );
}

export type PinMoreSheetProps = RecordPinControls &
  Pick<PhoneSheetProps, "open" | "defaultOpen" | "onOpenChange"> & {
    className?: string;
    children?: (trigger: ReactNode) => ReactNode;
    trigger?: ReactElement;
    actions?: ReactNode;
    actionsFirst?: boolean;
    beforePins?: ReactNode;
    onCopyLink?: () => void;
    onArchive?: () => void;
  };

export function PinMoreSheet({
  objectName,
  targets,
  onTargetChange,
  children,
  className,
  trigger: triggerElement,
  actions,
  actionsFirst = false,
  beforePins,
  onCopyLink,
  onArchive,
  ...openProps
}: PinMoreSheetProps) {
  const t = useTranslations();
  const id = useId();
  const triggerButton = useRef<HTMLButtonElement>(null);
  const changeTarget = useTargetChange(onTargetChange, triggerButton);
  const moreLabel = t("ui.shared.pinMoreSheet.more");
  const trigger = (
    <PhoneSheetTrigger
      ref={triggerButton}
      render={
        triggerElement ?? (
          <IconButton icon={Ellipsis} label={moreLabel} size="sm" />
        )
      }
    />
  );

  const pinGroup = (
    <div role="group" aria-labelledby={id} className={styles.sheetGroup}>
      <span id={id} className={styles.sheetLabel}>
        {t("ui.shared.pinMoreSheet.pin")}
      </span>
      {targets.map((target) => (
        <PhoneSheetAction
          key={target.id}
          icon={Pin}
          disabled={target.disabled}
          onClick={() => {
            changeTarget(target, !target.pinned);
          }}
        >
          <span className={styles.targetText}>
            {targetActionRich(t, target)}
            {target.pinned && target.pinnedBy && (
              <small className={styles.pinnedBy}>
                {t.rich("ui.shared.pinButton.pinnedBy", {
                  name: target.pinnedBy,
                  v: bdi,
                })}
              </small>
            )}
          </span>
          {target.pinned && <Icon icon={Check} className={styles.check} />}
        </PhoneSheetAction>
      ))}
    </div>
  );
  const actionList =
    actions === undefined ? (
      <>
        <PhoneSheetAction
          icon={Copy}
          onClick={(event) => {
            if (onCopyLink) onCopyLink();
            else event.preventDefault();
          }}
        >
          {t("ui.shared.pinMoreSheet.copyLink")}
        </PhoneSheetAction>
        <hr />
        <PhoneSheetAction
          icon={Archive}
          onClick={(event) => {
            if (onArchive) onArchive();
            else event.preventDefault();
          }}
        >
          {t("ui.shared.pinMoreSheet.archive")}
        </PhoneSheetAction>
      </>
    ) : (
      actions
    );
  const hasActions = actions === undefined || Boolean(actions);

  return (
    <PhoneSheet {...openProps}>
      {children ? children(trigger) : trigger}
      <PhoneSheetContent
        className={className}
        title={
          <>
            <VisuallyHidden>{moreLabel}</VisuallyHidden>
            <span className={styles.sheetCaption}>{objectName}</span>
          </>
        }
        initialFocus="content"
        finalFocus={() => triggerButton.current}
      >
        {actionsFirst ? (
          <>
            {hasActions && actionList}
            {hasActions && <hr />}
            {pinGroup}
          </>
        ) : (
          <>
            {beforePins}
            {pinGroup}
            {hasActions && <hr />}
            {actionList}
          </>
        )}
      </PhoneSheetContent>
    </PhoneSheet>
  );
}
