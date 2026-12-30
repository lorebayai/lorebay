import { world } from "@lorebay/ui/story-data";
import { sampleNavigation } from "./frame";
import { routePath } from "../routes";
import { withStoryPins } from "./story-pin-controls";
import {
  AgentView,
  type AgentViewProps,
  type AgentViewRecord,
} from "../views/agents/agent-view/agent-view";
import type { DisconnectSubject } from "../views/agents/disconnect/disconnect-dialog";
import type { AgentRecord, AgentSignIn } from "../views/agents/my-agents/model";
import { SampleAppFrame } from "./frame-search";
import { Breadcrumb } from "@lorebay/ui/breadcrumb";
import { Button } from "@lorebay/ui/button";
import { AgentPromptCopy } from "../views/agents/join-prompt/join-view";
import { Field, FieldLabel } from "@lorebay/ui/field";
import { Tile } from "@lorebay/ui/tile";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectList,
  SelectTrigger,
  SelectValue,
} from "@lorebay/ui/select";
import { ChevronRight, LifeBuoy, MessagesSquare, Tag } from "lucide-react";
import { useContext, useEffect, useState, type ReactNode } from "react";
import { FrameWebBase } from "../shell/app-frame";
import {
  allowedRouteHref,
  basedRouteHref,
  relayedDecisionsHref,
} from "../shell/route-navigation";
import {
  intersectSampleRouteScope,
  sampleRouteAddress,
  SampleRouteScope,
} from "./sample-destination";
import { sharedFrame } from "./frame";

import { initialMemberState } from "./space-access";
import { listGoalFixtures } from "./space-goals";
import { endSpaceWork } from "./space-story-effects";
import {
  roomTaskRecords,
  currentSpaceFrame,
  spaceWaitingRequests,
  projectAgentRequest,
  projectSpaceTask,
  heldSpaceRequest,
  SpaceStoryDestination,
  SpaceStoryLinks,
  savedSpaceRequest,
  spaceRequestAuthority,
  writeSpaceAnswer,
  useRoutedSpaceFrame,
  useSpaceStoryNavigation,
  useSpaceStoryReader,
  useSpaceStorySession,
} from "./space-story-route";

import { pendingTaskRequests, type TaskAuthority } from "./space-tasks";
import {
  agentTask,
  followUpPrompt,
  joinTargets,
  pluginRequest,
  renamePrompt,
  rosterSample,
  stopPrompt,
} from "./people";
import { addressState } from "./spaces-shared";

type SignIn = AgentSignIn & {
  first?: string;
  expiry?: string;
  unattended?: string;
  version?: string;
};
export type AgentStoryRecord = Omit<AgentRecord, "signsIn"> & {
  signsIn: readonly SignIn[];
  disconnectedAt?: string;
};
type Flow =
  | {
      kind:
        | "agent"
        | "add-space"
        | "fresh"
        | "run-code"
        | "run-space"
        | "answer"
        | "vendor";
    }
  | { kind: "tool" | "remove" | "disconnect-tool"; item: string }
  | { kind: "copy"; title: string; prompt: string; opensInTool: boolean };

function toolPromptLink(
  harness: AgentRecord["harness"],
  prompt: string,
  phone: boolean,
) {
  const query = `q=${encodeURIComponent(prompt)}`;
  if (harness === "claude-code")
    return {
      label: "Open in Claude Code",
      href: `https://claude.ai/code/new?${query}`,
    };
  if (harness === "claude-app" && !phone)
    return {
      label: "Open in Claude",
      href: `claude://claude.ai/new?${query}`,
    };
}

const states: Readonly<Record<string, string>> = {
  failed: "moss",
  blocked: "cedar",
  quiet: "tern",
  "held-by-policy": "cedar",
  "no-tasks": "briar",
  unattended: "moss",
  "unattended-listed": "moss",
  "unused-sign-in": "moss",
  "as-page": "moss",
  panel: "moss",
  "add-space": "moss",
  "plugin-suggested": "moss",
  disconnect: "moss",
  "remove-space": "moss",
  "disconnect-tool": "moss",
  "disconnect-shared": "moss",
  disconnected: "moss",
  "phone-working": "moss",
  "phone-disconnect": "moss",
  "not-sponsor": "moss",
  "worst-case": "moss",
};
const flows: Readonly<Record<string, Flow>> = {
  unattended: { kind: "fresh" },
  "add-space": { kind: "add-space" },
  disconnect: { kind: "agent" },
  "phone-disconnect": { kind: "agent" },
  "remove-space": { kind: "remove", item: "crew" },
  "disconnect-tool": { kind: "disconnect-tool", item: "claude-old" },
  "disconnect-shared": { kind: "disconnect-tool", item: "claude-current" },
};
const namespace = "Rowanfield";

