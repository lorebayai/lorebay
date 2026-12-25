"use client";

import { useTranslations } from "#translator";
import { useFormats } from "../../../format";
import { BookOpen } from "lucide-react";
import { useState } from "react";
import {
  BarList,
  barListTable,
  type BarListRow,
} from "../../../patterns/bar-list";
import { Figure } from "../../../patterns/figure";
import { StatFigure } from "../../../patterns/stat-figure";
import {
  WidgetFrame,
  type WidgetFrameProps,
  type WidgetFrameSeeAll,
} from "../../../patterns/widget-frame";
import {
  Avatar,
  AvatarFallback,
  AvatarImage,
} from "../../../primitives/avatar";
import { Button } from "../../../primitives/button";
import { Tile } from "../../../primitives/tile";
import { HarnessLogo } from "../../agents/harness-logo";
import type { ActorIdentity } from "../../shared/actor-mark";
import { StatusLabel } from "../../shared/status-label";
import styles from "./knowledge-to-review.module.css";

const title = "Knowledge to review";
const orders = [
  { value: "waiting-on-you-first", label: "Waiting on you first" },
  { value: "by-space", label: "By space" },
  { value: "most-proposals", label: "Most proposals" },
] as const;
const number = new Intl.NumberFormat("en-US");
const rowLimit = { M: 5, L: 8, phone: 1 } as const;
const empty = {
  kind: "empty",
  message: "No Knowledge waiting on you",
} as const;

type Person = Extract<ActorIdentity, { kind: "person" }> & { id: string };
type Agent = Extract<ActorIdentity, { kind: "agent" }> & {
  id: string;
  harness?: string;
  sponsor?: Pick<Person, "id" | "name">;
};
type SpaceRef = { id: string; name: string };
type Destination =
  | Omit<Extract<WidgetFrameSeeAll, { href: string }>, "label">
  | Omit<Extract<WidgetFrameSeeAll, { onClick: () => void }>, "label">;

export type KnowledgeToReviewOrder = (typeof orders)[number]["value"];

export type KnowledgeToReviewBatch = {
  id: string;
  proposer: Person | Agent;
  space: SpaceRef;
  waitingOn: Pick<Person, "id" | "name">;
  /** Full proposal count, which can exceed the number of preview titles. */
  changeCount: number;
  entryTitles: readonly string[];
  age: string;
  /** Nonnegative minutes elapsed at the widget's reporting time. */
  ageMinutes: number;
  canReview: boolean;
};

export type KnowledgeToReviewSpaceFlags = {
  space: SpaceRef;
  changesWaiting: number;
  brokenLinks: number;
  reviewDatesPassed: number;
};

export type KnowledgeToReviewProps = Omit<
  WidgetFrameProps,
  "title" | "icon" | "children" | "footer" | "seeAll" | "loadingPlaceholder"
> & {
  /** Pending batches visible to the reader before applying the saved Space scope. */
  batches: readonly KnowledgeToReviewBatch[];
  spaceFlags: readonly KnowledgeToReviewSpaceFlags[];
  reader: Pick<Person, "id">;
  /** Saved Space IDs for the data. The frame's scope controls are independent. */
  scopeIds?: readonly string[];
  order?: KnowledgeToReviewOrder;
  defaultOrder?: KnowledgeToReviewOrder;
  onOrderChange?: (order: KnowledgeToReviewOrder) => void;
  readOnly?: boolean;
  onReview?: (batch: KnowledgeToReviewBatch) => void;
  seeAll?: Destination;
};

function changes(count: number) {
  return `${number.format(count)} ${count === 1 ? "change" : "changes"}`;
}

function firstName(name: string) {
  return name.trim().split(/\s+/u)[0];
}

