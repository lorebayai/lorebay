import { Button } from "@lorebay/ui/button";
import { Card, CardTitle } from "@lorebay/ui/card";
import type { TrailItem } from "@lorebay/ui/column";
import { CopyButton } from "@lorebay/ui/copy-button";
import { coverColors } from "@lorebay/ui/cover";
import { Icon } from "@lorebay/ui/icon";
import { Link } from "@lorebay/ui/link";
import { RowMark } from "@lorebay/ui/row-mark";
import { FileText } from "lucide-react";
import { useId, useRef, useState } from "react";
import { followRouteLink } from "../../../../shell/route-navigation";
import { KnowledgePaper } from "./knowledge-column";
import { mostRead, type Entry, type Folder } from "./model";
import styles from "./knowledge-view.module.css";

export type KnowledgeCardItem = {
  item: TrailItem;
  summary?: string;
  rule?: boolean;
  href?: string;
  onOpen: () => void;
};

function itemTotal(total: number) {
  return `${total.toLocaleString("en-US")} ${total === 1 ? "entry" : "entries"}`;
}

function KnowledgeCard({
  item,
  summary,
  rule,
  href,
  onOpen,
}: KnowledgeCardItem) {
  const description = item.kind === "folder" ? itemTotal(item.total) : summary;
  const contents = (
    <>
      <span className={styles.cardTitle}>
        <span className={styles.cardName}>
          {item.kind === "entry" && <KnowledgePaper proposed={item.proposed} />}
          <strong>{item.name}</strong>
        </span>
        <span className={styles.cardCues}>
          {rule && <span className={styles.ruleCue}>Rule</span>}
          <RowMark counts={item.counts} />
        </span>
      </span>
      {description && <span className={styles.cardSummary}>{description}</span>}
    </>
  );
  return (
    <Card size="tight">
      {href ? (
        <Link
          variant="ink"
          className={styles.cardLink}
          href={href}
          onClick={(event) => {
            followRouteLink(event, href, onOpen);
          }}
        >
          {contents}
        </Link>
      ) : (
        <div className={styles.cardLink}>{contents}</div>
      )}
    </Card>
  );
}

export function KnowledgeCards({
  cards,
}: {
  cards: readonly KnowledgeCardItem[];
}) {
  return cards.length ? (
    <ul className={styles.cardGrid} role="list" aria-label="Folder cards">
      {cards.map((card) => (
        <li key={`${card.item.kind}:${card.item.id}`}>
          <KnowledgeCard {...card} />
        </li>
      ))}
    </ul>
  ) : (
    <p className={styles.note}>This folder is empty.</p>
  );
}

