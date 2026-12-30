"use client";

import { useTranslations } from "#translator";
import { useFormats } from "@lorebay/ui/format";
import type { Translate } from "@lorebay/ui/messages";
import { Avatar, AvatarFallback } from "@lorebay/ui/avatar";
import { Mark } from "@lorebay/ui/mark";
import { Button } from "@lorebay/ui/button";
import { Icon } from "@lorebay/ui/icon";
import { IconButton } from "@lorebay/ui/icon-button";
import { QueueRow } from "@lorebay/ui/queue-row";
import { Link } from "@lorebay/ui/link";
import { MarkdownView } from "@lorebay/ui/markdown-view";
import { personInitials } from "@lorebay/ui/person-initials";
import { Tile } from "@lorebay/ui/tile";
import { ToolBadge } from "@lorebay/ui/vendor-mark";
import { VisuallyHidden } from "@lorebay/ui/visually-hidden";
import { BellRing, ChevronRight, CircleAlert, MailOpen } from "lucide-react";
import { useContext, type RefObject, type ReactNode } from "react";
import { RequestPane } from "@lorebay/ui/request-pane";
import {
  isOpenRequest,
  type Activity,
  type ReadActivityTime,
} from "./activity";
import { kindIcons, type KindActor } from "@lorebay/ui/kind-mark";
import { requestActor } from "./waiting-list";
import { FrameWebBase } from "../../../../shell/app-frame";
import {
  allowedRouteHref,
  followRouteLink,
  type RouteNavigation,
} from "../../../../shell/route-navigation";
import { ResultCard } from "../../../spaces/requests/waiting-on-you/result-card";
import {
  isTakenBack,
  kindLabel,
  kindSelectKey,
  taskVerdict,
  verbLabel,
  verbSelectKey,
} from "./inbox-model";
import { defaultInboxDisplay, type InboxDisplayChoice } from "./inbox-controls";
import css from "./all.module.css";
import { isolateValues, DotValues } from "@lorebay/ui/ltr-value";

const recordNouns: Partial<Record<string, Parameters<Translate>[0]>> = {
  F: "web.catchUp.inbox.record.file",
  G: "web.catchUp.inbox.record.goal",
  K: "web.catchUp.inbox.record.knowledge",
  R: "web.catchUp.inbox.record.request",
  T: "web.catchUp.inbox.record.task",
};

function requestObject(t: Translate, item: Activity): string {
  const req = item.request;
  if (req?.amount && req.payee) {
    return t("web.catchUp.inbox.amountToPayee", {
      amount: req.amount,
      payee: `\u2068${req.payee}\u2069`,
    });
  }
  if (req?.changes) {
    return t("web.catchUp.inbox.changesToTarget", {
      count: req.changes.length,
      target: `\u2068${req.target.title}\u2069`,
    });
  }
  return item.object ?? "";
}

function taskRequestParts(
  t: Translate,
  item: Activity,
  actor: string,
  phone?: boolean,
) {
  const task = item.taskRequest;
  const request = item.request;
  if (!task || !request) return [];
  const words =
    phone && request.question && task.words === request.question
      ? task.title
      : task.words !== task.title
        ? task.words
        : undefined;
  if (!item.receipt) {
    const note =
      actor &&
      t("web.catchUp.inbox.requestNote", {
        kind: kindSelectKey(request.kind),
        actor: `\u2068${actor}\u2069`,
      });
    return [note, words];
  }
  const { text, attribution, closingDecision } = item.receipt;
  const verb = item.outcomeVerb ?? item.receipt.verb;
  const verdict = taskVerdict(t, {
    version: request.submittedVersion,
    verb,
    actor,
    text,
  });
  const answer = verdict ? verdict.reason : text;
  const decision =
    verdict?.decision ??
    (actor
      ? t("web.catchUp.inbox.requestResolvedNote", {
          actor: `\u2068${actor}\u2069`,
          verb: verbSelectKey(verb),
        })
      : verbLabel(t, verb));
  const asker =
    task.asker &&
    t("web.catchUp.inbox.requestAskedBy", {
      asker: `\u2068${task.asker}\u2069`,
    });
  return [
    decision,
    asker,
    words,
    answer,
    item.after,
    attribution && closingDecision,
    attribution,
  ];
}

