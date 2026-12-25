"use client";

import { Newspaper } from "lucide-react";
import { useState } from "react";
import { Figure } from "../../../patterns/figure";
import {
  WidgetFrame,
  type WidgetFrameProps,
  type WidgetFrameSize,
} from "../../../patterns/widget-frame";
import {
  Avatar,
  AvatarFallback,
  AvatarImage,
} from "../../../primitives/avatar";
import { Tile } from "../../../primitives/tile";
import { cx } from "../../../styles/cx";
import { HarnessLogo } from "../../agents/harness-logo";
import {
  FileThumbnail,
  type FileThumbnailPreview,
} from "../../files/file-thumbnail";
import {
  GoalStatusProgress,
  type GoalStatusChecks,
} from "../../goals/goal-status";
import type { ActorIdentity } from "../../shared/actor-mark";
import { StatusLabel, type StatusState } from "../../shared/status-label";
import { FeedCard } from "../../spaces/feed-card";
import styles from "./feed.module.css";

const orders = [
  { value: "newest-first", label: "Newest first" },
  { value: "unseen-first", label: "Unseen first" },
] as const;
const limits = { S: 3, M: 5, L: 8, phone: 3 };
const cardSizes = { S: "sm", M: "md", L: "lg", phone: "sm" } as const;

const kinds = {
  "goal-update": "Goal update",
  request: "Request",
  knowledge: "Knowledge change",
  result: "Result",
  "live-view": "Live view",
  "task-ended": "Task ended",
  goal: "Goal",
};

export type FeedOrder = (typeof orders)[number]["value"];
export type FeedEventKind = keyof typeof kinds;

export type FeedPersonRef = { id: string; name: string };

export type FeedActor = { id: string } & (
  | Extract<ActorIdentity, { kind: "person" }>
  | (Extract<ActorIdentity, { kind: "agent" }> & {
      harness?: string;
      sponsor?: FeedPersonRef;
    })
);

type FeedEventIdentity = {
  id: string;
  actor: FeedActor;
  space: { id: string; name: string };
  goalId?: string;
  dateTime?: string;
  age: string;
  seen: boolean;
};

export type FeedEvent = FeedEventIdentity &
  (
    | {
        kind: "goal-update";
        text: string;
        state?: StatusState<"goal">;
        checks?: GoalStatusChecks;
      }
    | {
        kind: "request";
        text: string;
        recipient?: FeedPersonRef;
        amount?: string;
      }
    | { kind: "knowledge"; text: string; state: StatusState<"knowledge"> }
    | {
        kind: "result";
        taskKey: string;
        title: string;
        state: StatusState<"review">;
        file?: { name: string; preview: FileThumbnailPreview };
        figure?: string;
      }
    | { kind: "live-view"; taskKey: string; title: string }
    | {
        kind: "task-ended";
        taskKey: string;
        title: string;
        state: Extract<StatusState<"task">, "done" | "failed" | "canceled">;
        note?: string;
      }
    | { kind: "goal"; text: string; checks?: GoalStatusChecks }
  );

/** Match any selected ID within a field and every populated field across the scope. */
export interface FeedFilters {
  spaceIds?: readonly string[];
  goalIds?: readonly string[];
  agentIds?: readonly string[];
  kinds?: readonly FeedEventKind[];
}

export type FeedProps = Omit<
  WidgetFrameProps,
  "title" | "icon" | "children" | "footer" | "loadingPlaceholder" | "seeAll"
> & {
  /** Reader-visible cards in newest-first Feed order, including tied activity. */
  events: readonly FeedEvent[];
  /** The fixed Space subject on Overview. */
  spaceId?: string;
  /** Saved result filters, independent of the frame's scope display. */
  filters?: FeedFilters;
  viewer?: FeedPersonRef;
  defaultOrder?: FeedOrder;
  seeAll?:
    { href: string; onClick?: never } | { onClick: () => void; href?: never };
};

function matches<T>(choices: readonly T[] | undefined, value: T | undefined) {
  return !choices?.length || (value !== undefined && choices.includes(value));
}

function feedHeadline(event: FeedEvent) {
  switch (event.kind) {
    case "goal-update":
    case "request":
      return `“${event.text}”`;
    case "task-ended":
      return `${event.taskKey} ${event.title}${event.note ? ` · “${event.note}”` : ""}`;
    case "result":
    case "live-view":
      return `${event.taskKey} ${event.title}`;
    case "knowledge":
    case "goal":
      return event.text;
  }
}

function FeedStatus({
  event,
  viewerId,
}: {
  event: FeedEvent;
  viewerId?: string;
}) {
  switch (event.kind) {
    case "goal-update":
      return event.state ? (
        <StatusLabel object="goal" state={event.state} />
      ) : null;
    case "request": {
      const { recipient } = event;
      const recipientName = recipient?.name.trim();
      return (
        <StatusLabel
          object="request"
          state="waiting"
          who={recipientName}
          viewer={
            recipient && recipient.id === viewerId ? recipientName : undefined
          }
        />
      );
    }
    case "knowledge":
      return <StatusLabel object="knowledge" state={event.state} />;
    case "result":
      return <StatusLabel object="review" state={event.state} />;
    case "live-view":
      return <StatusLabel object="task" state="working" />;
    case "task-ended":
      return <StatusLabel object="task" state={event.state} />;
    case "goal":
      return <StatusLabel object="goal" state="achieved" />;
  }
}

