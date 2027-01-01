import type { PersonRemovalPreview } from "../../api/people";
import type { RemovalPreviewEvidence } from "./removal-resume";
import type {
  MemberRecord,
  RemovalImpact,
} from "../../views/people/members/model";

type RemovalItem = PersonRemovalPreview["items"][number];

function visibleOwners(
  owners: { id: string; name: string; username?: string }[],
) {
  return owners
    .map(({ id, name, username }) => ({
      id,
      name,
      ...(username ? { username } : {}),
    }))
    .sort((a, b) => compareStrings(a.id, b.id));
}

function compareStrings(a: string, b: string) {
  return a < b ? -1 : a > b ? 1 : 0;
}

function workIds(work: readonly { id: string }[] = []) {
  return work.map(({ id }) => id).sort(compareStrings);
}

function itemOrderKey(item: RemovalItem): string {
  switch (item.kind) {
    case "agent":
      return `agent:${item.agent_id}`;
    case "withdrawn_requests":
      return `withdrawn_requests:${item.space_id ?? ""}`;
    case "requests":
      return `requests:${item.space_id}:${item.recipient?.id ?? ""}`;
    case "goal":
      return `goal:${item.space_id}:${item.goal_id}:${item.recipient.id}`;
    case "space_owners":
      return `space_owners:${item.space_id}`;
    case "refusal":
      return `refusal:${item.code}`;
    default:
      return item.kind;
  }
}

function projectedItem(item: RemovalItem) {
  switch (item.kind) {
    case "agent":
      return {
        kind: item.kind,
        agent_id: item.agent_id,
        tasks_canceled: item.tasks_canceled,
        planned_tasks_returned: item.planned_tasks_returned,
        requests_withdrawn: item.requests_withdrawn,
        goals_released: item.goals_released,
        canceled_tasks: workIds(item.canceled_tasks),
        returned_tasks: workIds(item.returned_tasks),
        released_goals: workIds(item.released_goals),
        withdrawn_requests: workIds(item.withdrawn_requests),
      };
    case "private_tasks":
      return {
        kind: item.kind,
        tasks_canceled: item.tasks_canceled,
        planned_tasks_returned: item.planned_tasks_returned,
        requests_withdrawn: item.requests_withdrawn,
        goals_released: item.goals_released,
        spaces: item.spaces,
      };
    case "withdrawn_requests":
      return {
        kind: item.kind,
        space_id: item.space_id,
        count: item.count,
        requests: workIds(item.requests),
      };
    case "requests":
      return {
        kind: item.kind,
        space_id: item.space_id,
        count: item.count,
        recipient_id: item.recipient?.id ?? null,
      };
    case "private_requests":
      return {
        kind: item.kind,
        count: item.count,
        unassigned: item.unassigned,
        spaces: item.spaces,
      };
    case "goal":
      return {
        kind: item.kind,
        space_id: item.space_id,
        goal_id: item.goal_id,
        recipient_id: item.recipient.id,
      };
    case "private_goals":
      return {
        kind: item.kind,
        goals: item.goals,
        spaces: item.spaces,
      };
    case "space_owners":
      return {
        kind: item.kind,
        space_id: item.space_id,
        private: item.private ?? false,
        owner_ids: item.owners.map(({ id }) => id).sort(compareStrings),
        gaining_owner_ids: [...(item.gaining_owner_ids ?? [])].sort(
          compareStrings,
        ),
      };
    case "private_space_owners":
      return item;
    case "credentials":
      return {
        kind: item.kind,
        cli_sign_ins: item.cli_sign_ins,
        ...(item.tokens !== undefined && { tokens: item.tokens }),
        ...(item.webhooks !== undefined && { webhooks: item.webhooks }),
      };
    case "refusal":
      return {
        kind: item.kind,
        code: item.code,
        status: item.status,
      };
  }
}

export function removalPreviewEvidence(
  preview: PersonRemovalPreview,
): RemovalPreviewEvidence {
  if (preview.confirmation !== undefined)
    return { confirmation: preview.confirmation };
  return { signature: removalPreviewSignature(preview) };
}

function removalPreviewSignature(preview: PersonRemovalPreview): string {
  const items = [...preview.items]
    .sort((a, b) => compareStrings(itemOrderKey(a), itemOrderKey(b)))
    .map(projectedItem);
  return JSON.stringify({
    items,
    hostLines: preview.hostLines,
  });
}

export function matchesRemovalPreview(
  shown: RemovalPreviewEvidence,
  fresh: PersonRemovalPreview,
): boolean {
  if (shown.confirmation !== undefined || fresh.confirmation !== undefined)
    return false;
  const current = removalPreviewSignature(fresh);
  if (shown.signature === current) return true;
  // Older tabs stored the access sentence, which can include a mutable username.
  try {
    const { items, hostLines } = JSON.parse(shown.signature) as {
      items: unknown;
      hostLines: unknown;
    };
    return JSON.stringify({ items, hostLines }) === current;
  } catch {
    return false;
  }
}

