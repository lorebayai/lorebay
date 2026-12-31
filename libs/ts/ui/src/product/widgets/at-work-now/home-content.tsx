import { useTranslations } from "#translator";
import { Button } from "@lorebay/ui/button";
import { useFormats } from "@lorebay/ui/format";
import { widgetTint } from "@lorebay/ui/widget-content";
import type { Translate } from "../../../../messages";
import { AgentRow } from "./agent-row";

import css from "../widget-content/records.module.css";

import {
  type HomeAgent,
  type HomeSpace,
  type OpenRecord,
  type WidgetRequest,
} from "@lorebay/ui/widget-content";

function agentStateLabel(
  t: Translate,
  state: HomeAgent["state"],
  waitsOnViewer: boolean,
) {
  switch (state) {
    case "Waiting":
      return waitsOnViewer
        ? t("ui.widgets.atWorkNow.stateWaitingOnYou")
        : t("ui.widgets.atWorkNow.stateWaiting");
    case "Quiet":
      return t("ui.widgets.atWorkNow.stateQuiet");
    case "Failed":
      return t("ui.widgets.atWorkNow.stateFailed");
    case "Working":
      return t("ui.widgets.atWorkNow.stateWorking");
    case "Idle":
      return t("ui.widgets.atWorkNow.stateIdle");
  }
}

function TaskSteps({ current, total }: { current: number; total: number }) {
  const t = useTranslations();
  const format = useFormats();
  const words = t("ui.widgets.atWorkNow.stepOf", {
    current: format.number(current),
    total: format.number(total),
  });
  return (
    <span className={css.taskProgress}>
      <span
        className={css.taskTrack}
        role="progressbar"
        aria-label={t("ui.widgets.atWorkNow.taskStepsLabel")}
        aria-valuemin={0}
        aria-valuemax={total}
        aria-valuenow={current}
        aria-valuetext={words}
      >
        {Array.from({ length: total }, (_, index) => (
          <i key={index} data-done={index < current || undefined} />
        ))}
      </span>
      <span className={css.stepCount}>{words}</span>
    </span>
  );
}

export function HomeAtWork<T extends WidgetRequest>({
  agents,
  spaces,
  requests,
  onOpen,
  onAsk,
  phone,
  limit = 3,
  compact = false,
  detail = false,
  hideFailedTally = false,
  onBring,
  shownRequest,
}: {
  agents: readonly HomeAgent[];
  spaces: readonly HomeSpace[];
  requests: readonly T[];
  onOpen?: OpenRecord;
  onAsk?: (request: T) => void;
  phone?: boolean;
  limit?: number;
  compact?: boolean;
  detail?: boolean;
  hideFailedTally?: boolean;
  onBring?: () => void;
  shownRequest?: string;
}) {
  const t = useTranslations();
  if (!agents.length)
    return (
      <div className={css.emptyAgent}>
        <span>{t("ui.widgets.atWorkNow.noAgentsYet")}</span>
        {onBring && (
          <Button variant="ghost" onClick={onBring}>
            {t("ui.widgets.atWorkNow.bringOneIn")}
          </Button>
        )}
      </div>
    );
  const waiting = agents.filter(
    ({ requestId }) => requestId && requests.some(({ id }) => id === requestId),
  ).length;
  const working = agents.filter(({ state }) => state === "Working").length;
  const quiet = agents.filter(({ state }) => state === "Quiet").length;
  const failed = agents.filter(({ state }) => state === "Failed").length;
  const idle = agents.filter(({ state }) => state === "Idle").length;
  const tallies = [
    waiting ? t("ui.widgets.atWorkNow.tallyToAnswer", { count: waiting }) : "",
    working ? t("ui.widgets.atWorkNow.tallyWorking", { count: working }) : "",
    quiet ? t("ui.widgets.atWorkNow.tallyQuiet", { count: quiet }) : "",
    failed ? t("ui.widgets.atWorkNow.tallyFailed", { count: failed }) : "",
    idle ? t("ui.widgets.atWorkNow.tallyIdle", { count: idle }) : "",
  ].filter(Boolean);
  return (
    <>
      {(phone && tallies.length > 0) ||
      (!hideFailedTally && ((failed > 0 && compact) || failed > limit)) ? (
        <p
          className={
            !phone && failed > 0 ? css.agentTallyFailed : css.agentTally
          }
        >
          {phone && tallies.length > 0
            ? tallies.join(" · ")
            : t("ui.widgets.atWorkNow.tallyFailed", { count: failed })}
        </p>
      ) : null}
      <ul
        className={css.agentList}
        data-agent-list
        data-phone={phone || undefined}
      >
        {agents.slice(0, limit).map((item) => {
          const request = requests.find(
            (current) => current.id === item.requestId,
          );
          const state = item.requestId && !request ? "Working" : item.state;
          const waitsOnViewer = state === "Waiting" && Boolean(request);
          const work =
            state === "Working" || state === "Waiting" || state === "Failed"
              ? item.task
              : undefined;
          const taskName = work?.title;
          const update = work
            ? work.update
            : request?.id === shownRequest
              ? request?.meanwhile
              : request?.question;
          return (
            <li key={item.id}>
              <AgentRow
                variant={compact && !phone ? "work-summary" : "home"}
                agent={{
                  name: item.name,
                  harness: item.harness,
                  tone: widgetTint[item.tint],
                }}
                status={{
                  label: agentStateLabel(t, state, waitsOnViewer),
                  tone: waitsOnViewer
                    ? "waiting"
                    : state === "Working"
                      ? "working"
                      : state === "Failed"
                        ? "failed"
                        : "neutral",
                }}
                work={
                  compact && !phone
                    ? taskName || update
                      ? (taskName ?? update)
                      : undefined
                    : (taskName || update || work) && (
                        <span className={css.agentWork}>
                          {!compact && update && (
                            <span className={css.agentQuote} dir="auto">
                              {t.rich("ui.widgets.atWorkNow.quoted", {
                                text: update,
                                v: (chunks) => <bdi>{chunks}</bdi>,
                              })}
                            </span>
                          )}
                          {taskName && (
                            <span className={css.agentTask}>{taskName}</span>
                          )}
                          {!compact && work && work.total > 0 && (
                            <TaskSteps current={work.step} total={work.total} />
                          )}
                          {detail && (
                            <span className={css.agentTask}>
                              {spaces.find(({ id }) => id === item.space)
                                ?.name ?? item.space}
                              {item.spendLabel && ` · ${item.spendLabel}`}
                            </span>
                          )}
                        </span>
                      )
                }
                onOpen={
                  onOpen &&
                  (() => {
                    if (request && onAsk) onAsk(request);
                    else
                      onOpen(
                        item.name,
                        update ?? taskName,
                        item.href ?? `/agents/${item.id}`,
                      );
                  })
                }
              />
            </li>
          );
        })}
      </ul>
    </>
  );
}
