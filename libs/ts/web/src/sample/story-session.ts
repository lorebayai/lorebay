import { routePath } from "../routes";
import { createContext, useContext, useState } from "react";
import { world } from "@lorebay/ui/story-data";
import type { UserMenuTheme } from "@lorebay/ui/user-menu";
import type { PageWidget } from "@lorebay/ui/widget-grid";
import type { HomeLayout } from "../views/home/home-page/model";
import type { Folder } from "../views/spaces/knowledge/library/model";
import type { Outcome } from "../views/spaces/requests/request";
import type { MembersAddress } from "../views/spaces/spaces/members/members-view";
import type { TaskListOrigin } from "./tasks-list-story";
import type { AgentStoryRecord } from "./agent-view-story";
import { crewAgentMembers, rosterSample, stressAgents } from "./people";
import {
  fieldNotesSpace,
  firstPersonalSpaceName,
  personalMemberState,
  personalSpaceData,
  personalSpaceHolder,
  personalSpaceOwner,
  type PersonalStart,
} from "./personal-space";
import { initialMemberState, useMemberSession } from "./space-access";
import { useRoomFiles } from "./space-file-session";
import type { SpaceOrder } from "./space-order";
import type { SpaceData } from "./space-settings-story";
import { partnerSpace, useStoryAccount } from "./story-account";
import { useStoryPins } from "./story-pin-controls";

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
    if (!worst) return;
    const state = initialMemberState("default");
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
  });
  const partnerMembers = useMemberSession(() => {
    if (!populationScene || worst) return;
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
  });
  const researchMembers = useMemberSession(() =>
    initialMemberState("default", undefined, "research"),
  );
  const opsMembers = useMemberSession(() =>
    initialMemberState("default", undefined, "ops"),
  );
  const [outcomes, setOutcomes] = useState<
    Readonly<Record<string, Outcome | undefined>>
  >({});
  const [seen, setSeen] = useState<readonly string[]>([]);
  const [mute, setMute] = useState(initialMutes);
  const [linkReports, setLinkReports] = useState<
    Readonly<Record<string, readonly string[]>>
  >({});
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
                entry.state === "Waiting" ? "Waiting on you" : entry.state,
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
  const [personalAccount] = useState(personalStart);
  const personalHolder =
    personalAccount === "field-notes"
      ? personalSpaceHolder
      : personalSpaceOwner;
  const [personalSettings, setPersonalSettings] = useState(() =>
    startingPersonalSpace(personalStart),
  );
  const personalMembers = useMemberSession(() =>
    personalStart === "first-space" && personalSettings
      ? personalMemberState(personalSettings, personalSpaceOwner)
      : undefined,
  );
  function createPersonalSpace(
    draft: Pick<SpaceData, "name" | "slug" | "visibility">,
  ) {
    const space = { ...personalSpaceData(draft.name), ...draft };
    setPersonalSettings(space);
    personalMembers.update(() => personalMemberState(space, personalHolder));
    return space;
  }
  const [knowledge, setKnowledge] = useState<
    Readonly<Partial<Record<string, Folder>>>
  >({});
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
    setOutcomes,
    seen,
    setSeen,
    mute,
    setMute,
    linkReports,
    setLinkReports,
    ...files,
    pins,
    agents,
    setAgents,
    evidenceOrigin,
    setEvidenceOrigin,
    settings,
    setSettings,
    personalAccount,
    personalHolder,
    personalMembers,
    personalSettings,
    setPersonalSettings,
    createPersonalSpace,
    knowledge,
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
) {
  const parent = useContext(SpaceStorySession);
  const owned = useOwnedSpaceStorySession(initialMutes, scene, personalStart);
  return parent ?? owned;
}
