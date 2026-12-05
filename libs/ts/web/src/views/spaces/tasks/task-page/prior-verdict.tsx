import type { ReactNode } from "react";
import { Mark } from "./frame";
import { VerdictName } from "./request-details";
import type { EarlierVerdict } from "./use-task";
import css from "./tabs.module.css";

export function PriorVerdict({
  record,
  onNotMe,
  children,
}: {
  record: EarlierVerdict & { mark?: string };
  onNotMe?: () => void;
  children?: ReactNode;
}) {
  return (
    <div className={css.earlier}>
      <Mark name={record.who} />
      <span>
        <q>{record.words}</q>
        <small>
          {record.mark ? (
            <>
              {record.who}, {record.when} · {record.channel}
            </>
          ) : (
            <>
              <VerdictName
                name={record.who}
                channel={record.channel}
                version={record.version}
                onNotMe={onNotMe}
              />
              {record.when && `, ${record.when}`}
            </>
          )}
        </small>
        {record.mark && <small>{record.mark}</small>}
        {children}
      </span>
    </div>
  );
}
