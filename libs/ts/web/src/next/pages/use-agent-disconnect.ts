"use client";

import { useCallback, useRef, useState } from "react";

import type { AgentEffects, AgentSignIn, ListedAgent } from "../../api/agents";
import {
  newIdempotencyKey,
  type ActionResult,
} from "../../shell/action-result";
import {
  DisconnectBlocked,
  type DisconnectSelection,
} from "../../views/agents/disconnect/disconnect-dialog";
import type {
  RegistryDisconnectPreview,
  RegistryDisconnectResult,
  RegistryTarget,
} from "../../views/agents/agents-registry/model";
import {
  disconnectAgentAction,
  disconnectSignInAction,
  removeAgentFromSpaceAction,
  type DisconnectActionValue,
  type DisconnectGoalDetail,
  type DisconnectTaskDetail,
} from "../actions/agents";
import { registryDisconnection, taskTitleKey } from "./agents-data";
import { networkResult } from "./network-result";

type TaskRef = { spaceId: string; key: string };

type WorkSummary = {
  goalEntries: TaskRef[];
  privateGoals: number;
  workingEntries: TaskRef[];
  workingCount: number;
  plannedEntries: TaskRef[];
  plannedCount: number;
  requests: number;
  taskDetails: Record<string, DisconnectTaskDetail>;
  goalDetails: Record<string, DisconnectGoalDetail>;
};

type AgentTarget = { id: string; name: string; confirmKey: string };

async function runPool<T, R>(
  items: readonly T[],
  limit: number,
  worker: (item: T) => Promise<R>,
): Promise<R[]> {
  const results = new Array<R>(items.length);
  let nextIndex = 0;
  async function runWorker() {
    while (nextIndex < items.length) {
      const index = nextIndex++;
      const item = items[index];
      if (item !== undefined) results[index] = await worker(item);
    }
  }
  await Promise.all(
    Array.from({ length: Math.min(limit, items.length) }, () => runWorker()),
  );
  return results;
}

function emptyWork(): WorkSummary {
  return {
    goalEntries: [],
    privateGoals: 0,
    workingEntries: [],
    workingCount: 0,
    plannedEntries: [],
    plannedCount: 0,
    requests: 0,
    taskDetails: {},
    goalDetails: {},
  };
}

function addEffects(
  summary: WorkSummary,
  effects: AgentEffects | null,
  taskDetails: Readonly<Record<string, DisconnectTaskDetail>> | undefined,
  goalDetails: Readonly<Record<string, DisconnectGoalDetail>> | undefined,
  seenGoals: Set<string>,
  seenWorking: Set<string>,
  seenPlanned: Set<string>,
) {
  if (taskDetails) {
    Object.assign(summary.taskDetails, taskDetails);
  }
  if (goalDetails) {
    Object.assign(summary.goalDetails, goalDetails);
  }
  if (!effects) return;
  summary.privateGoals += Math.max(
    0,
    effects.released_goals - effects.released_goal_keys.length,
  );
  summary.workingCount += effects.working_tasks;
  summary.plannedCount += effects.planned_assignments;
  summary.requests += effects.requests;
  for (const entry of effects.released_goal_keys) {
    const id = taskTitleKey(entry.space_id, entry.key);
    if (!seenGoals.has(id)) {
      seenGoals.add(id);
      summary.goalEntries.push({ spaceId: entry.space_id, key: entry.key });
    }
  }
  for (const entry of effects.canceled_task_keys) {
    const id = taskTitleKey(entry.space_id, entry.key);
    if (!seenWorking.has(id)) {
      seenWorking.add(id);
      summary.workingEntries.push({ spaceId: entry.space_id, key: entry.key });
    }
  }
  for (const entry of effects.returned_task_keys) {
    const id = taskTitleKey(entry.space_id, entry.key);
    if (!seenPlanned.has(id)) {
      seenPlanned.add(id);
      summary.plannedEntries.push({ spaceId: entry.space_id, key: entry.key });
    }
  }
}