function Sentence({ item }: { item: Activity }) {
  const t = useTranslations();
  if (item.text) return item.text;
  const act = (chunks: ReactNode) => <bdi>{chunks}</bdi>;
  const txt = (chunks: ReactNode) => <bdi>{chunks}</bdi>;
  const obj = () => (
    <strong>
      <bdi>{isolateValues(requestObject(t, item))}</bdi>
    </strong>
  );
  const actor = item.actorIsYou
    ? t("web.catchUp.inbox.you")
    : (item.actor ?? "");
  if (item.removedFromSpace && actor) {
    return t.rich("web.catchUp.inbox.removedFromSpaceSentence", {
      actor,
      act,
      obj,
    });
  }
  if (item.request && actor && !item.receipt) {
    return t.rich("web.catchUp.inbox.requestSentence", {
      kind: kindSelectKey(item.request.kind),
      actor,
      act,
      obj,
    });
  }
  if (!item.actor || (item.actor === "Lorebay" && !item.verb)) {
    return item.after
      ? t.rich("web.catchUp.inbox.sentenceObjectAfter", {
          after: item.after,
          obj,
        })
      : t.rich("web.catchUp.inbox.sentenceObject", { obj });
  }
  if (item.outcomeVerb && !item.after) {
    const objectText = requestObject(t, item);
    return objectText
      ? t.rich("web.catchUp.inbox.receiptByActor", {
          actor,
          verb: verbSelectKey(item.outcomeVerb),
          text: objectText,
          act,
          txt,
        })
      : t.rich("web.catchUp.inbox.receiptByActorNoText", {
          actor,
          verb: verbSelectKey(item.outcomeVerb),
          act,
        });
  }
  if (item.outcomeVerb && item.after) {
    return t.rich("web.catchUp.inbox.sentenceWithOutcomeAfter", {
      actor,
      verb: verbSelectKey(item.outcomeVerb),
      after: item.after,
      act,
      obj,
    });
  }
  if (item.verb && item.after) {
    return t.rich("web.catchUp.inbox.sentenceWithAfter", {
      actor,
      verb: item.verb,
      after: item.after,
      act,
      obj,
    });
  }
  return item.verb
    ? t.rich("web.catchUp.inbox.sentenceWithVerb", {
        actor,
        verb: item.verb,
        act,
        obj,
      })
    : t.rich("web.catchUp.inbox.sentenceObject", { obj });
}

const openWordKeys = {
  Result: "web.catchUp.inbox.openResult",
  Task: "web.catchUp.inbox.openTask",
  Goal: "web.catchUp.inbox.openGoal",
  Space: "web.catchUp.inbox.openSpace",
  Org: "web.catchUp.inbox.openOrg",
  Knowledge: "web.catchUp.inbox.openKnowledge",
  Security: "web.catchUp.inbox.openSecurity",
} as const satisfies Partial<
  Record<NonNullable<Activity["kind"]>, Parameters<Translate>[0]>
>;

const capital = (text: string) => text.charAt(0).toUpperCase() + text.slice(1);

const lorebayActor: KindActor = { name: "Lorebay", type: "org" };
const actorTones = { 1: "tint-1", 2: "tint-2", 3: "tint-3" } as const;

function stripQuotes(text: string): string {
  return text.startsWith("“") && text.endsWith("”") ? text.slice(1, -1) : text;
}

function ActivityActorMark({
  actor,
  size = "row",
}: {
  actor: KindActor;
  size?: "row" | "card";
}) {
  const trimmed = actor.name.trim();
  const letter = actor.initial ?? Array.from(trimmed)[0] ?? "";
  const tileSize = size === "card" ? "lg" : "md";
  const tileClass = size === "card" ? css.cardTile : css.compactTile;
  const wrapClass = size === "card" ? css.cardMark : css.compactMark;
  const badgeClass = size === "card" ? css.cardToolBadge : css.compactToolBadge;
  const glyphClass = size === "card" ? css.cardToolGlyph : css.compactToolGlyph;
  let inner: ReactNode;
  if (actor.type === "org") {
    if (actor.logo) {
      inner = (
        <Tile
          size={tileSize}
          tone="inverse"
          variant="label"
          className={tileClass}
          image={{ src: actor.logo, fallbackLetter: letter }}
        />
      );
    } else if (trimmed !== "Lorebay" && letter) {
      inner = (
        <Tile
          size={tileSize}
          tone="inverse"
          variant="label"
          className={tileClass}
          letter={letter}
        />
      );
    } else {
      inner = <Mark className={tileClass} />;
    }
  } else if (actor.type === "agent") {
    inner = (
      <Tile
        size={tileSize}
        tone={actorTones[actor.tint ?? 1]}
        letter={letter}
        className={tileClass}
      />
    );
  } else {
    inner = (
      <Avatar size={tileSize} className={tileClass}>
        <AvatarFallback>{personInitials(actor.name)}</AvatarFallback>
      </Avatar>
    );
  }
  return (
    <span className={wrapClass} aria-hidden="true">
      {inner}
      {actor.type === "agent" && actor.harness && (
        <ToolBadge
          vendor={actor.harness}
          className={badgeClass}
          glyphClassName={glyphClass}
        />
      )}
    </span>
  );
}

