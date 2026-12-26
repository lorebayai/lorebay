"use client";

import { useTranslations } from "#translator";
import type { Translate } from "../../../../messages";
import { useFormats } from "../../../format";
import {
  Empty,
  Person,
  Rows,
  sizeLimit,
  type OpenRecord,
  type WidgetContentProps,
  type WidgetRequest,
} from "../widget-content";
import css from "./asked-by-you.module.css";

export type HomeAskedByYouRecord = {
  id: string;
  title: string;
  recipient: string;
  kind: WidgetRequest["kind"];
  age: string;
  ageMinutes: number;
  detail?: string;
  href?: string;
};

type Props = Pick<
  WidgetContentProps,
  "size" | "phone" | "preview" | "fullList" | "contributors"
> & {
  records: readonly HomeAskedByYouRecord[];
  onOpen: OpenRecord;
};

const requestKinds: readonly WidgetRequest["kind"][] = [
  "Question",
  "Approval",
  "Review",
  "Goal decision",
];

function homeKindLabel(t: Translate, kind: WidgetRequest["kind"]) {
  switch (kind) {
    case "Question":
      return t("ui.agentWidgets.askedByYou.kindQuestion");
    case "Approval":
      return t("ui.agentWidgets.askedByYou.kindApproval");
    case "Review":
      return t("ui.agentWidgets.askedByYou.kindReview");
    case "Goal decision":
      return t("ui.agentWidgets.askedByYou.kindGoalDecision");
  }
}

function homeKindCount(
  t: Translate,
  kind: WidgetRequest["kind"],
  count: number,
) {
  switch (kind) {
    case "Question":
      return t("ui.agentWidgets.askedByYou.countQuestions", { count });
    case "Approval":
      return t("ui.agentWidgets.askedByYou.countApprovals", { count });
    case "Review":
      return t("ui.agentWidgets.askedByYou.countReviews", { count });
    case "Goal decision":
      return t("ui.agentWidgets.askedByYou.countGoalDecisions", { count });
  }
}

export function HomeAskedByYou({
  records,
  size,
  phone,
  preview,
  fullList,
  contributors,
  onOpen,
}: Props) {
  const t = useTranslations();
  const format = useFormats();
  if (!records.length)
    return (
      <Empty
        name={t("ui.agentWidgets.askedByYou.title")}
        message={t("ui.agentWidgets.askedByYou.homeEmpty")}
      />
    );

  const recipients = [
    ...new Set(records.map(({ recipient }) => recipient)),
  ].sort((a, b) => format.compare(a, b));
  const oldestFirst = [...records].sort((a, b) => b.ageMinutes - a.ageMinutes);
  const rows = (items: readonly HomeAskedByYouRecord[]) =>
    items.map(({ id, title, recipient, kind, age, detail, href }) => ({
      id,
      title,
      note: <Person name={recipient} contributors={contributors} />,
      mark: t("ui.agentWidgets.askedByYou.kindAge", {
        kind: homeKindLabel(t, kind),
        age,
      }),
      open: () => {
        onOpen(title, detail, href);
      },
    }));

  if (fullList) {
    return (
      <div className={css.groupedRows}>
        {recipients.map((recipient) => (
          <section key={recipient} aria-label={recipient}>
            <h3>
              <Person name={recipient} contributors={contributors} />
            </h3>
            <Rows
              rows={rows(
                oldestFirst.filter((record) => record.recipient === recipient),
              )}
            />
          </section>
        ))}
      </div>
    );
  }

  const kinds = requestKinds
    .map((kind) => ({
      kind,
      count: records.filter((record) => record.kind === kind).length,
    }))
    .filter(({ count }) => count > 0);
  const oldest = format
    .age(Math.max(...records.map(({ ageMinutes }) => ageMinutes)))
    .replace(" ", "\u00a0");

  return (
    <>
      {!phone && (
        <figure className={css.breakdown}>
          <div className={css.stack} aria-hidden="true">
            {kinds.map(({ kind, count }) => (
              <span key={kind} data-kind={kind} style={{ flexGrow: count }} />
            ))}
          </div>
          <figcaption>
            {kinds
              .map(({ kind, count }) => homeKindCount(t, kind, count))
              .join(" · ")}
          </figcaption>
        </figure>
      )}
      <p className={css.caption}>
        {t.rich("ui.agentWidgets.askedByYou.waitingOldest", {
          number: records.length,
          count: format.number(records.length),
          oldest,
          b: (chunks) => <strong>{chunks}</strong>,
        })}
      </p>
      {!phone &&
        (size === "S" && !preview ? (
          <div className={css.people}>
            {recipients.map((name) => (
              <Person name={name} contributors={contributors} key={name} />
            ))}
          </div>
        ) : (
          <Rows
            rows={rows(oldestFirst.slice(0, preview ? 1 : sizeLimit[size]))}
            preview={preview}
          />
        ))}
    </>
  );
}