function finalizeWork(summary: WorkSummary) {
  const spaceIds = new Set<string>();
  for (const entry of summary.goalEntries) spaceIds.add(entry.spaceId);
  for (const entry of summary.workingEntries) spaceIds.add(entry.spaceId);
  for (const entry of summary.plannedEntries) spaceIds.add(entry.spaceId);
  const multipleSpaces = spaceIds.size > 1;
  const formatGoal = (entry: TaskRef) => {
    const detail = summary.goalDetails[taskTitleKey(entry.spaceId, entry.key)];
    if (!detail) return entry.key;
    return multipleSpaces
      ? `${entry.key} ${detail.title} in ${detail.spaceName}`
      : `${entry.key} ${detail.title}`;
  };
  const formatEntry = (entry: TaskRef) => {
    const detail = summary.taskDetails[taskTitleKey(entry.spaceId, entry.key)];
    if (!detail) return entry.key;
    return multipleSpaces
      ? `${detail.title} in ${detail.spaceName}`
      : detail.title;
  };
  const firstWorking = summary.workingEntries[0]
    ? summary.taskDetails[
        taskTitleKey(
          summary.workingEntries[0].spaceId,
          summary.workingEntries[0].key,
        )
      ]
    : undefined;
  return {
    work: {
      goals: summary.goalEntries.map(formatGoal),
      goalsCount: summary.goalEntries.length + summary.privateGoals,
      working: summary.workingEntries.map(formatEntry),
      workingCount: summary.workingCount,
      planned: summary.plannedEntries.map(formatEntry),
      plannedCount: summary.plannedCount,
      requests: summary.requests,
    },
    firstWorking,
  };
}

