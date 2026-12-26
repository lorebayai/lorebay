import type { PersonRemovalPreview } from "../../api/people";
import type {
  MemberRecord,
  RemovalImpact,
} from "../../views/people/members/model";

function compareStrings(a: string, b: string) {
  return a < b ? -1 : a > b ? 1 : 0;
}

function normalizeRemovalPreview(
  preview: PersonRemovalPreview,
  includeWebhooks: boolean,
) {
  const agents: {
    agent_id: string;
    agent_name: string;
    tasks_canceled: number;
    planned_tasks_returned: number;
    requests_withdrawn: number;
    goals_released: number;
  }[] = [];
  let privateTasks = {
    tasks_canceled: 0,
    planned_tasks_returned: 0,
    requests_withdrawn: 0,
    goals_released: 0,
    spaces: 0,
  };
  let privateRequests = {
    count: 0,
    unassigned: 0,
    spaces: 0,
  };
  let credentials = {
    cli_sign_ins: 0,
    tokens: 0,
    webhooks: 0,
  };
  let refusal: { code: string; status: number; sentence: string } | undefined;
  const withdrawnRequests: {
    space_id: string | null;
    space_name: string | null;
    count: number;
  }[] = [];
  const requests: {
    space_id: string;
    space_name: string;
    count: number;
    recipient_id: string | null;
    recipient_name: string | null;
  }[] = [];

  for (const item of preview.items) {
    if (item.kind === "agent") {
      agents.push({
        agent_id: item.agent_id,
        agent_name: item.agent_name,
        tasks_canceled: item.tasks_canceled,
        planned_tasks_returned: item.planned_tasks_returned,
        requests_withdrawn: item.requests_withdrawn,
        goals_released: item.goals_released,
      });
    } else if (item.kind === "withdrawn_requests" && item.count > 0) {
      withdrawnRequests.push({
        space_id: item.space_id,
        space_name: item.space_name,
        count: item.count,
      });
    } else if (item.kind === "requests" && item.count > 0) {
      requests.push({
        space_id: item.space_id,
        space_name: item.space_name,
        count: item.count,
        recipient_id: item.recipient?.id ?? null,
        recipient_name: item.recipient?.name ?? null,
      });
    } else if (item.kind === "private_tasks") {
      privateTasks = {
        tasks_canceled: privateTasks.tasks_canceled + item.tasks_canceled,
        planned_tasks_returned:
          privateTasks.planned_tasks_returned + item.planned_tasks_returned,
        requests_withdrawn:
          privateTasks.requests_withdrawn + item.requests_withdrawn,
        goals_released: privateTasks.goals_released + item.goals_released,
        spaces: privateTasks.spaces + item.spaces,
      };
    } else if (item.kind === "private_requests") {
      privateRequests = {
        count: privateRequests.count + item.count,
        unassigned: privateRequests.unassigned + item.unassigned,
        spaces: privateRequests.spaces + item.spaces,
      };
    } else if (item.kind === "credentials") {
      credentials = {
        cli_sign_ins: credentials.cli_sign_ins + item.cli_sign_ins,
        tokens: credentials.tokens + (item.tokens ?? 0),
        webhooks:
          credentials.webhooks + (includeWebhooks ? (item.webhooks ?? 0) : 0),
      };
    } else if (item.kind === "refusal" && !refusal) {
      refusal = {
        code: item.code,
        status: item.status,
        sentence: item.sentence,
      };
    }
  }

  agents.sort((a, b) => compareStrings(a.agent_id, b.agent_id));
  withdrawnRequests.sort((a, b) =>
    compareStrings(a.space_id ?? "", b.space_id ?? ""),
  );
  requests.sort(
    (a, b) =>
      compareStrings(a.space_id, b.space_id) ||
      compareStrings(a.recipient_id ?? "", b.recipient_id ?? ""),
  );

  const hasPrivateTasks =
    privateTasks.spaces > 0 &&
    (privateTasks.tasks_canceled > 0 ||
      privateTasks.planned_tasks_returned > 0 ||
      privateTasks.requests_withdrawn > 0 ||
      privateTasks.goals_released > 0);
  const hasPrivateRequests =
    privateRequests.spaces > 0 &&
    (privateRequests.count > 0 || privateRequests.unassigned > 0);
  const hasCredentials =
    credentials.cli_sign_ins > 0 ||
    credentials.tokens > 0 ||
    credentials.webhooks > 0;

  return {
    access: preview.access,
    agents,
    privateTasks: hasPrivateTasks ? privateTasks : undefined,
    withdrawnRequests,
    requests,
    privateRequests: hasPrivateRequests ? privateRequests : undefined,
    credentials: hasCredentials ? credentials : undefined,
    hostLines: [...preview.hostLines].sort(compareStrings),
    refusal,
  };
}

