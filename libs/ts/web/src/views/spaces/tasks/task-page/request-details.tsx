import {
  Popover,
  PopoverClose,
  PopoverContent,
  PopoverDescription,
  PopoverTitle,
  PopoverTrigger,
} from "@lorebay/ui/popover";
import { Button } from "@lorebay/ui/button";
import { useState, type ReactNode } from "react";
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
  version,
  onNotMe,
}: {
  name: string;
  label?: string;
  channel: string;
  version?: number;
  onNotMe?: () => void;
}) {
  const [confirming, setConfirming] = useState(false);
  if (!channel) return <>{label}</>;
  return (
    <Popover
      onOpenChange={(open) => {
        if (!open) setConfirming(false);
      }}
    >
      <PopoverTrigger className={css.requestDisclosure}>{label}</PopoverTrigger>
      <PopoverContent>
        <PopoverTitle>{name}</PopoverTitle>
        <PopoverDescription>{channel}</PopoverDescription>
        {onNotMe &&
          (confirming ? (
            <div className={css.requestDetails}>
              <p>
                Reopens 1 review request and takes back the request for changes
                {version === undefined
                  ? "."
                  : ` on version ${String(version)}.`}
              </p>
              <PopoverClose
                render={<Button variant="primary" />}
                onClick={onNotMe}
              >
                Confirm Not me
              </PopoverClose>
              <Button
                variant="ghost"
                onClick={() => {
                  setConfirming(false);
                }}
              >
                Back
              </Button>
            </div>
          ) : (
            <Button
              variant="ghost"
              onClick={() => {
                setConfirming(true);
              }}
            >
              Not me
            </Button>
          ))}
      </PopoverContent>
    </Popover>
  );
}
