import { cx } from "../../styles/cx";
import { EmptyDrawing } from "./empty";
import { ErrorDrawing } from "./error";
import styles from "./spot.module.css";
import { UsageLimitDrawing } from "./usage-limit";

export type SpotName = "usage-limit" | "empty" | "error";

export interface SpotProps {
  name: SpotName;
  size?: "md" | "lg";
  className?: string;
}

const drawings = {
  "usage-limit": UsageLimitDrawing,
  empty: EmptyDrawing,
  error: ErrorDrawing,
} satisfies Record<SpotName, () => React.JSX.Element>;

export function Spot({
  name,
  size = "md",
  className,
}: SpotProps): React.JSX.Element {
  const Drawing = drawings[name];
  return (
    <svg
      className={cx(styles.spot, className)}
      viewBox="0 0 96 96"
      aria-hidden="true"
      focusable="false"
      data-size={size}
    >
      <Drawing />
    </svg>
  );
}
