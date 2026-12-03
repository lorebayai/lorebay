import {
  mergeProps,
  renderElement,
  type PartProps,
} from "@ui-sdk/react/primitive";
import type { ReactNode } from "react";
import { partClassName } from "../../styles/part-class-name";
import styles from "./state-panel.module.css";

type StatePanelProps = Omit<PartProps<"div">, "title"> & {
  picture: ReactNode;
  title: ReactNode;
  description: ReactNode;
  action?: ReactNode;
  placement: "page" | "inline";
  headingLevel: 1 | 2 | 3;
  titleSize?: "lg";
};

const headingTags = { 1: "h1", 2: "h2", 3: "h3" } as const;

export function StatePanel({
  picture,
  title,
  description,
  action,
  placement,
  headingLevel,
  titleSize,
  children,
  render,
  className,
  ...props
}: StatePanelProps) {
  const Heading = headingTags[headingLevel];
  const own = {
    className: partClassName(styles.panel, className),
    "data-layout": placement,
    children: (
      <>
        {picture}
        <div className={styles.text}>
          <Heading className={styles.title} data-size={titleSize}>
            {title}
          </Heading>
          <div className={styles.description}>{description}</div>
          {typeof children === "function" ? children({}) : children}
        </div>
        {action}
      </>
    ),
  };

  return renderElement("div", mergeProps(own, props), render);
}
