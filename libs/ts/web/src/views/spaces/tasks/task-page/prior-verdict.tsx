import { useTranslations } from "#translator";
import { Button } from "@lorebay/ui/button";
import { useFormats } from "@lorebay/ui/format";
import type { ReactNode } from "react";
import { relayProvenance } from "../../../../relay-provenance";
import { Mark } from "./frame";
import { VerdictName } from "./request-details";
import type { EarlierVerdict, TaskView } from "./use-task";
import css from "./tabs.module.css";

export function PriorVerdict({
  record,
  buttonSize,
  onNotMe,
  notMePending,
  children,
}: {
  record: EarlierVerdict & { mark?: string };
  buttonSize?: TaskView["buttonSize"];
  onNotMe?: () => void;
  notMePending?: boolean;
  children?: ReactNode;
}) {
  const t = useTranslations();
  const format = useFormats();
  const structured = Boolean(record.review);
  const takenBack = Boolean(record.mark || record.voidedBy);
  const declined = record.review === "declined";
  const dup = record.declineOfKey
    ? t("web.tasks.taskReview.duplicateOf", { key: record.declineOfKey })
    : undefined;
  const provenance = relayProvenance(record.channel, record.relayAttribution);
  const metaParts = [
    (!structured || declined) &&
      t("web.tasks.taskPage.versionLabel", { version: record.version }),
    record.tag,
    !declined && (dup ?? record.declineReason),
    record.when,
    provenance,
  ].filter((part): part is string => Boolean(part));
  const relayBy = record.relayBy ?? record.who;
  const allowNotMe = takenBack ? undefined : onNotMe;

  return (
    <div className={css.earlier}>
      <Mark name={record.who} />
      <span>
        {record.review ? (
          takenBack ? (
            record.words
          ) : (
            t.rich("web.tasks.taskReview.priorVerdictLine", {
              state: record.review,
              version: record.version,
              ownParty: record.ownParty ? "yes" : "no",
              declineCode: record.declineCode ?? "",
              hasDuplicateKey: record.declineOfKey ? "yes" : "no",
              duplicateKey: record.declineOfKey ?? "",
              name: record.who,
              who: () => (
                <VerdictName name={record.who} channel={record.channel} />
              ),
            })
          )
        ) : (
          <q>{record.words}</q>
        )}
        {record.reason && (
          <>
            {" · "}
            <q>{record.reason}</q>
          </>
        )}
        <small>
          {takenBack ? (
            t("web.tasks.taskReview.takenBackMeta", {
              who: record.who,
              version: record.version,
              when: record.when,
              hasChannel: provenance ? "yes" : "no",
              channel: provenance ?? "",
            })
          ) : record.review && !declined ? (
            format.list(metaParts, "dot")
          ) : (
            <>
              <VerdictName name={record.who} channel={record.channel} />
              {metaParts.length > 0 && ` · ${format.list(metaParts, "dot")}`}
            </>
          )}
        </small>
        {record.relayQuote && (
          <small>
            {t.rich("web.tasks.taskReview.relayReply", {
              who: relayBy,
              bdi: (chunks) => <bdi>{chunks}</bdi>,
              q: () => <q dir="auto">{record.relayQuote}</q>,
            })}
          </small>
        )}
        {record.mark && <small>{record.mark}</small>}
        {allowNotMe && (
          <Button
            variant="ghost"
            size={buttonSize}
            onClick={allowNotMe}
            loading={notMePending}
          >
            {t("web.tasks.taskReview.notMe")}
          </Button>
        )}
        {children}
      </span>
    </div>
  );
}
