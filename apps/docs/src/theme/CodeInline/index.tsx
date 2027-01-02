import type { ReactNode } from "react";
import CodeInline from "@theme-original/CodeInline";
import type { Props } from "@theme/CodeInline";
import { breakable } from "../../components/Marked";

export default function WrappingCodeInline(
  props: Props & { "data-breakable"?: string },
): ReactNode {
  const { children } = props;
  return (
    <CodeInline {...props}>
      {props["data-breakable"] !== undefined && typeof children === "string"
        ? breakable(children)
        : children}
    </CodeInline>
  );
}
