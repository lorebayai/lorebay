"use client";

import { useTranslations } from "#translator";
import { useFormats } from "@lorebay/ui/format";
import {
  Accordion,
  AccordionHeader,
  AccordionItem,
  AccordionPanel,
  AccordionTrigger,
} from "@lorebay/ui/accordion";
import { Button } from "@lorebay/ui/button";
import type { KindActor } from "@lorebay/ui/kind-mark";
import { DotValues } from "@lorebay/ui/ltr-value";
import { QueueRow } from "@lorebay/ui/queue-row";
import { ChoiceChip } from "@lorebay/ui/toggle-chips";
import type { Receipt, Request } from "../../../spaces/requests/request";
import {
  AskerLine,
  RequestByline,
} from "../../../spaces/requests/request-byline";
import type { ReactNode, RefObject } from "react";
import type { Activity } from "./activity";
import {
  countLabel,
  isTakenBack,
  lowerInitial,
  quietOutcome,
  requestWords,
  type InboxViewProps,
} from "./inbox-model";
import { ReceiptGapMotion } from "./row-motion";
import css from "./inbox-view.module.css";

export function requestActor(
  request: Request,
  actors: Readonly<Record<string, KindActor>>,
) {
  return {
    ...actors[request.asker],
    name: request.who ?? actors[request.asker]?.name ?? request.asker,
  };
}

