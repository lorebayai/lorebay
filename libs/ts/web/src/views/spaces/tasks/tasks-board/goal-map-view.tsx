import { CheckPipsTrack, type CheckPipState } from "@lorebay/ui/check-pips";
import { Icon } from "@lorebay/ui/icon";
import { MapGraph, type MapGraphNode } from "@lorebay/ui/map-graph";
import { Agent, Dot, Face } from "@lorebay/ui/space-list";
import { ArrowUp } from "lucide-react";
import { healthTone } from "../../goals/goals-list/goal-list-record";
import css from "../tasks-list/tasks-list-view.module.css";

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

function node(agent: GoalMapAgent, context?: string): MapGraphNode {
  const { id, name, harness, tint, headline, working, planned } = agent;
  return {
    id: `agent:${id}`,
    title: [name, harness, context].filter(Boolean).join(" · "),
    mark: <Agent name={name} harness={harness} tint={tint} small />,
    quote: headline,
    detail: `${String(working)} working · ${String(planned)} planned`,
    badges: agent.badges,
    links: agent.waitingOn.map(({ name, age }, index) => ({
      id: `${String(index)}-${name}`,
      label: `waiting on ${name}`,
      icon: <Icon icon={ArrowUp} />,
      mark: <Face name={name} size="sm" />,
      detail: age,
    })),
    children: agent.children.map((child) => node(child)),
    folded: agent.delegated.map((child) => node(child)),
  };
}

export function GoalMapView({ map, phone }: { map: GoalMap; phone: boolean }) {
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
      ? node(pursuer, `working on ${goal.key}`)
      : {
          id: "nobody",
          title: `No agent is working on ${goal.key}`,
          muted: true,
        },
    ...contributors.map((agent) => node(agent, "contributing")),
  ];
  const footer = unlinked.length
    ? {
        label: pursuer
          ? `Not linked to ${pursuer.name}'s plan`
          : "Not linked to a plan",
        items: unlinked.map(
          ({ key, title, agent, harness, sponsor, status }) => ({
            id: key,
            keyLabel: key,
            title,
            detail: [
              harness ? `${agent} · ${harness}` : agent,
              sponsor && `for ${sponsor}`,
              status,
            ]
              .filter(Boolean)
              .join(" · "),
          }),
        ),
      }
    : undefined;

  return (
    <MapGraph
      levels="tree"
      name={`${goal.key} map`}
      variant={phone ? "outline" : "graph"}
      root={root}
      nodes={nodes}
      footer={footer}
      labels={{
        treeCaption: "Each agent and who it waits on",
        treeColumns: { name: "Agent", detail: "Doing", links: "Waiting" },
      }}
    />
  );
}