export function useAgentDisconnect({
  namespaceId,
  namespaceSlug,
  namespaceName,
  viewerId,
  readUnfilteredAll,
  reloadRoster,
  onReceipt,
}: {
  namespaceId: string;
  namespaceSlug: string;
  namespaceName: string;
  viewerId: string;
  readUnfilteredAll?: () => Promise<ListedAgent[]>;
  reloadRoster: () => Promise<void>;
  onReceipt: (message: string) => void;
}) {
  const [selection, setSelection] = useState<DisconnectSelection>();
  const busy = useRef(false);
  const remainingAll = useRef<readonly AgentTarget[]>([]);

  const close = useCallback(() => {
    setSelection(undefined);
  }, []);

  const openOne = useCallback(
    async (target: {
      id: string;
      name: string;
      /** Removes the agent from this space alone. */
      space?: { id: string; name: string };
      sponsor?: string;
    }) => {
      if (busy.current) return;
      busy.current = true;
      const { space } = target;
      const previewFailed = space
        ? `Couldn’t preview removing ${target.name}.`
        : `Couldn’t preview disconnect for ${target.name}.`;
      const failed = space
        ? "Couldn’t remove. Try again."
        : "Couldn’t disconnect. Try again.";
      const send = (confirm: boolean, idempotencyKey: string) => {
        const input = {
          namespace: namespaceSlug,
          agent: target.id,
          confirm,
          idempotencyKey,
        };
        type Answer = Pick<
          DisconnectActionValue,
          "outcome" | "effects" | "taskDetails" | "goalDetails"
        >;
        return networkResult<ActionResult<Answer>>(() =>
          space
            ? removeAgentFromSpaceAction({
                ...input,
                namespace: namespaceId,
                space: space.id,
                sponsor: target.sponsor,
              })
            : disconnectAgentAction(input),
        );
      };
      try {
        const preview = await send(false, newIdempotencyKey());
        if (!preview.ok || preview.value.outcome !== "preview") {
          onReceipt(
            preview.ok ? previewFailed : (preview.detail ?? previewFailed),
          );
          return;
        }
        const summary = emptyWork();
        addEffects(
          summary,
          preview.value.effects,
          preview.value.taskDetails,
          preview.value.goalDetails,
          new Set<string>(),
          new Set<string>(),
          new Set<string>(),
        );
        const { work, firstWorking } = finalizeWork(summary);
        const stopPrompt = firstWorking
          ? `Finish “${firstWorking.title}” in ${firstWorking.spaceName}, then stop.`
          : `Finish the work you are on in ${space?.name ?? namespaceName}, then stop.`;
        let confirmKey = newIdempotencyKey();
        setSelection({
          subject: {
            ...(space
              ? {
                  kind: "space" as const,
                  spaceId: space.id,
                  space: space.name,
                  remaining: ["Other spaces and sign-ins stay connected."],
                }
              : { kind: "agent" as const }),
            namespaceId,
            namespace: namespaceName,
            agentId: target.id,
            name: target.name,
            stopPrompt,
            work,
          },
          onClose: close,
          onConfirm: async () => {
            const confirmed = await send(true, confirmKey);
            if (!confirmed.ok || confirmed.value.outcome !== "done") {
              if (confirmed.ok || confirmed.code !== "unavailable") {
                confirmKey = newIdempotencyKey();
              }
              throw new Error(
                confirmed.ok ? failed : (confirmed.detail ?? failed),
              );
            }
            await reloadRoster().catch(() => undefined);
            onReceipt(
              space
                ? `${target.name} removed from ${space.name}.`
                : `${target.name} disconnected.`,
            );
          },
        });
      } catch {
        onReceipt(previewFailed);
      } finally {
        busy.current = false;
      }
    },
    [close, namespaceId, namespaceName, namespaceSlug, onReceipt, reloadRoster],
  );

  const openAll = useCallback(async () => {
    if (!readUnfilteredAll || busy.current) return;
    busy.current = true;
    try {
      let allItems: ListedAgent[];
      try {
        allItems = await readUnfilteredAll();
      } catch {
        onReceipt("Couldn’t load all agents to disconnect. Try again.");
        return;
      }
      const liveTargets: AgentTarget[] = allItems
        .filter((item) => item.disconnected === null)
        .map(({ id, name }) => ({ id, name, confirmKey: newIdempotencyKey() }));
      if (!liveTargets.length) {
        await reloadRoster().catch(() => undefined);
        onReceipt("No current agents to disconnect.");
        return;
      }

      const previews = await runPool(liveTargets, 5, async (target) => {
        const result = await networkResult(() =>
          disconnectAgentAction({
            namespace: namespaceSlug,
            agent: target.id,
            confirm: false,
            idempotencyKey: newIdempotencyKey(),
          }),
        );
        return { target, result };
      });

      const activeTargets: AgentTarget[] = [];
      const summary = emptyWork();
      const seenGoals = new Set<string>();
      const seenWorking = new Set<string>();
      const seenPlanned = new Set<string>();
      let previewError: string | undefined;

      for (const { target, result } of previews) {
        if (!result.ok) {
          if (result.code === "not_found.generic") continue;
          previewError ??=
            result.detail ?? `Couldn’t prepare ${target.name} for disconnect.`;
          activeTargets.push(target);
          continue;
        }
        if (result.value.outcome !== "preview") {
          previewError ??= `Couldn’t prepare ${target.name} for disconnect.`;
          activeTargets.push(target);
          continue;
        }
        activeTargets.push(target);
        addEffects(
          summary,
          result.value.effects,
          result.value.taskDetails,
          result.value.goalDetails,
          seenGoals,
          seenWorking,
          seenPlanned,
        );
      }

      if (!activeTargets.length) {
        await reloadRoster().catch(() => undefined);
        onReceipt("No current agents to disconnect.");
        return;
      }
      if (previewError) {
        onReceipt(previewError);
        return;
      }

      remainingAll.current = activeTargets;
      const initialCount = activeTargets.length;
      const { work } = finalizeWork(summary);

      setSelection({
        subject: {
          kind: "all",
          sponsorId: viewerId,
          count: initialCount,
          namespaceId,
          namespace: namespaceName,
          stopPrompt: `Finish the work you are on in ${namespaceName}, then stop.`,
          work,
        },
        onClose: close,
        onConfirm: async () => {
          const pending = remainingAll.current;
          const succeededIds = new Set<string>();
          const refused: { target: AgentTarget; detail: string }[] = [];

          for (let offset = 0; offset < pending.length; offset += 100) {
            const batch = pending.slice(offset, offset + 100);
            const outcomes = await runPool(batch, 4, async (target) => {
              const confirmed = await networkResult(() =>
                disconnectAgentAction({
                  namespace: namespaceSlug,
                  agent: target.id,
                  confirm: true,
                  idempotencyKey: target.confirmKey,
                }),
              );
              return { target, confirmed };
            });
            for (const { target, confirmed } of outcomes) {
              if (
                (confirmed.ok && confirmed.value.outcome === "done") ||
                (!confirmed.ok && confirmed.code === "not_found.generic")
              ) {
                succeededIds.add(target.id);
              } else {
                if (confirmed.ok || confirmed.code !== "unavailable") {
                  target.confirmKey = newIdempotencyKey();
                }
                refused.push({
                  target,
                  detail: confirmed.ok
                    ? "Couldn’t disconnect. Try again."
                    : (confirmed.detail ?? "Couldn’t disconnect. Try again."),
                });
              }
            }
          }

          remainingAll.current = pending.filter(
            ({ id }) => !succeededIds.has(id),
          );
          await reloadRoster().catch(() => undefined);

          if (refused.length > 0) {
            const failedList = refused
              .map(({ target, detail }) => `${target.name} (${detail})`)
              .join("; ");
            const message =
              succeededIds.size > 0
                ? `Disconnected ${String(succeededIds.size)}; couldn’t disconnect ${failedList}.`
                : `Couldn’t disconnect ${failedList}.`;
            onReceipt(message);
            setSelection((current) =>
              current && current.subject.kind === "all"
                ? {
                    ...current,
                    subject: {
                      ...current.subject,
                      count: remainingAll.current.length,
                    },
                  }
                : current,
            );
            throw new Error(message);
          }

          onReceipt(
            `Disconnected ${String(succeededIds.size)} ${succeededIds.size === 1 ? "agent" : "agents"}.`,
          );
        },
      });
    } finally {
      busy.current = false;
    }
  }, [
    close,
    namespaceId,
    namespaceName,
    namespaceSlug,
    onReceipt,
    readUnfilteredAll,
    reloadRoster,
    viewerId,
  ]);

  const openSignIn = useCallback(
    async (target: {
      signIn: AgentSignIn;
      agentId: string;
      agentLiveSignInCount: number;
    }) => {
      if (busy.current) return;
      busy.current = true;
      const toolName = target.signIn.tool.name;
      try {
        const preview = await networkResult(() =>
          disconnectSignInAction({
            namespace: namespaceSlug,
            signIn: target.signIn.id,
            confirm: false,
            idempotencyKey: newIdempotencyKey(),
          }),
        );
        if (!preview.ok || preview.value.outcome !== "preview") {
          onReceipt(
            preview.ok
              ? `Couldn’t preview disconnect for ${toolName}.`
              : (preview.detail ??
                  `Couldn’t preview disconnect for ${toolName}.`),
          );
          return;
        }
        const carried = preview.value.agents;
        const agents = carried.map((agent) => ({
          id: agent.id,
          name: agent.name,
          harness: preview.value.agentDetails?.[agent.id]?.harness,
          keepsWorking:
            preview.value.agentDetails?.[agent.id]?.keepsWorking ??
            (agent.id === target.agentId && target.agentLiveSignInCount > 1),
        }));
        const shared =
          agents.length > 1 ||
          target.signIn.agents.some(
            (agent) => agent.id !== target.agentId && agent.ended_at === null,
          );
        let confirmKey = newIdempotencyKey();
        setSelection({
          subject: {
            kind: shared ? "shared" : "sign-in",
            namespaceId,
            namespace: namespaceName,
            signInId: target.signIn.id,
            tool: toolName,
            agents,
          },
          onClose: close,
          onConfirm: async () => {
            const confirmed = await networkResult(() =>
              disconnectSignInAction({
                namespace: namespaceSlug,
                signIn: target.signIn.id,
                confirm: true,
                idempotencyKey: confirmKey,
              }),
            );
            if (!confirmed.ok || confirmed.value.outcome !== "done") {
              if (confirmed.ok || confirmed.code !== "unavailable") {
                confirmKey = newIdempotencyKey();
              }
              if (
                !confirmed.ok &&
                confirmed.code === "agent_sign_in.only_one"
              ) {
                const owner =
                  agents.find(({ id }) => id === target.agentId)?.name ??
                  agents[0]?.name ??
                  "This agent";
                throw new DisconnectBlocked(
                  `${owner} has no other sign-in that works, so ${toolName} stays connected. Connect another tool first.`,
                );
              }
              throw new Error(
                confirmed.ok
                  ? `Couldn’t disconnect ${toolName}. Try again.`
                  : (confirmed.detail ??
                      `Couldn’t disconnect ${toolName}. Try again.`),
              );
            }
            await reloadRoster().catch(() => undefined);
            onReceipt(`${toolName} disconnected.`);
          },
        });
      } catch {
        onReceipt(`Couldn’t preview disconnect for ${toolName}.`);
      } finally {
        busy.current = false;
      }
    },
    [close, namespaceId, namespaceName, namespaceSlug, onReceipt, reloadRoster],
  );

  return { selection, openOne, openAll, openSignIn };
}

