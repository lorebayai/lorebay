"use client";

import {
  mergeProps,
  renderElement,
  type PartProps,
} from "@ui-sdk/react/primitive";
import type { LucideIcon } from "lucide-react";
import { useEffect, useState } from "react";
import { Icon } from "../../icon";
import { partClassName } from "../../styles/part-class-name";
import { Tooltip, TooltipContent, TooltipTrigger } from "../tooltip";
import styles from "./tag.module.css";

export type TagProps = Omit<PartProps<"span">, "children"> & {
  children: string;
} & (
    | { variant?: "boxed"; icon?: LucideIcon; truncate?: boolean }
    | { variant: "plain"; icon?: never; truncate?: never }
  );

export function Tag({
  variant = "boxed",
  children,
  icon,
  truncate = true,
  className,
  render,
  ...props
}: TagProps) {
  const own = {
    className: partClassName(styles.tag, className),
    "data-variant": variant,
    "data-wrap": (variant === "boxed" && !truncate) || undefined,
    children:
      variant === "plain" ? (
        children
      ) : truncate ? (
        <BoxedLabel label={children} icon={icon} />
      ) : (
        <span className={styles.box}>
          {icon && <Icon icon={icon} className={styles.icon} />}
          <span className={styles.label}>{children}</span>
        </span>
      ),
  };
  return renderElement("span", mergeProps(own, props), render);
}

function BoxedLabel({ label, icon }: { label: string; icon?: LucideIcon }) {
  const [text, setText] = useState<HTMLSpanElement | null>(null);
  const [truncated, setTruncated] = useState(false);

  useEffect(() => {
    if (!text) return;

    const range = text.ownerDocument.createRange();
    const measure = () => {
      // Integer scroll metrics can round a visibly clipped label down to its box width.
      range.selectNodeContents(text);
      const overflow =
        range.getBoundingClientRect().width -
        text.getBoundingClientRect().width;
      // Firefox's range can end a 1/60px layout unit past an unclipped label.
      setTruncated(overflow > 0.05);
    };
    const resize = new ResizeObserver(measure);
    resize.observe(text);
    const { fonts } = text.ownerDocument;
    fonts.addEventListener("loadingdone", measure);
    return () => {
      resize.disconnect();
      fonts.removeEventListener("loadingdone", measure);
    };
  }, [text, label]);

  const content = (
    <>
      {icon && <Icon icon={icon} className={styles.icon} />}
      <span ref={setText} className={styles.label}>
        {label}
      </span>
    </>
  );

  return truncated ? (
    <Tooltip toggleable type="label">
      <TooltipTrigger className={styles.box}>{content}</TooltipTrigger>
      <TooltipContent align="center">{label}</TooltipContent>
    </Tooltip>
  ) : (
    <span className={styles.box}>{content}</span>
  );
}