function rowActor(
  item: Activity,
  actors: Readonly<Record<string, KindActor>>,
  org?: KindActor,
): KindActor {
  if (item.request && !item.receipt) {
    return requestActor(item.request, actors);
  }
  const name =
    item.actorType === "agent" && !item.receipt
      ? (item.request?.asker ?? item.actor)
      : item.actor;
  if (name) {
    if (item.actorType === "agent" && item.actorInitial)
      return {
        ...actors[name],
        name: item.actor ?? name,
        type: "agent",
        initial: item.actorInitial,
      };
    const known = actors[name];
    if (known) {
      return item.actorType === "org" &&
        org &&
        name === org.name &&
        org.logo &&
        !known.logo
        ? { ...known, logo: org.logo }
        : known;
    }
    if (item.actorType === "org" && org && name === org.name) {
      return org;
    }
    return item.actorType ? { name, type: item.actorType } : { name };
  }
  if (item.account) {
    return actors.Lorebay ?? lorebayActor;
  }
  return (
    (org && (org.logo ? org : (actors[org.name] ?? org))) ??
    actors.Lorebay ??
    lorebayActor
  );
}

/** One update in the All tab's row form; with `href`, the row links to its object. */
export function ActivityRow({
  item,
  actors,
  org,
  spaces,
  readTime,
  selected,
  unread,
  error,
  takenBack,
  undo,
  readPending,
  mark,
  choose,
  href,
  onNavigate,
  titleTask,
  phone,
  display = defaultInboxDisplay,
}: {
  item: Activity;
  actors: Readonly<Record<string, KindActor>>;
  org?: KindActor;
  spaces: Readonly<Record<string, { name: string; href: string }>>;
  readTime: ReadActivityTime;
  selected?: boolean;
  unread: boolean;
  error?: string;
  takenBack?: boolean;
  undo?: () => void;
  readPending: ReadonlySet<string>;
  mark?: (item: Activity, read: boolean) => void;
  choose?: (item: Activity, keyboard: boolean) => void;
  href?: string;
  onNavigate?: RouteNavigation["onNavigate"];
  titleTask?: boolean;
  phone?: boolean;
  display?: InboxDisplayChoice;
}) {
  const t = useTranslations();
  const fmt = useFormats();
  const time = readTime(item.minutes);
  const spaceName = (item.space && spaces[item.space]?.name) || item.spaceName;
  const taskRequest = titleTask && item.taskRequest;
  const taskTitle = taskRequest
    ? taskRequest.title
    : titleTask && item.taskActivity && item.title;
  const taskActivity = taskTitle && item.taskActivity;
  const otherSpace =
    display.space &&
    !item.spaceInText &&
    spaceName !== item.object &&
    spaceName;
  // The server sends the note as one string of values.
  const actor = item.actorIsYou
    ? t("web.catchUp.inbox.you")
    : (item.actor ?? "");
  const verdict =
    item.outcomeState &&
    taskVerdict(t, {
      version: item.request?.submittedVersion,
      verb: item.outcomeState.verb,
      actor,
      text: item.outcomeState.answer,
    });
  const note =
    item.request && actor && !item.receipt && item.noteKind === "request"
      ? t("web.catchUp.inbox.requestNote", {
          kind: kindSelectKey(item.request.kind),
          actor: `\u2068${actor}\u2069`,
        })
      : item.request &&
          actor &&
          item.outcomeVerb &&
          item.noteKind === "resolved"
        ? t("web.catchUp.inbox.requestResolvedNote", {
            actor: `\u2068${actor}\u2069`,
            verb: verbSelectKey(item.outcomeVerb),
          })
        : taskActivity || item.note;
  const subline = [
    ...(taskRequest
      ? taskRequestParts(t, item, actor, phone)
      : verdict
        ? [
            verdict.decision,
            verdict.reason,
            item.after,
            ...(!item.noteKind &&
            item.note !== actor &&
            item.note !== item.actor
              ? item.note.split(" · ")
              : []),
          ]
        : note.split(" · ")),
    otherSpace,
  ].filter(Boolean);
  const shownState = item.waiting
    ? t("web.catchUp.inbox.waitingOnYou")
    : item.outcomeState
      ? item.outcomeState.answer
        ? t("web.catchUp.inbox.outcomePair", {
            verb: verbLabel(t, item.outcomeState.verb),
            answer: item.outcomeState.answer,
          })
        : verbLabel(t, item.outcomeState.verb)
      : item.state;
  // A phone row holds no button, so a held answer's line says where Undo is.
  const held = phone && choose && !href && !takenBack && undo;
  const context = held ? [t("web.catchUp.inbox.openToUndo")] : subline;
  const rowState = takenBack
    ? t("web.catchUp.inbox.takenBack")
    : held || (taskRequest && item.receipt) || verdict
      ? undefined
      : shownState;
  const heading = stripQuotes(
    item.request?.question
      ? item.request.question
      : taskTitle ||
          (item.title ?? item.text ?? capital(requestObject(t, item))),
  );
  const phoneExtra = [
    display.space && spaceName ? spaceName : undefined,
    display.kind && item.kind ? kindLabel(t, item.kind) : undefined,
    display.age
      ? item.minutes >= 1440
        ? fmt.age(item.minutes, "words")
        : time.label
      : undefined,
  ].filter(Boolean) as string[];
  const phoneContext = held
    ? [t("web.catchUp.inbox.openToUndo")]
    : [...phoneExtra, ...(takenBack && rowState ? [rowState] : [])];
  const undoName = item.request?.question.trim() || heading.trim();
  const hasContext = Boolean(context.length || rowState);
  const words = (
    <VisuallyHidden>
      {item.kind && `${kindLabel(t, item.kind)} · `}
      {phone && item.request?.question ? (
        <>
          <bdi>{isolateValues(item.request.question)}</bdi> ·{" "}
        </>
      ) : taskTitle ? (
        <>
          <bdi>{taskTitle}</bdi> ·{" "}
        </>
      ) : verdict ? (
        <>
          <bdi>{isolateValues(heading)}</bdi> ·{" "}
        </>
      ) : (
        item.title && item.text && `${item.title} · `
      )}
      {held || taskRequest || verdict ? (
        <DotValues values={context} leads />
      ) : (
        <>
          {taskActivity || <Sentence item={item} />}
          {otherSpace && ` · ${otherSpace}`}
        </>
      )}
      {rowState && <> · {rowState}</>}
      {unread && ` · ${t("web.catchUp.inbox.unreadSuffix")}`} · {time.label}
    </VisuallyHidden>
  );
  if (item.request) {
    const requestDetail =
      error ??
      (held
        ? t("web.catchUp.inbox.openToUndo")
        : actor || item.request.askerLabel || item.request.asker);
    const requestState =
      !error && !held && !item.waiting && (takenBack || item.outcomeState)
        ? rowState
        : undefined;
    const requestWhen =
      item.minutes >= 1440 ? fmt.age(item.minutes, "words") : time.label;
    return (
      <QueueRow
        render={<li className={css.allRequestRow} />}
        id={item.id}
        allRow
        kind={item.request.kind}
        variant="compact"
        phone={phone}
        actor={rowActor(item, actors, org)}
        when={requestWhen}
        minutes={item.minutes}
        space={spaceName}
        showSpace={Boolean(otherSpace)}
        showKind={display.kind}
        showAge={display.age}
        words={heading}
        detail={requestDetail}
        detailSuffix={requestState}
        detailError={Boolean(error)}
        unread={unread}
        read={!unread}
        reserveDot
        pressed={Boolean(selected)}
        href={href}
        onLinkClick={
          href
            ? (event) => {
                followRouteLink(event, href, onNavigate);
              }
            : undefined
        }
        choose={(keyboard) => {
          if (!href) choose?.(item, keyboard);
        }}
        outcomeCue={Boolean(held)}
        onUndo={undo && !(phone && choose && !href) ? undo : undefined}
        trailing={
          !phone && mark && item.updateId && !isOpenRequest(item) && !undo ? (
            <IconButton
              icon={unread ? MailOpen : BellRing}
              label={
                unread
                  ? t("web.catchUp.inbox.markAsRead")
                  : t("web.catchUp.inbox.markAsUnread")
              }
              disabled={readPending.has(`read:${item.updateId}`)}
              onClick={() => {
                mark(item, unread);
              }}
            />
          ) : undefined
        }
      />
    );
  }
  return (
    <li
      className={css.activityRow}
      data-unread={unread || undefined}
      data-selected={selected || undefined}
      data-task-title={taskTitle ? "" : undefined}
      data-task-request={taskRequest ? "" : undefined}
      data-phone={phone || undefined}
      data-layout-columns
    >
      <span className={css.activityDot} aria-hidden="true" />
      <span
        className={css.activityMark}
        title={
          item.updateId && item.actorType === "agent" ? item.actor : undefined
        }
      >
        <ActivityActorMark actor={rowActor(item, actors, org)} />
      </span>
      {/* The cut line takes its direction from here, not from a child. */}
      <span className={css.activitySentence} aria-hidden="true" dir="auto">
        <strong>{isolateValues(heading)}</strong>
      </span>
      {error ? (
        <span className={css.activityContext} role="alert">
          <span className={css.activityError}>
            <Icon icon={CircleAlert} />
            {error}
          </span>
        </span>
      ) : phone ? (
        phoneContext.length > 0 && (
          <span className={css.activityContext} aria-hidden="true">
            <span
              className={css.activitySpace}
              data-wraps={held ? true : undefined}
            >
              <DotValues values={phoneContext} leads />
            </span>
          </span>
        )
      ) : (
        hasContext && (
          <span className={css.activityContext} aria-hidden="true">
            {context.length > 0 && (
              <span
                className={css.activitySpace}
                data-wraps={held ? true : undefined}
              >
                <DotValues values={context} leads />
              </span>
            )}
            {rowState && (
              <span
                className={css.activityState}
                data-waiting={item.waiting || undefined}
              >
                {rowState}
              </span>
            )}
          </span>
        )
      )}
      {(display.age ||
        item.minutes >= 1440 ||
        (display.kind && item.kind) ||
        (phone && item.waiting) ||
        phone) && (
        <span className={css.activityEnd}>
          {phone && item.waiting && (
            <span
              className={css.waitingDotOnly}
              role="img"
              aria-label={t("web.catchUp.inbox.waitingOnYou")}
            />
          )}
          {!phone && display.kind && item.kind && (
            <span className={css.activityKindTag}>
              {kindLabel(t, item.kind)}
            </span>
          )}
          {(display.age || item.minutes >= 1440) && !(phone && display.age) && (
            <time
              className={css.activityWhen}
              dateTime={time.dateTime}
              aria-hidden="true"
            >
              {item.minutes >= 1440
                ? fmt.age(item.minutes, "words")
                : time.label}
            </time>
          )}
          {phone && (
            <Icon
              icon={ChevronRight}
              size="sm"
              className={css.activityChevron}
            />
          )}
        </span>
      )}
      {href ? (
        <a
          className={css.activityTrigger}
          href={href}
          onClick={(event) => {
            followRouteLink(event, href, onNavigate);
          }}
        >
          {words}
        </a>
      ) : choose ? (
        <button
          className={css.activityTrigger}
          type="button"
          data-all-row={item.id}
          aria-pressed={selected}
          onClick={() => {
            choose(item, false);
          }}
          onKeyDown={(event) => {
            if (event.key === "Enter") {
              event.preventDefault();
              choose(item, true);
            }
          }}
        >
          {words}
        </button>
      ) : (
        words
      )}
      {undo && !(phone && choose && !href) && (
        <Button
          className={css.allUndo}
          variant="ghost"
          size="sm"
          aria-label={
            undoName
              ? t("web.catchUp.inbox.undoItem", { item: undoName })
              : t("web.catchUp.inbox.undo")
          }
          onClick={undo}
        >
          {t("web.catchUp.inbox.undo")}
        </Button>
      )}
      {mark && item.updateId && !isOpenRequest(item) && !undo && (
        <IconButton
          icon={unread ? MailOpen : BellRing}
          label={
            unread
              ? t("web.catchUp.inbox.markAsRead")
              : t("web.catchUp.inbox.markAsUnread")
          }
          className={css.activityRead}
          disabled={readPending.has(`read:${item.updateId}`)}
          onClick={() => {
            mark(item, unread);
          }}
        />
      )}
    </li>
  );
}

