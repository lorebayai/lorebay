import "server-only";

import {
  accountDeletionPreviewItem,
  deleteAccount,
  deletionRefusalOrg,
} from "../api/accounts";
import { call, newIdempotencyKey, WebApiError } from "./caller";
import type {
  DeleteAccount,
  DeletionRefusalOrg,
} from "../views/account/accounts/profile/model";

export type DeletionPreviewRead = {
  deletion?: DeleteAccount;
  deletionRefusal?: string;
  deletionRefusalOrgs?: readonly DeletionRefusalOrg[];
  deletionReadFailed?: boolean;
};

function parseRefusalOrgs(
  members: Record<string, unknown> | undefined,
): DeletionRefusalOrg[] {
  const rawOrgs = members?.orgs;
  if (!Array.isArray(rawOrgs)) return [];
  const orgs: DeletionRefusalOrg[] = [];
  for (const org of rawOrgs) {
    const parsed = deletionRefusalOrg.safeParse(org);
    if (parsed.success) orgs.push(parsed.data);
  }
  return orgs;
}

export async function readDeletionPreview(profile: {
  id: string;
  username: string;
  email: string | null;
}): Promise<DeletionPreviewRead> {
  try {
    await call(deleteAccount, {}, { idempotencyKey: newIdempotencyKey() });
    return {};
  } catch (error) {
    if (!(error instanceof WebApiError)) throw error;
    if (error.status === 422 && Array.isArray(error.preview)) {
      return parseDeletionPreview(profile, error.preview);
    }
    if (error.status === 402 || error.status === 403 || error.status === 409) {
      return { deletionRefusal: error.detail ?? error.code };
    }
    throw error;
  }
}

function parseDeletionPreview(
  profile: { id: string; username: string; email: string | null },
  raw: unknown[],
): DeletionPreviewRead {
  let personal: DeleteAccount["personal"];
  const organizations: DeleteAccount["organizations"][number][] = [];
  const lines: string[] = [];
  let deletionRefusal: string | undefined;
  let deletionRefusalOrgs: DeletionRefusalOrg[] = [];
  for (const item of raw) {
    const parsed = accountDeletionPreviewItem.safeParse(item);
    if (!parsed.success) continue;
    const entry = parsed.data;
    if (entry.kind === "namespace") {
      personal = {
        spaces: entry.spaces,
        spaceNames: entry.space_names,
        goals: entry.goals,
        files: entry.files,
        agents: entry.agents,
        tokens: entry.tokens,
      };
    } else if (entry.kind === "org") {
      organizations.push({
        id: entry.namespace_id,
        name: entry.name,
        slug: entry.slug,
        signIns: entry.sign_ins,
        cliSignIns: entry.cli_sign_ins,
        tokens: entry.tokens,
        staysAsFormerMember: entry.stays_as_former_member,
        passingRequests: entry.passing_requests?.map((group) => ({
          spaceId: group.space_id,
          spaceSlug: group.space_slug,
          spaceName: group.space_name,
          count: group.count,
          recipient: group.recipient,
        })),
        withdrawnRequests: entry.withdrawn_requests?.map((group) => ({
          spaceId: group.space_id,
          spaceSlug: group.space_slug,
          spaceName: group.space_name,
          count: group.count,
          requests: group.requests,
        })),
        passingGoals: entry.passing_goals?.map((goal) => ({
          spaceId: goal.space_id,
          spaceSlug: goal.space_slug,
          spaceName: goal.space_name,
          goalId: goal.goal_id,
          key: goal.key,
          title: goal.title,
          recipient: goal.recipient,
        })),
        spaceOwners: entry.space_owners?.map((space) => ({
          spaceId: space.space_id,
          spaceSlug: space.space_slug,
          spaceName: space.space_name,
          private: space.private ?? false,
          gainsAccess: space.gains_access ?? false,
          gainingOwnerIds: space.gaining_owner_ids ?? [],
          owners: space.owners,
        })),
        agents: entry.agents.map((agent) => ({
          id: agent.id,
          name: agent.name,
          harness: agent.vendor?.name ?? agent.harness,
          tasksCanceled: agent.tasks_canceled,
          plannedTasksReturned: agent.planned_tasks_returned,
          goalsReleased: agent.goals_released,
          requests: agent.requests,
          canceledTasks: agent.canceled_tasks,
          returnedTasks: agent.returned_tasks,
          releasedGoals: agent.released_goals,
          withdrawnRequests: agent.withdrawn_requests,
        })),
        ...(entry.private_work
          ? {
              privateWork: {
                tasksCanceled: entry.private_work.tasks_canceled,
                plannedTasksReturned: entry.private_work.planned_tasks_returned,
                requestsWithdrawn: entry.private_work.requests_withdrawn,
                goalsReleased: entry.private_work.goals_released,
                spaces: entry.private_work.spaces,
              },
            }
          : {}),
      });
    } else if (entry.kind === "host_line") {
      lines.push(entry.line);
    } else {
      deletionRefusal = entry.sentence;
      deletionRefusalOrgs = parseRefusalOrgs(entry.members);
    }
  }
  const by = profile.email ? "email" : "username";
  const confirmation = profile.email ?? profile.username;
  return {
    deletion: {
      accountId: profile.id,
      username: profile.username,
      confirmation,
      by,
      freshSignInRequired: false,
      personal,
      organizations,
      ...(lines.length > 0 ? { lines } : {}),
    },
    ...(deletionRefusal ? { deletionRefusal } : {}),
    ...(deletionRefusal && deletionRefusalOrgs.length > 0
      ? { deletionRefusalOrgs }
      : {}),
  };
}
