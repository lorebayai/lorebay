import {
  mergeProps,
  renderElement,
  type PartProps,
} from "@ui-sdk/react/primitive";
import type { ReactNode } from "react";
import { partClassName } from "../../styles/part-class-name";
import { InlineOverflow } from "../../styles/inline-overflow";
import styles from "./state-chip.module.css";

export type StateChipTone = "on" | "risk" | "off" | "info" | "neutral";
export type StateChipAppearance = "default" | "struck" | "draft" | "plain";
export type StateChipProps = PartProps<"span"> & {
  tone?: StateChipTone;
  appearance?: StateChipAppearance;
  leading?: ReactNode;
};

export function StateChip({
  tone = "neutral",
  appearance = "default",
  leading,
  children,
  render,
  className,
  ...props
}: StateChipProps) {
  const own = {
    className: partClassName(styles.chip, className),
    "data-variant": tone,
    "data-appearance": appearance,
    "data-leading": leading == null ? undefined : "custom",
    children: (state: object) => (
      <>
        {leading ??
          (appearance !== "plain" && (
            <span aria-hidden="true" className={styles.dot} />
          ))}
        <InlineOverflow as="span" className={styles.label} scrollFromControl>
          {typeof children === "function" ? children(state) : children}
        </InlineOverflow>
      </>
    ),
  };
  return renderElement("span", mergeProps(own, props), render);
}
