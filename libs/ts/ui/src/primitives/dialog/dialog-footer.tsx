"use client";

import {
  mergeProps,
  renderElement,
  type PartProps,
} from "@ui-sdk/react/primitive";
import {
  Children,
  Fragment,
  cloneElement,
  isValidElement,
  useState,
  type ReactNode,
} from "react";
import { partClassName } from "../../styles/part-class-name";
import { DialogFooterLayout } from "./dialog-footer-layout";
import styles from "./dialog.module.css";

export type DialogFooterProps = PartProps<"div"> & { align?: "start" };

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

function arrangeActions(children: ReactNode, submitFirst: boolean): ReactNode {
  if (
    isValidElement<{ children?: ReactNode }>(children) &&
    children.type === Fragment
  ) {
    const ordered = arrangeActions(children.props.children, submitFirst);
    return ordered && cloneElement(children, undefined, ordered);
  }

  const items = Children.toArray(children);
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

export function DialogFooter({
  render,
  className,
  align,
  children,
  ...props
}: DialogFooterProps) {
  const [stacked, setStacked] = useState(false);
  const content = typeof children === "function" ? children({}) : children;
  const ordered = arrangeActions(content, stacked);
  const own = {
    "data-slot": "dialog-footer",
    "data-align": ordered ? undefined : align,
    className: partClassName(styles.footer, className),
    children: ordered ?? content,
  };
  // The measurement marker stays outside the caller's render and children.
  return (
    <>
      {renderElement("div", mergeProps(own, props), render, {})}
      <DialogFooterLayout onStackChange={setStacked} />
    </>
  );
}