export function AllList({
  rows,
  phone,
  display = defaultInboxDisplay,
  actors,
  org,
  spaces,
  readTime,
  selected,
  unread,
  listRef,
  choose,
  mark,
  readPending,
  rowHref,
  onNavigate,
  end,
  takenBack,
  undos,
  errors,
}: {
  rows: readonly Activity[];
  phone: boolean;
  display?: InboxDisplayChoice;
  actors: Readonly<Record<string, KindActor>>;
  org?: KindActor;
  spaces: Readonly<Record<string, { name: string; href: string }>>;
  readTime: ReadActivityTime;
  selected?: string;
  unread: ReadonlySet<string>;
  listRef?: RefObject<HTMLDivElement | null>;
  choose?: (item: Activity, keyboard: boolean) => void;
  mark?: (item: Activity, read: boolean) => void;
  readPending: ReadonlySet<string>;
  rowHref?: (item: Activity) => string | undefined;
  onNavigate?: RouteNavigation["onNavigate"];
  end?: ReactNode;
  takenBack?: string | ReadonlySet<string>;
  undos?: Readonly<Record<string, (() => void) | undefined>>;
  errors?: Readonly<Record<string, string | undefined>>;
}) {
  const days = new Map<string, Activity[]>();
  for (const row of rows) {
    const { day } = readTime(row.minutes);
    const existing = days.get(day);
    if (existing) existing.push(row);
    else days.set(day, [row]);
  }
  return (
    <div
      ref={listRef}
      className={css.activityList}
      data-phone={phone || undefined}
    >
      {[...days].map(([day, records]) => (
        <section key={day} aria-label={day}>
          <h2 className={css.day}>{day}</h2>
          <ul className={css.activityRows}>
            {records.map((item) => (
              <ActivityRow
                key={item.id}
                item={item}
                actors={actors}
                org={org}
                spaces={spaces}
                readTime={readTime}
                selected={item.id === selected}
                unread={unread.has(item.id)}
                error={errors?.[item.id]}
                takenBack={isTakenBack(takenBack, item.id)}
                undo={undos?.[item.id]}
                readPending={readPending}
                mark={mark}
                choose={choose}
                href={rowHref?.(item)}
                onNavigate={onNavigate}
                titleTask
                phone={phone}
                display={display}
              />
            ))}
          </ul>
        </section>
      ))}
      {end}
    </div>
  );
}

