"use client";

import { useTranslations } from "#translator";
import type { ProposalWithdrawal } from "./review-model";

/** Renders the status sentence for a withdrawn proposal or change inside one span so flex `.outcome` containers do not insert gaps before punctuation or `<time>`. */
export function WithdrawnOutcome({
  withdrawal,
  itemKind = "request",
  showPrefix = false,
}: {
  withdrawal: ProposalWithdrawal;
  itemKind?: "request" | "change";
  showPrefix?: boolean;
}) {
  const t = useTranslations();
  const { cause, told, by, requestKey, clock, date, isoDate } = withdrawal;
  if (cause) {
    return (
      <span>
        {t.rich("web.knowledgeReview.withdrawn.cause", {
          hasPrefix: showPrefix ? "yes" : "no",
          cause,
          hasTold: told ? "yes" : "no",
          told: told ?? "",
          who: (name) => <bdi>{name}</bdi>,
        })}
      </span>
    );
  }
  const actor = by ?? t("brand");
  const whenKind = clock ? (date ? "dateTime" : "time") : "none";
  return (
    <span>
      {t.rich("web.knowledgeReview.withdrawn.manual", {
        hasPrefix: showPrefix ? "yes" : "no",
        actor,
        hasKey: requestKey ? "yes" : "no",
        requestKey: requestKey ?? "",
        subject: itemKind,
        whenKind,
        date: date ?? "",
        clock: clock ?? "",
        person: (name) => <bdi>{name}</bdi>,
        key: (value) => <bdi>{value}</bdi>,
        when: (value) =>
          isoDate ? <time dateTime={isoDate}>{value}</time> : <>{value}</>,
      })}
    </span>
  );
}

/** Renders actor and timestamp metadata when a product or system cause withdrew the request. */
export function WithdrawnMeta({
  withdrawal,
  className,
}: {
  withdrawal: ProposalWithdrawal;
  className?: string;
}) {
  const t = useTranslations();
  if (!withdrawal.cause) return null;
  const { by, clock, date, isoDate } = withdrawal;
  if (!by && !clock) return null;
  const formattedWhen = clock
    ? date
      ? t("web.knowledgeReview.withdrawn.dateTime", { date, clock })
      : clock
    : "";
  return (
    <p className={className}>
      {t.rich("web.knowledgeReview.withdrawn.meta", {
        hasBy: by ? "yes" : "no",
        by: by ?? "",
        both: by && formattedWhen ? "yes" : "no",
        hasWhen: formattedWhen ? "yes" : "no",
        whenText: formattedWhen,
        person: (name) => <bdi>{name}</bdi>,
        when: (value) =>
          isoDate ? <time dateTime={isoDate}>{value}</time> : <>{value}</>,
      })}
    </p>
  );
}
