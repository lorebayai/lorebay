"use client";

import {
  mergeProps,
  renderElement,
  type PartProps,
} from "@ui-sdk/react/primitive";
import {
  Tree as UiTree,
  TreeGroup as UiTreeGroup,
  TreeItem as UiTreeItem,
  TreeItemIndicator as UiTreeItemIndicator,
  TreeItemLabel as UiTreeItemLabel,
} from "@ui-sdk/react/tree";
import { ChevronLeft, ChevronRight, type LucideIcon } from "lucide-react";
import {
  useId,
  useLayoutEffect,
  useRef,
  useState,
  type ComponentProps,
  type CSSProperties,
  type ReactNode,
} from "react";
import { Icon } from "../../icon";
import { cx } from "../../styles/cx";
import { partClassName } from "../../styles/part-class-name";
import styles from "./tree.module.css";

export type TreeProps = Omit<
  ComponentProps<typeof UiTree<"single">>,
  "className"
> & { className?: string };
export type TreeItemProps = Omit<
  ComponentProps<typeof UiTreeItem>,
  "className"
> & { className?: string };
export type TreeItemLabelProps = Omit<
  ComponentProps<typeof UiTreeItemLabel>,
  "className"
> & { className?: string };
export type TreeItemIndicatorProps = Omit<
  ComponentProps<typeof UiTreeItemIndicator>,
  "className"
> & { className?: string };
export type TreeGroupProps = Omit<
  ComponentProps<typeof UiTreeGroup>,
  "className"
> & { className?: string };

export function Tree({ className, ...props }: TreeProps) {
  return (
    <UiTree
      activation="automatic"
      expandOnPress
      className={cx(styles.tree, className)}
      {...props}
    />
  );
}

export function TreeItem({ className, ...props }: TreeItemProps) {
  return <UiTreeItem className={cx(styles.item, className)} {...props} />;
}

export function TreeItemLabel({ className, ...props }: TreeItemLabelProps) {
  return <UiTreeItemLabel className={cx(styles.label, className)} {...props} />;
}

export function TreeItemIndicator({
  className,
  ...props
}: TreeItemIndicatorProps) {
  return (
    <UiTreeItemIndicator className={cx(styles.indicator, className)} {...props}>
      {props.children ?? (
        <Icon icon={ChevronRight} className={styles.chevron} />
      )}
    </UiTreeItemIndicator>
  );
}

export function TreeGroup({ className, ...props }: TreeGroupProps) {
  return <UiTreeGroup className={cx(styles.group, className)} {...props} />;
}

export interface TreeNode {
  /** Stable and unique within the hierarchy. */
  value: string;
  label: string;
  icon?: LucideIcon;
  count?: string | number;
  end?: ReactNode;
  disabled?: boolean;
  /** An empty array represents an empty branch. */
  children?: readonly TreeNode[];
}

function NodeContent({ node }: { node: TreeNode }) {
  return (
    <>
      {node.icon && <Icon icon={node.icon} className={styles.nodeIcon} />}
      <span className={styles.name}>{node.label}</span>
      {node.count != null && <span className={styles.count}>{node.count}</span>}
      {node.end && <span className={styles.end}>{node.end}</span>}
    </>
  );
}

export interface TreeNodesProps {
  nodes: readonly TreeNode[];
  empty?: ReactNode;
}

export function TreeNodes({ nodes, empty }: TreeNodesProps) {
  return nodes.map((node) => (
    <TreeNodeRow key={node.value} node={node} empty={empty} />
  ));
}

function TreeNodeRow({ node, empty }: { node: TreeNode; empty?: ReactNode }) {
  const groupId = useId();
  const children = node.children;

  // Keep each branch's row label separate from the descendants it owns.

  return (
    <TreeItem
      value={node.value}
      label={node.label}
      disabled={node.disabled}
      branch={Boolean(children)}
      onKeyDownCapture={(event) => {
        const item = event.currentTarget;
        if (
          event.defaultPrevented ||
          event.target !== item ||
          event.key !== " " ||
          event.altKey ||
          event.ctrlKey ||
          event.metaKey ||
          event.shiftKey ||
          event.nativeEvent.isComposing ||
          item.getAttribute("aria-disabled") === "true"
        ) {
          return;
        }

        event.preventDefault();
        item.dispatchEvent(
          new KeyboardEvent("keydown", {
            key: "Enter",
            code: "Enter",
            bubbles: true,
            cancelable: true,
            repeat: event.repeat,
          }),
        );
      }}
      render={
        children
          ? (itemProps, { expanded }) => (
              <>
                <div
                  {...itemProps}
                  aria-owns={expanded ? groupId : undefined}
                />
                <TreeGroup
                  id={groupId}
                  style={({ level }) =>
                    ({ "--tree-group-level": level }) as CSSProperties
                  }
                >
                  {children.length > 0 ? (
                    <TreeNodes nodes={children} empty={empty} />
                  ) : (
                    <div className={styles.empty}>{empty}</div>
                  )}
                </TreeGroup>
              </>
            )
          : undefined
      }
    >
      <TreeItemLabel>
        <span aria-hidden="true" className={styles.indicator}>
          {children && <Icon icon={ChevronRight} className={styles.chevron} />}
        </span>
        <NodeContent node={node} />
      </TreeItemLabel>
    </TreeItem>
  );
}