export function WaitingList({
  rows,
  resolved,
  view,
  list,
  viewed,
  cues,
  selected,
  also,
  alsoEnd,
  end,
  relayedEnd,
  orgName,
  hasFilters,
  undo,
  undoTakeBack,
  zones,
  toggle,
  pick,
  receipt,
}: {
  rows: readonly Request[];
  resolved: readonly Activity[];
  view: InboxViewProps;
  list: RefObject<HTMLDivElement | null>;
  viewed: Readonly<Record<string, readonly string[] | undefined>>;
  cues: ReadonlySet<string>;
  selected?: string;
  also: readonly Request[];
  alsoEnd?: ReactNode;
  end?: ReactNode;
  relayedEnd?: ReactNode;
  orgName?: string;
  hasFilters?: boolean;
  undo: (request: Request) => (() => void) | undefined;
  undoTakeBack: (item: Activity) => (() => void) | undefined;
  zones: readonly string[];
  toggle: (value: string[]) => void;
  pick: (id: string, section: "queue" | "resolved", keyboard: boolean) => void;
  receipt: (activity: Activity) => Receipt;
}) {
  const t = useTranslations();
  const fmt = useFormats();
  const { phone, actors, outcomes, unavailable, notes, takenBack, errors } =
    view;

  const shownWords = new Map(
    [...rows, ...also].map((row) => [
      row.id,
      requestWords(t, row, viewed[row.id]?.length, phone),
    ]),
  );
  const waitingWords = [...rows, ...(zones.includes("also") ? also : [])]
    .filter((row) => !outcomes[row.id] && !unavailable?.[row.id])
    .map((row) => shownWords.get(row.id) ?? "");

  function queueRow(row: Request, otherwise: ReactNode) {
    const outcome = outcomes[row.id];
    const error = errors?.[row.id];
    const phoneLine = (phone && error && view.shortErrors?.[row.id]) || error;
    const held = undo(row);
    return (
      <QueueRow
        key={row.id}
        id={row.id}
        kind={row.kind}
        phone={phone}
        actor={requestActor(row, actors)}
        when={row.age}
        words={shownWords.get(row.id) ?? ""}
        waitingWords={
          outcome || unavailable?.[row.id] ? undefined : waitingWords
        }
        detail={
          phoneLine ??
          (phone && held
            ? t("web.catchUp.inbox.openToUndo")
            : outcome
              ? quietOutcome(t, outcome)
              : (unavailable?.[row.id]?.words ?? otherwise))
        }
        detailError={!!error}
        pressed={!phone && selected === row.id}
        choose={(keyboard) => {
          pick(row.id, "queue", keyboard);
        }}
        outcomeCue={view.recentOutcomes.has(row.id) && cues.has(row.id)}
        onUndo={phone ? undefined : held}
      />
    );
  }
  function band(
    id: string,
    title: string,
    count: ReactNode,
    children: ReactNode,
    footer?: ReactNode,
    control?: ReactNode,
  ) {
    return (
      <AccordionItem
        value={id}
        className={css.resolvedItem}
        data-also={id === "also" || undefined}
        data-resolved={id === "resolved" || undefined}
      >
        {control ? (
          <div className={css.resolvedHeadRow}>
            <AccordionHeader>
              <AccordionTrigger className={css.resolvedHead}>
                {title}
                {count !== undefined && (
                  <span className={css.headCount}>{count}</span>
                )}
              </AccordionTrigger>
            </AccordionHeader>
            {control}
          </div>
        ) : (
          <AccordionHeader>
            <AccordionTrigger className={css.resolvedHead}>
              {title}
              <span className={css.headCount}>{count}</span>
            </AccordionTrigger>
          </AccordionHeader>
        )}
        <AccordionPanel className={css.resolvedPanel}>
          {children}
          {footer}
        </AccordionPanel>
      </AccordionItem>
    );
  }
  const queue = (
    <div ref={list} className={css.queueScroll}>
      {rows.length > 0 && (
        <div className={css.index}>
          {[true, false].map((blocking) => {
            const group = rows.filter(
              (row) => Boolean(row.blocking) === blocking,
            );
            if (!group.length) return null;
            return (
              <section className={css.group} key={String(blocking)}>
                <h2 data-queue-heading>
                  {blocking
                    ? t("web.catchUp.inbox.blocking")
                    : t("web.catchUp.inbox.otherRequests")}
                </h2>
                <div className={css.groupRows}>
                  {group.map((row) =>
                    queueRow(
                      row,
                      <RequestByline
                        request={row}
                        wrap={phone}
                        note={
                          [
                            phone &&
                              row.changes &&
                              t("web.catchUp.inbox.changesViewed", {
                                count: row.changes.length,
                                viewed: viewed[row.id]?.length ?? 0,
                              }),
                            row.taskFinished &&
                              t("web.catchUp.inbox.taskFinished"),
                            notes?.[row.id] ?? row.note,
                          ]
                            .filter(Boolean)
                            .join(" · ") || undefined
                        }
                      />,
                    ),
                  )}
                </div>
              </section>
            );
          })}
        </div>
      )}
      {end}
      {(also.length > 0 ||
        resolved.length > 0 ||
        Boolean(view.onResolvedFilterChange)) && (
        <Accordion
          multiple
          value={[...zones]}
          onValueChange={toggle}
          className={css.resolved}
        >
          {also.length > 0 &&
            band(
              "also",
              t("web.catchUp.inbox.alsoDecide"),
              view.head?.alsoDecide === undefined
                ? undefined
                : countLabel(t, fmt, view.head.alsoDecide),
              also.map((request) =>
                queueRow(
                  request,
                  <AskerLine
                    name={request.askerLabel ?? request.asker}
                    bareName={request.asker}
                    harness={request.askerHarness}
                    after={request.note}
                    wrap={phone}
                  />,
                ),
              ),
              alsoEnd,
            )}
          {(resolved.length > 0 || Boolean(view.onResolvedFilterChange)) &&
            band(
              "resolved",
              t("web.catchUp.inbox.resolved"),
              view.resolvedFilter === "relayed" || !view.head?.resolved
                ? undefined
                : t("web.catchUp.inbox.resolvedToday", {
                    count: countLabel(t, fmt, view.head.resolved),
                  }),
              resolved.length === 0 ? (
                view.resolvedFilter === "relayed" ? (
                  <div className={css.resolvedEmptyWrap}>
                    <p className={css.resolvedEmpty}>
                      {orgName
                        ? t("web.catchUp.inbox.nothingRecordedInOrg", {
                            org: `\u2068${orgName}\u2069`,
                          })
                        : t("web.catchUp.inbox.nothingRecordedInYou")}
                    </p>
                    {hasFilters && (
                      <Button
                        size="sm"
                        variant="secondary"
                        onClick={() => {
                          view.onFiltersChange({});
                        }}
                      >
                        {t("web.catchUp.inbox.clearFilter")}
                      </Button>
                    )}
                  </div>
                ) : (
                  <p className={css.resolvedEmpty}>
                    {t("web.catchUp.inbox.nothingResolvedToday")}
                  </p>
                )
              ) : (
                resolved.flatMap((item) => {
                  const snapshot = receipt(item);
                  const request = item.request;
                  if (!request) {
                    if (view.resolvedFilter !== "relayed") return [];
                    const actor: KindActor = {
                      name: item.actor ?? "",
                      initial: item.actorInitial,
                      type: item.actorType ?? "agent",
                    };
                    const held = isTakenBack(takenBack, item.id);
                    const voided = item.receipt?.verb === "Taken back";
                    const outcomeLabel =
                      item.receipt?.verb && !voided
                        ? item.receipt.verb
                        : undefined;
                    const channelLabel = item.receipt?.channel
                      ? lowerInitial(item.receipt.channel)
                      : undefined;
                    const channelCode = item.receipt?.channelCode;
                    const showActor =
                      Boolean(item.actor) &&
                      channelCode !== "chat_relay" &&
                      channelCode !== "cli_relay" &&
                      !(channelLabel && /relayed by /iu.test(channelLabel));
                    return (
                      <QueueRow
                        key={item.id}
                        id={item.id}
                        kind={item.kind ?? "Question"}
                        phone={phone}
                        actor={actor}
                        when={snapshot.when}
                        words={item.title || item.text || item.object || ""}
                        detail={
                          held ? (
                            t("web.catchUp.inbox.takenBack")
                          ) : (
                            <DotValues
                              leads
                              values={[
                                voided
                                  ? t("web.catchUp.inbox.takenBack")
                                  : outcomeLabel,
                                showActor ? item.actor : undefined,
                                channelLabel,
                              ]}
                            />
                          )
                        }
                        pressed={!phone && selected === item.id}
                        choose={(keyboard) => {
                          pick(item.id, "resolved", keyboard);
                        }}
                        onUndo={!phone && held ? undoTakeBack(item) : undefined}
                      />
                    );
                  }
                  const outcome = outcomes[item.id];
                  const knowledgeDecisions = outcome?.knowledgeDecisions;
                  return (
                    <QueueRow
                      key={item.id}
                      id={item.id}
                      kind={request.kind}
                      phone={phone}
                      actor={requestActor(request, actors)}
                      when={snapshot.when}
                      words={requestWords(
                        t,
                        request,
                        viewed[item.id]?.length,
                        phone,
                      )}
                      detail={
                        isTakenBack(takenBack, item.id) ? (
                          t("web.catchUp.inbox.takenBack")
                        ) : (
                          <span
                            className={
                              knowledgeDecisions
                                ? css.knowledgeReceipt
                                : undefined
                            }
                          >
                            <DotValues
                              leads
                              values={[
                                knowledgeDecisions
                                  ? outcome.message
                                  : snapshot.words,
                                ...(knowledgeDecisions?.flatMap(
                                  ({ words, actor }) => [words, actor],
                                ) ?? []),
                                !knowledgeDecisions &&
                                  (item.receipt?.channelCode === "web"
                                    ? t("web.catchUp.inbox.onTheWeb")
                                    : item.receipt?.channel &&
                                      lowerInitial(item.receipt.channel)),
                              ]}
                            />
                          </span>
                        )
                      }
                      pressed={!phone && selected === item.id}
                      choose={(keyboard) => {
                        pick(item.id, "resolved", keyboard);
                      }}
                      onUndo={
                        !phone && isTakenBack(takenBack, item.id)
                          ? undoTakeBack(item)
                          : undefined
                      }
                    />
                  );
                })
              ),
              view.resolvedFilter === "relayed" ? relayedEnd : undefined,
              view.onResolvedFilterChange ? (
                <ChoiceChip
                  className={css.resolvedFilterChip}
                  size={phone ? "phone" : "default"}
                  pressed={view.resolvedFilter === "relayed"}
                  onPressedChange={(pressed) => {
                    if (pressed && !zones.includes("resolved"))
                      toggle([...zones, "resolved"]);
                    view.onResolvedFilterChange?.(
                      pressed ? "relayed" : "recent",
                    );
                  }}
                >
                  {t("web.catchUp.inbox.recordedByAgents")}
                </ChoiceChip>
              ) : undefined,
            )}
        </Accordion>
      )}
    </div>
  );
  return (
    <ReceiptGapMotion
      cues={cues}
      filters={view.filters}
      list={list}
      order={view.order}
      outcomes={outcomes}
      phone={phone}
      recentOutcomes={view.recentOutcomes}
    >
      {queue}
    </ReceiptGapMotion>
  );
}