export function ActivityDetail({
  item,
  readAction,
  phone,
  actors,
  org,
  spaces,
  readTime,
  navigation,
  receipt,
}: {
  item: Activity;
  phone: boolean;
  actors: Readonly<Record<string, KindActor>>;
  org?: KindActor;
  spaces: Readonly<Record<string, { name: string; href: string }>>;
  readTime: ReadActivityTime;
  readAction?: { unread: boolean; disabled?: boolean; toggle: () => void };
  navigation: RouteNavigation;
  receipt?: ReactNode;
}) {
  const t = useTranslations();
  const time = readTime(item.minutes);
  const base = useContext(FrameWebBase);
  const href = allowedRouteHref(base, navigation, item.href, undefined, {
    spaceId: item.space,
  });
  const destination =
    item.kind === "Space" && item.removedFromSpace
      ? t("web.catchUp.inbox.seeYourSpaces")
      : item.kind && item.kind in openWordKeys
        ? t(openWordKeys[item.kind as keyof typeof openWordKeys])
        : t("web.catchUp.inbox.open");
  const open = href && (
    <Button
      render={<a href={href} />}
      size={phone ? "md" : "sm"}
      onClick={(event) => {
        followRouteLink(event, href, navigation.onNavigate);
      }}
    >
      {destination}
    </Button>
  );
  const action = item.action;
  const second = readAction && (
    <Button
      variant="ghost"
      disabled={readAction.disabled}
      onClick={readAction.toggle}
    >
      {readAction.unread
        ? t("web.catchUp.inbox.markAsRead")
        : t("web.catchUp.inbox.markAsUnread")}
    </Button>
  );
  const footer =
    phone && ((item.kind !== "Result" && open) || second || receipt) ? (
      <div className={css.actions}>
        {item.kind !== "Result" && open}
        {second}
        {receipt}
      </div>
    ) : second || receipt ? (
      <>
        {second}
        {receipt}
      </>
    ) : undefined;
  const location = item.space ? spaces[item.space] : undefined;
  const space = location?.name;
  const spaceHref = allowedRouteHref(
    base,
    navigation,
    location?.href,
    "space",
    { spaceId: item.space },
  );
  const spaceLabel =
    space &&
    space !== item.object &&
    (spaceHref ? (
      <Link
        href={spaceHref}
        onClick={(event) => {
          followRouteLink(event, spaceHref, navigation.onNavigate);
        }}
      >
        {space}
      </Link>
    ) : (
      space
    ));
  return (
    <RequestPane footer={footer}>
      <div className={css.requestMeta}>
        {item.kind && (
          <span className={css.activityKind}>
            <Icon icon={kindIcons[item.kind]} />
            {kindLabel(t, item.kind)}
          </span>
        )}
        <time dateTime={time.dateTime}>{time.label}</time>
      </div>
      <div className={css.activityIdentity}>
        <ActivityActorMark actor={rowActor(item, actors, org)} size="card" />
        <h2 className={css.activityTitle} data-pane-heading tabIndex={-1}>
          {/* The server's full sentence names a task by key; a titled record below names it better. */}
          {item.taskActivity && item.records?.some(({ title }) => title) ? (
            item.taskActivity
          ) : item.kind === "Result" && item.object && item.actor ? (
            t("web.catchUp.inbox.deliveredResult", {
              actor: `\u2068${item.actor}\u2069`,
            })
          ) : (
            <Sentence item={item} />
          )}
        </h2>
      </div>
      {item.kind === "Result"
        ? (item.object || item.result || href) && (
            <ResultCard
              name={capital(requestObject(t, item))}
              {...item.result}
              href={href}
              onNavigate={navigation.onNavigate}
              after={spaceLabel}
            />
          )
        : (item.object || open) && (
            <div className={css.objectCard}>
              {item.kind && (
                <span className={css.objectIcon} aria-hidden="true">
                  <Icon icon={kindIcons[item.kind]} />
                </span>
              )}
              <span className={css.objectWords}>
                <strong>
                  {isolateValues(capital(requestObject(t, item)))}
                </strong>
                {(item.fact || space) && (
                  <span>
                    {item.fact}
                    {item.fact && space && space !== item.object && " · "}
                    {spaceLabel}
                  </span>
                )}
              </span>
              {!phone && open}
            </div>
          )}
      {item.approvedText?.summary && <p>{item.approvedText.summary}</p>}
      {item.approvedText?.content && (
        <MarkdownView
          markdown={item.approvedText.content}
          headingLevel={3}
          variant="review"
        />
      )}
      {!!item.records?.length && (
        <ul>
          {item.records.map((record, index) => {
            const href = allowedRouteHref(
              base,
              navigation,
              record.href,
              undefined,
              { spaceId: item.space },
            );
            // A key never stands alone; without a title, its letter says what it names.
            const noun = recordNouns[record.key.charAt(0)];
            const name = !record.title && noun ? t(noun) : record.key;
            return (
              <li key={index}>
                {href ? (
                  <Link
                    href={href}
                    onClick={(event) => {
                      followRouteLink(event, href, navigation.onNavigate);
                    }}
                  >
                    {name}
                  </Link>
                ) : (
                  <strong>{name}</strong>
                )}
                {record.title && <> · {record.title}</>}
                {record.state && <> · {record.state}</>}
              </li>
            );
          })}
        </ul>
      )}
      {action && (
        <Link
          href={action.href}
          onClick={(event) => {
            followRouteLink(event, action.href, navigation.onNavigate);
          }}
        >
          {action.label}
        </Link>
      )}
    </RequestPane>
  );
}
