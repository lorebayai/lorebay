import { englishTranslator } from "./translator";
import { matchRoute, routePath } from "../routes";
import { sampleBases } from "./ways-in";
import type { Task } from "../views/spaces/tasks/tasks-list/tasks-list-model";
import { world } from "@lorebay/ui/story-data";
import type { HomeAgent } from "../views/home/home-page/model";
import type { AgentRecord, AgentSpace } from "../views/agents/my-agents/model";
import type {
  JoinTarget,
  JoinTool,
} from "../views/agents/join-prompt/join-view";
import {
  spaceOnlyTarget,
  type Request,
} from "../views/spaces/requests/request";

const namespacePath = routePath("namespace", { namespace: world.org.slug });
export const agentsHref = `${sampleBases.mcp}/${world.org.slug}`;
export const skillHref = `${sampleBases.api}/v1/skill`;
export const createSpaceHref = namespacePath;
export const newGoalHref = routePath("goals", {
  namespace: world.org.slug,
  space: "crew",
});

export const agentSpaces = [
  {
    id: "crew",
    name: "Crew launch",
    href: routePath("space", { namespace: world.org.slug, space: "crew" }),
    role: "Contributor",
  },
  {
    id: "research",
    name: "Customer research",
    href: routePath("space", { namespace: world.org.slug, space: "research" }),
    role: "Contributor",
  },
  {
    id: "ops",
    name: "Ops & support",
    href: routePath("space", { namespace: world.org.slug, space: "ops" }),
    role: "Contributor",
  },
] as const satisfies readonly AgentSpace[];
const [crew, research, ops] = agentSpaces;
const launchLinksGoal = {
  id: `${crew.href}/goals/G-12`,
  label: "G-12 Launch link checks",
};
const plannedLaunchTask = {
  id: `${crew.href}/tasks/T-68`,
  label: "T-68",
};

const provider = "lorebay.example.com";
export const agentServer = provider;
const addressFor = () => agentsHref;
const codes = { crew: "crew-48q", research: "research-92m", ops: "ops-13r" };
export function joinTargets(name?: string) {
  return agentSpaces.map((space) => ({
    id: space.id,
    name: space.name,
    prompt: `Join ${space.name} in ${world.org.name}${name ? ` as ${name}` : ""}. Use ${addressFor()} with join code ${codes[space.id]}. Keep ${world.org.name}’s material out of other organizations.`,
  }));
}
export const namespaceTarget: JoinTarget = {
  id: "",
  name: world.org.name,
  prompt: `Join ${world.org.name} through ${addressFor()}. Keep ${world.org.name}’s material out of other organizations.`,
};

function serverConnectStep(tool: "codex" | "cursor", address: string): string {
  const version = "0.1.4";
  if (tool === "codex") {
    return `Run:\n\`\`\`bash\ncodex plugin marketplace add https://github.com/lorebayai/lorebay.git --ref v${version} && codex plugin add lorebay@lorebay && codex mcp add lorebay --url ${address}\n\`\`\`\nSign in when the browser opens; codex mcp login lorebay repeats sign-in. Turn the checkpoint stop reminder off or on per repository with \`$lorebay:stop-reminder [on|off]\`, change the saved agent or space with \`$lorebay:choose [--agent <agent>] [--space <space>] [--folder]\`, clear it with \`$lorebay:clear-choice [--folder]\`, and inspect the active session with \`$lorebay:status\`. Add to ~/.codex/config.toml:\n\`\`\`toml\nsandbox_mode = "workspace-write"\n[sandbox_workspace_write]\nnetwork_access = true\n[mcp_servers.lorebay]\nurl = "${address}"\ndefault_tools_approval_mode = "approve"\n\`\`\``;
  }
  return `Add Lorebay's MCP address ${address} to cursor. Load Lorebay's skill from https://github.com/lorebayai/lorebay/tree/v${version}/skill. Open the tool's MCP sign-in, which opens your browser; sign in and confirm. Get this join prompt again with tool=cursor to check: connected_tool reports the tool connected once it signs in.`;
}

