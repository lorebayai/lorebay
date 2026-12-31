"use client";

import { useTranslations } from "#translator";
import { Check, ChevronRight, Ellipsis, type LucideIcon } from "lucide-react";
import { useId, useRef, type MouseEvent, type ReactNode } from "react";
import { Icon } from "../../../icon";
import { Card } from "../../../primitives/card";
import { IconButton } from "../../../primitives/icon-button";
import { Link } from "../../../primitives/link";
import {
  Menu,
  MenuContent,
  MenuItem,
  MenuTrigger,
} from "../../../primitives/menu";
import { Tile, type TileProps } from "../../../primitives/tile";
import css from "./feed-entry.module.css";

export type FeedEntryResult = {
  id: string;
  title: string;
  href?: string;
  state?: string;
};

export type FeedEntryProps = {
  title: string;
  summary?: string;
  phoneSummary?: string;
  /** Shown beneath a compact phone row so failure explanations are never hidden. */
  failureSummary?: string;
  icon: LucideIcon;
  media?: ReactNode;
  tint?: TileProps["tone"];
  status?: ReactNode;
  unseen?: boolean;
  phone?: boolean;
  targetHref?: string;
  onOpen?: () => void;
  onNavigate?: (href: string) => void;
  question?: { label: string; href: string };
  results?: readonly FeedEntryResult[];
  actions?: { markSeen: () => void };
};

function followLink(
  event: MouseEvent<HTMLAnchorElement>,
  href: string,
  onNavigate?: (href: string) => void,
) {
  if (
    !onNavigate ||
    event.defaultPrevented ||
    event.button !== 0 ||
    event.metaKey ||
    event.altKey ||
    event.shiftKey ||
    event.ctrlKey
  )
    return;
  event.preventDefault();
  onNavigate(href);
}

export function FeedEntry({
  title,
  summary,
  phoneSummary,
  failureSummary,
  icon,
  media,
  tint,
  status,
  unseen,
  phone = false,
  targetHref,
  onOpen,
  onNavigate,
  question,
  results,
  actions,
}: FeedEntryProps) {
  const t = useTranslations();
  const heading = useId();
  const opener = useRef<HTMLAnchorElement>(null);
  const titleNode = targetHref ? (
    <a
      ref={opener}
      href={targetHref}
      className={css.open}
      onClick={(event) => {
        onOpen?.();
        followLink(event, targetHref, onNavigate);
      }}
    >
      <bdi>{title}</bdi>
    </a>
  ) : (
    <span className={css.titleText}>
      <bdi>{title}</bdi>
    </span>
  );

  const unseenDot = unseen && (
    <span
      className={css.unseen}
      role="img"
      aria-label={t("ui.spaces.feedEntry.unseen")}
    />
  );

  const cardMenu = !phone && unseen && actions && (
    <Menu>
      <MenuTrigger
        render={
          <IconButton
            icon={Ellipsis}
            label={t("ui.spaces.feedEntry.moreFor", {
              title: `\u2068${title}\u2069`,
            })}
            size="sm"
            className={css.menuButton}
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
  );

  if (phone) {
    return (
      <article
        className={css.phoneRow}
        data-unseen={unseen || undefined}
        data-has-failure={failureSummary ? "" : undefined}
        aria-labelledby={heading}
      >
        <div className={css.phoneTile} aria-hidden="true">
          {media ?? <Tile icon={icon} tone={tint} size="md" />}
        </div>
        <h3 id={heading} className={css.phoneTitle} dir="auto">
          {titleNode}
        </h3>
        <div className={css.phoneEnd}>
          {phoneSummary && (
            <span className={css.phoneWord}>{phoneSummary}</span>
          )}
          {unseenDot}
          {targetHref && (
            <ChevronRight className={css.chevron} aria-hidden="true" />
          )}
        </div>
        {failureSummary && (
          <p className={css.phoneFailure} dir="auto">
            {failureSummary}
          </p>
        )}
      </article>
    );
  }

  return (
    <Card
      className={css.card}
      data-unseen={unseen || undefined}
      render={<article />}
      aria-labelledby={heading}
    >
      <div className={css.tile} aria-hidden="true">
        {media ?? <Tile icon={icon} tone={tint} size="lg" />}
      </div>
      <div className={css.body}>
        <h3 id={heading} className={css.title} dir="auto">
          {titleNode}
        </h3>
        {summary && (
          <p className={css.summary} dir="auto">
            {summary}
          </p>
        )}
        {status && <div className={css.status}>{status}</div>}
        {results && results.length > 0 && (
          <ul className={css.results} role="list">
            {results.slice(0, 2).map((result) => (
              <li key={result.id} className={css.resultItem}>
                {result.href ? (
                  <Link
                    href={result.href}
                    className={css.siblingLink}
                    onClick={(event) => {
                      onOpen?.();
                      followLink(event, result.href ?? "", onNavigate);
                    }}
                  >
                    <bdi>{result.title}</bdi>
                  </Link>
                ) : (
                  <span className={css.resultText}>
                    <bdi>{result.title}</bdi>
                  </span>
                )}
                {result.state && (
                  <span className={css.resultState}>{result.state}</span>
                )}
              </li>
            ))}
          </ul>
        )}
        {question && (
          <div className={css.questionLine}>
            <Link
              href={question.href}
              className={css.siblingLink}
              onClick={(event) => {
                onOpen?.();
                followLink(event, question.href, onNavigate);
              }}
            >
              {question.label}
              <ChevronRight className={css.inlineChevron} aria-hidden="true" />
            </Link>
          </div>
        )}
      </div>
      {(unseenDot || cardMenu || targetHref) && (
        <div className={css.meta}>
          {unseenDot}
          {cardMenu}
          {targetHref && (
            <ChevronRight className={css.chevron} aria-hidden="true" />
          )}
        </div>
      )}
    </Card>
  );
}
