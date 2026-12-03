import { cx } from "../../styles/cx";
import styles from "./slot-placeholder.module.css";

export function SlotPlaceholder({
  name,
  layout = "inline",
  className,
}: {
  name: string;
  layout?: "inline" | "block";
  className?: string;
}): React.JSX.Element {
  const Element = layout === "inline" ? "span" : "div";

  return (
    <Element
      className={cx(styles.placeholder, className)}
      data-slot-place={name}
    >
      ‹{name}›
    </Element>
  );
}