function FeedActorMark({ actor }: { actor: FeedActor }) {
  const initial = Array.from(actor.name.trim())[0] ?? "";
  return actor.kind === "agent" ? (
    <Tile size="sm" letter={actor.letter ?? initial} tone={actor.tone} />
  ) : (
    <Avatar size="sm" aria-hidden="true">
      {actor.src && <AvatarImage src={actor.src} alt="" />}
      <AvatarFallback>{actor.initials ?? initial}</AvatarFallback>
    </Avatar>
  );
}

function FeedByline({
  actor,
  viewerId,
}: {
  actor: FeedActor;
  viewerId?: string;
}) {
  if (actor.kind === "person") {
    return <strong>{actor.id === viewerId ? "You" : actor.name}</strong>;
  }
  const sponsorName = actor.sponsor?.name.trim();
  return (
    <>
      <strong>{actor.name}</strong>
      {actor.harness && (
        <>
          {" "}
          <HarnessLogo
            harness={actor.harness}
            namedBy={actor.name}
            presentation="nested"
          />
        </>
      )}
      {sponsorName &&
        ` for ${actor.sponsor?.id === viewerId ? "you" : sponsorName.replace(/\s.*$/u, "")}`}
    </>
  );
}

function feedDetail(event: FeedEvent) {
  switch (event.kind) {
    case "goal-update":
    case "goal":
      return (
        event.checks && (
          <div className={styles.checks}>
            <GoalStatusProgress checks={event.checks} />
          </div>
        )
      );
    case "request":
      return (
        event.amount && <span className={styles.amount}>{event.amount}</span>
      );
    case "result":
      return event.file ? (
        <span
          className={styles.thumbnail}
          role="img"
          aria-label={event.file.name}
        >
          <FileThumbnail preview={event.file.preview} aria-hidden="true" />
        </span>
      ) : (
        event.figure && <span className={styles.amount}>{event.figure}</span>
      );
    default:
      return undefined;
  }
}

function FeedEvents({
  events,
  size,
  viewer,
}: Pick<FeedProps, "events" | "viewer"> & { size: WidgetFrameSize }) {
  return (
    <ul className={styles.events} role="list">
      {events.slice(0, limits[size]).map((event) => (
        <li key={event.id}>
          <FeedCard
            variant="compact"
            size={cardSizes[size]}
            headline={feedHeadline(event)}
            kind={kinds[event.kind]}
            space={event.space.name}
            time={
              event.dateTime ? (
                <time dateTime={event.dateTime}>{event.age}</time>
              ) : (
                event.age
              )
            }
            seen={event.seen}
            actor={<FeedActorMark actor={event.actor} />}
            byline={<FeedByline actor={event.actor} viewerId={viewer?.id} />}
            status={<FeedStatus event={event} viewerId={viewer?.id} />}
            figure={size === "L" ? feedDetail(event) : undefined}
          />
        </li>
      ))}
    </ul>
  );
}

const emptyMessage = "Nothing happened yet";

export function Feed({
  events,
  spaceId,
  filters,
  viewer,
  size = "M",
  state,
  menu,
  defaultOrder = "newest-first",
  seeAll,
  className,
  cardClassName,
  ...frameProps
}: FeedProps) {
  const [order, setOrder] = useState<FeedOrder>(defaultOrder);
  // The phone keeps its three newest headlines even when the desktop order is saved.
  const unseenFirst =
    size !== "phone" && (menu?.order?.value ?? order) === "unseen-first";
  const matchingEvents = events.filter(
    (event) =>
      (spaceId
        ? event.space.id === spaceId
        : matches(filters?.spaceIds, event.space.id)) &&
      matches(filters?.goalIds, event.goalId) &&
      matches(
        filters?.agentIds,
        event.actor.kind === "agent" ? event.actor.id : undefined,
      ) &&
      matches(filters?.kinds, event.kind),
  );
  const visible = unseenFirst
    ? matchingEvents.sort((a, b) => Number(a.seen) - Number(b.seen))
    : matchingEvents;

  const frameState =
    (!visible.length && (!state || state.kind === "ready")) ||
    state?.kind === "empty"
      ? {
          kind: "empty" as const,
          message: emptyMessage,
          ...(state?.kind === "empty" ? state : undefined),
        }
      : state?.kind === "loading"
        ? { shape: "rows" as const, ...state }
        : state;

  const pending = state?.kind === "loading" || state?.kind === "failed";

  return (
    <WidgetFrame
      {...frameProps}
      title="Feed"
      icon={Newspaper}
      size={size}
      state={frameState}
      className={cx(styles.frame, className)}
      cardClassName={cx(pending && styles.pending, cardClassName)}
      menu={{
        ...menu,
        order:
          size === "phone"
            ? undefined
            : (menu?.order ?? {
                value: order,
                options: orders,
                onChange: (value) => {
                  const selected = orders.find(
                    (option) => option.value === value,
                  );
                  if (selected) setOrder(selected.value);
                },
              }),
      }}
      seeAll={seeAll && { ...seeAll, label: "See all in Feed" }}
    >
      {visible.length ? (
        <FeedEvents events={visible} size={size} viewer={viewer} />
      ) : state?.kind === "stale" ? (
        <Figure name="Feed" state={{ kind: "empty", message: emptyMessage }} />
      ) : null}
    </WidgetFrame>
  );
}
