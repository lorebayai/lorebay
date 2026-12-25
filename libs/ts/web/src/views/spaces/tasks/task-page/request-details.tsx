import {
  Popover,
  PopoverClose,
  PopoverContent,
  PopoverDescription,
  PopoverTitle,
  PopoverTrigger,
} from "@lorebay/ui/popover";
import { Button } from "@lorebay/ui/button";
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
  return (
    <Popover>
      <PopoverTrigger className={css.requestDisclosure}>
        {children}
      </PopoverTrigger>
      <PopoverContent>
        <PopoverTitle>Question details</PopoverTitle>
        <div className={css.requestDetails}>
          {ask.answerer && (
            <span className={css.requestPerson}>
              <Mark name={ask.answerer} /> Waiting on {ask.answerer}
            </span>
          )}
          {answer ? (
            <span>Answered {answer}</span>
          ) : ask.options?.length ? (
            <ul>
              {ask.options.map(({ id, label, recommended }) => (
                <li key={id}>
                  {label}
                  {recommended && ` · recommended by ${ask.who}`}
                </li>
              ))}
              <li>Write an answer</li>
            </ul>
          ) : null}
          {ask.meanwhile && (
            <span>
              Meanwhile · <q>{ask.meanwhile}</q>
            </span>
          )}
          {ask.fallback && (
            <span>
              If no answer · <q>{ask.fallback}</q>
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
  onNotMe,
}: {
  name: string;
  label?: string;
  channel: string;
  version?: number;
  onNotMe?: () => void;
}) {
  if (!channel) return <>{label}</>;
  return (
    <Popover>
      <PopoverTrigger className={css.requestDisclosure}>{label}</PopoverTrigger>
      <PopoverContent>
        <PopoverTitle>{name}</PopoverTitle>
        <PopoverDescription>{channel}</PopoverDescription>
        {onNotMe && (
          <PopoverClose render={<Button variant="ghost" />} onClick={onNotMe}>
            Not me
          </PopoverClose>
        )}
      </PopoverContent>
    </Popover>
  );
}