export function removalImpactFromPreview(
  preview: PersonRemovalPreview,
  member: MemberRecord | undefined,
): RemovalImpact {
  const knownAgents = new Map(
    (member?.sponsoredAgents ?? []).map((agent) => [agent.id, agent]),
  );
  const agents: NonNullable<RemovalImpact["agents"]>[number][] = [];
  const withdrawnRequests: NonNullable<
    RemovalImpact["withdrawnRequests"]
  >[number][] = [];
  const goals: NonNullable<RemovalImpact["goals"]>[number][] = [];
  const requests: NonNullable<RemovalImpact["requests"]>[number][] = [];
  const spaceOwners: NonNullable<RemovalImpact["spaceOwners"]>[number][] = [];
  let cliSignIns: number | undefined;
  let tokens: number | undefined;
  let webhooks: number | undefined;
  let privateTasks: RemovalImpact["privateTasks"];
  let privateGoals: RemovalImpact["privateGoals"];
  let privateRequests: RemovalImpact["privateRequests"];
  let privateSpaceOwners: RemovalImpact["privateSpaceOwners"];
  let refusal: string | undefined;
  let refusalCode: string | undefined;

  for (const item of preview.items) {
    if (item.kind === "agent") {
      agents.push({
        agent: knownAgents.get(item.agent_id) ?? {
          id: item.agent_id,
          name: item.agent_name,
          harness: item.vendor?.name,
          vendor: item.vendor?.code,
          tone: "tint-1",
        },
        ...(item.goals_released > 0 && { pursuits: item.goals_released }),
        ...(item.tasks_canceled > 0 && { tasks: item.tasks_canceled }),
        ...(item.planned_tasks_returned > 0 && {
          plannedTasks: item.planned_tasks_returned,
        }),
        ...(item.requests_withdrawn > 0 && {
          taskRequests: item.requests_withdrawn,
        }),
        canceledTasks: item.canceled_tasks,
        returnedTasks: item.returned_tasks,
        releasedGoals: item.released_goals,
        withdrawnRequests: item.withdrawn_requests,
      });
    } else if (item.kind === "withdrawn_requests" && item.count > 0) {
      withdrawnRequests.push({
        id: item.space_id ?? "outside",
        ...(item.space_name !== null && { spaceName: item.space_name }),
        count: item.count,
        requests: item.requests,
      });
    } else if (item.kind === "requests" && item.count > 0) {
      requests.push({
        id: `${item.space_id}:${item.recipient?.id ?? "none"}`,
        spaceId: item.space_id,
        spaceSlug: item.space_slug,
        name: item.space_name,
        count: item.count,
        recipient: item.recipient?.name ?? null,
        recipientId: item.recipient?.id ?? null,
        ...(item.recipient?.username && {
          recipientUsername: item.recipient.username,
        }),
      });
    } else if (item.kind === "goal") {
      goals.push({
        id: `${item.space_id}:${item.goal_id}`,
        name: item.title,
        spaceId: item.space_id,
        spaceSlug: item.space_slug,
        spaceName: item.space_name,
        key: item.key,
        recipient: item.recipient.name,
        recipientId: item.recipient.id,
        ...(item.recipient.username && {
          recipientUsername: item.recipient.username,
        }),
      });
    } else if (item.kind === "private_goals") {
      if (item.spaces > 0 && item.goals > 0) {
        privateGoals = { goals: item.goals, spaces: item.spaces };
      }
    } else if (item.kind === "private_tasks") {
      if (
        item.spaces > 0 &&
        (item.tasks_canceled > 0 ||
          item.planned_tasks_returned > 0 ||
          item.requests_withdrawn > 0 ||
          item.goals_released > 0)
      ) {
        privateTasks = {
          tasks: item.tasks_canceled,
          ...(item.planned_tasks_returned > 0 && {
            plannedTasks: item.planned_tasks_returned,
          }),
          ...(item.requests_withdrawn > 0 && {
            taskRequests: item.requests_withdrawn,
          }),
          ...(item.goals_released > 0 && { pursuits: item.goals_released }),
          spaces: item.spaces,
        };
      }
    } else if (item.kind === "private_requests") {
      if (item.spaces > 0 && (item.count > 0 || item.unassigned > 0)) {
        privateRequests = {
          requests: item.count,
          ...(item.unassigned > 0 && { unassigned: item.unassigned }),
          spaces: item.spaces,
        };
      }
    } else if (item.kind === "space_owners" && item.owners.length > 0) {
      spaceOwners.push({
        id: item.space_id,
        name: item.space_name,
        spaceSlug: item.space_slug,
        owners: visibleOwners(item.owners),
        ...(item.private ? { private: true } : {}),
        ...(item.gains_access ? { gainsAccess: true } : {}),
        ...(item.gaining_owner_ids?.length
          ? {
              gainingOwnerIds: [...item.gaining_owner_ids].sort(compareStrings),
            }
          : {}),
      });
    } else if (item.kind === "private_space_owners") {
      privateSpaceOwners = {
        spaces: item.spaces,
        yours: item.yours,
        accessForYou: item.access_for_you,
        accessForOthers: item.access_for_others,
      };
    } else if (item.kind === "credentials") {
      if (item.cli_sign_ins > 0) cliSignIns = item.cli_sign_ins;
      if (item.tokens) tokens = item.tokens;
      if (item.webhooks) webhooks = item.webhooks;
    } else if (item.kind === "refusal") {
      refusal = item.sentence;
      refusalCode = item.code;
    }
  }

  return {
    access: preview.access,
    ...(agents.length > 0 && { agents }),
    ...(cliSignIns !== undefined && { cliSignIns }),
    ...(tokens !== undefined && { tokens }),
    ...(webhooks !== undefined && { webhooks }),
    ...(privateTasks && { privateTasks }),
    ...(goals.length > 0 && { goals }),
    ...(privateGoals && { privateGoals }),
    ...(withdrawnRequests.length > 0 && { withdrawnRequests }),
    ...(requests.length > 0 && { requests }),
    ...(privateRequests && { privateRequests }),
    ...(spaceOwners.length > 0 && { spaceOwners }),
    ...(privateSpaceOwners && { privateSpaceOwners }),
    ...(preview.hostLines.length > 0 && { hostLines: preview.hostLines }),
    ...(refusal !== undefined && { refusal }),
    ...(refusalCode !== undefined && { refusalCode }),
  };
}