export function KnowledgeDeck({
  folder,
  cover,
  cards,
  onLayout,
  phone,
}: {
  folder: Extract<TrailItem, { kind: "folder" }>;
  cover?: KnowledgeCardItem;
  cards: readonly KnowledgeCardItem[];
  onLayout?: () => void;
  phone: boolean;
}) {
  const fanId = useId();
  const countId = useId();
  const trigger = useRef<HTMLButtonElement>(null);
  const [hovered, setHovered] = useState(false);
  const [focused, setFocused] = useState(false);
  const [pinned, setPinned] = useState(false);
  const [dismissed, setDismissed] = useState(false);
  const counts = folder.counts;
  const states = [
    counts.review > 0 && `${counts.review.toLocaleString("en-US")} to review`,
    counts.fix > 0 && `${counts.fix.toLocaleString("en-US")} to fix`,
    counts.new > 0 && `${counts.new.toLocaleString("en-US")} new`,
  ]
    .filter(Boolean)
    .join(" · ");
  const canFan = Boolean(
    states || cards.length > 1 || (cards.length && !cover),
  );
  const open = canFan && !dismissed && (hovered || focused || pinned);
  const heading = (
    <>
      <strong>{folder.name}</strong>
      <span id={countId}>{itemTotal(folder.total)}</span>
    </>
  );
  return (
    <li
      className={[styles.deck, coverColors(folder.hue)].join(" ")}
      data-knowledge-deck=""
      data-fanned={open || undefined}
      onPointerEnter={(event) => {
        if (!canFan || event.pointerType === "touch") return;
        setHovered(true);
        setDismissed(false);
      }}
      onPointerLeave={() => {
        setHovered(false);
      }}
      onFocus={(event) => {
        if (
          !canFan ||
          (!open && !trigger.current?.isSameNode(event.target)) ||
          !event.target.matches(":focus-visible")
        )
          return;
        setFocused(true);
        if (!event.currentTarget.contains(event.relatedTarget))
          setDismissed(false);
      }}
      onBlur={(event) => {
        if (!event.currentTarget.contains(event.relatedTarget))
          setFocused(false);
      }}
      onKeyDown={(event) => {
        if (event.key !== "Escape" || !open) return;
        event.stopPropagation();
        trigger.current?.focus();
        setPinned(false);
        setDismissed(true);
      }}
    >
      {canFan ? (
        <button
          ref={trigger}
          className={styles.deckToggle}
          type="button"
          aria-label={folder.name}
          aria-describedby={countId}
          aria-expanded={open}
          aria-controls={fanId}
          onClick={() => {
            setDismissed(pinned);
            setPinned(!pinned);
          }}
        >
          {heading}
        </button>
      ) : (
        <div className={styles.deckHeading}>{heading}</div>
      )}
      {!open && (
        <div
          className={styles.deckTop}
          data-deck-cover=""
          data-stacked={(cover !== undefined && cards.length > 1) || undefined}
        >
          {cover ? (
            <KnowledgeCard {...cover} />
          ) : (
            <p className={styles.deckEmpty}>
              {cards.length > 0
                ? "No entries at this level."
                : "This folder is empty."}
            </p>
          )}
        </div>
      )}
      {canFan && (
        <div id={fanId} hidden={!open}>
          {open && (
            <>
              {cards.length > 0 && (
                <ul className={styles.fanCards} data-deck-fan="" role="list">
                  {cards.map((card) => (
                    <li key={`${card.item.kind}:${card.item.id}`}>
                      <KnowledgeCard {...card} />
                    </li>
                  ))}
                </ul>
              )}
              {states && <p className={styles.deckStates}>{states}</p>}
            </>
          )}
        </div>
      )}
      {onLayout && (
        <Button
          className={styles.deckLayout}
          variant="ghost"
          size={phone ? "touch" : "sm"}
          aria-label={`Lay out ${folder.name}`}
          onClick={onLayout}
        >
          Lay out
        </Button>
      )}
    </li>
  );
}

type RecentGroup = { count: number; entryIds: readonly string[] };

export type KnowledgeChangedLately = {
  thisWeek: RecentGroup;
  thisQuarter: RecentGroup;
  settled: RecentGroup;
};

export function ChangedLately({
  facts,
  open,
  href,
  onOpen,
  cardFor,
}: {
  facts: KnowledgeChangedLately;
  open: boolean;
  href: string;
  onOpen?: (href: string) => void;
  cardFor: (id: string) => KnowledgeCardItem | undefined;
}) {
  const id = useId();
  const groups = [
    { label: "This week", ...facts.thisWeek },
    { label: "This quarter", ...facts.thisQuarter },
    { label: "Settled", ...facts.settled },
  ];
  return (
    <section className={styles.changedLately} aria-labelledby={id}>
      <div className={styles.modeHeading}>
        <CardTitle id={id}>Changed lately</CardTitle>
        {!open && (
          <span className={styles.recentCounts}>
            {groups
              .map(
                ({ label, count }) =>
                  `${label} ${count.toLocaleString("en-US")}`,
              )
              .join(" · ")}
          </span>
        )}
        <Link
          variant="ink"
          href={href}
          aria-label={open ? undefined : "See Changed lately"}
          onClick={(event) => {
            followRouteLink(event, href, onOpen);
          }}
        >
          {open ? "Back to Knowledge" : "See"}
        </Link>
      </div>
      {open &&
        groups.map(({ label, count, entryIds }) => (
          <section key={label} aria-label={label}>
            <div className={styles.recentGroupHeading}>
              <CardTitle level={3}>{label}</CardTitle>
              <span>{itemTotal(count)}</span>
            </div>
            <ul className={styles.resultRows} role="list">
              {Array.from(new Set(entryIds), cardFor).map(
                (card) =>
                  card && (
                    <li key={card.item.id}>
                      <KnowledgeCard {...card} />
                    </li>
                  ),
              )}
            </ul>
          </section>
        ))}
    </section>
  );
}

