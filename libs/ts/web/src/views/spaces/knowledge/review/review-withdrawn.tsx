"use client";

import type { ProposalWithdrawal } from "./review-model";

/** Renders the status sentence for a withdrawn proposal or change inside one span so flex `.outcome` containers do not insert gaps before punctuation or `<time>`. */
export function WithdrawnOutcome({
  withdrawal,
  fallbackSubject = "this request",
  prefix = "",
}: {
  withdrawal: ProposalWithdrawal;
  fallbackSubject?: string;
  prefix?: string;
}) {
  const { cause, told, by, requestKey, clock, date, isoDate } = withdrawal;
  if (cause) {
    return (
      <span>
        {prefix}
        {cause}
        {told ? ` ${told} was told.` : ""}
      </span>
    );
  }
  const actor = by ?? "Lorebay";
  const target = requestKey ?? fallbackSubject;
  const when = clock && (
    <>
      {date ? ` on ${date} at ` : " at "}
      {isoDate ? <time dateTime={isoDate}>{clock}</time> : clock}
    </>
  );
  return (
    <span>
      {prefix}
      {actor} withdrew {target}
      {when}.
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
  if (!withdrawal.cause) return null;
  const { by, clock, date, isoDate } = withdrawal;
  if (!by && !clock) return null;
  const formattedWhen = clock
    ? date
      ? `${date}, ${clock}`
      : clock
    : undefined;
  const timeNode =
    formattedWhen &&
    (isoDate ? <time dateTime={isoDate}>{formattedWhen}</time> : formattedWhen);
  return (
    <p className={className}>
      {by ? `Withdrawn by ${by}` : null}
      {by && timeNode ? " · " : null}
      {timeNode}
    </p>
  );
}
