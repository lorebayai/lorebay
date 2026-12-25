"use client";

import {
  mergeProps,
  renderElement,
  type PartProps,
} from "@ui-sdk/react/primitive";
import { Toggle } from "@ui-sdk/react/toggle";
import { useState } from "react";
import { useFormats } from "../../format";
import { cx } from "../../styles/cx";
import { nativeFocusOriginProps } from "../../styles/focus-origin";
import { StackedBar, type StackedBarTone } from "../stacked-bar";
import styles from "./count-strip.module.css";

export interface CountStripItem {
  id: string;
  label: string;
  /** A nonnegative whole number. Omit for a label such as "oldest 2 d". */
  count?: number;
  /** Set false for totals or subsets that don't form a segment. */
  segment?: boolean;
  loud?: boolean;
  /** Use this item's ID as a toggleable filter key. */
  filter?: boolean;
  href?: string;
  tone?: StackedBarTone;
}

export type CountStripProps = Omit<
  PartProps<"div">,
  "children" | "className"
> & {
  className?: string;
  name: string;
  items: readonly CountStripItem[];
  variant?: "thin" | "tiles" | "words";
  by?: "kind" | "state";
  cap?: number;
  selectedKey?: string | null;
  defaultSelectedKey?: string | null;
  onSelectionChange?: (key: string | null) => void;
};

function isCounted(
  item: CountStripItem,
): item is CountStripItem & { count: number } {
  return item.count !== undefined;
}

export function CountStrip({
  name,
  items,
  variant = "thin",
  by = "kind",
  cap = 99,
  selectedKey,
  defaultSelectedKey = null,
  onSelectionChange,
  className,
  render,
  ...props
}: CountStripProps) {
  const { number: formatNumber } = useFormats();
  const [selection, setSelection] = useState(defaultSelectedKey);
  const activeKey = selectedKey === undefined ? selection : selectedKey;
  if (!items.some(({ count }) => count !== undefined && count > 0)) return null;

  const counted = items.filter(isCounted);
  const parts = counted.filter(({ segment }) => segment !== false);
  const rest = items.filter(
    (item) => !isCounted(item) || item.segment === false,
  );

  const itemContent = (
    { id, label, count, loud, filter, href }: CountStripItem,
    tile = false,
  ) => {
    const attrs = {
      className: tile ? styles.tile : styles.item,
      "data-zero": count === 0 || undefined,
      "data-loud": loud || undefined,
    };
    const number =
      count === undefined ? null : (
        <b>{count > cap ? `${formatNumber(cap)}+` : formatNumber(count)}</b>
      );
    const children = tile ? (
      <>
        {number}
        <span>{label}</span>
      </>
    ) : (
      <span>
        {number}
        {number && "\u00a0"}
        {label}
      </span>
    );

    if (count !== 0 && filter) {
      return (
        <Toggle
          {...nativeFocusOriginProps}
          {...attrs}
          pressed={activeKey === id}
          onPressedChange={(pressed) => {
            const key = pressed ? id : null;
            if (selectedKey === undefined) setSelection(key);
            onSelectionChange?.(key);
          }}
        >
          {children}
        </Toggle>
      );
    }
    if (count !== 0 && href) {
      return (
        <a href={href} {...nativeFocusOriginProps} {...attrs}>
          {children}
        </a>
      );
    }
    return <span {...attrs}>{children}</span>;
  };

  const line = (lineItems: readonly CountStripItem[]) =>
    lineItems.length > 0 && (
      <p className={styles.line}>
        {lineItems.map((item) => (
          <span className={styles.lineEntry} key={item.id}>
            {itemContent(item)}
          </span>
        ))}
      </p>
    );

  let content;
  if (variant === "tiles") {
    content = (
      <>
        <div className={styles.tiles}>
          {counted.map((item) => (
            <div className={styles.tileCell} key={item.id}>
              {itemContent(item, true)}
            </div>
          ))}
        </div>
        {line(items.filter((item) => !isCounted(item)))}
      </>
    );
  } else if (variant === "words") {
    content = line([...parts, ...rest]);
  } else {
    content = (
      <>
        {line(parts)}
        {parts.length > 0 && (
          <StackedBar
            className={styles.bar}
            name={name}
            parts={parts}
            variant={by}
            legend={false}
            cap={cap}
            highlightedPartId={
              parts.find(
                ({ filter, id, count }) =>
                  filter && id === activeKey && count > 0,
              )?.id
            }
          />
        )}
        {line(rest)}
      </>
    );
  }

  return renderElement(
    "div",
    mergeProps(
      {
        className: cx(styles.root, className),
        role: "group",
        "aria-label": name,
        "data-variant": variant,
        children: content,
      },
      props,
    ),
    render,
  );
}