export function ReadMost({
  entries,
  hue,
  onEntry,
}: {
  entries: readonly Entry[];
  hue: Folder["hue"];
  onEntry: (id: string) => void;
}) {
  const top = mostRead(entries);
  const max = top[0]?.count;
  if (!max) return null;
  return (
    <section
      className={[styles.most, coverColors(hue)].join(" ")}
      aria-label="Agents read most, last 14 days"
    >
      <h3>Agents read most, last 14 days</h3>
      <ul>
        {top.map(({ entry, count }) => (
          <li key={entry.id}>
            <button
              type="button"
              onClick={() => {
                onEntry(entry.id);
              }}
            >
              <span>{entry.name}</span>
              <i
                aria-hidden="true"
                style={{ inlineSize: `${String((count / max) * 100)}%` }}
              />
              <small>{count}</small>
            </button>
          </li>
        ))}
      </ul>
    </section>
  );
}

export function RulesLimit({
  count,
  percent,
  attempt,
  setBy,
  phone,
  compact,
}: {
  count: number;
  percent?: number;
  attempt?: { required: number; remaining: number };
  setBy: string;
  phone?: boolean;
  compact?: boolean;
}) {
  return (
    <div className={styles.limit} data-phone={phone || undefined}>
      <p>
        {count} {count === 1 ? "Rule" : "Rules"}
        {percent !== undefined && ` · ${String(percent)}% of the Rules limit`}
        {!compact && ` · set by ${setBy}`}
      </p>
      {!compact && (
        <p>
          Agents read these first. Lorebay can’t force an agent to follow them.
        </p>
      )}
      {attempt ? (
        <p>
          This change needs {String(attempt.required)}% of the Rules limit.{" "}
          {String(attempt.remaining)}% is left.
        </p>
      ) : percent !== undefined && percent >= 100 ? (
        <p>At the limit, you can’t add more Rules.</p>
      ) : percent !== undefined && percent >= 80 ? (
        <p>You’re near the Rules limit.</p>
      ) : null}
    </div>
  );
}

export function EmptyCopy({
  phone,
  prompt,
  connect,
}: {
  phone: boolean;
  prompt?: string;
  connect?: { label: string; onOpen: () => void };
}) {
  return (
    <section className={styles.emptyCopy} data-phone={phone || undefined}>
      <h3>No entries yet</h3>
      {connect ? (
        <Button
          variant="primary"
          size={phone ? "touch" : "lg"}
          onClick={connect.onOpen}
        >
          {connect.label}
        </Button>
      ) : (
        prompt && (
          <>
            <p>Ask your agent to bring in the first entry.</p>
            <CopyButton
              variant="primary"
              size={phone ? "touch" : "lg"}
              text={prompt}
              label="Copy prompt"
            />
          </>
        )
      )}
    </section>
  );
}

export function ExampleRow() {
  return (
    <li className={styles.exampleRow}>
      <Icon icon={FileText} />
      <span>
        <strong>Working in this space</strong>
        <small>Where to find the Crew plan and who to ask about it.</small>
      </span>
    </li>
  );
}
