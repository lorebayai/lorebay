import { routePath } from "../routes";
import {
  createContext,
  useCallback,
  useContext,
  useRef,
  useState,
  useSyncExternalStore,
} from "react";
import { world } from "@lorebay/ui/story-data";
import type { InboxOperation } from "../api/requests";
import type { DecisionDetails } from "../views/spaces/requests/request";
import type { UserMenuTheme } from "@lorebay/ui/user-menu";
import type { PageWidget } from "@lorebay/ui/widget-grid";
import type { HomeLayout } from "../views/home/home-page/model";
import type { Folder } from "../views/spaces/knowledge/library/model";
import type { GoalListGoal } from "../views/spaces/goals/goals-list/goals-list-model";
import type { Outcome } from "../views/spaces/requests/request";
import type { MembersAddress } from "../views/spaces/spaces/members/members-view";
import type { TaskListOrigin } from "./tasks-list-story";
import type { SignedInStoryReader } from "./space-story-route";
import type { AgentStoryRecord } from "./agent-view-story";
import { crewAgentMembers, rosterSample, stressAgents } from "./people";
import {
  defaultPersonalOwnerId,
  fieldNotesSpace,
  firstPersonalSpaceName,
  personalMemberState,
  personalNamespaceId,
  personalSpaceData,
  personalSpaceHolder,
  personalSpaceOwner,
  type PersonalStart,
} from "./personal-space";
import { webinarOwnershipRequest } from "./inbox";
import { defaultOrgId, personalOrgId } from "./goal-findings";
import { initialMemberState, useMemberSession } from "./space-access";
import { useRoomFiles } from "./space-file-session";
import type { SpaceOrder } from "./space-order";
import type { SpaceData } from "./space-settings-story";
import { partnerSpace, useStoryAccount } from "./story-account";
import { useStoryPins } from "./story-pin-controls";

export type StoryOutcome = Outcome & {
  actorId?: string;
  at?: number;
  reason?: string;
  details?: DecisionDetails;
  operation?: InboxOperation;
  optionId?: string;
  requestVersion?: number;
  replacedPick?: boolean;
  confirmation?: {
    revision: number;
    passes: readonly string[];
    goal: GoalListGoal;
  };
};

export type AgentAnswerSubject = {
  namespace: string;
  spaceId: string;
  recordId: string;
  agentId: string;
  requestId: string;
  version: string | number;
  operation: string;
  actorId: string;
};

type AgentAnswer = {
  subject: AgentAnswerSubject;
  outcome: Outcome;
  optionId?: string;
  until?: number;
};

export function agentAnswerKey(subject: AgentAnswerSubject) {
  return [
    subject.namespace,
    subject.spaceId,
    subject.recordId,
    subject.agentId,
    subject.requestId,
    typeof subject.version,
    String(subject.version),
    subject.operation,
    subject.actorId,
  ]
    .map(encodeURIComponent)
    .join("/");
}

function createAgentAnswerStore() {
  let answers: Readonly<Record<string, AgentAnswer>> = {};
  const seeded = new Set<string>();
  const listeners = new Set<() => void>();
  function publish(next: typeof answers) {
    answers = next;
    for (const listener of listeners) listener();
  }
  function acceptAgentAnswer(
    details: Omit<AgentAnswer, "until">,
    hold: boolean,
    seed = false,
  ) {
    const key = agentAnswerKey(details.subject);
    if (answers[key] || (seed && seeded.has(key))) return;
    if (seed) seeded.add(key);
    const answer: AgentAnswer = {
      ...details,
      subject: { ...details.subject },
      outcome: { ...details.outcome },
      until: hold ? Date.now() + 10_000 : undefined,
    };
    publish({ ...answers, [key]: answer });
    if (answer.until === undefined) return;
    window.setTimeout(
      () => {
        if (answers[key] !== answer) return;
        publish({ ...answers, [key]: { ...answer, until: undefined } });
      },
      Math.max(0, answer.until - Date.now()),
    );
  }
  function undoAgentAnswer(answer: AgentAnswer) {
    const key = agentAnswerKey(answer.subject);
    if (
      answer.until === undefined ||
      answer.until <= Date.now() ||
      !answer.optionId ||
      answers[key] !== answer
    )
      return false;
    publish(
      Object.fromEntries(Object.entries(answers).filter(([id]) => id !== key)),
    );
    return true;
  }
  return {
    acceptAgentAnswer,
    undoAgentAnswer,
    read: () => answers,
    subscribe: (listener: () => void) => {
      listeners.add(listener);
      return () => {
        listeners.delete(listener);
      };
    },
  };
}

