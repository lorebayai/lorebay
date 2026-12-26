import { useTranslations } from "#translator";
import { Check, ChevronRight, Ellipsis, type LucideIcon } from "lucide-react";
import { useId, useRef, type ReactNode } from "react";
import { Icon } from "../../../icon";
import { Button } from "../../../primitives/button";
import { Card } from "../../../primitives/card";
import { IconButton } from "../../../primitives/icon-button";
import {
  Menu,
  MenuContent,
  MenuItem,
  MenuTrigger,
} from "../../../primitives/menu";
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
  actions?: { markSeen: () => void };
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
            <q dir="auto">{quote}</q>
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
  actions,
  onOpen,
  ...detail
}: FeedEntryProps) {
  const t = useTranslations();
  const heading = useId();
  const opener = useRef<HTMLButtonElement>(null);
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
            ref={opener}
            variant="ghost"
            className={css.open}
            onClick={(event) => {
              onOpen(event.currentTarget);
            }}
          >
            <span dir="auto">{title}</span>
            <small>
              {title !== space && (
                <>
                  <bdi>{space}</bdi> ·{" "}
                </>
              )}
              <bdi>{time}</bdi>
            </small>
          </Button>
        </h3>
        {unseen && (
          <div className={css.meta}>
            <span
              className={css.unseen}
              role="img"
              aria-label={t("ui.spaces.feedEntry.unseen")}
            />
            {actions && (
              <Menu>
                <MenuTrigger
                  render={
                    <IconButton
                      icon={Ellipsis}
                      label={t("ui.spaces.feedEntry.moreFor", {
                        title: `\u2068${title}\u2069`,
                      })}
                      size="sm"
                    />
                  }
                />
                <MenuContent align="end">
                  <MenuItem
                    onSelect={() => {
                      actions.markSeen();
                      requestAnimationFrame(() => {
                        opener.current?.focus({ preventScroll: true });
                      });
                    }}
                  >
                    <Icon icon={Check} />
                    {t("ui.spaces.feedEntry.markSeen")}
                  </MenuItem>
                </MenuContent>
              </Menu>
            )}
          </div>
        )}
      </div>
      <FeedEntryDetails {...detail} />
    </Card>
  );
}
