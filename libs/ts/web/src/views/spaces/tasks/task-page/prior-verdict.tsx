import { useTranslations } from "#translator";
import { Button } from "@lorebay/ui/button";
import {
  Disclosure,
  DisclosurePanel,
  DisclosureTrigger,
} from "@lorebay/ui/disclosure";
import type { ReactNode } from "react";
import { relayProvenance } from "../../../../relay-provenance";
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
  const takenBack = Boolean(record.mark || record.voidedBy);
  const provenance = relayProvenance(record.channel, record.relayAttribution);
  const reason = record.declineOfKey
    ? t("web.tasks.taskReview.duplicateOf", { key: record.declineOfKey })
    : record.declineReason;
  const lines = (
    <span className={css.verdictLines}>
      <small>
        {t("web.tasks.taskReview.priorVerdictMeta", {
          state: record.review ?? "",
          version: record.version,
          when: record.when,
        })}
      </small>
      <span>
        {t.rich("web.tasks.taskReview.priorVerdictLine", {
          state: takenBack ? "taken_back" : (record.review ?? ""),
          ownParty: record.ownParty ? "yes" : "no",
          who: () => <bdi>{record.voidedBy?.name ?? record.who}</bdi>,
        })}
      </span>
    </span>
  );
  const hasDetail =
    provenance ||
    record.reason ||
    record.relayQuote ||
    record.mark ||
    record.tag ||
    reason ||
    !record.review ||
    children;
  return (
    <div className={css.earlier}>
      {hasDetail ? (
        <Disclosure>
          <DisclosureTrigger variant="row">{lines}</DisclosureTrigger>
          <DisclosurePanel>
            <div className={css.verdictNotes}>
              {provenance && (
                <span className={css.verdictProvenance}>{provenance}</span>
              )}
              {record.tag && <span>{record.tag}</span>}
              {reason && <span>{reason}</span>}
              {record.reason && record.reason !== record.relayQuote && (
                <q dir="auto">{record.reason}</q>
              )}
              {!record.review && <q dir="auto">{record.words}</q>}
              {record.relayQuote && (
                <span>
                  {t.rich("web.tasks.taskReview.relayReply", {
                    who: record.relayBy ?? record.who,
                    bdi: (chunks) => <bdi>{chunks}</bdi>,
                    q: () => <q dir="auto">{record.relayQuote}</q>,
                  })}
                </span>
              )}
              {record.mark && <span>{record.mark}</span>}
              {children}
            </div>
          </DisclosurePanel>
        </Disclosure>
      ) : (
        lines
      )}
      {!takenBack && onNotMe && (
        <Button
          variant="ghost"
          size={buttonSize}
          onClick={onNotMe}
          loading={notMePending}
        >
          {t("web.tasks.taskReview.notMe")}
        </Button>
      )}
    </div>
  );
}
