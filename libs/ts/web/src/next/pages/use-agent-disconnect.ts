"use client";

import { useCallback, useRef, useState } from "react";

import type { AgentEffects, AgentSignIn, ListedAgent } from "../../api/agents";
import { newIdempotencyKey } from "../../shell/action-result";
import {
  DisconnectBlocked,
  type DisconnectSelection,
} from "../../views/agents/disconnect/disconnect-dialog";
import {
  disconnectAgentAction,
  disconnectSignInAction,
  type DisconnectTaskDetail,
} from "../actions/agents";
import { taskTitleKey } from "./agents-data";
import { networkResult } from "./network-result";

type TaskRef = { spaceId: string; key: string };

type WorkSummary = {
  workingEntries: TaskRef[];
  workingCount: number;
  plannedEntries: TaskRef[];
  plannedCount: number;
  requests: number;
  taskDetails: Record<string, DisconnectTaskDetail>;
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
    workingEntries: [],
    workingCount: 0,
    plannedEntries: [],
    plannedCount: 0,
    requests: 0,
    taskDetails: {},
  };
}

function addEffects(
  summary: WorkSummary,
  effects: AgentEffects | null,
  taskDetails: Readonly<Record<string, DisconnectTaskDetail>> | undefined,
  seenWorking: Set<string>,
  seenPlanned: Set<string>,
) {
  if (taskDetails) {
    Object.assign(summary.taskDetails, taskDetails);
  }
  if (!effects) return;
  summary.workingCount += effects.working_tasks;
  summary.plannedCount += effects.planned_assignments;
  summary.requests += effects.requests;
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
  for (const entry of summary.workingEntries) spaceIds.add(entry.spaceId);
  for (const entry of summary.plannedEntries) spaceIds.add(entry.spaceId);
  const multipleSpaces = spaceIds.size > 1;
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
    async (target: { id: string; name: string }) => {
      if (busy.current) return;
      busy.current = true;
      try {
        const preview = await networkResult(
          () =>
            disconnectAgentAction({
              namespace: namespaceSlug,
              agent: target.id,
              confirm: false,
              idempotencyKey: newIdempotencyKey(),
            }),
          `Couldn’t preview disconnect for ${target.name}.`,
        );
        if (!preview.ok || preview.value.outcome !== "preview") {
          onReceipt(
            preview.ok
              ? `Couldn’t preview disconnect for ${target.name}.`
              : (preview.detail ??
                  `Couldn’t preview disconnect for ${target.name}.`),
          );
          return;
        }
        const summary = emptyWork();
        addEffects(
          summary,
          preview.value.effects,
          preview.value.taskDetails,
          new Set<string>(),
          new Set<string>(),
        );
        const { work, firstWorking } = finalizeWork(summary);
        const stopPrompt = firstWorking
          ? `Finish “${firstWorking.title}” in ${firstWorking.spaceName}, then stop.`
          : `Finish the work you are on in ${namespaceName}, then stop.`;
        let confirmKey = newIdempotencyKey();
        setSelection({
          subject: {
            kind: "agent",
            namespaceId,
            namespace: namespaceName,
            agentId: target.id,
            name: target.name,
            stopPrompt,
            work,
          },
          onClose: close,
          onConfirm: async () => {
            const confirmed = await networkResult(
              () =>
                disconnectAgentAction({
                  namespace: namespaceSlug,
                  agent: target.id,
                  confirm: true,
                  idempotencyKey: confirmKey,
                }),
              "Couldn’t disconnect. Try again.",
            );
            if (!confirmed.ok || confirmed.value.outcome !== "done") {
              if (confirmed.ok || confirmed.code !== "unavailable") {
                confirmKey = newIdempotencyKey();
              }
              throw new Error(
                confirmed.ok
                  ? "Couldn’t disconnect. Try again."
                  : (confirmed.detail ?? "Couldn’t disconnect. Try again."),
              );
            }
            await reloadRoster().catch(() => undefined);
            onReceipt(`${target.name} disconnected.`);
          },
        });
      } catch {
        onReceipt(`Couldn’t preview disconnect for ${target.name}.`);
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
        const result = await networkResult(
          () =>
            disconnectAgentAction({
              namespace: namespaceSlug,
              agent: target.id,
              confirm: false,
              idempotencyKey: newIdempotencyKey(),
            }),
          `Couldn’t prepare ${target.name} for disconnect.`,
        );
        return { target, result };
      });

      const activeTargets: AgentTarget[] = [];
      const summary = emptyWork();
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
              const confirmed = await networkResult(
                () =>
                  disconnectAgentAction({
                    namespace: namespaceSlug,
                    agent: target.id,
                    confirm: true,
                    idempotencyKey: target.confirmKey,
                  }),
                "Couldn’t disconnect. Try again.",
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
        const preview = await networkResult(
          () =>
            disconnectSignInAction({
              namespace: namespaceSlug,
              signIn: target.signIn.id,
              confirm: false,
              idempotencyKey: newIdempotencyKey(),
            }),
          `Couldn’t preview disconnect for ${toolName}.`,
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
            const confirmed = await networkResult(
              () =>
                disconnectSignInAction({
                  namespace: namespaceSlug,
                  signIn: target.signIn.id,
                  confirm: true,
                  idempotencyKey: confirmKey,
                }),
              `Couldn’t disconnect ${toolName}. Try again.`,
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
