"use client";

import { isolateValues, LtrValue } from "@lorebay/ui/ltr-value";
import css from "./approval-block.module.css";

export type ApprovalBlockValue = {
  readonly name: string;
  readonly value: string;
};

export function ApprovalBlock({
  values,
  amount,
  payee,
  period,
  preview,
  variant = "box",
  className,
}: {
  values?: readonly ApprovalBlockValue[];
  amount?: string;
  payee?: string;
  period?: string;
  preview?: readonly string[];
  variant?: "box" | "plain";
  className?: string;
}) {
  const hasValues = Boolean(values?.length);
  const subline = [payee, period].filter(Boolean).join(" · ");
  const hasTerms = !hasValues && Boolean(amount || subline);
  const hasPreview = Boolean(preview?.length);
  if (!hasValues && !hasTerms && !hasPreview) return null;
  const classes = [
    css.block,
    variant === "plain" ? css.plain : undefined,
    className,
  ]
    .filter(Boolean)
    .join(" ");
  return (
    <div className={classes} data-approval-block="">
      {hasValues ? (
        <dl className={css.values}>
          {values?.map(({ name, value }, index) => (
            <div key={`${name}:${String(index)}`} className={css.row}>
              <dt className={css.name} dir="auto">
                <bdi>{name}</bdi>
              </dt>
              <dd className={css.value} dir="auto">
                <bdi>{isolateValues(value, "", true)}</bdi>
              </dd>
            </div>
          ))}
        </dl>
      ) : (
        hasTerms && (
          <div className={css.terms}>
            {amount && (
              <strong className={css.amount}>
                <LtrValue>{amount}</LtrValue>
              </strong>
            )}
            {subline && (
              <span className={css.subline} dir="auto">
                <bdi>{subline}</bdi>
              </span>
            )}
          </div>
        )
      )}
      {preview && preview.length === 1 && preview[0] !== undefined ? (
        <p className={css.previewLine} dir="auto">
          <bdi>{isolateValues(preview[0], "", true)}</bdi>
        </p>
      ) : (
        !!preview?.length && (
          <ul className={css.preview}>
            {preview.map((line, index) => (
              <li key={index} dir="auto">
                <bdi>{isolateValues(line, "", true)}</bdi>
              </li>
            ))}
          </ul>
        )
      )}
    </div>
  );
}