function ProposerMark({ proposer }: { proposer: Person | Agent }) {
  const initial = Array.from(proposer.name.trim())[0] ?? "";
  if (proposer.kind === "agent") {
    return (
      <Tile
        aria-hidden="true"
        size="sm"
        tone={proposer.tone}
        letter={proposer.letter ?? initial}
      />
    );
  }
  return (
    <Avatar
      aria-hidden="true"
      size="sm"
      variant={proposer.state === "removed" ? "pale" : undefined}
    >
      {proposer.src && !proposer.state && (
        <AvatarImage src={proposer.src} alt="" />
      )}
      <AvatarFallback>{proposer.initials ?? initial}</AvatarFallback>
    </Avatar>
  );
}

function BatchRow({
  batch,
  readerId,
  onReview,
}: {
  batch: KnowledgeToReviewBatch;
  readerId: string;
  onReview?: KnowledgeToReviewProps["onReview"];
}) {
  const {
    proposer,
    space,
    waitingOn,
    changeCount,
    entryTitles,
    age,
    canReview,
  } = batch;
  const yours = waitingOn.id === readerId;
  const entries = entryTitles.join(", ");
  const sponsor = proposer.kind === "agent" ? proposer.sponsor : undefined;

  return (
    <li className={styles.row}>
      <ProposerMark proposer={proposer} />
      <div className={styles.rowBody}>
        <p className={styles.meta}>
          <span>
            <b>
              {proposer.id === readerId && proposer.kind === "person"
                ? "You"
                : proposer.name}
            </b>
            {proposer.kind === "agent" && proposer.harness && (
              <>
                {" "}
                <HarnessLogo
                  harness={proposer.harness}
                  namedBy={proposer.name}
                  presentation="nested"
                />
              </>
            )}
            {sponsor && (
              <>
                {" "}
                for {sponsor.id === readerId ? "you" : firstName(sponsor.name)}
              </>
            )}
          </span>
          <span>{changes(changeCount)}</span>
          <span>{space.name}</span>
        </p>
        {entries && (
          <p className={styles.entries} title={entries}>
            {entries}
          </p>
        )}
      </div>
      <StatusLabel
        className={styles.recipient}
        object="request"
        state="waiting"
        who={waitingOn.name}
        viewer={yours ? waitingOn.name : undefined}
        title={waitingOn.name}
      />
      <span className={styles.age}>{age}</span>
      {yours && canReview && onReview && (
        <Button
          className={styles.review}
          size="sm"
          aria-label={`Review ${changes(changeCount)} in ${space.name} from ${proposer.name}`}
          onClick={() => {
            onReview(batch);
          }}
        >
          Review
        </Button>
      )}
    </li>
  );
}

function FlaggedKnowledge({
  spaceFlags,
}: {
  spaceFlags: readonly KnowledgeToReviewSpaceFlags[];
}) {
  const t = useTranslations();
  const name = "Flagged Knowledge, by space";
  const rows = spaceFlags
    .map(
      ({ space, changesWaiting, brokenLinks, reviewDatesPassed }) =>
        ({
          id: space.id,
          label: space.name,
          value: changesWaiting + brokenLinks + reviewDatesPassed,
          segments: [
            {
              id: "changes-waiting",
              label:
                changesWaiting === 1 ? "change waiting" : "changes waiting",
              value: changesWaiting,
            },
            {
              id: "broken-links",
              label: brokenLinks === 1 ? "broken link" : "broken links",
              value: brokenLinks,
            },
            {
              id: "review-dates-passed",
              label:
                reviewDatesPassed === 1
                  ? "review date passed"
                  : "review dates passed",
              value: reviewDatesPassed,
            },
          ],
        }) satisfies BarListRow,
    )
    .sort((a, b) => b.value - a.value);

  const most = rows[0];
  if (!most) return null;
  const table = barListTable(t, rows, {
    caption: name,
    rowColumn: "Space",
    valueColumn: "Flags",
  });

  return (
    <Figure
      name={name}
      takeaway={`${most.label} has the most flags, ${number.format(most.value)}.`}
      table={table}
    >
      <BarList name="Flags by space" rows={rows} />
    </Figure>
  );
}

