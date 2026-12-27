import { useTranslations } from "#translator";
import {
  Popover,
  PopoverContent,
  PopoverDescription,
  PopoverTitle,
  PopoverTrigger,
} from "@lorebay/ui/popover";
import type { ReactNode } from "react";
import type { Ask } from "./model";
import { Mark } from "./frame";
import css from "./decision.module.css";

export function QuestionDetails({
  ask,
  children,
  answer,
}: {
  ask: Ask;
  children: ReactNode;
  answer?: string;
}) {
  const t = useTranslations();
  return (
    <Popover>
      <PopoverTrigger className={css.requestDisclosure}>
        {children}
      </PopoverTrigger>
      <PopoverContent>
        <PopoverTitle>{t("web.tasks.taskPage.questionDetails")}</PopoverTitle>
        <div className={css.requestDetails}>
          {ask.answerer && (
            <span className={css.requestPerson}>
              <Mark name={ask.answerer} />{" "}
              {t.rich("web.tasks.taskPage.waitingOnPersonRich", {
                name: ask.answerer,
                bdi: (chunks) => <bdi>{chunks}</bdi>,
              })}
            </span>
          )}
          {answer ? (
            <span>{t("web.tasks.taskPage.answeredValue", { answer })}</span>
          ) : ask.options?.length ? (
            <ul>
              {ask.options.map(({ id, label, recommended }) => (
                <li key={id}>
                  {label}
                  {recommended &&
                    t("web.tasks.taskPage.recommendedBySuffix", {
                      who: ask.who,
                    })}
                </li>
              ))}
              {!ask.optionOnly && (
                <li>{t("web.tasks.taskPage.writeAnAnswer")}</li>
              )}
            </ul>
          ) : null}
          {ask.note && <span dir="auto">{ask.note}</span>}
          {ask.meanwhile && (
            <span>
              {t.rich("web.tasks.taskPage.meanwhileQuote", {
                q: () => <q>{ask.meanwhile}</q>,
              })}
            </span>
          )}
          {ask.fallback && (
            <span>
              {t.rich("web.tasks.taskPage.ifNoAnswerQuote", {
                q: () => <q>{ask.fallback}</q>,
              })}
            </span>
          )}
        </div>
      </PopoverContent>
    </Popover>
  );
}

export function VerdictName({
  name,
  label = name,
  channel,
}: {
  name: string;
  label?: string;
  channel: string;
}) {
  if (!channel) return <bdi>{label}</bdi>;
  return (
    <Popover>
      <PopoverTrigger className={css.requestDisclosure}>
        <bdi>{label}</bdi>
      </PopoverTrigger>
      <PopoverContent>
        <PopoverTitle>
          <bdi>{name}</bdi>
        </PopoverTitle>
        <PopoverDescription>{channel}</PopoverDescription>
      </PopoverContent>
    </Popover>
  );
}