function formatStopTasks(
  count: number,
  entries: readonly { key: string }[],
  label: string,
): string {
  const keys = entries.map(({ key }) => key);
  if (!keys.length) return `${String(count)} ${label}`;
  const hidden = count - keys.length;
  const suffix = hidden > 0 ? `, +${String(hidden)} private` : "";
  return `${String(count)} ${label}: ${keys.join(", ")}${suffix}`;
}

function registryStops(
  effects: AgentEffects | null,
  goalDetails: Readonly<Record<string, DisconnectGoalDetail>> | undefined,
): string[] {
  if (!effects) return [];
  const stops: string[] = [];
  for (const entry of effects.released_goal_keys) {
    const detail = goalDetails?.[taskTitleKey(entry.space_id, entry.key)];
    stops.push(
      detail
        ? `${entry.key} ${detail.title} loses its agent`
        : `${entry.key} loses its agent`,
    );
  }
  const hiddenGoals = Math.max(
    0,
    effects.released_goals - effects.released_goal_keys.length,
  );
  if (hiddenGoals > 0) {
    stops.push(
      hiddenGoals === 1
        ? "1 goal in a private space loses its agent"
        : `${String(hiddenGoals)} goals in private spaces lose their agent`,
    );
  }
  if (effects.working_tasks > 0) {
    stops.push(
      formatStopTasks(
        effects.working_tasks,
        effects.canceled_task_keys,
        effects.working_tasks === 1
          ? "working task canceled"
          : "working tasks canceled",
      ),
    );
  }
  if (effects.planned_assignments > 0) {
    stops.push(
      formatStopTasks(
        effects.planned_assignments,
        effects.returned_task_keys,
        effects.planned_assignments === 1
          ? "planned task returned for another agent"
          : "planned tasks returned for another agent",
      ),
    );
  }
  if (effects.requests > 0) {
    stops.push(
      `${String(effects.requests)} ${
        effects.requests === 1 ? "request withdrawn" : "requests withdrawn"
      }`,
    );
  }
  return stops;
}