export type TreeDrillInProps = Omit<
  PartProps<"div">,
  "children" | "onSelect"
> & {
  rootLabel: string;
  nodes: readonly TreeNode[];
  defaultPath?: readonly string[];
  selected?: string | null;
  onSelect?: (value: string) => void;
  empty?: ReactNode;
};

function resolveLevels(root: TreeNode, path: readonly string[]) {
  const levels = [root];
  for (const value of path) {
    const branch = levels
      .at(-1)
      ?.children?.find((node) => node.value === value);
    if (!branch?.children || branch.disabled) break;
    levels.push(branch);
  }
  return levels;
}

export function TreeDrillIn({
  render,
  className,
  rootLabel,
  nodes,
  defaultPath = [],
  selected,
  onSelect,
  empty,
  ...props
}: TreeDrillInProps) {
  const [{ path, outgoing, focusOn }, setLocation] = useState<{
    path: readonly string[];
    outgoing?: TreeNode;
    focusOn?: { value?: string };
  }>({ path: defaultPath });
  const [selection, setSelection] = useState<string | null>(null);
  const heading = useRef<HTMLHeadingElement>(null);
  const activeLevel = useRef<HTMLElement>(null);
  const id = useId();
  const levels = resolveLevels(
    { value: "", label: rootLabel, children: nodes },
    path,
  );
  const activeIndex = levels.length - 1;
  const visiblePath = levels.slice(1).map((level) => level.value);

  useLayoutEffect(() => {
    if (!focusOn) return;
    const value = focusOn.value;
    const folder =
      value === undefined
        ? null
        : activeLevel.current?.querySelector<HTMLButtonElement>(
            `[data-value="${CSS.escape(value)}"]`,
          );
    const target = folder ?? heading.current;
    target?.focus({ preventScroll: true });
  }, [focusOn]);

  function enter(value: string) {
    setLocation({ path: [...visiblePath, value], focusOn: {} });
  }

  function back(level: TreeNode) {
    setLocation({
      path: visiblePath.slice(0, -1),
      outgoing: level,
      focusOn: { value: level.value },
    });
  }

  const children = [...levels, ...(outgoing ? [outgoing] : [])].map(
    (level, index) => {
      const isActive = index === activeIndex;
      const state = isActive
        ? "active"
        : index === activeIndex - 1
          ? "under"
          : index > activeIndex
            ? "outgoing"
            : "hidden";
      const titleId = `${id}-${String(index)}`;
      return (
        <section
          key={index === 0 ? "root" : `branch-${level.value}`}
          aria-labelledby={titleId}
          ref={isActive ? activeLevel : undefined}
          inert={!isActive}
          data-state={state}
          className={styles.level}
        >
          {index > 0 ? (
            <button
              type="button"
              className={styles.back}
              onClick={() => {
                back(level);
              }}
            >
              <Icon icon={ChevronLeft} className={styles.drillIcon} />
              {levels[index - 1]?.label}
            </button>
          ) : (
            <span className={styles.back} aria-hidden="true" />
          )}
          <h2
            ref={isActive ? heading : undefined}
            tabIndex={-1}
            id={titleId}
            className={styles.title}
          >
            {level.label}
          </h2>
          {level.children?.map((node) => (
            <button
              key={node.value}
              data-value={node.value}
              type="button"
              className={styles.drillRow}
              aria-current={
                (!node.children &&
                  (selected === undefined ? selection : selected) ===
                    node.value) ||
                undefined
              }
              disabled={node.disabled}
              onClick={() => {
                if (node.children) enter(node.value);
                else {
                  if (selected === undefined) setSelection(node.value);
                  onSelect?.(node.value);
                }
              }}
            >
              <NodeContent node={node} />
              {node.children && (
                <Icon icon={ChevronRight} className={styles.drillChevron} />
              )}
            </button>
          ))}
          {!level.children?.length && (
            <div className={styles.drillEmpty}>{empty}</div>
          )}
        </section>
      );
    },
  );

  return renderElement(
    "div",
    mergeProps(
      { className: partClassName(styles.drill, className), children },
      props,
    ),
    render,
  );
}
