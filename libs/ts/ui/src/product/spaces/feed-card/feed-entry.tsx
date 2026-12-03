import { ChevronRight, type LucideIcon } from "lucide-react";
import { useId, type ReactNode } from "react";
import { Icon } from "../../../icon";
import { Button } from "../../../primitives/button";
import { Card } from "../../../primitives/card";
import { InlineOverflow } from "../../../styles/inline-overflow";
import { Tile, type TileProps } from "../../../primitives/tile";
import type { FeedCardChange } from "./feed-card";
import css from "./feed-entry.module.css";

export type FeedEntryContent = {
  quote?: string;
  byline?: ReactNode;
  status?: ReactNode;
  checks?: ReactNode;
  changes: readonly FeedCardChange[];
  results?: ReactNode;
  folds?: readonly {
    id: string;
    label: ReactNode;
    changes: readonly FeedCardChange[];
  }[];
};

export type FeedEntryProps = FeedEntryContent & {
  title: string;
  space: string;
  time: string;
  icon: LucideIcon;
  tint?: TileProps["tone"];
  unseen?: boolean;
  onOpen: (trigger: HTMLElement) => void;
};

function Changes({ changes }: { changes: readonly FeedCardChange[] }) {
  return (
    <ul className={css.changes}>
      {changes.map(({ id, byline, sentence, figure }) => (
        <li key={id}>
          <div className={css.actor}>{byline}</div>
          <InlineOverflow as="div" className={css.sentence}>
            {sentence}
          </InlineOverflow>
          {figure && <div className={css.figure}>{figure}</div>}
        </li>
      ))}
    </ul>
  );
}

export function FeedEntryDetails({
  quote,
  byline,
  status,
  checks,
  changes,
  results,
  folds,
  decision,
}: FeedEntryContent & { decision?: ReactNode }) {
  return (
    <div className={css.details}>
      {quote && (
        <div className={css.quote}>
          <InlineOverflow as="div" className={css.quotation}>
            <q>{quote}</q>
          </InlineOverflow>
          {byline}
        </div>
      )}
      {(status || checks) && (
        <div className={css.status}>
          {status}
          {checks}
        </div>
      )}
      {decision}
      <Changes changes={changes} />
      {results}
      {folds?.map(({ id, label, changes }) => (
        <details className={css.fold} key={id}>
          <summary>
            <Icon icon={ChevronRight} />
            {label}
          </summary>
          <Changes changes={changes} />
        </details>
      ))}
    </div>
  );
}

export function FeedEntry({
  title,
  space,
  time,
  icon,
  tint,
  unseen,
  onOpen,
  ...detail
}: FeedEntryProps) {
  const heading = useId();
  return (
    <Card
      className={css.card}
      data-unseen={unseen || undefined}
      render={<article />}
      aria-labelledby={heading}
    >
      <div className={css.heading}>
        <Tile icon={icon} tone={tint} aria-hidden="true" />
        <h3 id={heading}>
          <Button
            variant="ghost"
            className={css.open}
            onClick={(event) => {
              onOpen(event.currentTarget);
            }}
          >
            <span>{title}</span>
            <small>{title === space ? time : `${space} · ${time}`}</small>
          </Button>
        </h3>
        {unseen && (
          <span className={css.unseen} role="img" aria-label="New change" />
        )}
      </div>
      <FeedEntryDetails {...detail} />
    </Card>
  );
}
