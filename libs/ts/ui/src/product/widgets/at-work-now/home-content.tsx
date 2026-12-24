import { Button } from "@lorebay/ui/button";
import { widgetTint } from "@lorebay/ui/widget-content";
import { AgentRow } from "./agent-row";

import css from "../widget-content/records.module.css";

import {
  type HomeAgent,
  type HomeSpace,
  type OpenRecord,
  type WidgetRequest,
} from "@lorebay/ui/widget-content";
function TaskSteps({ current, total }: { current: number; total: number }) {
  const words = `Step ${String(current)} of ${String(total)}`;
  return (
    <span className={css.taskProgress}>
      <span
        className={css.taskTrack}
        role="progressbar"
        aria-label="Task steps"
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
  limit = 5,
  compact = false,
  detail = false,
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
  onBring?: () => void;
  shownRequest?: string;
}) {
  if (!agents.length)
    return (
      <div className={css.emptyAgent}>
        <span>No agents yet</span>
        {onBring && (
          <Button variant="ghost" onClick={onBring}>
            Bring one in
          </Button>
        )}
      </div>
    );
  const waiting = agents.filter(
    ({ requestId }) => requestId && requests.some(({ id }) => id === requestId),
  ).length;
  const working = agents.filter(({ state }) => state === "Working").length;
  const tallies = [
    waiting ? `${String(waiting)} to answer` : "",
    working ? `${String(working)} working` : "",
    ...["Quiet", "Failed", "Idle"].flatMap((state) => {
      const count = agents.filter((item) => item.state === state).length;
      return count ? [`${String(count)} ${state.toLowerCase()}`] : [];
    }),
  ].filter(Boolean);
  return (
    <>
      {(phone || compact) && tallies.length > 0 && (
        <p className={css.agentTally}>{tallies.join(" · ")}</p>
      )}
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
          const work = state === "Working" ? item.task : undefined;
          const taskName = work?.title;
          const update = work
            ? work.update
            : request?.id === shownRequest
              ? request?.meanwhile
              : request?.question;
          return (
            <li key={item.id}>
              <AgentRow
                variant="home"
                agent={{
                  name: item.name,
                  harness: item.harness,
                  tone: widgetTint[item.tint],
                }}
                status={{
                  label: state,
                  tone:
                    state === "Waiting"
                      ? "waiting"
                      : state === "Working"
                        ? "working"
                        : "neutral",
                }}
                work={
                  (taskName || update || work) && (
                    <span className={css.agentWork}>
                      {update && (
                        <span className={css.agentQuote} dir="auto">
                          “<bdi>{update}</bdi>”
                        </span>
                      )}
                      {taskName && (
                        <span className={css.agentTask}>{taskName}</span>
                      )}
                      {work && work.total > 0 && (
                        <TaskSteps current={work.step} total={work.total} />
                      )}
                      {detail && (
                        <span className={css.agentTask}>
                          {spaces.find(({ id }) => id === item.space)?.name ??
                            item.space}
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
                        `/agents/${item.id}`,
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
