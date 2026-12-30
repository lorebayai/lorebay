"use client";

import { useTranslations } from "#translator";
import { useFormats, type Formats } from "@lorebay/ui/format";
import type { Translate } from "@lorebay/ui/messages";
import { useCallback, useContext, useRef, useState } from "react";

import type {
  AgentDetail,
  AgentEffects,
  AgentSignIn,
  ListedAgent,
} from "../../api/agents";
import {
  newIdempotencyKey,
  refusalText,
  type ActionResult,
} from "../../shell/action-result";
import { FrameWebBase } from "../../shell/app-frame";
import { FrameContext } from "../../shell/frame-context";
import { oauthToolLabel } from "../../shell/oauth-tool-words";
import { allowedRouteHref, basedRouteHref } from "../../shell/route-navigation";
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

function finalizeWork(t: Translate, summary: WorkSummary) {
  const spaceIds = new Set<string>();
  for (const entry of summary.goalEntries) spaceIds.add(entry.spaceId);
  for (const entry of summary.workingEntries) spaceIds.add(entry.spaceId);
  for (const entry of summary.plannedEntries) spaceIds.add(entry.spaceId);
  const multipleSpaces = spaceIds.size > 1;
  const formatGoal = (entry: TaskRef) => {
    const detail = summary.goalDetails[taskTitleKey(entry.spaceId, entry.key)];
    if (!detail) return entry.key;
    return multipleSpaces
      ? t("web.agentPages.disconnect.goalTitleInSpace", {
          key: entry.key,
          title: `\u2068${detail.title}\u2069`,
          space: `\u2068${detail.spaceName}\u2069`,
        })
      : `${entry.key} ${detail.title}`;
  };
  const formatEntry = (entry: TaskRef) => {
    const detail = summary.taskDetails[taskTitleKey(entry.spaceId, entry.key)];
    if (!detail) return entry.key;
    return multipleSpaces
      ? t("web.agentPages.disconnect.taskTitleInSpace", {
          title: `\u2068${detail.title}\u2069`,
          space: `\u2068${detail.spaceName}\u2069`,
        })
      : detail.title;
  };
  const firstWorkingEntry = summary.workingEntries[0];
  const firstWorking = firstWorkingEntry
    ? {
        spaceId: firstWorkingEntry.spaceId,
        key: firstWorkingEntry.key,
        detail:
          summary.taskDetails[
            taskTitleKey(firstWorkingEntry.spaceId, firstWorkingEntry.key)
          ],
      }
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
  permissions,
  viewerId,
  readUnfilteredAll,
  reloadRoster,
  onReceipt,
  onDisconnected,
}: {
  namespaceId: string;
  namespaceSlug: string;
  namespaceName: string;
  permissions: readonly string[];
  viewerId: string;
  readUnfilteredAll?: () => Promise<ListedAgent[]>;
  reloadRoster: () => Promise<void>;
  onReceipt: (message: string) => void;
  onDisconnected?: (result: AgentDetail | string) => void;
}) {
  const t = useTranslations();
  const frameContext = useContext(FrameContext);
  const webBase = useContext(FrameWebBase);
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
      isSponsor?: boolean;
      /** Removes the agent from this space alone. */
      space?: { id: string; name: string; slug: string };
      sponsor?: string;
    }) => {
      if (busy.current) return;
      busy.current = true;
      const { space } = target;
      const previewFailed = space
        ? t("web.agentPages.disconnect.previewRemoveFailed", {
            name: `\u2068${target.name}\u2069`,
          })
        : t("web.agentPages.disconnect.previewDisconnectFailed", {
            name: `\u2068${target.name}\u2069`,
          });
      const failed = space
        ? t("web.agentPages.disconnect.removeFailed")
        : t("web.agentPages.disconnect.failed");
      const send = (confirm: boolean, idempotencyKey: string) => {
        const input = {
          namespace: namespaceId,
          agent: target.id,
          confirm,
          idempotencyKey,
        };
        type Answer = Pick<
          DisconnectActionValue,
          "outcome" | "effects" | "taskDetails" | "goalDetails"
        > & { agent?: AgentDetail };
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
            preview.ok
              ? previewFailed
              : (refusalText(t, preview) ?? previewFailed),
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
        const { work, firstWorking } = finalizeWork(t, summary);
        const workingSpaceSlug = firstWorking
          ? (firstWorking.detail?.spaceSlug ??
            (space && space.id === firstWorking.spaceId
              ? space.slug
              : undefined))
          : undefined;
        const workingLink = firstWorking
          ? ((firstWorking.detail?.shortLink && frameContext
              ? allowedRouteHref(
                  webBase,
                  {
                    released: frameContext.frame.released,
                    restrictedTo: frameContext.frame.restrictedTo,
                    namespace: namespaceSlug,
                    permissions: new Set(permissions),
                    spaces: frameContext.frame.spaces,
                  },
                  firstWorking.detail.shortLink,
                  "task_link",
                  { spaceId: firstWorking.spaceId },
                )
              : undefined) ??
            (workingSpaceSlug
              ? basedRouteHref(webBase, "task", {
                  namespace: namespaceSlug,
                  space: workingSpaceSlug,
                  key: firstWorking.key,
                })
              : undefined))
          : undefined;
        const stopPrompt = firstWorking
          ? t("web.agentPages.disconnect.stopTaskPrompt", {
              key: firstWorking.key,
              hasSpace: workingSpaceSlug ? "yes" : "no",
              space: workingSpaceSlug ?? "",
              hasLink: workingLink ? "yes" : "no",
              link: workingLink ?? "",
            })
          : t("web.agentPages.disconnect.stopCurrentWorkPrompt", {
              room: space?.slug ?? namespaceSlug,
            });
        let confirmKey = newIdempotencyKey();
        setSelection({
          subject: {
            ...(space
              ? {
                  kind: "space" as const,
                  spaceId: space.id,
                  space: space.name,
                  remaining: [t("web.agentPages.disconnect.otherSpacesStay")],
                }
              : { kind: "agent" as const }),
            namespaceId,
            namespace: namespaceName,
            agentId: target.id,
            name: target.name,
            showRelayedLink: target.isSponsor === true,
            relayedAgentId: target.isSponsor === true ? target.id : undefined,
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
                confirmed.ok ? failed : (refusalText(t, confirmed) ?? failed),
              );
            }
            if (confirmed.value.agent) onDisconnected?.(confirmed.value.agent);
            await reloadRoster().catch(() => undefined);
            onReceipt(
              space
                ? t("web.agentPages.disconnect.removedFromSpace", {
                    name: `\u2068${target.name}\u2069`,
                    space: `\u2068${space.name}\u2069`,
                  })
                : t("web.agentPages.disconnect.agentDisconnected", {
                    name: `\u2068${target.name}\u2069`,
                  }),
            );
          },
        });
      } catch {
        onReceipt(previewFailed);
      } finally {
        busy.current = false;
      }
    },
    [
      close,
      frameContext,
      namespaceId,
      namespaceName,
      namespaceSlug,
      onDisconnected,
      onReceipt,
      permissions,
      reloadRoster,
      t,
      webBase,
    ],
  );

  const openAll = useCallback(async () => {
    if (!readUnfilteredAll || busy.current) return;
    busy.current = true;
    try {
      let allItems: ListedAgent[];
      try {
        allItems = await readUnfilteredAll();
      } catch {
        onReceipt(t("web.agentPages.disconnect.loadAllFailed"));
        return;
      }
      const liveTargets: AgentTarget[] = allItems
        .filter((item) => item.disconnected === null)
        .map(({ id, name }) => ({ id, name, confirmKey: newIdempotencyKey() }));
      if (!liveTargets.length) {
        await reloadRoster().catch(() => undefined);
        onReceipt(t("web.agentPages.disconnect.noCurrentAgents"));
        return;
      }

      const previews = await runPool(liveTargets, 5, async (target) => {
        const result = await networkResult(() =>
          disconnectAgentAction({
            namespace: namespaceId,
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
            refusalText(t, result) ??
            t("web.agentPages.disconnect.prepareFailed", {
              name: `\u2068${target.name}\u2069`,
            });
          activeTargets.push(target);
          continue;
        }
        if (result.value.outcome !== "preview") {
          previewError ??= t("web.agentPages.disconnect.prepareFailed", {
            name: `\u2068${target.name}\u2069`,
          });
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
        onReceipt(t("web.agentPages.disconnect.noCurrentAgents"));
        return;
      }
      if (previewError) {
        onReceipt(previewError);
        return;
      }

      remainingAll.current = activeTargets;
      const initialCount = activeTargets.length;
      const { work } = finalizeWork(t, summary);

      setSelection({
        subject: {
          kind: "all",
          sponsorId: viewerId,
          count: initialCount,
          namespaceId,
          namespace: namespaceName,
          showRelayedLink: true,
          stopPrompt: t("web.agentPages.disconnect.stopCurrentWorkPrompt", {
            room: namespaceSlug,
          }),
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
                  namespace: namespaceId,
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
                    ? t("web.agentPages.disconnect.failed")
                    : (refusalText(t, confirmed) ??
                      t("web.agentPages.disconnect.failed")),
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
              .map(({ target, detail }) =>
                t("web.agentPages.disconnect.failedListItem", {
                  name: `\u2068${target.name}\u2069`,
                  detail,
                }),
              )
              .join("; ");
            const message =
              succeededIds.size > 0
                ? t("web.agentPages.disconnect.disconnectedPartial", {
                    count: succeededIds.size,
                    failed: failedList,
                  })
                : t("web.agentPages.disconnect.couldntDisconnectList", {
                    failed: failedList,
                  });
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
            t("web.agentPages.disconnect.disconnectedCount", {
              count: succeededIds.size,
            }),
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
    t,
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
      const toolName = oauthToolLabel(target.signIn.tool, t);
      const previewFailed = t(
        "web.agentPages.disconnect.previewDisconnectFailed",
        {
          name: `\u2068${toolName}\u2069`,
        },
      );
      try {
        const preview = await networkResult(() =>
          disconnectSignInAction({
            namespace: namespaceId,
            signIn: target.signIn.id,
            confirm: false,
            idempotencyKey: newIdempotencyKey(),
          }),
        );
        if (!preview.ok || preview.value.outcome !== "preview") {
          onReceipt(
            preview.ok
              ? previewFailed
              : (refusalText(t, preview) ?? previewFailed),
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
            showRelayedLink: true,
            relayedAgentId:
              !shared && agents.length === 1 ? agents[0]?.id : undefined,
            signInId: target.signIn.id,
            tool: toolName,
            agents,
          },
          onClose: close,
          onConfirm: async () => {
            const confirmed = await networkResult(() =>
              disconnectSignInAction({
                namespace: namespaceId,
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
                  t("web.agentPages.disconnect.thisAgent");
                throw new DisconnectBlocked(
                  t("web.agentPages.disconnect.blocked", {
                    owner: `\u2068${owner}\u2069`,
                    tool: `\u2068${toolName}\u2069`,
                  }),
                );
              }
              const failed = t("web.agentPages.disconnect.failedToDisconnect", {
                name: `\u2068${toolName}\u2069`,
              });
              throw new Error(
                confirmed.ok ? failed : (refusalText(t, confirmed) ?? failed),
              );
            }
            onDisconnected?.(target.signIn.id);
            await reloadRoster().catch(() => undefined);
            onReceipt(
              t("web.agentPages.disconnect.toolDisconnected", {
                tool: `\u2068${toolName}\u2069`,
              }),
            );
          },
        });
      } catch {
        onReceipt(previewFailed);
      } finally {
        busy.current = false;
      }
    },
    [
      close,
      namespaceId,
      namespaceName,
      onDisconnected,
      onReceipt,
      reloadRoster,
      t,
    ],
  );

  return { selection, openOne, openAll, openSignIn };
}

function formatStopTasks(
  t: Translate,
  format: Formats,
  kind: "working" | "planned",
  count: number,
  entries: readonly { key: string }[],
): string {
  const keys = entries.map(({ key }) => key);
  const hidden = Math.max(0, count - keys.length);
  return t(
    kind === "working"
      ? "web.agentPages.disconnect.stopWorkingTasks"
      : "web.agentPages.disconnect.stopPlannedTasks",
    {
      count,
      hasKeys: keys.length > 0 ? "yes" : "no",
      keys: keys.length > 0 ? format.list(keys, "comma") : "",
      hasHidden: hidden > 0 ? "yes" : "no",
      hidden,
    },
  );
}

function registryStops(
  t: Translate,
  format: Formats,
  effects: AgentEffects | null,
  goalDetails: Readonly<Record<string, DisconnectGoalDetail>> | undefined,
): string[] {
  if (!effects) return [];
  const stops: string[] = [];
  for (const entry of effects.released_goal_keys) {
    const detail = goalDetails?.[taskTitleKey(entry.space_id, entry.key)];
    stops.push(
      detail
        ? t("web.agentPages.disconnect.stopGoal", {
            key: entry.key,
            title: `\u2068${detail.title}\u2069`,
          })
        : t("web.agentPages.disconnect.stopGoalNoTitle", { key: entry.key }),
    );
  }
  const hiddenGoals = Math.max(
    0,
    effects.released_goals - effects.released_goal_keys.length,
  );
  if (hiddenGoals > 0) {
    stops.push(
      t("web.agentPages.disconnect.stopPrivateGoal", { count: hiddenGoals }),
    );
  }
  if (effects.working_tasks > 0) {
    stops.push(
      formatStopTasks(
        t,
        format,
        "working",
        effects.working_tasks,
        effects.canceled_task_keys,
      ),
    );
  }
  if (effects.planned_assignments > 0) {
    stops.push(
      formatStopTasks(
        t,
        format,
        "planned",
        effects.planned_assignments,
        effects.returned_task_keys,
      ),
    );
  }
  if (effects.requests > 0) {
    stops.push(
      t("web.agentPages.disconnect.stopWithdrawn", { count: effects.requests }),
    );
  }
  return stops;
}

export function useRegistryDisconnect({
  namespaceId,
  viewerId,
  reloadRoster,
}: {
  namespaceId: string;
  viewerId: string;
  reloadRoster: () => Promise<void>;
}) {
  const t = useTranslations();
  const format = useFormats();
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
            namespace: namespaceId,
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
          const fallback = t("web.agentPages.disconnect.stopCheckFailed");
          throw new Error(
            result.ok ? fallback : (refusalText(t, result) ?? fallback),
          );
        }
      }

      const agents = responses.map(({ target, result }) => ({
        id: target.id,
        stops: result.ok
          ? registryStops(
              t,
              format,
              result.value.effects,
              result.value.goalDetails,
            )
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
    [format, namespaceId, t, viewerId],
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
              namespace: namespaceId,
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
                    actor: { kind: "you" },
                    at: new Date().toISOString(),
                  },
            });
          } else if (confirmed.ok || confirmed.code !== "unavailable") {
            confirmKeys.current.set(target.id, newIdempotencyKey());
            const fallback = t(
              "web.agentPages.disconnect.couldntDisconnectAgent",
            );
            results.push({
              id: target.id,
              refusal: confirmed.ok
                ? fallback
                : (refusalText(t, confirmed) ?? fallback),
            });
          }
        }
      }

      if (succeededCount > 0) {
        await reloadRoster().catch(() => undefined);
      }
      return results;
    },
    [namespaceId, reloadRoster, t, viewerId],
  );

  return { preview, confirm };
}
