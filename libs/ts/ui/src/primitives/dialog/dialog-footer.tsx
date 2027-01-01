"use client";

import {
  mergeProps,
  renderElement,
  type PartProps,
} from "@ui-sdk/react/primitive";
import {
  Children,
  Fragment,
  createContext,
  isValidElement,
  useCallback,
  useContext,
  useLayoutEffect,
  useRef,
  useState,
  type ReactNode,
} from "react";
import { partClassName } from "../../styles/part-class-name";
import { DialogFooterLayout } from "./dialog-footer-layout";
import styles from "./dialog.module.css";

export type DialogFooterProps = PartProps<"div"> & {
  align?: "start";
  /** Keeps the caller's order instead of moving the main action to its place. */
  keepOrder?: boolean;
  onStackedChange?: (stacked: boolean) => void;
};

type ActionProps = {
  "data-dialog-submit"?: string;
  type?: string;
  variant?: string;
  value?: unknown;
  onClick?: unknown;
  render?: unknown;
};

function actionRole(child: ReactNode) {
  if (!isValidElement<ActionProps>(child)) return;
  const { props } = child;
  const render = isValidElement<ActionProps>(props.render)
    ? props.render.props
    : undefined;
  if (
    props["data-dialog-submit"] != null ||
    props.type === "submit" ||
    render?.type === "submit" ||
    props.value === "confirm"
  )
    return "submit";
  const variant = props.variant ?? render?.variant;
  if (variant === "primary" || variant === "danger") return "primary";
  if (variant || render || props.onClick || child.type === "button")
    return "other";
}

const DialogFooterStack = createContext<boolean | null>(null);

/** Tells a child component whether its enclosing DialogFooter has stacked its actions. */
export function useDialogFooterStacked(): boolean | null {
  return useContext(DialogFooterStack);
}

function unwrapFragments(children: ReactNode): ReactNode {
  if (Array.isArray(children)) return children.map(unwrapFragments);
  if (
    isValidElement<{ children?: ReactNode }>(children) &&
    children.type === Fragment
  )
    return unwrapFragments(children.props.children);
  return children;
}

// One way of keying for every order, so a change never remounts a focused button.
function toActions(children: ReactNode) {
  return Children.toArray(unwrapFragments(children));
}

function arrangeActions(
  items: ReturnType<typeof toActions>,
  submitFirst: boolean,
) {
  const roles = items.map(actionRole);
  const targetRole = roles.includes("submit") ? "submit" : "primary";
  const submitIndex = roles.indexOf(targetRole);
  if (submitIndex < 0 || roles.lastIndexOf(targetRole) !== submitIndex) return;

  const actionIndexes = roles.flatMap((role, index) => (role ? [index] : []));
  if (actionIndexes.length < 2) return;
  const otherActions = actionIndexes
    .filter((index) => index !== submitIndex)
    .map((index) => items[index]);
  const submit = items[submitIndex];
  const actions = submitFirst
    ? [submit, ...otherActions]
    : [...otherActions, submit];
  let actionIndex = 0;
  return items.map((item, index) =>
    roles[index] ? actions[actionIndex++] : item,
  );
}

/** Orders dialog footer actions around the primary or submit action for horizontal or stacked footers. */
export function arrangeDialogActions(
  children: ReactNode,
  submitFirst: boolean,
): ReactNode {
  return arrangeActions(toActions(children), submitFirst) ?? children;
}

export function DialogFooter({
  render,
  className,
  align,
  keepOrder,
  onStackedChange,
  children,
  ...props
}: DialogFooterProps) {
  const [stacked, setStacked] = useState(false);
  const focusedAction = useRef<HTMLElement | null>(null);
  const changeStacked = useCallback(
    (next: boolean, focused: HTMLElement | null) => {
      focusedAction.current = focused;
      setStacked(next);
      onStackedChange?.(next);
    },
    [onStackedChange],
  );
  // Moving a focused button to its new place in the DOM can drop its focus.
  useLayoutEffect(() => {
    const focused = focusedAction.current;
    focusedAction.current = null;
    if (!focused?.isConnected) return;
    const active = focused.ownerDocument.activeElement;
    if (active !== focused && (!active || active.contains(focused))) {
      focused.focus({ preventScroll: true });
    }
  }, [stacked]);
  const content = typeof children === "function" ? children({}) : children;
  const items = toActions(content);
  const ordered = keepOrder ? undefined : arrangeActions(items, stacked);
  const own = {
    "data-slot": "dialog-footer",
    "data-align": ordered ? undefined : align,
    className: partClassName(styles.footer, className),
    children: ordered ?? items,
  };
  // The measurement marker stays outside the caller's render and children.
  return (
    <DialogFooterStack.Provider value={stacked}>
      {renderElement("div", mergeProps(own, props), render, {})}
      <DialogFooterLayout onStackChange={changeStacked} />
    </DialogFooterStack.Provider>
  );
}