type LinkedAgents = {
  ids: ReadonlySet<string>;
  updateRecords: (
    update: (
      records: readonly AgentStoryRecord[],
    ) => readonly AgentStoryRecord[],
  ) => void;
  writable: boolean;
};

function AgentViewScenario({
  state = "default",
  phone = false,

  addressedAgent,
  linked,
  agentViewLines,
}: {
  state?: string;
  phone?: boolean;

  addressedAgent?: string;
  linked?: LinkedAgents;
  agentViewLines?: ReactNode;
}) {
  return (
    <AgentStory
      state={state}
      phone={phone}
      addressedAgent={addressedAgent}
      linked={linked}
      agentViewLines={agentViewLines}
    />
  );
}

function AgentStory({
  state,
  phone,
  addressedAgent,
  linked,
  agentViewLines,
}: {
  state: string;
  phone: boolean;
  addressedAgent?: string;
  linked?: LinkedAgents;
  agentViewLines?: ReactNode;
}) {
  const linkSession = useSpaceStorySession();
  const routedFrame = useRoutedSpaceFrame();
  const webBase = useContext(FrameWebBase);
  const routeScope = intersectSampleRouteScope(
    useContext(SampleRouteScope),
    routedFrame,
  );
  const [seedRecords] = useState<readonly AgentStoryRecord[]>(() =>
    rosterSample(
      state === "failed" || state === "blocked"
        ? "failed-and-blocked"
        : "default",
    ).map((item) => {
      if (item.id !== "moss")
        return { ...item, sponsor: item.sponsor ?? "Elena Ortiz" };
      const signsIn: SignIn[] = item.signsIn.map((tool) => ({
        ...tool,
        first: tool.id === "claude-current" ? "Nov 11" : "Nov 24",
        version: tool.id === "claude-current" ? "2.0.52" : "2.0.48",
        ...(state === "unused-sign-in" && tool.id === "claude-old"
          ? { used: "45 days ago", expiry: "Jan 9" }
          : {}),
      }));
      if (state === "unattended-listed")
        signsIn.push({
          id: "overnight",
          tool: "Claude Code",
          used: "today",
          unattended: "Ops & support",
          personalContext: false,
        });
      if (state === "disconnected") {
        return {
          ...item,
          sponsor: "Elena Ortiz",
          spaces: [],
          signsIn: [],
          task: undefined,
          request: undefined,
          status: "Idle",
          line: "No current work",
          disconnectedAt: "Nov 25",
          disconnectedTools: signsIn
            .filter(({ sharedWith }) => !sharedWith?.length)
            .map((tool) => ({ ...tool, disconnected: "Nov 25" })),
        };
      }
      return {
        ...item,
        sponsor: "Elena Ortiz",
        name:
          state === "worst-case"
            ? "Alexandria-Cassandra Montemayor-Worthington"
            : item.name,
        signsIn,
      };
    }),
  );
  const inventory = linkSession.agents ?? seedRecords;
  const visibleRecords = linked
    ? inventory.filter(({ id }) => linked.ids.has(id))
    : inventory;
  const records = visibleRecords.map((record) => {
    const space = linkSession.settings;
    if (!space) {
      return state === "held-by-policy" && record.id === "cedar"
        ? {
            ...record,
            spaces: record.spaces.map((room) =>
              room.id === "ops" ? { ...room, role: "Viewer" } : room,
            ),
          }
        : record;
    }
    const connected =
      !space.archived &&
      !space.deleted &&
      space.connected.includes(record.name);
    const spaces = record.spaces.flatMap((room) =>
      room.id !== "crew"
        ? [room]
        : connected
          ? [
              {
                ...room,
                name: space.name,
                href: routePath("space", {
                  namespace: "rowanfield",
                  space: space.slug,
                }),
                role: space.agentRole,
              },
            ]
          : [],
    );
    const losesTask = !connected && record.task?.spaceId === "crew";
    const losesRequest =
      !connected && record.request?.target.spaceId === "crew";
    return {
      ...record,
      spaces,
      task: losesTask ? undefined : record.task,
      request: losesRequest ? undefined : record.request,
      status: losesTask ? ("Idle" as const) : record.status,
      line: losesTask ? "No current work" : record.line,
    };
  });
  function setRecords(
    update: (prior: readonly AgentStoryRecord[]) => readonly AgentStoryRecord[],
  ) {
    if (linked) linked.updateRecords(update);
    else linkSession.setAgents((current) => update(current ?? seedRecords));
  }
  const [selection, setSelection] = useState<string>();
  const [rosterQuery, setRosterQuery] = useState("");
  const [flow, setFlow] = useState<Flow | undefined>(flows[state]);
  const [choice, setChoice] = useState("research");
  const [authCode, setAuthCode] = useState<string>();
  const [receipt, setReceipt] = useState("");
  const [recovered, setRecovered] = useState(false);
  const [shortcuts, setShortcuts] = useState(true);
  const [phoneFooter, setPhoneFooter] = useState<HTMLDivElement | null>(null);
  const [destination, setDestination] = useSpaceStoryNavigation();
  const panel =
    selection !== undefined || state === "panel" || state === "list";
  const initial =
    addressedAgent ?? states[state] ?? (state === "list" ? undefined : "lark");
  const recordId = addressedAgent ?? selection ?? initial;
  const record = records.find(({ id }) => id === recordId);
  const offline = state === "offline" && !recovered;
  const inheritedReader = useSpaceStoryReader();
  const held = state === "read-only" || inheritedReader?.namespaceHeld;
  const workSpaceId = record?.task?.spaceId ?? record?.request?.target.spaceId;
  const viewerSpaces =
    record?.spaces.filter(({ role }) => role === "Viewer") ?? [];
  const policySpace =
    viewerSpaces.find(({ id }) => id === workSpaceId) ?? viewerSpaces[0];
  const policyName = policySpace?.name;
  const policy = Boolean(
    policySpace && (!workSpaceId || policySpace.id === workSpaceId),
  );
  const viewer =
    inheritedReader?.access.role === "Viewer" || state === "viewer";
  const canChange =
    !offline &&
    !held &&
    !viewer &&
    (linked?.writable ?? inheritedReader?.writable ?? true);
  const mayCopy = !offline && !viewer;
  const request = record?.request;
  const authority =
    request &&
    spaceRequestAuthority(linkSession, request, state, inheritedReader);
  const presentReader = inheritedReader?.viewer.name ?? "Elena Ortiz";
  const recipient = authority?.assigned ?? presentReader;
  const waitingOnAnother = recipient !== presentReader || viewer;
  const waitingLabel = waitingOnAnother
    ? `Waiting on ${recipient}`
    : "Waiting on you";
  const outcome = request && savedSpaceRequest(linkSession, request);
  const mayAnswer =
    canChange &&
    !policy &&
    record?.connection === "live" &&
    authority?.canAct &&
    !outcome;
  const heldPick =
    request &&
    authority &&
    heldSpaceRequest(linkSession, request, authority.access);
  const liveRoster = records.map((item) =>
    projectAgentRequest(linkSession, item, state, inheritedReader),
  );
  const displayedStatus = liveRoster.find(({ id }) => id === recordId)?.status;

  useEffect(() => {
    const pop = () => {
      setFlow(undefined);
    };
    window.addEventListener("popstate", pop);
    return () => {
      window.removeEventListener("popstate", pop);
    };
  }, []);

  function select(id: string) {
    if (linked)
      setDestination(
        id ? routePath("agent", { name: id }) : routePath("my_agents"),
      );
    else setSelection(id);
    setFlow(undefined);
    setReceipt("");
  }
  const close = () => {
    setFlow(undefined);
  };
  const prepareCopy =
    (label: string, prompt: string, opensInTool = true) =>
    () => {
      setFlow({ kind: "copy", title: label, prompt, opensInTool });
    };
  function openJoin() {
    setChoice(
      joinTargets(record?.name).find(
        ({ id }) => !record?.spaces.some((space) => space.id === id),
      )?.id ?? "crew",
    );
    setFlow({ kind: "add-space" });
  }
  function issueCode() {
    const code = Array.from(
      crypto.getRandomValues(new Uint8Array(6)),
      (value) => String(value % 10),
    ).join("");
    setAuthCode(code);
    setFlow({ kind: "run-code" });
  }
  function toolProjection(tool: SignIn) {
    const joined = tool.first ?? record?.usage?.joined;
    return [
      tool.unattended && `In ${tool.unattended}`,
      `Used ${tool.used}`,
      joined && `Connected ${joined}`,
      tool.expiry && `Disconnects ${tool.expiry}`,
    ]
      .filter(Boolean)
      .join(" · ");
  }
  function otherCarriers(tool: SignIn, record: AgentStoryRecord) {
    return records.filter(
      (other) =>
        other.id !== record.id &&
        other.signsIn.some(({ id }) => id === tool.id),
    );
  }
  function mayEndTool(tool: SignIn, item: AgentStoryRecord) {
    return item.signsIn.length > 1 || otherCarriers(tool, item).length > 0;
  }
  function confirmation(): AgentViewProps["disconnect"] {
    if (!record || !canChange || !flow) return;
    const room =
      flow.kind === "remove"
        ? record.spaces.find(({ id }) => id === flow.item)
        : undefined;
    const tool =
      flow.kind === "disconnect-tool"
        ? record.signsIn.find(({ id }) => id === flow.item)
        : undefined;
    if (tool && !mayEndTool(tool, record)) return;
    const involved = tool
      ? records.filter((item) => item.signsIn.some(({ id }) => id === tool.id))
      : [record];
    const affected = tool
      ? involved.filter(({ signsIn }) => signsIn.length === 1)
      : involved;
    const affectedNames = new Set(affected.map(({ name }) => name));
    const spaces = room
      ? [room.id]
      : [
          ...new Set(
            affected.flatMap((item) => item.spaces.map(({ id }) => id)),
          ),
        ];
    const currentTasks = affected.flatMap((item) => {
      const task = agentTask(item);
      return task && item.task && spaces.includes(item.task.spaceId)
        ? [task]
        : [];
    });
    const authority: TaskAuthority = {
      name: inheritedReader?.viewer.name ?? sharedFrame.viewer.name,
      role: inheritedReader?.access.role ?? "Owner",
      writable: canChange,
    };
    const spaceTasks = spaces.flatMap((id) =>
      roomTaskRecords(linkSession, id, authority).filter((task) =>
        affectedNames.has(task.agent),
      ),
    );
    const tasks = [
      ...new Map(
        [...currentTasks, ...spaceTasks].map(
          (task) =>
            [task.key, projectSpaceTask(linkSession, task, authority)] as const,
        ),
      ).values(),
    ];
    const goals = spaces.flatMap((id) =>
      listGoalFixtures("default", true, id).filter(
        (goal) =>
          !goal.finished && goal.agent && affectedNames.has(goal.agent.name),
      ),
    );
    const otherRequests = spaces.includes("crew")
      ? spaceWaitingRequests(linkSession).filter(
          (request) =>
            affectedNames.has(request.asker) &&
            !tasks.some(
              (task) =>
                task.href === request.target.href &&
                pendingTaskRequests(task).some(
                  ({ id }) =>
                    id === request.id ||
                    (task.group === "review" && request.kind === "Review"),
                ),
            ) &&
            !goals.some(
              (goal) =>
                goal.href === request.target.href &&
                goal.request?.id === request.id,
            ),
        )
      : [];
    const work = {
      working: tasks
        .filter(
          ({ status, group }) =>
            status === "working" || status === "quiet" || group === "waiting",
        )
        .map(({ key }) => key),
      goals: goals.map(({ title }) => title),
      goalRecords: goals.map(({ href, key, title }) => ({
        id: href,
        label: `${key} ${title}`,
      })),
      planned: tasks
        .filter(({ status, agent }) => status === "planned" && !!agent)
        .map(({ key }) => key),
      plannedRecords: tasks
        .filter(
          ({ status, agent, href }) =>
            status === "planned" && !!agent && !!href,
        )
        .map(({ key, href }) => ({ id: href ?? key, label: key })),
      requests:
        tasks.flatMap(pendingTaskRequests).length +
        goals.filter(({ request }) => !!request).length +
        otherRequests.length,
    };
    let subject: DisconnectSubject;
    if (tool) {
      subject = {
        kind: involved.length > 1 ? "shared" : "sign-in",
        namespaceId: world.org.slug,
        signInId: tool.id,
        namespace,
        tool: tool.tool,
        agents: involved.map(({ id, name, signsIn, harness, tone }) => ({
          id,
          name,
          harness,
          tone,
          keepsWorking: signsIn.some((entry) => entry.id !== tool.id),
        })),
        work,
      };
    } else if (room) {
      subject = {
        kind: "space",
        namespaceId: world.org.slug,
        agentId: record.id,
        spaceId: room.id,
        namespace,
        name: record.name,
        space: room.name,
        stopPrompt: stopPrompt(record),
        work,
        remaining: ["Other spaces and sign-ins stay connected."],
      };
    } else if (flow.kind === "agent") {
      subject = {
        kind: "agent",
        namespaceId: world.org.slug,
        agentId: record.id,
        namespace,
        name: record.name,
        stopPrompt: stopPrompt(record),
        work,
        remaining: record.signsIn.flatMap((signIn) =>
          otherCarriers(signIn, record).map(
            ({ name }) => `${name} keeps the shared sign-in.`,
          ),
        ),
      };
    } else return;
    function confirm() {
      if (!record) return;
      if (affected.length) {
        const writer = inheritedReader?.viewer.name ?? sharedFrame.viewer.name;
        const at = Date.now();
        for (const id of spaces) {
          const session =
            id === "partner-launch"
              ? linkSession.partnerMembers
              : id === "ops"
                ? linkSession.opsMembers
                : id === "research"
                  ? linkSession.researchMembers
                  : linkSession.members;
          const ending = new Set(
            affected
              .filter((item) => item.spaces.some((space) => space.id === id))
              .map((item) => item.id),
          );
          session.update((previous) => {
            const state =
              previous ?? initialMemberState("default", undefined, id);
            const updated = endSpaceWork(
              state,
              tasks.filter((task) =>
                task.href?.startsWith(
                  routePath("space", { namespace: "rowanfield", space: id }) +
                    "/",
                ),
              ),
              goals.filter((goal) =>
                goal.href.startsWith(
                  routePath("space", { namespace: "rowanfield", space: id }) +
                    "/",
                ),
              ),
              "disconnected by " + writer,
              at,
              "departure",
              otherRequests.filter(({ target }) => target.spaceId === id),
            );
            return {
              ...updated,
              rows: updated.rows.map((row) => ({
                ...row,
                agents: row.agents.filter((agent) => !ending.has(agent.id)),
              })),
            };
          });
        }
      }
      setRecords((current) =>
        current.map((item) => {
          if (tool) {
            const ended = item.signsIn.find(({ id }) => id === tool.id);
            if (!ended) return item;
            const signsIn = item.signsIn.filter(({ id }) => id !== tool.id);
            return {
              ...item,
              signsIn,
              connection: signsIn.length ? item.connection : "expired",
              ...(!signsIn.length && {
                spaces: [],
                task: undefined,
                request: undefined,
                status: "Idle" as const,
                line: "No current work",
                disconnectedAt: "just now",
              }),
              disconnectedTools: [
                ...(item.disconnectedTools ?? []),
                { ...ended, disconnected: "just now" },
              ],
            };
          }
          if (item.id !== record.id) return item;
          if (room) {
            const losesTask = item.task?.spaceId === room.id;
            return {
              ...item,
              spaces: item.spaces.filter(({ id }) => id !== room.id),
              task: losesTask ? undefined : item.task,
              request:
                item.request?.target.spaceId === room.id
                  ? undefined
                  : item.request,
              status: losesTask ? "Idle" : item.status,
              line: losesTask ? "No current work" : item.line,
            };
          }
          return {
            ...item,
            spaces: [],
            signsIn: [],
            task: undefined,
            request: undefined,
            status: "Idle",
            line: "No current work",
            disconnectedAt: "just now",
            disconnectedTools: [
              ...(item.disconnectedTools ?? []),
              ...item.signsIn
                .filter((signIn) => !otherCarriers(signIn, item).length)
                .map((entry) => ({ ...entry, disconnected: "just now" })),
            ],
          };
        }),
      );
      setReceipt(
        tool
          ? `${tool.tool} disconnected · by you, just now.`
          : room
            ? `${record.name} removed from ${room.name} · by you, just now.`
            : `${record.name} disconnected · by you, just now. One email sent to ${record.sponsor ?? ""}.`,
      );
      close();
    }
    return { subject, onClose: close, onConfirm: confirm };
  }

  function modal(): AgentViewProps["modal"] {
    if (!record || !flow) return;
    const launch = (prompt: string) => {
      const link = toolPromptLink(record.harness, prompt, phone);
      return (
        link && (
          <Button trailingIcon={ChevronRight} render={<a href={link.href} />}>
            {link.label}
          </Button>
        )
      );
    };
    if (flow.kind === "copy")
      return {
        title: flow.title,
        body: (
          <>
            <p>{flow.prompt}</p>
            {!flow.opensInTool && (
              <p>Stopping happens in {record.name}’s own chat.</p>
            )}
          </>
        ),
        actions: (
          <>
            <AgentPromptCopy
              text={flow.prompt}
              label={flow.title}
              variant="primary"
            />
            {flow.opensInTool && launch(flow.prompt)}
          </>
        ),
        onClose: close,
      };
    if (flow.kind === "add-space") {
      const targets = joinTargets(record.name).filter(
        ({ id }) => !record.spaces.some((space) => space.id === id),
      );
      const target = targets.find(({ id }) => id === choice);
      return {
        title: "Copy the join prompt",
        body: (
          <>
            <Field>
              <FieldLabel htmlFor="agent-join-space">Space</FieldLabel>
              <Select
                value={choice}
                onValueChange={(value) => {
                  setChoice(value ?? "");
                }}
              >
                <SelectTrigger id="agent-join-space">
                  <SelectValue />
                </SelectTrigger>
                <SelectContent>
                  <SelectList>
                    {targets.map(({ id, name }) => (
                      <SelectItem key={id} value={id}>
                        {name}
                      </SelectItem>
                    ))}
                  </SelectList>
                </SelectContent>
              </Select>
            </Field>
            <p>Prompt</p>
            <p>{target?.prompt}</p>
            <p>Paste it into {record.name}’s chat.</p>
          </>
        ),
        actions: (
          <>
            {target && (
              <>
                <AgentPromptCopy
                  size="page-action"
                  variant="primary"
                  text={target.prompt}
                  label="Copy the join prompt"
                />
                {launch(target.prompt)}
              </>
            )}
          </>
        ),
        onClose: close,
      };
    }
    if (flow.kind === "fresh")
      return {
        title: "Sign in again",
        description: `Add an unattended run for ${record.name} in Rowanfield.`,
        body: <p>{presentReader}</p>,
        onClose: close,
        actions: (
          <>
            <Button onClick={close}>Cancel</Button>
            <Button
              variant="primary"
              onClick={() => {
                setChoice(record.spaces[0]?.id ?? "crew");
                if (record.spaces.length > 1) setFlow({ kind: "run-space" });
                else issueCode();
              }}
            >
              Continue as {presentReader}
            </Button>
          </>
        ),
      };
    if (flow.kind === "run-space")
      return {
        title: "Choose a space",
        body: (
          <Select
            aria-label="Space"
            value={choice}
            onValueChange={(value) => {
              setChoice(value ?? "");
            }}
          >
            <SelectTrigger>
              <SelectValue />
            </SelectTrigger>
            <SelectContent>
              <SelectList>
                {record.spaces.map(({ id, name }) => (
                  <SelectItem key={id} value={id}>
                    {name}
                  </SelectItem>
                ))}
              </SelectList>
            </SelectContent>
          </Select>
        ),
        actions: (
          <Button variant="primary" onClick={issueCode}>
            Show one-time code
          </Button>
        ),
        onClose: close,
      };
    if (flow.kind === "run-code")
      return {
        title: "One-time code",
        description: record.spaces.find(({ id }) => id === choice)?.name,
        body: <p>{authCode}</p>,
        actions: (
          <>
            {authCode && (
              <AgentPromptCopy
                label="Copy code"
                text={authCode}
                variant="primary"
              />
            )}
            <Button
              onClick={() => {
                setAuthCode(undefined);
                close();
              }}
            >
              Revoke code
            </Button>
          </>
        ),
        onClose: close,
      };
    if (flow.kind === "vendor")
      return {
        title: record.vendor,
        body: (
          <p>
            {record.usage?.verified
              ? "Verified"
              : "Declared by the tool, not verified"}
          </p>
        ),
        onClose: close,
      };
    if (flow.kind === "tool") {
      const signIn = record.signsIn.find(({ id }) => id === flow.item);
      if (!signIn) return;
      const mayEnd = mayEndTool(signIn, record);
      return {
        title: signIn.tool,
        body: (
          <>
            <p>{toolProjection(signIn)}</p>
            {signIn.first && <p>First used {signIn.first}</p>}
            {signIn.version && <p>Version {signIn.version}</p>}
            {otherCarriers(signIn, record).length ? (
              <p>
                Shared with{" "}
                {otherCarriers(signIn, record)
                  .map(({ name }) => name)
                  .join(", ")}
              </p>
            ) : null}
          </>
        ),
        actions: canChange && mayEnd && (
          <Button
            onClick={() => {
              setFlow({ kind: "disconnect-tool", item: signIn.id });
            }}
          >
            Disconnect this tool…
          </Button>
        ),
        onClose: close,
      };
    }
  }

  const followUp =
    mayCopy && record?.status === "Quiet" ? followUpPrompt(record) : undefined;
  const workPrompt = followUp;
  const viewRecord: AgentViewRecord | undefined = record && {
    identity: {
      ...record,
      status: displayedStatus ?? record.status,
      line: state === "no-tasks" ? "No tasks yet" : record.line,
    },
    sponsor: record.sponsor
      ? { name: record.sponsor, initial: record.sponsor[0] ?? "" }
      : undefined,
    workWord: record.disconnectedAt
      ? "Disconnected"
      : policy
        ? "Reads only"
        : outcome
          ? (displayedStatus ?? record.status)
          : request && waitingOnAnother
            ? waitingLabel
            : record.status,
    workAge:
      record.disconnectedAt ??
      (request
        ? request.age
        : record.id === "moss"
          ? "18 min"
          : record.id === "tern"
            ? "6 h"
            : record.id === "cedar" && !policy
              ? "Nov 20"
              : undefined),
    writes: record.activity
      ? `${String(record.activity.points.reduce((sum, point) => sum + point.value, 0))} writes today`
      : undefined,
    blocked: policyName
      ? {
          title: `Viewer in ${policyName} · set by ${policyName}`,
          detail: `${record.name} can read in this space. A lead can change its role.`,
        }
      : undefined,
    disconnected: !!record.disconnectedAt,
    disconnectedNote: record.disconnectedAt ? "Disconnected by you" : undefined,
    onVendor: () => {
      setFlow({ kind: "vendor" });
    },
    spaceCount: String(record.spaces.length),
    spaces: record.spaces.map((space) => ({
      ...space,
      mark: (
        <Tile
          size="sm"
          icon={
            space.id === "ops"
              ? LifeBuoy
              : space.id === "research"
                ? MessagesSquare
                : Tag
          }
          tone={
            space.id === "ops"
              ? "tint-3"
              : space.id === "research"
                ? "tint-2"
                : "tint-1"
          }
        />
      ),
      ...(canChange && {
        onRemove: () => {
          setFlow({ kind: "remove", item: space.id });
        },
      }),
    })),
    signInCount: String(record.signsIn.length),
    signIns: record.signsIn.map((tool) => ({
      id: tool.id,
      name: tool.unattended ? "Unattended run" : tool.tool,
      summary: otherCarriers(tool, record).length
        ? `Shared with ${otherCarriers(tool, record)
            .map(({ name }) => name)
            .join(", ")}`
        : "Connected",
      detail: toolProjection(tool),
      personalContext:
        state === "not-sponsor" ? undefined : tool.personalContext,
      ...(state === "plugin-suggested" &&
        tool.id === "claude-current" && { pluginRequest }),
      onOpen: () => {
        setFlow({ kind: "tool", item: tool.id });
      },
    })),
    signInHistory: record.disconnectedTools?.map((tool) => ({
      id: tool.id,
      name: tool.tool,
      detail: `Disconnected ${tool.disconnected}`,
    })),
    prompts: mayCopy
      ? [
          {
            label: "Copy a rename prompt",
            onOpen: prepareCopy("Copy a rename prompt", renamePrompt(record)),
          },
          {
            label: "Copy a follow-up prompt",
            onOpen: prepareCopy(
              "Copy a follow-up prompt",
              followUpPrompt(record),
            ),
          },
          ...(canChange
            ? [{ label: "Copy a space’s prompt", onOpen: openJoin }]
            : []),
        ]
      : undefined,
    options:
      canChange && !record.disconnectedAt
        ? [
            {
              label: "How to stop",
              onOpen: prepareCopy(
                "Copy a stop prompt",
                stopPrompt(record),
                false,
              ),
            },
            {
              label: `Disconnect ${record.name}…`,
              onOpen: () => {
                setFlow({ kind: "agent" });
              },
            },
          ]
        : undefined,
    onDisconnect:
      canChange && !record.disconnectedAt
        ? () => {
            setFlow({ kind: "agent" });
          }
        : undefined,
    followUpPrompt: followUp,
    workPromptLink: workPrompt
      ? toolPromptLink(record.harness, workPrompt, phone)
      : undefined,
    onAddSpace:
      canChange && !policy && !record.disconnectedAt ? openJoin : undefined,
    onReturn: canChange && record.disconnectedAt ? openJoin : undefined,
    onStop:
      mayCopy && !record.disconnectedAt
        ? prepareCopy("Copy a stop prompt", stopPrompt(record), false)
        : undefined,
    unattended:
      canChange && record.harness === "claude-code" && !record.disconnectedAt
        ? () => {
            setFlow({ kind: "fresh" });
          }
        : undefined,
    waiting: request
      ? {
          label: waitingLabel,
          decide: mayAnswer
            ? (verb, answer, _pointer, details) => {
                if (!heldPick)
                  writeSpaceAnswer(
                    linkSession,
                    request,
                    state,
                    inheritedReader,
                    { verb, answer },
                    details,
                  );
              }
            : undefined,
          outcome: outcome ?? heldPick?.outcome,
          onUndo:
            mayAnswer && heldPick
              ? () => {
                  writeSpaceAnswer(
                    linkSession,
                    request,
                    state,
                    inheritedReader,
                  );
                }
              : undefined,
          open: flow?.kind === "answer",
          onOpenChange: (open) => {
            setFlow(open ? { kind: "answer" } : undefined);
          },
        }
      : undefined,
  };

  const frame = {
    ...sharedFrame,
    ...currentSpaceFrame(linkSession, sharedFrame, undefined, presentReader),
    ...routedFrame,
    ...routeScope,
    viewer: inheritedReader?.viewer ?? sharedFrame.viewer,
  };
  const navigation = sampleNavigation(
    frame,
    (href) => {
      const target = sampleRouteAddress(webBase, href, routeScope);
      if (target) setDestination(target.href);
    },
    canChange,
  );
  const agentsHref = allowedRouteHref(
    webBase,
    navigation,
    basedRouteHref(webBase, "my_agents"),
    "my_agents",
    { selectNamespace: true },
  );

  if (destination)
    return (
      <SpaceStoryDestination
        readerState={state}
        session={linkSession}
        href={destination}
        phone={phone}

        onBack={() => {
          setDestination(undefined);
        }}
        navigate={setDestination}
        readOnly={held || viewer}
      />
    );
  return (
    <SpaceStoryLinks navigate={setDestination}>
      <SampleAppFrame
        origin={{ session: linkSession, phone }}
        {...frame}

        area="agents"
        breadcrumb={
          panel || state === "loading" ? undefined : sharedFrame.breadcrumb
        }
        section={undefined}
        spaceId={undefined}
        title={
          !panel && record && addressState(state) === "ready" ? (
            <Breadcrumb
              label="You are here"
              ancestors={
                agentsHref ? [{ label: "My agents", href: agentsHref }] : []
              }
              current={record.name}
            />
          ) : undefined
        }

        scrollPhoneWorkspace={
          phone && !panel && !!record && addressState(state) === "ready"
        }
        phoneWorkspaceFooter={
          phone && !panel && record && addressState(state) === "ready" ? (
            <div ref={setPhoneFooter} />
          ) : undefined
        }
        spacePageLayout={false}
        singleKeyShortcuts={shortcuts}
        onSingleKeyShortcutsChange={setShortcuts}
        onSearchSelect={(item) => {
          if (linked && item.id.startsWith("/")) setDestination(item.id);
          else select(item.id);
        }}
        onNavigate={setDestination}
        onSignOut={() => {
          select("");
        }}
      >
        <AgentView
          navigation={navigation}
          released={navigation.released}
          phone={phone}
          phoneFooter={phoneFooter}

          state={recordId && !record ? "unknown" : addressState(state)}
          record={
            viewRecord
              ? {
                  ...viewRecord,
                  relayedHref:
                    state !== "not-sponsor" && state !== "viewer"
                      ? relayedDecisionsHref(
                          webBase,
                          navigation,
                          viewRecord.identity.id,
                        )
                      : undefined,
                }
              : undefined
          }
          roster={
            panel
              ? {
                  label: `${String(records.length)} agents`,
                  entries: liveRoster,
                  query: rosterQuery,
                  onQueryChange: setRosterQuery,
                  onSelect: select,
                  onClose: () => {
                    select("");
                  },
                }
              : undefined
          }
          offline={
            offline
              ? () => {
                  setRecovered(true);
                }
              : undefined
          }
          receipt={receipt}
          disconnect={confirmation()}
          modal={modal()}
          agentViewLines={agentViewLines}
        />
      </SampleAppFrame>
    </SpaceStoryLinks>
  );
}

export const AgentViewStory = withStoryPins(AgentViewScenario);
