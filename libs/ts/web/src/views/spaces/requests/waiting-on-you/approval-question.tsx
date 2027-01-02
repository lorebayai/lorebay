"use client";

import { useTranslations } from "#translator";
import { isolateValues } from "@lorebay/ui/ltr-value";
import { AmountFigure } from "@lorebay/ui/stat-figure";
import { ApprovalBlock, type ApprovalBlockValue } from "../approval-block";
import css from "./approval-question.module.css";

const currencies = new Set<string>(Intl.supportedValuesOf("currency"));
const currencyAmount =
  /^([A-Z]{3}|[A-Z]{0,3}\p{Sc})?\s*([+\u2212-]?\s*\p{Nd}+(?:[.,'’\u00a0\u202f \u066b\u066c]\p{Nd}+)*)\s*([A-Z]{3}|[A-Z]{0,3}\p{Sc})?$/u;

export function isCurrencyAmount(value: string): boolean {
  const match = currencyAmount.exec(
    value
      .trim()
      .replace(
        /^[+\u2212-](?=\s*(\p{Sc}|[A-Z]{3}\s))/u,
        (sign, currency: string) =>
          currencies.has(currency.trim()) || /\p{Sc}/u.test(currency)
            ? ""
            : sign,
      ),
  );
  const before = match?.[1];
  const after = match?.[3];
  const currency = before ?? after;
  return Boolean(
    currency &&
    !(before && after) &&
    (/\p{Sc}$/u.test(currency) || currencies.has(currency)),
  );
}

export function splitLeadAmount(values: readonly ApprovalBlockValue[]) {
  const moneyValues = values.filter(({ value }) => isCurrencyAmount(value));
  const leadAmount = moneyValues.length === 1 ? moneyValues[0] : undefined;
  const remainingValues = leadAmount
    ? values.filter((entry) => entry !== leadAmount)
    : values;
  return {
    leadAmount,
    remainingValues,
    moneyValues,
    moneyCount: moneyValues.length,
  };
}

export function partitionApprovalRows(
  values: readonly ApprovalBlockValue[],
  maxInlineRows?: number,
) {
  const { leadAmount, remainingValues, moneyValues, moneyCount } =
    splitLeadAmount(values);
  if (!maxInlineRows || remainingValues.length <= maxInlineRows) {
    return {
      leadAmount,
      shownRows: remainingValues,
      overflowRows: [] as readonly ApprovalBlockValue[],
      moneyValues,
      moneyCount,
    };
  }
  const currencyRows = remainingValues.filter(({ value }) =>
    isCurrencyAmount(value),
  );
  const otherRows = remainingValues.filter(
    ({ value }) => !isCurrencyAmount(value),
  );
  const ordered = [...currencyRows, ...otherRows];
  const keepCount = Math.max(maxInlineRows, currencyRows.length);
  return {
    leadAmount,
    shownRows: ordered.slice(0, keepCount),
    overflowRows: ordered.slice(keepCount),
    moneyValues,
    moneyCount,
  };
}

export function ApprovalQuestionBody({
  values,
  amount,
  payee,
  period,
  preview,
  gateWording,
  askerName,
  maxInlineRows,
  showConsequence = false,
  compact = false,
}: {
  values: readonly ApprovalBlockValue[];
  amount?: string;
  payee?: string;
  period?: string;
  preview?: readonly string[];
  gateWording?: string;
  askerName: string;
  maxInlineRows?: number;
  showConsequence?: boolean;
  /** Hides non-monetary rows and consequence line while keeping all costs and rule wording visible. */
  compact?: boolean;
}) {
  const t = useTranslations();
  const { leadAmount, shownRows, moneyValues, moneyCount } =
    partitionApprovalRows(values, maxInlineRows);
  const hasMoney = moneyCount > 0 || Boolean(amount);
  const compactMoneyRows = !leadAmount && moneyCount > 0 ? moneyValues : [];

  return (
    <div className={css.body} data-approval-question="">
      {leadAmount && (
        <div className={css.leadAmount}>
          <AmountFigure
            value={leadAmount.value}
            purpose={
              leadAmount.name.trim().toLowerCase() !== "amount" ? (
                <bdi>{leadAmount.name}</bdi>
              ) : undefined
            }
          />
        </div>
      )}
      {compact ? (
        (compactMoneyRows.length > 0 || (!leadAmount && amount)) && (
          <ApprovalBlock
            variant="plain"
            values={compactMoneyRows}
            amount={leadAmount ? undefined : amount}
          />
        )
      ) : (
        <ApprovalBlock
          variant="plain"
          values={shownRows}
          amount={leadAmount ? undefined : amount}
          payee={payee}
          period={period}
          preview={preview}
        />
      )}
      {gateWording && (
        <p className={css.gateQuote} dir="auto">
          {t.rich("web.requests.requestDetail.youSaidGate", {
            v: () => <bdi>{isolateValues(gateWording, "", true)}</bdi>,
          })}
        </p>
      )}
      {!compact && showConsequence && (
        <p className={css.consequence} dir="auto">
          {t.rich(
            hasMoney
              ? "web.requests.requestDetail.afterApprovePay"
              : "web.requests.requestDetail.afterApprove",
            {
              asker: askerName,
              brand: t("brand"),
              who: (chunks) => <bdi>{chunks}</bdi>,
            },
          )}
        </p>
      )}
    </div>
  );
}