function useAgentAnswerStore(store: ReturnType<typeof createAgentAnswerStore>) {
  return {
    agentAnswers: useSyncExternalStore(store.subscribe, store.read, store.read),
    acceptAgentAnswer: store.acceptAgentAnswer,
    undoAgentAnswer: store.undoAgentAnswer,
  };
}

const standaloneAgentAnswerStores = {
  regular: createAgentAnswerStore(),
  "answer-held": createAgentAnswerStore(),
  answered: createAgentAnswerStore(),
};

export const StandaloneAgentAnswerWorld = createContext<
  ReturnType<typeof createAgentAnswerStore> | undefined
>(undefined);

export function useStandaloneAgentAnswerWorld() {
  const [world] = useState(createAgentAnswerStore);
  return world;
}

export function useStandaloneAgentAnswers(mode: string) {
  const example =
    mode === "answer-held" || mode === "answered" ? mode : "regular";
  const world = useContext(StandaloneAgentAnswerWorld);
  return useAgentAnswerStore(world ?? standaloneAgentAnswerStores[example]);
}

export type PersonalCreateSubject = {
  namespaceId: string;
  actorId: string;
  revision: number;
};

export type EvidenceOrigin = {
  from: string;
  to: string;
  selection: { members: MembersAddress } | { tasks: TaskListOrigin };
};

export const partnerAgent: AgentStoryRecord = {
  id: "partner-harbor",
  name: "Harbor",
  harness: "claude-app",
  tone: "tint-2",
  vendor: "Anthropic",
  sponsor: world.me.name,
  spaces: [
    {
      ...partnerSpace,
      href: routePath("space", {
        namespace: "rowanfield",
        space: "partner-launch",
      }),
      role: "Contributor",
    },
  ],
  connection: "live",
  status: "Idle",
  line: "Joined just now",
  signsIn: [],
};
const stressExtras = stressAgents
  .slice(0, 40 - crewAgentMembers.length)
  .map((agent) => ({
    ...agent,
    id: "crew-stress-" + agent.id,
    sponsor: world.me.name,
    vendor: agent.vendor ?? "OpenAI",
  }));
export const stressCrewPopulation = [...stressExtras, ...crewAgentMembers];
function startingPersonalSpace(start: PersonalStart) {
  if (start === "field-notes") return fieldNotesSpace;
  if (start === "first-space") return personalSpaceData(firstPersonalSpaceName);
  return undefined;
}

