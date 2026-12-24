"use client";

import { useTranslations } from "#translator";
import type { Translate } from "../../../../messages";
import { Archive, Check, Copy, Ellipsis, Pin } from "lucide-react";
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

export function PinButton({
  className,
  objectName,
  pinned,
  onPinnedChange,
  disabled,
  pending,
}: PinButtonProps) {
  const id = useId();
  const button = useRef<HTMLButtonElement>(null);
  const feedback = usePinFeedback();

  function toggle() {
    if (disabled || pending || onPinnedChange(!pinned) === false) return;
    if (pinned) {
      feedback?.unpinned(id, `Unpinned ${objectName}`, () => {
        if (onPinnedChange(true, "undo") === false) return false;
        button.current?.focus({ preventScroll: true });
        feedback.announce(`Pinned ${objectName}`);
      });
    } else {
      feedback?.pinned(id, `Pinned ${objectName}`);
    }
  }

  return (
    <div className={cx(styles.control, className)}>
      <Button
        ref={button}
        className={styles.pin}
        type="button"
        leadingIcon={Pin}
        aria-label={`${pinned ? "Pinned" : "Pin"} ${objectName}`}
        aria-pressed={pinned}
        disabled={disabled}
        loading={pending}
        onClick={toggle}
      >
        {pinned ? "Pinned" : "Pin"}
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

function pinnedWords(t: Translate, targets: readonly PinTarget[]) {
  const places = new Map<string | undefined, string[]>([[undefined, []]]);
  for (const { label, pinned, pinnedBy } of targets)
    if (pinned) places.set(pinnedBy, [...(places.get(pinnedBy) ?? []), label]);
  return Array.from(places)
    .filter(([, names]) => names.length > 0)
    .map(([by, names]) => `to ${joinNames(t, names)}${by ? ` by ${by}` : ""}`)
    .join(", and ");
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

function targetAction({ label, pinned, disabled }: PinTarget) {
  if (pinned && disabled) return `Pinned to ${label}`;
  return pinned ? `Unpin from ${label}` : `Pin to ${label}`;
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
    const message = `Pinned to ${target.label}`;
    if (pinned) {
      feedback?.pinned(key, message);
      return;
    }
    feedback?.unpinned(key, `Unpinned from ${target.label}`, () => {
      if (onTargetChange(target.id, true, "undo") === false) return false;
      trigger.current?.focus({ preventScroll: true });
      feedback.announce(message);
    });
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
  const words = pinnedWords(t, targets);
  const tip = words ? `Pinned ${words}` : "Pin";
  const name = words ? `Pinned ${objectName} ${words}` : `Pin ${objectName}`;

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
            data-pinned={words ? "" : undefined}
          />
        }
      />
      <MenuContent aria-label={`Pin ${objectName}`}>
        <MenuGroup>
          <MenuGroupLabel>Pin {objectName}</MenuGroupLabel>
          {targets.map((target) => (
            <MenuCheckboxItem
              key={target.id}
              value={target.id}
              label={targetAction(target)}
              checked={target.pinned}
              disabled={target.disabled}
              closeOnSelect
              onCheckedChange={(pinned) => {
                changeTarget(target, pinned);
              }}
            >
              <Icon icon={Pin} />
              <span className={styles.targetText}>
                {targetAction(target)}
                {target.pinned && target.pinnedBy && (
                  <small className={styles.pinnedBy}>
                    Pinned by {target.pinnedBy}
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
  const feedback = usePinFeedback();
  const heading = useRef<HTMLHeadingElement>(null);
  const buttons = useRef(new Map<string, HTMLButtonElement>());
  const nextFocus = useRef<string | null | undefined>(undefined);
  const pinned = items.filter((item) => item.pinned);

  useLayoutEffect(() => {
    if (nextFocus.current === undefined) return;
    const target = nextFocus.current && buttons.current.get(nextFocus.current);
    (target || heading.current)?.focus({ preventScroll: true });
    nextFocus.current = undefined;
  }, [items]);

  function unpin(item: PinnedItem, index: number) {
    if (onPinnedChange(item.id, false) === false) return;
    const active = buttons.current.get(item.id);
    if (active && active === active.ownerDocument.activeElement) {
      nextFocus.current = (pinned[index + 1] ?? pinned[index - 1])?.id ?? null;
    }
    feedback?.unpinned(`${id}-${item.id}`, `Unpinned ${item.name}`, () => {
      if (onPinnedChange(item.id, true, "undo") === false) return false;
      if (heading.current) nextFocus.current = item.id;
      feedback.announce(`Pinned ${item.name}`);
    });
  }

  const rows =
    pinned.length > 0 ? (
      <ul className={phone ? styles.phoneList : styles.list}>
        {pinned.map((item, index) => (
          <li
            className={phone ? styles.phoneListItem : styles.listItem}
            key={item.id}
          >
            <span className={styles.listName}>
              {item.name}
              <small className={styles.summary}>
                {item.kind} · {item.space} · pinned by {item.pinnedBy}
              </small>
            </span>
            <Button
              size="sm"
              variant="ghost"
              type="button"
              ref={(element) => {
                if (element) buttons.current.set(item.id, element);
                else buttons.current.delete(item.id);
              }}
              aria-label={`Unpin ${item.name}`}
              data-pin-id={item.id}
              onClick={() => {
                unpin(item, index);
              }}
            >
              Unpin
            </Button>
          </li>
        ))}
      </ul>
    ) : (
      <p className={styles.empty}>
        Nothing pinned. Pin a goal, task or Knowledge entry to keep it here.
      </p>
    );

  return (
    <Tray
      aria-labelledby={id}
      className={className}
      data-phone={phone || undefined}
    >
      <TrayHeader
        icon={Pin}
        heading={
          <h2 id={id} ref={heading} tabIndex={-1}>
            Pinned
          </h2>
        }
        actions={<span className={styles.count}>{pinned.length}</span>}
      />
      {phone ? rows : <Card size="tight">{rows}</Card>}
    </Tray>
  );
}

export type PinMoreSheetProps = RecordPinControls &
  Pick<PhoneSheetProps, "open" | "defaultOpen" | "onOpenChange"> & {
    className?: string;
    children?: (trigger: ReactNode) => ReactNode;
    trigger?: ReactElement;
    actions?: ReactNode;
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
  onCopyLink,
  onArchive,
  ...openProps
}: PinMoreSheetProps) {
  const id = useId();
  const triggerButton = useRef<HTMLButtonElement>(null);
  const changeTarget = useTargetChange(onTargetChange, triggerButton);
  const trigger = (
    <PhoneSheetTrigger
      ref={triggerButton}
      render={
        triggerElement ?? <IconButton icon={Ellipsis} label="More" size="sm" />
      }
    />
  );

  return (
    <PhoneSheet {...openProps}>
      {children ? children(trigger) : trigger}
      <PhoneSheetContent
        className={className}
        title={
          <>
            <VisuallyHidden>More</VisuallyHidden>
            <span className={styles.sheetCaption}>{objectName}</span>
          </>
        }
        initialFocus="content"
        finalFocus={() => triggerButton.current}
      >
        <div role="group" aria-labelledby={id} className={styles.sheetGroup}>
          <span id={id} className={styles.sheetLabel}>
            Pin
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
                {targetAction(target)}
                {target.pinned && target.pinnedBy && (
                  <small className={styles.pinnedBy}>
                    Pinned by {target.pinnedBy}
                  </small>
                )}
              </span>
              {target.pinned && <Icon icon={Check} className={styles.check} />}
            </PhoneSheetAction>
          ))}
        </div>
        {(actions === undefined || Boolean(actions)) && <hr />}
        {actions === undefined ? (
          <>
            <PhoneSheetAction
              icon={Copy}
              onClick={(event) => {
                if (onCopyLink) onCopyLink();
                else event.preventDefault();
              }}
            >
              Copy link
            </PhoneSheetAction>
            <hr />
            <PhoneSheetAction
              icon={Archive}
              onClick={(event) => {
                if (onArchive) onArchive();
                else event.preventDefault();
              }}
            >
              Archive
            </PhoneSheetAction>
          </>
        ) : (
          actions
        )}
      </PhoneSheetContent>
    </PhoneSheet>
  );
}
