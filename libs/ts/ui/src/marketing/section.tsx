import {
  mergeProps,
  renderElement,
  type PartProps,
} from "@ui-sdk/react/primitive";
import type { ReactNode } from "react";
import { cx } from "../styles/cx";
import { partClassName } from "../styles/part-class-name";
import styles from "./section.module.css";

export type SectionProps = Omit<PartProps<"section">, "children"> & {
  titleId: string;
  children: ReactNode;
};

export function Section({
  titleId,
  children,
  className,
  render,
  ...props
}: SectionProps) {
  const own = {
    className: partClassName(styles.section, className),
    "aria-labelledby": titleId,
    children: <div className={styles.inner}>{children}</div>,
  };

  return renderElement("section", mergeProps(own, props), render);
}

export type SectionHeadingProps = {
  id: string;
  level?: 1 | 2;
  eyebrow?: string;
  title: ReactNode;
  description?: ReactNode;
  className?: string;
};

export function SectionHeading({
  id,
  level = 2,
  eyebrow,
  title,
  description,
  className,
}: SectionHeadingProps) {
  const Heading = level === 1 ? "h1" : "h2";

  return (
    <div className={cx(styles.heading, className)}>
      {eyebrow && <p className={styles.eyebrow}>{eyebrow}</p>}
      <Heading id={id}>{title}</Heading>
      {description != null && (
        <div className={styles.description}>{description}</div>
      )}
    </div>
  );
}
