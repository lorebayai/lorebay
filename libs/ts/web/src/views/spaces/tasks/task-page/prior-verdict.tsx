import type { ReactNode } from "react";
import { Mark, Named } from "./frame";
import { VerdictName } from "./request-details";
import type { EarlierVerdict } from "./use-task";
import css from "./tabs.module.css";

function duplicateLabel(record: EarlierVerdict) {
  if (!record.declineOfKey) return undefined;
  const target = `duplicate of ${record.declineOfKey}`.toLowerCase();
  if (record.words.toLowerCase().includes(target)) return undefined;
  return `Duplicate of ${record.declineOfKey}`;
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
  onNotMe,
  children,
}: {
  record: EarlierVerdict & { mark?: string };
  onNotMe?: () => void;
  children?: ReactNode;
}) {
  const structured = Boolean(
    record.review ||
    record.reason ||
    record.tag ||
    record.declineReason ||
    record.declineOfKey,
  );
  const subject =
    structured && !record.mark
      ? leadingSubject(record.words, record.who)
      : undefined;
  const dup = duplicateLabel(record);
  const hasVersionInWords =
    containsPhrase(record.words, `v${String(record.version)}`) ||
    containsPhrase(record.words, `version ${String(record.version)}`);
  const metaParts = [
    !(structured && hasVersionInWords) && `Version ${String(record.version)}`,
    !(structured && containsPhrase(record.words, record.tag)) && record.tag,
    !dup &&
      !(structured && containsPhrase(record.words, record.declineReason)) &&
      record.declineReason,
    dup,
    record.when,
    record.channel,
  ].filter(Boolean);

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
                  version={record.version}
                  onNotMe={onNotMe}
                />
                <Named>{record.words.slice(subject.length)}</Named>
              </>
            ) : (
              <Named>{record.words}</Named>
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
          {record.mark ? (
            <>
              {record.who}, Version {record.version} · {record.when} ·{" "}
              {record.channel}
            </>
          ) : subject ? (
            metaParts.join(" · ")
          ) : (
            <>
              <VerdictName
                name={record.who}
                channel={record.channel}
                version={record.version}
                onNotMe={onNotMe}
              />
              {metaParts.length > 0 && ` · ${metaParts.join(" · ")}`}
            </>
          )}
        </small>
        {record.mark && <small>{record.mark}</small>}
        {children}
      </span>
    </div>
  );
}
