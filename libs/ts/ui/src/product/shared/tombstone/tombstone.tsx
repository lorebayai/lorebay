import { useTranslations } from "#translator";
import {
  mergeProps,
  renderElement,
  type PartProps,
} from "@ui-sdk/react/primitive";
import { ChevronRight, Eraser } from "lucide-react";
import type { ReactNode } from "react";
import { Icon } from "../../../icon";
import { partClassName } from "../../../styles/part-class-name";
import styles from "./tombstone.module.css";

type TombstoneDate = {
  label: string;
  dateTime: string;
};

export type TombstoneProps = Omit<PartProps<"span">, "children"> & {
  actor: string;
  date: TombstoneDate;
  reason?: string;
  /** Hide the eraser when the surrounding record already provides one. */
  showIcon?: boolean;
} & (
    | { variant?: "history" | "file-version" | "proposal"; subject: string }
    | { variant: "comment"; subject?: never }
  );

export function Tombstone({
  variant = "history",
  subject,
  actor,
  date,
  reason,
  showIcon = true,
  className,
  render,
  ...props
}: TombstoneProps) {
  const t = useTranslations();
  const bdi = (value: ReactNode) => <bdi>{value}</bdi>;
  const words =
    variant === "file-version"
      ? t.rich("ui.compositions.tombstone.fileVersionDeleted", {
          subject: subject ?? "",
          actor,
          v: bdi,
        })
      : variant === "proposal"
        ? t.rich("ui.compositions.tombstone.proposalErased", {
            subject: subject ?? "",
            actor,
            v: bdi,
          })
        : variant === "comment"
          ? t.rich("ui.compositions.tombstone.removedBy", { actor, v: bdi })
          : t.rich("ui.compositions.tombstone.erasedBy", { actor, v: bdi });
  const own = {
    className: partClassName(styles.line, className),
    "data-variant": variant,
    children: (
      <>
        {showIcon && <Icon icon={Eraser} className={styles.eraser} />}
        <span className={styles.words}>
          {variant === "history" && subject && (
            <>
              <bdi>{subject}</bdi>
              {" · "}
            </>
          )}
          {words} ·{" "}
          <time className={styles.time} dateTime={date.dateTime}>
            {date.label}
          </time>
          {reason && ` · ${reason}`}
        </span>
      </>
    ),
  };
  return renderElement("span", mergeProps(own, props), render);
}

export type TombstoneRunProps = Omit<PartProps<"details">, "children"> & {
  label: string;
  date: TombstoneDate;
  children: ReactNode;
};

export function TombstoneRun({
  label,
  date,
  children,
  className,
  render,
  ...props
}: TombstoneRunProps) {
  const own = {
    className: partClassName(styles.run, className),
    children: (
      <>
        <summary className={styles.summary}>
          <Icon icon={ChevronRight} className={styles.chevron} />
          <span className={styles.words}>
            {label} ·{" "}
            <time className={styles.time} dateTime={date.dateTime}>
              {date.label}
            </time>
          </span>
        </summary>
        <div className={styles.records}>{children}</div>
      </>
    ),
  };
  return renderElement("details", mergeProps(own, props), render);
}
