"use client";

import { isolateText } from "../task-live-view/model";
import { useTranslations } from "#translator";
import { RecordList } from "@lorebay/ui/goal-live-road";
import { AgentHarness, Mark } from "./actors";
import { RecordRow as Row } from "@lorebay/ui/goal-live-road";
import { openThing } from "./chapter-panel";
import {
  GoalThingMenu,
  type OpenGoalPanel,
  type OpenGoalSuggest,
} from "./goal-outline-menus";
import { allThings, type Ask } from "./records";
import css from "./panel-content.module.css";
import type { PanelSelection, LiveView } from "./view-model";

export function WaitingRequestRow({
  ask,
  view,
  open,
}: {
  ask: Ask;
  view: LiveView;
  open: PanelSelection;
}) {
  const t = useTranslations();
  const approver = ask.waitsOn ?? view.scene.owner ?? view.scene.reader;
  return (
    <Row
      title={ask.title}
      description={t("web.goalOutlines.request.decides", {
        name: isolateText(approver),
      })}
      line={
        <span className={css.workByline} title={approver}>
          <Mark name={approver} />
          <span>
            {t.rich("web.goalOutlines.request.personDecides", {
              person: () => (
                <>
                  <bdi>
                    {/^[\p{Script=Latin}\p{Mark}]+(?: +[\p{Script=Latin}\p{Mark}]+)+$/u.test(
                      approver,
                    )
                      ? approver.split(" ", 1)[0]
                      : approver}
                  </bdi>{" "}
                  <AgentHarness name={approver} />
                </>
              ),
            })}
          </span>
          {ask.age && <span>· {ask.age}</span>}
        </span>
      }
      workRequest
      onClick={() => {
        open({ kind: "request", id: ask.id });
      }}
    />
  );
}

export function Work({
  view,
  open,
  onSuggest,
}: {
  view: LiveView;
  open: OpenGoalPanel;
  onSuggest?: OpenGoalSuggest;
}) {
  const t = useTranslations();
  const tasks = allThings(view.scene).filter((thing) =>
    ["waiting", "working", "stopped"].includes(thing.kind),
  );
  return (
    <div className={css.records}>
      {Boolean(view.scene.otherAsks?.length) && (
        <section className={css.group}>
          <h3>{t("web.goalOutlines.work.waitingOnOthers")}</h3>
          <RecordList>
            {view.scene.otherAsks?.map((ask) => (
              <WaitingRequestRow
                key={ask.id}
                ask={ask}
                view={view}
                open={open}
              />
            ))}
          </RecordList>
        </section>
      )}
      <section className={css.group}>
        <h3>{t("web.goalOutlines.work.tasks")}</h3>
        <RecordList>
          {tasks.map((thing) => (
            <Row
              key={thing.id}
              title={thing.title}
              line={thing.line}
              action={
                view.phone && onSuggest ? (
                  <GoalThingMenu
                    thing={thing}
                    view={view}
                    open={open}
                    onSuggest={onSuggest}
                  />
                ) : undefined
              }
              onClick={() => {
                openThing(view, thing, open);
              }}
            />
          ))}
        </RecordList>
      </section>
    </div>
  );
}