/** Order-independent signature of the parsed removal effects. */
export function removalPreviewSignature(
  preview: PersonRemovalPreview,
  includeWebhooks: boolean,
): string {
  return JSON.stringify(normalizeRemovalPreview(preview, includeWebhooks));
}

export function removalImpactFromPreview(
  preview: PersonRemovalPreview,
  member: MemberRecord | undefined,
  includeWebhooks: boolean,
): RemovalImpact {
  const normalized = normalizeRemovalPreview(preview, includeWebhooks);
  const knownAgents = new Map(
    (member?.sponsoredAgents ?? []).map((agent) => [agent.id, agent]),
  );
  return {
    access: normalized.access,
    ...(normalized.agents.length > 0 && {
      agents: normalized.agents.map((item) => ({
        agent: knownAgents.get(item.agent_id) ?? {
          id: item.agent_id,
          name: item.agent_name,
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
      })),
    }),
    ...(normalized.credentials && {
      ...(normalized.credentials.cli_sign_ins > 0 && {
        cliSignIns: normalized.credentials.cli_sign_ins,
      }),
      ...(normalized.credentials.tokens > 0 && {
        tokens: normalized.credentials.tokens,
      }),
      ...(normalized.credentials.webhooks > 0 && {
        webhooks: normalized.credentials.webhooks,
      }),
    }),
    ...(normalized.privateTasks && {
      privateTasks: {
        tasks: normalized.privateTasks.tasks_canceled,
        ...(normalized.privateTasks.planned_tasks_returned > 0 && {
          plannedTasks: normalized.privateTasks.planned_tasks_returned,
        }),
        ...(normalized.privateTasks.requests_withdrawn > 0 && {
          taskRequests: normalized.privateTasks.requests_withdrawn,
        }),
        ...(normalized.privateTasks.goals_released > 0 && {
          pursuits: normalized.privateTasks.goals_released,
        }),
        spaces: normalized.privateTasks.spaces,
      },
    }),
    ...(normalized.withdrawnRequests.length > 0 && {
      withdrawnRequests: normalized.withdrawnRequests.map((item) => ({
        id: item.space_id ?? "outside",
        ...(item.space_name !== null && { spaceName: item.space_name }),
        count: item.count,
      })),
    }),
    ...(normalized.requests.length > 0 && {
      requests: normalized.requests.map((item) => ({
        id: `${item.space_id}:${item.recipient_id ?? "none"}`,
        name: item.space_name,
        count: item.count,
        recipient: item.recipient_name,
      })),
    }),
    ...(normalized.privateRequests && {
      privateRequests: {
        requests: normalized.privateRequests.count,
        ...(normalized.privateRequests.unassigned > 0 && {
          unassigned: normalized.privateRequests.unassigned,
        }),
        spaces: normalized.privateRequests.spaces,
      },
    }),
    ...(normalized.hostLines.length > 0 && {
      hostLines: normalized.hostLines,
    }),
    ...(normalized.refusal && { refusal: normalized.refusal.sentence }),
  };
}