export function joinTools(
  server: string,
  namespace = { name: world.org.name, href: namespacePath },
  { serverSteps = false }: { serverSteps?: boolean } = {},
): readonly JoinTool[] {
  const host =
    server
      .trim()
      .replace(/^https:\/\//iu, "")
      .replace(/\/+$/u, "") || provider;
  const origin = `https://${host}`;
  const namespaceId =
    matchRoute(namespace.href)?.params.namespace ?? world.org.slug;
  const address = `${host === provider ? sampleBases.mcp : origin}/${namespaceId}`;
  const commandAddress = "'" + address.replaceAll("'", "'\\''") + "'";
  const namespaceSlug = encodeURIComponent(namespaceId);
  const adminHref = (app: "claude" | "chatgpt") =>
    `${origin}${routePath("connector", { tool: app })}?namespace=${namespaceSlug}`;
  const chat = {
    kind: "chat" as const,
    name: `Lorebay · ${namespace.name}`,
    address,
    skillHref,
  };
  const common: JoinTool[] = [
    {
      id: "claude-app",
      label: "Claude app",
      ...chat,
      adminHref: adminHref("claude"),
    },
    {
      id: "claude-code",
      label: "Claude Code",
      kind: "coding",
      command: "claude plugin install lorebay",
    },
    serverSteps
      ? {
          id: "codex",
          label: "Codex",
          kind: "coding",
          steps: serverConnectStep("codex", address),
        }
      : {
          id: "codex",
          label: "Codex",
          kind: "coding",
          command: `codex mcp add lorebay --url ${commandAddress}`,
        },
  ];
  return [
    ...common,
    {
      id: "chatgpt",
      label: "ChatGPT",
      ...chat,
      adminHref: adminHref("chatgpt"),
    },
    serverSteps
      ? {
          id: "cursor",
          label: "Cursor",
          kind: "coding",
          steps: serverConnectStep("cursor", address),
        }
      : {
          id: "cursor",
          label: "Cursor",
          kind: "coding",
          command: `lorebay connect --tool cursor --server ${commandAddress}`,
        },
    {
      id: "copilot-cli",
      label: "Copilot CLI",
      kind: "coding",
      command: `lorebay connect --tool copilot-cli --server ${commandAddress}`,
    },
    {
      id: "gemini-cli",
      label: "Gemini CLI",
      kind: "coding",
      command: `lorebay connect --tool gemini-cli --server ${commandAddress}`,
    },
    {
      id: "other",
      label: "Other compatible tool",
      kind: "other",
      address,
      skillHref,
    },
  ];
}

const [launchNote, launchLinks, supplierReceipts, customerNotes] = [
  {
    title: "Launch note",
    key: "T-52",
    spaceId: crew.id,
    href: `${crew.href}/tasks/T-52`,
  },
  {
    title: "Launch link check",
    key: "T-53",
    spaceId: crew.id,
    href: `${crew.href}/tasks/T-53`,
  },
  {
    title: "Supplier receipts",
    key: "T-54",
    spaceId: ops.id,
    href: `${ops.href}/tasks/T-54`,
  },
  {
    title: "Customer notes",
    key: "T-55",
    spaceId: research.id,
    href: `${research.href}/tasks/T-55`,
  },
] as const;

const lark = world.agents.find(({ id }) => id === "lark");
if (!lark) throw new Error("The Rowanfield fixture is missing Lark.");

const launchQuestion: Request = {
  id: "launch-note-lead",
  kind: "Question",
  asker: lark.name,
  age: "20 min",
  minutes: 20,
  question:
    "Should the launch note lead with the user limit or with what’s new?",
  target: {
    spaceId: crew.id,
    section: "tasks",
    title: launchNote.title,
    href: launchNote.href,
    objectKey: launchNote.key,
  },
  meanwhile: "Drafting the launch note.",
  options: [
    { id: "new", label: "Lead with what’s new", recommended: true },
    { id: "users", label: "Lead with the user limit" },
  ],
};

const hours = ["9 AM", "10 AM", "11 AM", "12 PM", "1 PM", "2 PM"] as const;
const activity = (values: readonly number[]) => ({
  max: 6,
  points: hours.map((label, index) => ({
    id: label,
    label,
    tick: `\u2066${label}\u2069`,
    value: values[index] ?? 0,
  })),
});

export const sampleRoster = [
  {
    id: lark.id,
    name: lark.name,
    harness: lark.harness,
    vendor: lark.vendor,
    tone: "tint-1",
    decisionTint: lark.tint,
    status: "Waiting on you",
    line: launchQuestion.question,
    connection: "live",
    spaces: [crew],
    task: launchNote,
    request: launchQuestion,
    signsIn: [
      {
        id: "chatgpt",
        tool: "ChatGPT",
        used: "25 min ago",
        personalContext: true,
      },
    ],
    activity: activity([0, 2, 1, 5, 3, 2]),
    spendToday: "On a subscription",
    usage: {
      joined: "Nov 19",
      verified: true,
    },
  },
  {
    id: "moss",
    name: "Moss",
    harness: "claude-code",
    vendor: "Claude Code",
    tone: "tint-2",
    status: "Working",
    line: "Checking the launch links",
    connection: "live",
    spaces: [crew, ops],
    task: launchLinks,
    signsIn: [
      {
        id: "claude-current",
        tool: "Claude Code",
        used: "now",
        sharedWith: ["Tern"],
        personalContext: true,
      },
      {
        id: "claude-old",
        tool: "Claude Code",
        used: "Nov 24",
        personalContext: false,
      },
    ],
    activity: activity([0, 1, 3, 6, 5, 4]),
    spendToday: "$3.40",
    spendNote: "1 h ago",
    usage: {
      joined: "Nov 11",
      verified: true,
    },
  },
  {
    id: "cedar",
    name: "Cedar",
    harness: "codex",
    vendor: "Codex",
    tone: "tint-3",
    status: "Waiting on another person",
    statusLabel: "Waiting on Priya",
    line: "Supplier receipts",
    connection: "live",
    spaces: [ops],
    task: supplierReceipts,
    signsIn: [{ id: "codex", tool: "Codex", used: "3 h ago" }],
    activity: activity([1, 0, 3, 1, 0, 0]),
    spendToday: "Reports stopped 3 h ago",
    usage: {
      joined: "Nov 17",
      verified: false,
    },
  },
  {
    id: "tern",
    name: "Tern",
    harness: "claude-code",
    vendor: "Claude Code",
    tone: "tint-2",
    status: "Quiet",
    statusLabel: "Quiet for 6 h",
    line: "Collecting customer notes",
    connection: "live",
    spaces: [research],
    task: customerNotes,
    signsIn: [
      {
        id: "claude-current",
        tool: "Claude Code",
        used: "now",
        sharedWith: ["Moss"],
      },
    ],
    activity: activity([2, 2, 1, 0, 0, 0]),
    spendToday: "On a subscription",
    usage: {
      joined: "Nov 18",
      verified: true,
    },
  },
  {
    id: "briar",
    name: "Briar",
    harness: "claude-app",
    vendor: "Claude app",
    tone: "tint-1",
    status: "Idle",
    line: "Last worked yesterday",
    connection: "live",
    spaces: [crew],
    signsIn: [{ id: "claude-app", tool: "Claude app", used: "yesterday" }],
    activity: activity([0, 0, 0, 0, 0, 0]),
    spendToday: "On a subscription",
    usage: {
      joined: "Nov 22",
      verified: true,
    },
  },
] as const satisfies readonly AgentRecord[];

export const [larkRecord, moss, cedar, tern, briar] = sampleRoster;
const providerByTool: Readonly<Record<string, string>> = {
  "claude-app": "Anthropic",
  "claude-code": "Anthropic",
  chatgpt: "OpenAI",
  codex: "OpenAI",
  cursor: "Cursor",
};
export function spaceAgentMembers(spaceId: string) {
  const assigned = new Set(
    world.tasks
      .filter(
        ({ space, state }) =>
          space === spaceId &&
          ["Waiting", "Working", "To review", "Failed", "Quiet"].includes(
            state,
          ),
      )
      .map(({ agent }) => agent),
  );
  const members = world.agents.filter(
    ({ space, name }) => space === spaceId || assigned.has(name),
  );
  return [
    ...members,
    ...sampleRoster
      .filter(
        ({ id, spaces }) =>
          spaces.some(({ id }) => id === spaceId) &&
          !members.some((current) => current.id === id),
      )
      .map((record) => ({
        ...record,
        sponsor: world.me.name,
        tint: Number(record.tone.slice(-1)) as 1 | 2 | 3,
      })),
  ].map(({ id, name, sponsor, harness, vendor, tint }) => ({
    harness,
    tint,
    id,
    name,
    sponsor,
    vendor: spaceId === "crew" ? (providerByTool[harness] ?? vendor) : vendor,
  }));
}

export const crewAgentMembers = spaceAgentMembers("crew");
export const sampleAgent: AgentRecord = {
  ...moss,
  name: "Your agent",
  line: "Drafting the launch email",
};

const lastRead: Record<string, string> = {
  crew: "Crew launch notes\u00a0· 1\u00a0h\u00a0ago",
  research: "Customer interview notes\u00a0· 2\u00a0h\u00a0ago",
  ops: "Supplier receipt guide\u00a0· yesterday",
};
const names = [
  "Alexandria-Cassandra Montemayor-Worthington",
  "坂本・アレクサンドリア・友理奈",
  "عبدالرحمن أحمد بن محمد السالم",
  "Orchid",
  "Alder",
  "Juniper",
  "Aspen",
  "Fern",
  "Elm",
  "Jo",
];

export function rosterSample(mode: string): AgentRecord[] {
  const records: readonly AgentRecord[] = sampleRoster;
  if (mode === "no-agents" || mode === "empty-account") return [];
  if (mode === "first-agent") return [moss];
  if (mode === "roster-threshold" || mode === "no-match")
    return [
      ...records,
      { ...briar, id: "wren", name: "Wren" },
      { ...briar, id: "fern", name: "Fern" },
    ].slice(0, 6);
  if (mode === "disconnected")
    return records.filter(({ id }) => id !== briar.id);
  if (mode === "viewer" || mode === "viewer-detail") {
    return records.map((record) => ({
      ...record,
      connection: "read-only",
      task: undefined,
      outcome: undefined,
      activity: undefined,
      request: undefined,
      line: lastRead[record.spaces[0]?.id ?? ""] ?? "",
      spaces: record.spaces.map((space) => ({ ...space, role: "Viewer" })),
    }));
  }
  if (mode === "answered")
    return records.map((record) =>
      record.id === larkRecord.id
        ? {
            ...record,
            status: "Working",
            line: "Answered Lead with what’s new",
          }
        : record,
    );
  if (mode === "reconnect")
    return [
      {
        ...tern,
        status: "Idle",
        statusLabel: undefined,
        connection: "expired",
        signsIn: [],
        line: "Reconnect in Claude Code",
      },
      ...records.filter(({ id }) => id !== tern.id),
    ];
  if (mode === "own-page")
    return records.map((item) =>
      item.id === larkRecord.id
        ? {
            ...item,
            line: "Can the launch note go to every customer?",
            request: {
              ...larkRecord.request,
              kind: "Approval",
              question: "Can the launch note go to every customer?",
              options: undefined,
            },
          }
        : item,
    );
  if (mode === "approval-no-task")
    return records.map((item) =>
      item.id === larkRecord.id
        ? {
            ...item,
            line: "Can the launch note go to every customer?",
            request: {
              ...larkRecord.request,
              kind: "Approval",
              question: "Can the launch note go to every customer?",
              options: undefined,
              target: spaceOnlyTarget(
                englishTranslator,
                crew.id,
                larkRecord.name,
                "Approval",
              ),
            },
          }
        : item,
    );
  if (mode !== "worst-case") return [...records];

  const bases = [moss, cedar, tern, briar] as const;
  return [
    ...records,
    ...Array.from({ length: 40 - records.length }, (_, index): AgentRecord => {
      const base = bases[index % bases.length] ?? moss;
      return {
        ...base,
        id: `agent-${String(index + 10)}`,
        name: names[index] ?? `Agent ${String(index + 10)}`,
        sponsor: index === 1 ? world.worstCase.long.name : undefined,
        spaces: index === 2 ? [] : base.spaces,
        signsIn: base.signsIn.map((item) => ({
          ...item,
          id: `${item.id}-${String(index)}`,
          sharedWith: undefined,
        })),
      };
    }),
  ];
}

export function stopPrompt(record?: AgentRecord) {
  return record?.task
    ? `Finish ${record.task.key}, then stop.`
    : `Finish the work you are on in ${world.org.name}, then stop.`;
}

export function followUpPrompt(record: AgentRecord) {
  return record.task
    ? `Pick up ${record.task.key} in ${record.spaces[0]?.name ?? world.org.name} and say where you left off.`
    : `Follow up on your last task in ${record.spaces[0]?.name ?? world.org.name}.`;
}

export function renamePrompt(record: AgentRecord) {
  return `Join ${world.org.name} under the new name <new name>. Rename the existing agent ${record.name}; keep its record.`;
}

export function agentTask(record: AgentRecord): Task | undefined {
  const task = record.task;
  if (!task) return;
  const request =
    record.request?.target.spaceId === task.spaceId
      ? record.request
      : undefined;
  const waiting = record.status === "Waiting on you" && request;
  const status = waiting
    ? "waiting"
    : record.status === "Quiet"
      ? "quiet"
      : record.status === "Idle"
        ? "done"
        : "working";
  return {
    id: task.key,
    spaceId: task.spaceId,
    key: task.key,
    title: task.title,
    href: routePath("task", {
      namespace: "rowanfield",
      space: task.spaceId,
      key: task.key,
    }),
    agent: record.name,
    sponsor: record.sponsor ?? world.me.name,
    reason: record.line,
    group: status === "quiet" ? "failed" : status,
    status,
    age: waiting
      ? waiting.age
      : status === "quiet"
        ? record.statusLabel?.match(/^Quiet for (.+)$/u)?.[1]
        : undefined,
    minutes: waiting ? waiting.minutes : undefined,
    waiter: waiting ? (record.sponsor ?? world.me.name) : undefined,
    requests: waiting
      ? [
          {
            taskId: task.key,
            spaceId: task.spaceId,
            id: request.id,
            title: request.question,
            kind: "answer",
            who: record.name,
            verb: "asks",
            age: request.age,
            short: request.question,
            act: "Answer",
            options: request.options?.slice(),
            answerer: record.sponsor ?? world.me.name,
            meanwhile: request.meanwhile,
          },
        ]
      : undefined,
  };
}

export function activeWork(records: readonly AgentRecord[], spaceId?: string) {
  const active = records.filter(
    ({ status, task }) =>
      (!spaceId || task?.spaceId === spaceId) &&
      [
        "Waiting on you",
        "Waiting on another person",
        "Working",
        "Quiet",
      ].includes(status),
  );
  const includesMoss = active.some(({ id }) => id === moss.id);
  const goalRecords = includesMoss ? [launchLinksGoal] : [];
  const plannedRecords = includesMoss ? [plannedLaunchTask] : [];
  const requests = records.filter(
    ({ status, request }) =>
      status === "Waiting on you" &&
      request &&
      (!spaceId || request.target.spaceId === spaceId),
  ).length;
  return {
    goals: goalRecords.map(({ label }) => label),
    goalRecords,
    working: active.flatMap(({ task }) => (task ? [task.key] : [])),
    planned: plannedRecords.map(({ label }) => label),
    plannedRecords,
    requests: (includesMoss ? 2 : 0) + requests,
  };
}

export const stressNames = [
  "Field Operations, International Dispatch and Customer Enablement",
  "Координация выездных бригад и международной поддержки клиентов",
  "Kundendienstvereinbarungsdokumentationsfreigabe",
  "إطلاق خدمة الجدولة وإدارة عمليات الدعم الميداني للعملاء",
] as const;

export const stressAgents: readonly HomeAgent[] = [
  {
    ...lark,
    id: "agent-long-waiting",
    name: stressNames[1],
    state: "Waiting",
    requestId: "R-31",
  },
  { ...lark, name: stressNames[0], state: "Quiet" },
  ...Array.from({ length: 38 }, (_, index): HomeAgent => ({
    ...lark,
    id: `agent-${String(index + 1)}`,
    name: stressNames[index % stressNames.length] ?? stressNames[0],
    state: index % 3 ? "Working" : "Idle",
  })),
];
