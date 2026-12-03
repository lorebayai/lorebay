import {
  mergeProps,
  renderElement,
  type PartProps,
} from "@ui-sdk/react/primitive";
import type { ReactNode } from "react";
import { partClassName } from "../../styles/part-class-name";
import styles from "./description-list.module.css";

export interface DescriptionListItem {
  term: string;
  description: ReactNode;
}

export type DescriptionListProps = Omit<PartProps<"dl">, "children"> & {
  items: readonly DescriptionListItem[];
};

export function DescriptionList({
  items,
  render,
  className,
  ...props
}: DescriptionListProps) {
  const own = {
    className: partClassName(styles.list, className),
    children: items.map(({ term, description }) => (
      <div className={styles.row} key={term}>
        <dt className={styles.term}>{term}</dt>
        <dd className={styles.description}>{description}</dd>
      </div>
    )),
  };

  return renderElement("dl", mergeProps(own, props), render);
}
