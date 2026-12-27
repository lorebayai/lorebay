import { useTranslations } from "#translator";
import { CheckPipsTrack, type CheckPipState } from "@lorebay/ui/check-pips";
import { useFormats, type Formats } from "@lorebay/ui/format";
import { Icon } from "@lorebay/ui/icon";
import { MapGraph, type MapGraphNode } from "@lorebay/ui/map-graph";
import type { Translate } from "@lorebay/ui/messages";
import { Agent, Dot, Face } from "@lorebay/ui/space-list";
import { ArrowUp } from "lucide-react";
import { healthTone } from "../../goals/goals-list/goal-list-record";
import css from "../tasks-list/tasks-list-view.module.css";

const isolate = (value: string) => `\u2068${value}\u2069`;

export interface GoalMapAgent {
  id: string;
  name: string;
  harness?: string;
  tint?: 1 | 2 | 3;
  headline?: string;
  working: number;
  planned: number;
  waitingOn: readonly { name: string; age: string }[];
  badges: readonly string[];
  /** Agents working this agent's plan. */
  children: readonly GoalMapAgent[];
  /** Agents this agent delegated to, folded under it. */
  delegated: readonly GoalMapAgent[];
}

export interface GoalMap {
  goal: {
    key: string;
    title: string;
    health?: string;
    reason?: string;
    checks: readonly CheckPipState[];
  };
  pursuer?: GoalMapAgent;
  /** Agents with their own plan tracks, drawn after the pursuer. */
  contributors: readonly GoalMapAgent[];
  unlinked: readonly {
    key: string;
    title: string;
    agent: string;
    harness?: string;
    sponsor?: string;
    status: string;
  }[];
}

function node(
  t: Translate,
  format: Formats,
  agent: GoalMapAgent,
  context?: string,
): MapGraphNode {
  const { id, name, harness, tint, headline, working, planned } = agent;
  return {
    id: `agent:${id}`,
    title: format.list(
      [name, harness, context].filter((part): part is string => Boolean(part)),
      "dot",
    ),
    mark: <Agent name={name} harness={harness} tint={tint} small />,
    quote: headline,
    detail: t("web.taskBoard.board.map.doing", { working, planned }),
    badges: agent.badges,
    links: agent.waitingOn.map(({ name, age }, index) => ({
      id: `${String(index)}-${name}`,
      label: t("web.taskBoard.board.map.waitingOn", { name: isolate(name) }),
      icon: <Icon icon={ArrowUp} />,
      mark: <Face name={name} size="sm" />,
      detail: age,
    })),
    children: agent.children.map((child) => node(t, format, child)),
    folded: agent.delegated.map((child) => node(t, format, child)),
  };
}

export function GoalMapView({ map, phone }: { map: GoalMap; phone: boolean }) {
  const t = useTranslations();
  const format = useFormats();
  const { goal, pursuer, contributors, unlinked } = map;
  const root = (
    <div className={css.mapRoot}>
      <strong>
        {goal.key} {goal.title}
      </strong>
      {(goal.health || goal.reason) && (
        <small>
          {goal.health && (
            <Dot word={goal.health} tone={healthTone(goal.health)} />
          )}
          {goal.health && goal.reason && ": "}
          {goal.reason}
        </small>
      )}
      <CheckPipsTrack states={goal.checks} variant="compact" />
    </div>
  );
  const nodes: MapGraphNode[] = [
    pursuer
      ? node(
          t,
          format,
          pursuer,
          t("web.taskBoard.board.map.workingOn", { key: isolate(goal.key) }),
        )
      : {
          id: "nobody",
          title: t("web.taskBoard.board.map.nobodyWorking", {
            key: isolate(goal.key),
          }),
          muted: true,
        },
    ...contributors.map((agent) =>
      node(t, format, agent, t("web.taskBoard.board.map.contributing")),
    ),
  ];
  const footer = unlinked.length
    ? {
        label: pursuer
          ? t("web.taskBoard.board.map.notLinkedTo", {
              name: isolate(pursuer.name),
            })
          : t("web.taskBoard.board.map.notLinked"),
        items: unlinked.map(
          ({ key, title, agent, harness, sponsor, status }) => ({
            id: key,
            keyLabel: key,
            title,
            detail: format.list(
              [
                harness
                  ? t("web.taskBoard.board.map.agentHarness", {
                      agent,
                      harness,
                    })
                  : agent,
                sponsor &&
                  t("web.taskBoard.board.map.forSponsor", {
                    name: isolate(sponsor),
                  }),
                status,
              ].filter((part): part is string => Boolean(part)),
              "dot",
            ),
          }),
        ),
      }
    : undefined;

  return (
    <MapGraph
      levels="tree"
      name={t("web.taskBoard.board.map.name", { key: isolate(goal.key) })}
      variant={phone ? "outline" : "graph"}
      root={root}
      nodes={nodes}
      footer={footer}
      labels={{
        treeCaption: t("web.taskBoard.board.map.treeCaption"),
        treeColumns: {
          name: t("web.taskBoard.board.map.colName"),
          detail: t("web.taskBoard.board.map.colDetail"),
          links: t("web.taskBoard.board.map.colLinks"),
        },
      }}
    />
  );
}