function useOwnedSpaceStorySession(
  initialMutes: readonly string[],
  scene?: string,
  personalStart: PersonalStart = "field-notes",
  personalReader?: SignedInStoryReader,
) {
  const account = useStoryAccount();
  const [populationScene] = useState(scene);
  const worst = populationScene === "worst-case";
  const solo =
    populationScene === "invite-on-setup-card" ||
    populationScene === "invite-by-people-count";
  const seededJoin =
    populationScene === "setup-agent-idle"
      ? { minutes: 24 * 60, label: "1 d", joined: "Nov 24" }
      : populationScene === "setup-agent-joined" ||
          populationScene === "invite-by-people-count"
        ? { minutes: 2, label: "2 min", joined: "Nov 25" }
        : undefined;
  const members = useMemberSession(() => {
    const state = initialMemberState("default");
    const { askerId, assignedToId, recordId, target } = webinarOwnershipRequest;
    const key = target.objectKey;
    state.pendingGoals = key
      ? { [key]: { lead: askerId, offeredTo: assignedToId, recordId } }
      : {};
    if (!worst) return state;
    return {
      ...state,
      rows: state.rows.map((person) =>
        person.name === world.me.name
          ? {
              ...person,
              agents: [
                ...stressExtras.map((entry) => ({
                  id: entry.id,
                  name: entry.name,
                  harness: entry.harness,
                  tint: entry.tint,
                  role: "Contributor" as const,
                  status: entry.state,
                  reason: entry.task?.update ?? "No current work",
                })),
                ...person.agents,
              ],
            }
          : person,
      ),
    };
  }, defaultOrgId);
  const partnerMembers = useMemberSession(() => {
    if (!populationScene || worst || populationScene === "goal-achieved")
      return;
    const base = initialMemberState(
      "default",
      solo ? { id: "jordan", role: "Owner", availability: "ready" } : undefined,
    );
    const founder = base.rows.find(
      (row) => row.name === (solo ? "Jordan Ellis" : world.me.name),
    );
    const harbor = base.rows
      .flatMap((row) => row.agents)
      .find((entry) => entry.id === "harbor");
    if (!founder) return;
    return {
      ...base,
      spaceId: partnerSpace.id,
      rows: [
        {
          ...founder,
          role: "Owner",
          tasks: [],
          agents:
            seededJoin && harbor
              ? [
                  {
                    ...harbor,
                    id: partnerAgent.id,
                    joined: seededJoin.joined,
                    status: "Idle",
                    reason:
                      seededJoin.minutes < 24 * 60
                        ? "Joined just now"
                        : "No current work",
                    task: undefined,
                    waiting: undefined,
                    join: undefined,
                  },
                ]
              : [],
        },
      ],
    };
  }, defaultOrgId);
  const researchMembers = useMemberSession(
    () => initialMemberState("default", undefined, "research"),
    defaultOrgId,
  );
  const opsMembers = useMemberSession(
    () => initialMemberState("default", undefined, "ops"),
    defaultOrgId,
  );
  const [outcomes, setOutcomes] = useState<
    Readonly<Record<string, StoryOutcome | undefined>>
  >({});
  const currentOutcomes = useRef(outcomes);
  function settleRequest(key: string, outcome: StoryOutcome) {
    if (currentOutcomes.current[key]) return false;
    const next = { ...currentOutcomes.current, [key]: outcome };
    currentOutcomes.current = next;
    setOutcomes(next);
    return true;
  }
  const [agentAnswerStore] = useState(createAgentAnswerStore);
  const { agentAnswers, acceptAgentAnswer, undoAgentAnswer } =
    useAgentAnswerStore(agentAnswerStore);
  const [seen, setSeen] = useState<readonly string[]>([]);
  const [mute, setMute] = useState(initialMutes);
  const [linkReports, setLinkReports] = useState<
    Readonly<Record<string, readonly string[]>>
  >({});
  const currentReports = useRef(linkReports);
  function updateLinkReports(
    update: (current: typeof linkReports) => typeof linkReports,
  ) {
    const current = currentReports.current;
    const next = update(current);
    if (next === current) return false;
    currentReports.current = next;
    setLinkReports(next);
    return true;
  }
  const pins = useStoryPins();
  const files = useRoomFiles(pins);
  const [agents, setAgents] = useState<readonly AgentStoryRecord[] | undefined>(
    () =>
      worst
        ? [
            ...rosterSample("default"),
            ...stressExtras.map((entry): AgentStoryRecord => ({
              id: entry.id,
              name: entry.name,
              harness: entry.harness,
              vendor: entry.vendor,
              sponsor: entry.sponsor,
              spaces: [
                {
                  id: "crew",
                  name: "Crew launch",
                  href: routePath("space", {
                    namespace: "rowanfield",
                    space: "crew",
                  }),
                  role: "Contributor",
                },
              ],
              connection: "live",
              signsIn: [],
              status:
                entry.state === "Waiting"
                  ? "Waiting on you"
                  : entry.state === "Failed"
                    ? "Quiet"
                    : entry.state,
              line: entry.task?.update ?? "No current work",
              tone: ("tint-" + String(entry.tint)) as
                "tint-1" | "tint-2" | "tint-3",
            })),
          ]
        : seededJoin
          ? [
              ...rosterSample("default"),
              {
                ...partnerAgent,
                sponsor: solo ? "Jordan Ellis" : partnerAgent.sponsor,
                line:
                  seededJoin.minutes < 24 * 60
                    ? partnerAgent.line
                    : "No current work",
              },
            ]
          : undefined,
  );
  const partnerMembership = partnerMembers.state?.rows
    .filter(({ left }) => !left)
    .flatMap(({ agents }) => agents)
    .find(({ id }) => id === partnerAgent.id);
  const partnerJoinAge =
    partnerMembership?.joined === "Nov 25"
      ? { minutes: 2, label: "2 min" }
      : partnerMembership?.joined === "Nov 24"
        ? { minutes: 24 * 60, label: "1 d" }
        : undefined;
  function joinPartnerAgent(sponsor: string) {
    const owner = partnerMembers.state?.rows.find(
      ({ name, left }) => name === sponsor && !left,
    );
    if (!owner || partnerMembership) return;
    partnerMembers.update(
      (current) =>
        current && {
          ...current,
          rows: current.rows.map((row) =>
            row.id !== owner.id ||
            row.left ||
            row.agents.some(({ id }) => id === partnerAgent.id)
              ? row
              : {
                  ...row,
                  agents: [
                    ...row.agents,
                    {
                      id: partnerAgent.id,
                      name: partnerAgent.name,
                      harness: partnerAgent.harness,
                      tint: 2,
                      role: "Contributor",
                      joined: "Nov 25",
                      status: "Idle",
                      reason: partnerAgent.line,
                    },
                  ],
                },
          ),
        },
    );
    setAgents((current) => [
      ...(current ?? rosterSample("default")).filter(
        ({ id }) => id !== partnerAgent.id,
      ),
      { ...partnerAgent, sponsor },
    ]);
  }
  const [evidenceOrigin, setEvidenceOrigin] = useState<EvidenceOrigin>();
  const [settings, setSettings] = useState<SpaceData>();
  const [personalAccount] = useState(() =>
    personalReader && personalReader.access.id !== personalSpaceHolder.id
      ? "no-space"
      : personalStart,
  );
  const [personalIdentity] = useState(() => personalReader);
  const namespace = personalIdentity?.personal ?? world.me.personal;
  const [personalHolder] = useState(() =>
    personalAccount === "field-notes"
      ? personalSpaceHolder
      : personalIdentity
        ? {
            ...personalSpaceOwner,
            id: personalIdentity.access.id,
            name: personalIdentity.viewer.name,
          }
        : personalSpaceOwner,
  );
  const viewerName = personalIdentity?.viewer.name ?? world.me.name;
  const personalNamespace = {
    id: personalNamespaceId(
      personalIdentity?.access.id ?? defaultPersonalOwnerId,
    ),
    slug: namespace,
    name: `${viewerName}'s org`,
    person: viewerName,
    initial: personalIdentity?.viewer.initial ?? world.me.initial,
    href: routePath("namespace", { namespace }),
  };
  const [personalRecord, setPersonalRecord] = useState(() => ({
    space: startingPersonalSpace(personalAccount),
    revision: 1,
  }));
  const currentPersonalRecord = useRef(personalRecord);
  const personalSettings = personalRecord.space;
  const setPersonalSettings = useCallback(
    (change: (current: SpaceData | undefined) => SpaceData | undefined) => {
      const current = currentPersonalRecord.current;
      const space = change(current.space);
      if (space === current.space) return false;
      const next = { space, revision: current.revision + 1 };
      currentPersonalRecord.current = next;
      setPersonalRecord(next);
      return true;
    },
    [],
  );
  const personalMembers = useMemberSession(
    () =>
      personalSettings
        ? personalMemberState(personalSettings, personalHolder)
        : undefined,
    personalOrgId(personalHolder.id),
  );
  function createPersonalSpace(
    draft: Pick<SpaceData, "name" | "slug" | "visibility">,
    accepted: PersonalCreateSubject,
  ) {
    const current = currentPersonalRecord.current;
    if (
      accepted.namespaceId !== personalNamespace.id ||
      accepted.actorId !== personalHolder.id ||
      accepted.revision !== current.revision ||
      (current.space && !current.space.deleted) ||
      draft.slug === "settings" ||
      !draft.slug ||
      !draft.name.trim()
    )
      return;
    const space = { ...personalSpaceData(draft.name), ...draft };
    if (!setPersonalSettings(() => space)) return;
    personalMembers.update(() => personalMemberState(space, personalHolder));
    return space;
  }
  const [knowledge, publishKnowledge] = useState<
    Readonly<Partial<Record<string, Folder>>>
  >({});
  const currentKnowledge = useRef(knowledge);
  const [knowledgeAliasOwner] = useState(() => ({}));
  function setKnowledge(
    update: (current: typeof knowledge) => typeof knowledge,
  ) {
    const next = update(currentKnowledge.current);
    currentKnowledge.current = next;
    publishKnowledge(next);
  }
  const [shortcuts, setShortcuts] = useState(true);
  const [theme, setTheme] = useState<UserMenuTheme>("system");
  const previewAppearance = {
    value: theme,
    onValueChange(next: UserMenuTheme) {
      setTheme(next);
      if (next === "system")
        document.documentElement.removeAttribute("data-theme");
      else document.documentElement.dataset.theme = next;
    },
  };
  const [setupDismissed, setSetupDismissed] = useState<
    Readonly<Record<string, boolean>>
  >({});
  const [setupHidden, setSetupHidden] = useState<
    Readonly<Record<string, boolean>>
  >({});
  const [setupConnected, setSetupConnected] = useState<
    Readonly<Record<string, boolean>>
  >({});
  const [homeLayout, setHomeLayout] = useState<HomeLayout>();
  const [spaceOrder, setSpaceOrder] = useState<SpaceOrder>();
  const [overviewTemplates, setOverviewTemplates] = useState<
    Readonly<Partial<Record<string, string>>>
  >({});
  const [layouts, setLayouts] = useState<
    Partial<Record<`${string}:${"overview" | "files"}`, readonly PageWidget[]>>
  >({});
  return {
    account,
    goals: members.findings,
    populationScene,
    partnerJoinAge,
    joinPartnerAgent,
    partnerMembers,
    researchMembers,
    opsMembers,
    members,
    outcomes,
    settleRequest,
    requestOutcome: (key: string) => currentOutcomes.current[key],
    agentAnswers,
    acceptAgentAnswer,
    undoAgentAnswer,
    seen,
    setSeen,
    mute,
    setMute,
    linkReports,
    updateLinkReports,
    ...files,
    pins,
    agents,
    setAgents,
    evidenceOrigin,
    setEvidenceOrigin,
    settings,
    setSettings,
    personalAccount,
    personalIdentity,
    personalNamespace,
    personalHolder,
    personalMembers,
    personalSettings,
    personalRevision: personalRecord.revision,
    setPersonalSettings,
    createPersonalSpace,
    knowledge,
    knowledgeAliasOwner,
    readKnowledge: (key: string) => currentKnowledge.current[key],
    setKnowledge,
    shortcuts,
    setShortcuts,
    previewAppearance,
    setupDismissed,
    setSetupDismissed,
    setupHidden,
    setSetupHidden,
    setupConnected,
    setSetupConnected,
    homeLayout,
    setHomeLayout,
    spaceOrder,
    setSpaceOrder,
    overviewTemplates,
    setOverviewTemplates,
    layouts,
    setLayouts,
  };
}

export type StorySession = ReturnType<typeof useOwnedSpaceStorySession>;

export function restoredSpace(space: SpaceData): SpaceData {
  return { ...space, archived: false, code: space.code + 1 };
}

export const SpaceStorySession = createContext<StorySession | undefined>(
  undefined,
);

export function useProvidedStorySession() {
  return useContext(SpaceStorySession);
}

export function useSpaceStorySession(
  initialMutes: readonly string[] = [],
  scene?: string,
  personalStart?: PersonalStart,
  personalReader?: SignedInStoryReader,
) {
  const parent = useContext(SpaceStorySession);
  const owned = useOwnedSpaceStorySession(
    initialMutes,
    scene,
    personalStart,
    personalReader,
  );
  return parent &&
    (!personalReader ||
      (parent.personalHolder.id === personalReader.access.id &&
        parent.personalNamespace.id ===
          personalNamespaceId(personalReader.access.id)))
    ? parent
    : owned;
}