export function useRegistryDisconnect({
  namespaceSlug,
  viewerId,
  reloadRoster,
}: {
  namespaceSlug: string;
  viewerId: string;
  reloadRoster: () => Promise<void>;
}) {
  const confirmKeys = useRef(new Map<string, string>());

  const preview = useCallback(
    async (
      targets: readonly RegistryTarget[],
    ): Promise<RegistryDisconnectPreview> => {
      const nextKeys = new Map<string, string>();
      for (const { id } of targets) nextKeys.set(id, newIdempotencyKey());
      confirmKeys.current = nextKeys;

      const singleOwn =
        targets.length === 1 && targets[0]?.sponsorId === viewerId;
      const responses = await runPool(targets, 5, async (target) => ({
        target,
        result: await networkResult(() =>
          disconnectAgentAction({
            namespace: namespaceSlug,
            agent: target.id,
            sponsor: target.sponsorId,
            confirm: false,
            ...(singleOwn ? { stopPrompt: true } : {}),
            idempotencyKey: newIdempotencyKey(),
          }),
        ),
      }));

      for (const { result } of responses) {
        if (!result.ok || result.value.outcome !== "preview") {
          throw new Error(
            result.ok
              ? "Couldn’t check what disconnecting changes."
              : (result.detail ?? "Couldn’t check what disconnecting changes."),
          );
        }
      }

      const agents = responses.map(({ target, result }) => ({
        id: target.id,
        stops: result.ok
          ? registryStops(result.value.effects, result.value.goalDetails)
          : [],
      }));
      const first = responses[0]?.result;
      const stopPrompt =
        singleOwn && first?.ok ? first.value.stopPrompt : undefined;
      return {
        agents,
        ...(stopPrompt ? { stopPrompt } : {}),
      };
    },
    [namespaceSlug, viewerId],
  );

  const confirm = useCallback(
    async (
      targets: readonly RegistryTarget[],
    ): Promise<readonly RegistryDisconnectResult[]> => {
      const results: RegistryDisconnectResult[] = [];
      let succeededCount = 0;

      for (let offset = 0; offset < targets.length; offset += 100) {
        const batch = targets.slice(offset, offset + 100);
        const outcomes = await runPool(batch, 4, async (target) => {
          const confirmKey =
            confirmKeys.current.get(target.id) ?? newIdempotencyKey();
          confirmKeys.current.set(target.id, confirmKey);
          const confirmed = await networkResult(() =>
            disconnectAgentAction({
              namespace: namespaceSlug,
              agent: target.id,
              sponsor: target.sponsorId,
              confirm: true,
              idempotencyKey: confirmKey,
            }),
          );
          return { target, confirmed };
        });

        for (const { target, confirmed } of outcomes) {
          if (confirmed.ok && confirmed.value.outcome === "done") {
            succeededCount += 1;
            const ending = confirmed.value.agent.disconnected;
            results.push({
              id: target.id,
              disconnected: ending
                ? registryDisconnection(ending, viewerId, undefined)
                : {
                    by: viewerId,
                    reason: "disconnected by you",
                    at: new Date().toISOString(),
                  },
            });
          } else if (confirmed.ok || confirmed.code !== "unavailable") {
            confirmKeys.current.set(target.id, newIdempotencyKey());
            results.push({
              id: target.id,
              refusal: confirmed.ok
                ? "Couldn’t disconnect this agent."
                : (confirmed.detail ?? "Couldn’t disconnect this agent."),
            });
          }
        }
      }

      if (succeededCount > 0) {
        await reloadRoster().catch(() => undefined);
      }
      return results;
    },
    [namespaceSlug, reloadRoster, viewerId],
  );

  return { preview, confirm };
}
