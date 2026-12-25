import { useTranslations } from "#translator";
import type { Translate } from "../../../../messages";
import {
  mergeProps,
  renderElement,
  type PartProps,
} from "@ui-sdk/react/primitive";
import { CircleHelp, Eye, Stamp, Target } from "lucide-react";
import { StateChip } from "../../../primitives/state-chip";
import { Tag } from "../../../primitives/tag";
import { partClassName } from "../../../styles/part-class-name";
import styles from "./request-chip.module.css";

const kinds = {
  Question: {
    icon: CircleHelp,
    label: "ui.requests.requestKind.question",
    phrase: "ui.requests.kindPhrase.question",
  },
  Approval: {
    icon: Stamp,
    label: "ui.requests.requestKind.approval",
    phrase: "ui.requests.kindPhrase.approval",
  },
  Review: {
    icon: Eye,
    label: "ui.requests.requestKind.review",
    phrase: "ui.requests.kindPhrase.review",
  },
  "Goal decision": {
    icon: Target,
    label: "ui.requests.requestKind.goalDecision",
    phrase: "ui.requests.kindPhrase.goalDecision",
  },
} as const;

export type RequestKind = keyof typeof kinds;

export function requestKindLabel(t: Translate, kind: RequestKind) {
  return t(kinds[kind].label);
}

export function requestPhrase(t: Translate, kind: RequestKind) {
  return t(kinds[kind].phrase);
}

export type RequestChipProps = Omit<PartProps<"span">, "children"> & {
  kind: RequestKind;
  variant?: "meta" | "kind";
  blocking?: boolean;
  blockingLabel?: string;
};

export function RequestChip({
  kind,
  variant = "kind",
  blocking = false,
  blockingLabel,
  className,
  render,
  ...props
}: RequestChipProps) {
  const t = useTranslations();
  const { icon, label, phrase } = kinds[kind];
  return renderElement(
    "span",
    mergeProps(
      {
        className: partClassName(styles.chip, className),
        "data-variant": variant,
        children: (
          <>
            {variant === "meta" ? (
              t(phrase)
            ) : (
              <Tag className={styles.kind} icon={icon} truncate={false}>
                {t(label)}
              </Tag>
            )}
            {blocking && (
              <StateChip className={styles.blocking} tone="risk">
                {blockingLabel ?? t("ui.requests.requestChip.blocking")}
              </StateChip>
            )}
          </>
        ),
      },
      props,
    ),
    render,
  );
}
