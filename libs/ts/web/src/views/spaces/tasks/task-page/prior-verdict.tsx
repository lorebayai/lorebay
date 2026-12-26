import { useTranslations } from "#translator";
import type { Translate } from "@lorebay/ui/messages";
import { Button } from "@lorebay/ui/button";
import type { ReactNode } from "react";
import { Mark } from "./frame";
import { VerdictName } from "./request-details";
import type { EarlierVerdict, TaskView } from "./use-task";
import css from "./tabs.module.css";

function duplicateLabel(t: Translate, record: EarlierVerdict) {
  if (!record.declineOfKey) return undefined;
  const target = `duplicate of ${record.declineOfKey}`.toLowerCase();
  if (record.words.toLowerCase().includes(target)) return undefined;
  return t("web.tasks.taskReview.duplicateOf", { key: record.declineOfKey });
}

function leadingSubject(words: string, who: string) {
  if (words.startsWith("You ") || words === "You") return "You";
  if (words.startsWith(`${who} `) || words === who) return who;
  return undefined;
}

function containsPhrase(haystack: string, needle: string | undefined) {
  return Boolean(
    needle && haystack.toLowerCase().includes(needle.toLowerCase()),
  );
}

export function PriorVerdict({
  record,
  buttonSize,
  onNotMe,
  children,
}: {
  record: EarlierVerdict & { mark?: string };
  buttonSize?: TaskView["buttonSize"];
  onNotMe?: () => void;
  children?: ReactNode;
}) {
  const t = useTranslations();
  const structured = Boolean(
    record.review ||
    record.reason ||
    record.tag ||
    record.declineReason ||
    record.declineOfKey,
  );
  const takenBack = Boolean(record.mark || record.voidedBy);
  const subject =
    structured && !takenBack
      ? leadingSubject(record.words, record.who)
      : undefined;
  const dup = duplicateLabel(t, record);
  const hasVersionInWords =
    containsPhrase(record.words, `v${String(record.version)}`) ||
    containsPhrase(record.words, `version ${String(record.version)}`);
  const metaParts = [
    !(structured && hasVersionInWords) &&
      t("web.tasks.taskPage.versionLabel", { version: record.version }),
    !(structured && containsPhrase(record.words, record.tag)) && record.tag,
    !dup &&
      !(structured && containsPhrase(record.words, record.declineReason)) &&
      record.declineReason,
    dup,
    record.when,
    record.channel,
    record.relayAttribution,
  ].filter(Boolean);
  const relayBy = record.relayBy ?? record.who;
  const showMark = record.mark && !containsPhrase(record.words, record.mark);
  const allowNotMe = takenBack ? undefined : onNotMe;

  return (
    <div className={css.earlier}>
      <Mark name={record.who} />
      <span>
        {structured ? (
          <>
            {subject ? (
              <>
                <VerdictName
                  name={record.who}
                  label={subject}
                  channel={record.channel}
                />
                {record.words.slice(subject.length)}
              </>
            ) : (
              record.words
            )}
            {record.reason && (
              <>
                {" "}
                · <q>{record.reason}</q>
              </>
            )}
          </>
        ) : (
          <q>{record.words}</q>
        )}
        <small>
          {takenBack ? (
            <>
              {t("web.tasks.taskReview.takenBackMeta", {
                who: record.who,
                version: record.version,
                when: record.when,
                channel: record.channel,
              })}
              {record.relayAttribution && ` · ${record.relayAttribution}`}
            </>
          ) : subject ? (
            metaParts.join(" · ")
          ) : (
            <>
              <VerdictName name={record.who} channel={record.channel} />
              {metaParts.length > 0 && ` · ${metaParts.join(" · ")}`}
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
        {showMark && <small>{record.mark}</small>}
        {allowNotMe && (
          <Button variant="ghost" size={buttonSize} onClick={allowNotMe}>
            {t("web.tasks.taskReview.notMe")}
          </Button>
        )}
        {children}
      </span>
    </div>
  );
}