export function KnowledgeToReview({
  batches,
  spaceFlags,
  reader,
  scopeIds,
  size = "M",
  state,
  order,
  defaultOrder = "waiting-on-you-first",
  onOrderChange,
  readOnly,
  onReview,
  seeAll,
  menu,
  ...frameProps
}: KnowledgeToReviewProps) {
  const format = useFormats();
  const [localOrder, setLocalOrder] = useState(defaultOrder);
  const boardOrder = orders.find(({ value }) => value === menu?.order?.value);
  const activeOrder = boardOrder?.value ?? order ?? localOrder;
  const inScope = (id: string) => !scopeIds?.length || scopeIds.includes(id);
  const scoped = batches.filter(({ space }) => inScope(space.id));
  const scopedFlags =
    size === "L" ? spaceFlags.filter(({ space }) => inScope(space.id)) : [];
  const yours = scoped.filter(({ waitingOn }) => waitingOn.id === reader.id);
  const total = scoped.reduce((sum, batch) => sum + batch.changeCount, 0);
  const hasContent = total > 0 || scopedFlags.length > 0;
  const yourTotal = yours.reduce((sum, batch) => sum + batch.changeCount, 0);
  const oldest = yours.reduce<KnowledgeToReviewBatch | undefined>(
    (current, batch) =>
      !current || batch.ageMinutes > current.ageMinutes ? batch : current,
    undefined,
  );
  const rows =
    size === "S"
      ? []
      : scoped
          .sort((a, b) => {
            const primary =
              activeOrder === "by-space"
                ? format.compare(a.space.name, b.space.name)
                : activeOrder === "most-proposals"
                  ? b.changeCount - a.changeCount
                  : 0;

            return (
              primary ||
              Number(b.waitingOn.id === reader.id) -
                Number(a.waitingOn.id === reader.id) ||
              b.ageMinutes - a.ageMinutes
            );
          })
          .slice(0, rowLimit[size]);

  const frameState =
    state?.kind === "empty"
      ? { ...empty, ...state }
      : state?.kind === "loading"
        ? { shape: "rows" as const, ...state }
        : (!state || state.kind === "ready") && !hasContent
          ? empty
          : state;
  const content = hasContent && (
    <div className={styles.body} data-size={size}>
      <div className={styles.main}>
        <StatFigure
          name="Changes waiting on you"
          value={yourTotal > 99 ? "99+" : number.format(yourTotal)}
          label={
            yourTotal === 1 ? "change waits on you" : "changes wait on you"
          }
          comparison={oldest && `Oldest ${oldest.age}`}
        />
        {rows.length > 0 && (
          <ul
            className={styles.rows}
            role="list"
            aria-label="Pending Knowledge batches"
          >
            {rows.map((batch) => (
              <BatchRow
                key={batch.id}
                batch={batch}
                readerId={reader.id}
                onReview={readOnly ? undefined : onReview}
              />
            ))}
          </ul>
        )}
      </div>
      {scopedFlags.length > 0 && <FlaggedKnowledge spaceFlags={scopedFlags} />}
    </div>
  );

  return (
    <WidgetFrame
      {...frameProps}
      size={size}
      title={title}
      icon={BookOpen}
      state={frameState}
      loadingPlaceholder={size !== "S" ? content || undefined : undefined}
      menu={{
        ...menu,
        order: {
          value: activeOrder,
          options: orders,
          onChange: (value) => {
            const next = orders.find((item) => item.value === value)?.value;
            if (!next) return;
            setLocalOrder(next);
            onOrderChange?.(next);
            menu?.order?.onChange(next);
          },
        },
      }}
      seeAll={
        seeAll && total > 0
          ? { ...seeAll, label: `See all ${changes(total)}` }
          : undefined
      }
    >
      {content}
    </WidgetFrame>
  );
}
