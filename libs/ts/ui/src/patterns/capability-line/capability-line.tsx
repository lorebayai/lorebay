import { Lock } from "lucide-react";
import { Notice, type NoticeProps } from "../../primitives/notice";

export type CapabilityLineProps = Omit<
  NoticeProps,
  "tone" | "variant" | "title" | "action" | "icon" | "role"
> & {
  /** "unsupported": this server doesn't offer it. "read-only": the reader can't change it here. */
  cause: "unsupported" | "read-only";
};

/** Says what isn't available here and why, where the missing content or actions would be. */
export function CapabilityLine({ cause, ...props }: CapabilityLineProps) {
  return (
    <Notice
      {...props}
      tone="info"
      icon={cause === "read-only" ? Lock : undefined}
      data-cause={cause}
    />
  );
}
