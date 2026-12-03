import type { PartProps } from "@ui-sdk/react/primitive";
import { cx } from "./cx";

export function partClassName(
  own: string | undefined,
  className: PartProps<"div">["className"],
) {
  return cx(own, typeof className === "function" ? className({}) : className);
}
