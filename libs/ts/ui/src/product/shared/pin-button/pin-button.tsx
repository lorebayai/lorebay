"use client";

import { Archive, ChevronDown, Check, Copy, Ellipsis, Pin } from "lucide-react";
import {
  useId,
  useLayoutEffect,
  useRef,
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
import { Tray, TrayHeader } from "../../../primitives/tray";
import { VisuallyHidden } from "../../../primitives/visually-hidden";
import { cx } from "../../../styles/cx";
import { usePinFeedback, type PinMutationResult } from "./pin-feedback";
import styles from "./pin-button.module.css";

interface PinActionProps {
  objectName: string;
  pinned: boolean;
  onPinnedChange: (pinned: boolean, intent?: "undo") => PinMutationResult;
  attribution?: string;
  disabled?: boolean;
  pending?: boolean;
}

export type PinButtonProps = { className?: string } & (
  ({ viewer?: false } & PinActionProps) | { viewer: true; attribution: string }
);

export function PinButton(props: PinButtonProps) {
  if (props.viewer) {
    return (
      <span className={cx(styles.attribution, props.className)}>
        <Icon icon={Pin} />
        {props.attribution}
      </span>
    );
  }

  return <PinToggle {...props} />;
}

function PinToggle({
  className,
  objectName,
  pinned,
  onPinnedChange,
  attribution,
  disabled,
  pending,
}: PinActionProps & { className?: string }) {
  const id = useId();
  const description = useId();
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
        aria-describedby={attribution ? description : undefined}
        disabled={disabled}
        loading={pending}
        onClick={toggle}
      >
        {pinned ? "Pinned" : "Pin"}
      </Button>
      {attribution && <span id={description}>{attribution}</span>}
    </div>
  );
}

export interface PinTarget {
  id: string;
  label: string;
  pinned: boolean;
  disabled?: boolean;
}

interface PinTargetsProps {
  objectName: string;
  targets: readonly PinTarget[];
  onTargetChange: (
    id: string,
    pinned: boolean,
    intent?: "undo",
  ) => PinMutationResult;
  className?: string;
}

export type PinTargetMenuProps = PinTargetsProps &
  Pick<MenuProps, "open" | "defaultOpen" | "onOpenChange"> & {
    disabled?: boolean;
  };

function targetAction({ label, pinned }: PinTarget) {
  return pinned ? `Unpin from ${label}` : `Pin to ${label}`;
}

function useTargetChange(
  onTargetChange: PinTargetsProps["onTargetChange"],
  trigger: RefObject<HTMLButtonElement | null>,
) {
  const id = useId();
  const feedback = usePinFeedback();

  return (target: PinTarget, pinned: boolean) => {
    if (onTargetChange(target.id, pinned) === false) return;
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

export function PinTargetMenu({
  objectName,
  targets,
  onTargetChange,
  className,
  disabled,
  ...openProps
}: PinTargetMenuProps) {
  const id = useId();
  const trigger = useRef<HTMLButtonElement>(null);
  const changeTarget = useTargetChange(onTargetChange, trigger);
  const pinnedTargets = targets.filter(({ pinned }) => pinned);
  const targetNames = pinnedTargets.map(({ label }) => label).join(" and ");
  const triggerLabel = pinnedTargets.length
    ? `Pinned · ${String(pinnedTargets.length)}`
    : "Pin";

  return (
    <div className={cx(styles.targetMenu, className)}>
      <Menu presentation="popover" {...openProps}>
        <MenuTrigger
          ref={trigger}
          disabled={disabled}
          render={
            <Button
              className={styles.pin}
              type="button"
              leadingIcon={Pin}
              data-pinned={pinnedTargets.length ? "" : undefined}
              aria-label={`${triggerLabel}, pin targets for ${objectName}`}
              aria-describedby={id}
            />
          }
        >
          <span className={styles.triggerLabel}>
            {triggerLabel}
            <Icon icon={ChevronDown} className={styles.chevron} />
          </span>
        </MenuTrigger>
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
                <span>{targetAction(target)}</span>
                <MenuItemIndicator />
              </MenuCheckboxItem>
            ))}
          </MenuGroup>
        </MenuContent>
      </Menu>
      <p id={id} className={styles.summary}>
        {objectName} · {targetNames ? `pinned to ${targetNames}` : "not pinned"}
      </p>
    </div>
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
}

export function PinnedList({
  items,
  onPinnedChange,
  className,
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

  return (
    <Tray aria-labelledby={id} className={className}>
      <TrayHeader
        icon={Pin}
        heading={
          <h2 id={id} ref={heading} tabIndex={-1}>
            Pinned
          </h2>
        }
        actions={<span className={styles.count}>{pinned.length}</span>}
      />
      <Card size="tight">
        {pinned.length > 0 ? (
          <ul className={styles.list}>
            {pinned.map((item, index) => (
              <li className={styles.listItem} key={item.id}>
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
        )}
      </Card>
    </Tray>
  );
}

export type PinMoreSheetProps = PinTargetsProps &
  Pick<PhoneSheetProps, "open" | "defaultOpen" | "onOpenChange"> & {
    children?: (trigger: ReactNode) => ReactNode;
    trigger?: ReactElement;
    actions?: ReactNode;
    onCopyLink?: () => void;
    onArchive?: () => void;
  };

export type RecordPinControls = {
  header?: ReactNode;
  more?: Pick<PinMoreSheetProps, "objectName" | "targets" | "onTargetChange">;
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
        {targets.map((target) => (
          <PhoneSheetAction
            key={target.id}
            icon={Pin}
            disabled={target.disabled}
            onClick={() => {
              changeTarget(target, !target.pinned);
            }}
          >
            <span>{targetAction(target)}</span>
            {target.pinned && <Icon icon={Check} className={styles.check} />}
          </PhoneSheetAction>
        ))}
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
