import { useTranslations } from "#translator";
import { PreviewChangedNotice } from "../views/spaces/spaces/remove-someone/preview-changed-notice";
import {
  archiveEffect,
  restoredSpaceWords,
} from "../views/spaces/spaces/space-archive-words";
import { englishTranslator } from "./translator";
import { useSampleCopy } from "./frame-search";
import { crewJoinCode, crewJoinPrompt } from "./crew-join-prompt";
import { routeIsVisible } from "../shell/route-navigation";
import { sampleCounts } from "./frame";
import { routePath } from "../routes";
import { sampleActor } from "./story-account";
import { withStoryPins } from "./story-pin-controls";
import {
  SpaceAddress,
  SpaceSettingsView,
  ToolName,
  type SpaceSetting,
  type SpaceSettingsConfirmation,
  type SpaceAdvancedSettings,
} from "../views/spaces/spaces/space-settings/space-settings-view";
import {
  exportDialog,
  exportRow as buildExportRow,
  ExportRowFrame,
} from "../views/export/export-row";
import {
  sampleExportNow,
  sampleExportRecord,
  sampleOrgExportStarter,
} from "./export-story";
import { formats } from "@lorebay/ui/format";
import { SampleAppFrame } from "./frame-search";
import { entryCount } from "../views/spaces/knowledge/library/model";
import { AgentMark } from "@lorebay/ui/agent-mark";
import { Avatar, AvatarFallback } from "@lorebay/ui/avatar";
import { Button } from "@lorebay/ui/button";
import {
  Disclosure,
  DisclosurePanel,
  DisclosureTrigger,
} from "@lorebay/ui/disclosure";
import { Tile } from "@lorebay/ui/tile";
import { world } from "@lorebay/ui/story-data";
import { Archive, ArrowUpRight, Bot, Lock, Settings2 } from "lucide-react";
import { useContext, useEffect, useState, type ReactNode } from "react";
import {
  activeCrewAgents,
  historicalSpaceSlugs,
  currentSpaceFrame,
  projectSpaceTask,
  roomTaskRecords,
  spaceWaitingRequests,
  SpaceStoryDestination,
  SpaceStoryLinks,
  spaceGlyphs as glyphs,
  spaceColors as colors,
  settingsSpaceContext,
  useSpaceStoryNavigation,
  useSpaceStoryReader,
  useSpaceStorySession,
} from "./space-story-route";
import { sharedFrame } from "./frame";
import { knowledgeSample } from "./knowledge";
import { crewAgentMembers } from "./people";
import { goalAfterMemberChange, initialMemberState } from "./space-access";
import { files } from "./space-files-data";
import { listGoalFixtures } from "./space-goals";
import { endSpaceWork } from "./space-story-effects";
import { listTaskFixtures, pendingTaskRequests } from "./space-tasks";
import {
  addressState,
  sampleSpaceNotice,
  spaceStoryViewer,
  spaceActor,
} from "./spaces-shared";
import css from "../views/spaces/spaces/space-content.module.css";
import {
  personalSpace,
  personalSpaceAbout,
  personalSpaceHolder,
  personalSpaceJoinCode,
  personalSpaceJoinPrompt,
} from "./personal-space";
import {
  intersectSampleRouteScope,
  SampleRouteScope,
} from "./sample-destination";
import {
  currentPersonalSpace,
  PersonalSpaceDestination,
  personalSpaceAddress,
} from "./personal-space-route";
import { restoredSpace } from "./story-session";

const tools = ["Claude Code", "Claude", "Codex", "Cursor", "Another tool"];
const healthDefaults = [
  {
    id: "spend-margin",
    label: "Spend margin",
    defaultValue: "10 percentage points ahead of the share of time gone",
  },
  {
    id: "late-share",
    label: "Late share of the span",
    defaultValue: "75% of the time between start and deadline",
  },
  {
    id: "grace-period",
    label: "Grace period",
    defaultValue: "A seventh of the cadence, and at least one day",
  },
  {
    id: "wait-threshold",
    label: "Wait threshold",
    defaultValue:
      "The longer of twice the request kind’s typical wait in the space, and 4 hours",
  },
  {
    id: "repeated-failure",
    label: "Repeated failure",
    defaultValue: "Three failures in a row of tasks serving the same check",
  },
  { id: "no-pursuer", label: "No-pursuer time", defaultValue: "24 hours" },
  { id: "silence", label: "Silence time", defaultValue: "3 days" },
];
const advancedStates = new Set([
  "advanced",
  "health-thresholds",
  "reset-long-value",
  "personal-advanced",
  "new-agent",
  "new-code",
]);
const denied = new Set(["viewer", "contributor", "read-only-viewer"]);
const spaceTasks = listTaskFixtures("default");
const spaceGoals = listGoalFixtures("default", true);
const crewKnowledge = knowledgeSample("default").root;
const choices = (values: readonly string[]) =>
  values.map((value) => ({ value }));

function Actor({ name }: { name: string }) {
  const actor = spaceActor(name);
  return actor.kind === "agent" ? (
    <AgentMark {...actor.agent} nested />
  ) : (
    <AgentMark name={name} harness="chatgpt" nested />
  );
}

function Faces({ names }: { names: readonly string[] }) {
  return (
    <span className={css.actor} role="img" aria-label={names.join(", ")}>
      {names.map((name) => (
        <Avatar key={name} size="sm" aria-hidden="true">
          <AvatarFallback>{name.slice(0, 1)}</AvatarFallback>
        </Avatar>
      ))}
    </span>
  );
}

type Confirmation =
  | "archive"
  | "delete"
  | "code"
  | "export"
  | { kind: "visibility" | "connect"; value: string };
export type SpaceData = {
  name: string;
  slug: string;
  formerSlugs: readonly string[];
  about: string;
  icon: keyof typeof glyphs;
  color: keyof typeof colors;
  visibility: "Open" | "Private";
  personRole: string;
  invites: string;
  agentRole: "Contributor" | "Viewer";
  approval: "ok" | "join";
  tool: string;
  code: number;
  archived: boolean;
  archive?: { by: string; date: string };
  deleted: boolean;
  connected: readonly string[];
};

function seed(
  state: string,
  population: readonly { name: string }[] = crewAgentMembers,
  holder = personalSpaceHolder,
) {
  const personal = state.startsWith("personal");
  const archived = ["archived", "delete"].includes(state);
  const roster = initialMemberState(
    "default",
    undefined,
    personal ? personalSpace.id : undefined,
  );
  const base = personal ? { ...roster, rows: [holder] } : roster;
  const effects = archived
    ? endSpaceWork(
        base,
        spaceTasks,
        spaceGoals,
        "Crew launch was archived.",
        Date.UTC(2026, 10, 25),
        "archive",
      )
    : base;
  const record: SpaceData = {
    formerSlugs: [],
    archive: archived ? { by: "Elena Ortiz", date: "Nov 25" } : undefined,
    name: personal
      ? personalSpace.name
      : state === "worst-case"
        ? "إطلاق خدمة الجدولة الميدانية · Подготовка к запуску выездной службы"
        : "Crew launch",
    slug: personal ? personalSpace.id : "crew",
    about: personal
      ? personalSpaceAbout
      : "Launch the Crew plan with clear limits and support.",
    icon: "tag",
    color: "Teal",
    visibility: state === "private" ? "Private" : "Open",
    personRole: "Contributor",
    invites: "Owners and Admins",
    agentRole: "Contributor",
    approval: state === "new-agent" ? "ok" : "join",
    tool: state === "agents" ? "" : "Claude Code",
    code: 0,
    archived,
    deleted: state === "deleted",
    connected: personal
      ? holder.agents.map(({ name }) => name)
      : archived
        ? []
        : population.map(({ name }) => name),
  };
  return { record, effects };
}

const editorSeeds: Readonly<Record<string, string>> = {
  "editing-name": "name",
  "address-taken": "slug",
  access: "visibility",
  agents: "tool",
};

function SpaceSettingsScenario({
  state = "default",
  phone = false,
  spaceBanner,
  spaceAdvancedSettings,
  visibilityConfirmNotice,
  initialPhoneSection,
}: {
  state?: string;
  phone?: boolean;
  spaceBanner?: ReactNode;
  spaceAdvancedSettings?: ReactNode;
  visibilityConfirmNotice?: ReactNode;
  initialPhoneSection?:
    | "identity"
    | "access"
    | "join-prompt"
    | "goal-limits"
    | "advanced"
    | "end-space";
}) {
  const t = useTranslations();
  const archiveWords = archiveEffect(t);
  const routeScope = intersectSampleRouteScope(useContext(SampleRouteScope));
  const personal = state.startsWith("personal");
  const served = state === "as-served";
  const linkSession = useSpaceStorySession();
  const [opening] = useState(() =>
    seed(state, activeCrewAgents(linkSession), linkSession.personalHolder),
  );
  const personalScope = currentPersonalSpace(linkSession);
  const seedSpace = opening.record;
  const space =
    (personal ? linkSession.personalSettings : linkSession.settings) ??
    seedSpace;
  const spaceMembers = personal
    ? linkSession.personalMembers
    : linkSession.members;
  const effects = spaceMembers.state ?? opening.effects;
  const connected = personal
    ? (
        effects.rows.find(({ id }) => id === linkSession.personalHolder.id) ??
        linkSession.personalHolder
      ).agents
        .filter(({ name }) => space.connected.includes(name))
        .map(({ id, name }) => ({
          id,
          name,
          sponsor: linkSession.personalHolder.name,
          vendor: "Anthropic",
        }))
    : activeCrewAgents(linkSession, space.connected);
  const setSettings = personal
    ? linkSession.setPersonalSettings
    : linkSession.setSettings;
  const updateMembers = spaceMembers.update;
  useEffect(() => {
    if (!personal) setSettings((current) => current ?? seedSpace);
    if (seedSpace.archived)
      updateMembers((current) => current ?? opening.effects);
  }, [opening, personal, seedSpace, setSettings, updateMembers]);
  function setSpace(update: (current: SpaceData) => SpaceData) {
    function revise(current: SpaceData | undefined) {
      const before = current ?? seedSpace;
      const next = update(before);
      return before.slug === next.slug
        ? next
        : { ...next, formerSlugs: [...before.formerSlugs, before.slug] };
    }
    if (personal) {
      const actorId =
        inheritedReader?.access.id ?? linkSession.personalHolder.id;
      const owner = linkSession.personalMembers
        .read()
        ?.rows.find(
          ({ id, left, role }) => id === actorId && !left && role === "Owner",
        );
      if (!owner || !mayManage) return false;
      return linkSession.setPersonalSettings((current) =>
        current === space ? revise(current) : current,
      );
    }
    linkSession.setSettings(revise);
    return true;
  }
  const [advanced, setAdvanced] = useState(advancedStates.has(state));
  const [silence, setSilence] = useState("5 days");
  const [wait, setWait] = useState(
    "The longer of three times the request kind’s typical wait in the space, and 6 hours",
  );
  const [edit, setEdit] = useState<string | undefined>(editorSeeds[state]);
  const [saved, setSaved] = useState<string>();
  const [confirmation, setConfirmation] = useState<Confirmation | undefined>(
    state === "archive" || state === "delete"
      ? state
      : state === "archive-changed"
        ? "archive"
        : state === "new-code"
          ? "code"
          : undefined,
  );
  const [receipt, setReceipt] = useState("");
  const [exportState, setExportState] = useState<
    "idle" | "running" | "ready" | "other"
  >(
    state === "export-running"
      ? "running"
      : state === "export-ready"
        ? "ready"
        : state === "export-other"
          ? "other"
          : "idle",
  );
  const [recovered, setRecovered] = useState(false);
  const [shortcuts, setShortcuts] = useState(true);
  const inheritedReader = useSpaceStoryReader();
  const [destination, setDestination] = useSpaceStoryNavigation();
  const unavailable = denied.has(state) || space.deleted;
  const availability = unavailable ? "no-access" : addressState(state);
  const owner =
    (inheritedReader
      ? inheritedReader.access.role === "Owner"
      : state !== "admin") && !unavailable;
  const namespaceHeld = state.startsWith("read-only");
  const offline = state === "offline" && !recovered;
  const writable =
    !unavailable &&
    !space.archived &&
    !offline &&
    !namespaceHeld &&
    (!personal || owner) &&
    (inheritedReader?.writable ?? true);
  const mayManage =
    owner &&
    !offline &&
    !namespaceHeld &&
    (inheritedReader?.lifecycleWritable ?? inheritedReader?.writable ?? true);
  const mayArchive = mayManage && !space.archived;
  const namespace = personal
    ? linkSession.personalNamespace
    : sharedFrame.namespace;
  const namespaceSlug = personal
    ? linkSession.personalNamespace.slug
    : world.org.slug;
  const code = personal
    ? personalSpaceJoinCode(space)
    : crewJoinCode(space.code);
  const href = `${namespace.href}/${space.slug}`;
  const fixtureViewer = spaceStoryViewer(state);
  const reader = inheritedReader?.viewer.name ?? fixtureViewer.name;
  const fixtureActor = sampleActor(fixtureViewer);
  const authority = {
    name: reader,
    role: inheritedReader?.access.role ?? "Owner",
    writable,
  };
  const currentTasks = personal
    ? []
    : roomTaskRecords(linkSession, "crew", authority).map((task) =>
        projectSpaceTask(linkSession, task, authority, effects),
      );
  const currentGoals = personal
    ? []
    : spaceGoals.map((goal) =>
        goalAfterMemberChange(
          linkSession.goals.read(goal) ?? goal,
          effects,
          reader,
        ),
      );
  const extraRequests = personal
    ? []
    : spaceWaitingRequests(linkSession).filter(
        ({ target, id, kind }) =>
          target.spaceId === "crew" &&
          !currentTasks.some(
            (task) =>
              task.key === target.objectKey &&
              pendingTaskRequests(task).some(
                (request) => request.id === id || kind === "Review",
              ),
          ) &&
          !currentGoals.some((goal) => goal.request?.id === id),
      );
  const activeTaskCount = currentTasks.filter(
    ({ status, group }) =>
      status === "working" || status === "quiet" || group === "waiting",
  ).length;
  const activeGoalCount = currentGoals.filter(
    ({ finished }) => !finished,
  ).length;
  const requestCount =
    currentTasks.flatMap(pendingTaskRequests).length +
    currentGoals.filter(({ request }) => request).length +
    extraRequests.length;
  const joinText = personal
    ? personalSpaceJoinPrompt({ name: space.name }, code, namespaceSlug)
    : crewJoinPrompt(space);
  const mayCopyJoin = writable && routeIsVisible(routeScope, "space_settings");
  const copyScope = mayCopyJoin
    ? [namespaceSlug, space.slug, reader, joinText].join("\n")
    : undefined;
  const clipboard = useSampleCopy(phone, copyScope);
  const [copyReceipt, setCopyReceipt] = useState<{
    scope?: string;
    copied: boolean;
  }>({
    scope: copyScope,
    copied: false,
  });
  if (copyReceipt.scope !== copyScope)
    setCopyReceipt({ scope: copyScope, copied: false });
  const archivedBy = space.archive;
  const archiveBy = archivedBy && (
    <span className={css.actor}>
      Archived by <Faces names={[archivedBy.by]} /> {archivedBy.by} ·{" "}
      {archivedBy.date}
    </span>
  );

  function update(patch: Partial<SpaceData>) {
    return setSpace((current) => ({ ...current, ...patch }));
  }
  function begin(id?: string) {
    setEdit(id);
    setSaved(undefined);
  }
  function finish(id: string) {
    setEdit(undefined);
    setSaved(id);
  }
  function save<K extends keyof SpaceData>(key: K, value: SpaceData[K]) {
    if (update({ [key]: value })) finish(key);
  }

  function reset<K extends keyof SpaceData>(key: K, value: SpaceData[K]) {
    if (update({ [key]: value })) setSaved(key);
  }

  function ownsLifecycle() {
    if (!mayManage) return false;
    const current = spaceMembers.read();
    const actorId =
      inheritedReader?.access.id ??
      (personal ? linkSession.personalHolder.id : world.me.personal);
    return (
      !current ||
      current.rows.some(
        ({ id, left, role }) => id === actorId && !left && role === "Owner",
      )
    );
  }

  function restore() {
    if (!ownsLifecycle() || !setSpace(restoredSpace)) return;
    setReceipt(restoredSpaceWords(t, space.name));
  }

  function text(
    key: "name" | "slug" | "about",
    label: string,
    input: string,
    hint?: string,
  ): SpaceSetting {
    return {
      id: key,
      label,
      value:
        key === "slug" ? (
          <SpaceAddress address={"lorebay.example.com" + href} />
        ) : (
          space[key]
        ),
      hint: key === "slug" ? hint : undefined,
      saved: saved === key,
      edit: writable
        ? {
            label: `Edit ${label}`,
            field: {
              kind: "text",
              label: input,
              initial:
                key === "slug" &&
                state === "address-taken" &&
                space.slug === "crew"
                  ? "ops"
                  : space[key],
              hint,
              maxLength: { name: 100, slug: undefined, about: 120 }[key],
              optional: key === "about",
            },
            error:
              key === "slug" &&
              state === "address-taken" &&
              space.slug === "crew"
                ? "Another space in Rowanfield uses this address."
                : undefined,
            onSave: (draft) => {
              const value = draft;
              if (key === "slug" && !/^[a-z0-9]+(?:-[a-z0-9]+)*$/u.test(value))
                return "Use lowercase letters, numbers and hyphens.";
              if (
                key === "slug" &&
                value !== space.slug &&
                [
                  "settings",
                  "spaces",
                  ...(personal
                    ? []
                    : Object.keys(historicalSpaceSlugs).filter(
                        (slug) => historicalSpaceSlugs[slug] !== "crew",
                      )),
                  ...(personal
                    ? []
                    : world.spaces
                        .filter(({ id }) => id !== "crew")
                        .map(({ id }) => id)),
                ].includes(value)
              )
                return personal
                  ? "Choose another address."
                  : "Another space in Rowanfield uses this address.";
              save(key, value);
              return undefined;
            },
          }
        : undefined,
    };
  }

  function link(label: string, target: string, icon = ArrowUpRight) {
    return (
      <Button
        variant="ghost"
        size="page-action"
        trailingIcon={icon}
        render={<a href={target} />}
      >
        {label}
      </Button>
    );
  }
  const editing = edit !== undefined;
  const exportScope = {
    kind: "space" as const,
    namespaceId: namespace.id,
    spaceId: personal ? personalScope.space.id : "crew",
    name: space.name,
  };
  const exportRecord = sampleExportRecord(
    exportState,
    exportScope,
    space.slug,
    namespaceSlug,
  );
  const exportRow: SpaceSetting = buildExportRow({
    t: englishTranslator,
    fmt: formats("en", "UTC"),
    scope: exportScope,
    record: exportRecord,
    now: sampleExportNow,
    conflict:
      exportState === "other"
        ? `An export of ${space.name} is already running, started by ${sampleOrgExportStarter} at 10:42 AM.`
        : undefined,
    onStart: () => {
      setConfirmation("export");
    },
    downloadHref: exportState === "ready" ? "#export-download" : undefined,
    editing,
  });

  const sections: readonly {
    title: string;
    icon: typeof Settings2;
    rows: readonly SpaceSetting[];
  }[] = [
    {
      title: "General",
      icon: Settings2,
      rows: [
        text("name", "Name", "Space name"),
        text(
          "slug",
          "Address",
          "Address",
          "Old links keep working while the space exists.",
        ),
        text("about", "About", "About", "One line, up to 120 characters."),
        {
          id: "color",
          label: "Look",
          value: (
            <span className={css.actor}>
              <Tile
                size="sm"
                icon={glyphs[space.icon]}
                tone={colors[space.color]}
              />
              {space.color}
            </span>
          ),
          saved: saved === "color",
          edit: writable
            ? {
                label: "Edit look",
                field: {
                  kind: "select",
                  label: "Look",
                  initial: `${space.icon} · ${space.color}`,
                  choices: choices(
                    Object.keys(glyphs).flatMap((icon) =>
                      Object.keys(colors).map((color) => `${icon} · ${color}`),
                    ),
                  ),
                },
                onSave: (value) => {
                  const [icon, color] = value.split(" · ") as [
                    keyof typeof glyphs,
                    keyof typeof colors,
                  ];
                  update({ icon, color });
                  finish("color");
                  return undefined;
                },
              }
            : undefined,
        },
      ],
    },
    {
      title: "Access",
      icon: Lock,
      rows: [
        {
          id: "invites",
          label: "Who adds people",
          value: space.invites,
          defaultValue: "Owners and Admins",
          saved: saved === "invites",
          edit: writable
            ? {
                label: "Edit who adds people",
                title: `Who adds people to ${space.name}?`,
                field: {
                  kind: "radio",
                  label: "Who adds people",
                  initial: space.invites,
                  choices: [
                    {
                      value: "Owners and Admins",
                      label: "Owners and Admins",
                      description: "Only Owners and Admins can add people here",
                    },
                    {
                      value: "Contributors too",
                      label: "Contributors too",
                      description: "Everybody who can change things here",
                    },
                  ],
                  hint: "Contributors add people as Contributor or Viewer.",
                },
                onSave: (value) => {
                  update({ invites: value });
                  finish("invites");
                  return undefined;
                },
              }
            : undefined,
        },
        {
          id: "personRole",
          label: "New people can",
          value:
            space.personRole === "Viewer"
              ? "Only read"
              : "Add and change things",
          defaultValue: "Add and change things",
          saved: saved === "personRole",
          edit: writable
            ? {
                label: "Edit what new people can do",
                field: {
                  kind: "radio",
                  label: "New people can",
                  initial: space.personRole,
                  choices: [
                    {
                      value: "Contributor",
                      label: "Add and change things",
                      description: "Contributor",
                    },
                    {
                      value: "Viewer",
                      label: "Only read",
                      description: "Viewer",
                    },
                  ],
                  hint: "Space roles set what people can do here.",
                },
                onSave: (value) => {
                  update({ personRole: value });
                  finish("personRole");
                  return undefined;
                },
              }
            : undefined,
        },
      ],
    },
    {
      title: "Agents",
      icon: Bot,
      rows: [
        {
          id: "join",
          label: "Join prompt",
          value: mayCopyJoin ? (
            <Disclosure>
              <DisclosureTrigger variant="inline">
                Show join prompt
              </DisclosureTrigger>
              <DisclosurePanel>{joinText}</DisclosurePanel>
            </Disclosure>
          ) : (
            "Paste it into your agent’s chat."
          ),
          action: mayCopyJoin ? (
            <Button
              variant="ghost"
              onClick={() =>
                void clipboard.copy(joinText).then((copied) => {
                  if (copied)
                    setCopyReceipt({ scope: copyScope, copied: true });
                })
              }
            >
              {copyReceipt.copied && copyReceipt.scope === copyScope
                ? "Copied"
                : "Copy prompt"}
            </Button>
          ) : undefined,
        },
        {
          id: "tool",
          label: "Connected tool",
          value: space.tool ? (
            <ToolName
              tool={space.tool}
            >{`${space.tool} is connected`}</ToolName>
          ) : (
            "Choose the tool you use with your agent."
          ),
          saved: saved === "tool",
          edit: writable
            ? {
                label: "Edit connected tool",
                field: {
                  kind: "select",
                  label: "Tool",
                  initial: space.tool,
                  choices: tools.map((tool) => ({ value: tool, tool })),
                  hint: "Finish connecting in the tool. Your join prompt stays the same.",
                },
                verb: "Connect tool",
                onSave: (value) => {
                  setConfirmation({ kind: "connect", value: value });
                  return undefined;
                },
              }
            : undefined,
        },
        {
          id: "guidance",
          label: "Guidance",
          value: "Guidance for agents lives in Knowledge, marked Rule.",
          action: link(
            "Knowledge",
            routePath("knowledge", {
              namespace: namespaceSlug,
              space: space.slug,
            }) + "?view=rules",
          ),
        },
        ...(state === "new-agent"
          ? [
              {
                id: "echo",
                label: <Actor name="Echo" />,
                value: "Waiting for a lead’s OK",
                action: link(
                  "Members",
                  routePath("space_members", {
                    namespace: world.org.slug,
                    space: space.slug,
                  }),
                ),
              },
            ]
          : []),
      ],
    },
    {
      title: "Danger zone",
      icon: Archive,
      rows: [
        ...(owner ? [exportRow] : []),
        {
          id: "archive",
          label: "Archive",
          value: archiveWords,
          action: mayArchive ? (
            <Button
              variant={phone ? "ghost" : "secondary"}
              size={phone ? "touch" : "md"}
              onClick={() => {
                setConfirmation("archive");
              }}
            >
              Archive…
            </Button>
          ) : undefined,
        },
        {
          id: "delete",
          label: "Delete",
          value: space.archived
            ? "Permanently deletes the space and everything it holds."
            : "Only an archived space can be deleted.",
          action:
            mayManage && space.archived ? (
              <Button
                variant={phone ? "ghost" : "secondary"}
                size={phone ? "touch" : "md"}
                onClick={() => {
                  setConfirmation("delete");
                }}
              >
                Delete…
              </Button>
            ) : undefined,
        },
      ],
    },
  ];
  const advancedSettings: SpaceAdvancedSettings = {
    agentRole: {
      value: space.agentRole,
      defaultValue: "Contributor",
      saved: saved === "agentRole",
      onSave: writable
        ? (value) => {
            if (value === "Contributor" || value === "Viewer")
              save("agentRole", value);
            return undefined;
          }
        : undefined,
      onReset: writable
        ? () => {
            reset("agentRole", "Contributor");
          }
        : undefined,
    },
    agentApproval: personal
      ? undefined
      : {
          value: space.approval,
          defaultValue: "join",
          saved: saved === "approval",
          onSave: writable
            ? (value) => {
                if (value === "join" || value === "ok") save("approval", value);
                return undefined;
              }
            : undefined,
          onReset: writable
            ? () => {
                reset("approval", "join");
              }
            : undefined,
        },
    joinCode: {
      value: code,
      onReissue: writable
        ? () => {
            setConfirmation("code");
          }
        : undefined,
    },
    healthThresholds:
      state === "health-thresholds"
        ? {
            rows: healthDefaults.map((row) => ({
              ...row,
              value: row.id === "silence" ? silence : row.defaultValue,
              saved: row.id === "silence" && saved === "silence",
            })),
            onReset: writable
              ? () => {
                  setSilence("3 days");
                  setSaved("silence");
                }
              : undefined,
          }
        : state === "reset-long-value"
          ? {
              rows: healthDefaults
                .filter(({ id }) => id === "wait-threshold")
                .map((row) => ({
                  ...row,
                  value: wait,
                  saved: saved === row.id,
                  reset: writable
                    ? () => {
                        setWait(row.defaultValue);
                        setSaved(row.id);
                      }
                    : undefined,
                  edit: writable
                    ? {
                        label: `Edit ${row.label}`,
                        field: {
                          kind: "text",
                          label: row.label,
                          initial: wait,
                        },
                        onSave: (value: string) => {
                          setWait(value);
                          finish(row.id);
                          return undefined;
                        },
                      }
                    : undefined,
                })),
            }
          : undefined,
  };
  function closeConfirmation() {
    setConfirmation(undefined);
  }
  function dialog(): SpaceSettingsConfirmation | undefined {
    if (confirmation === "archive" && mayArchive)
      return {
        kind: "danger",
        dialog: {
          tone: "danger",
          title: `Archive ${space.name}?`,
          description: archiveWords,
          variant: "counted-effects",
          layout: "sectioned",
          notice:
            state === "archive-changed" ? <PreviewChangedNotice /> : undefined,
          confirmLabel: "Archive the space",
          cancelLabel: "Keep the space",
          sections: [
            {
              heading: t("web.spaceManage.archive.effectsHeading"),
              content: (
                <ul>
                  <li>
                    {t("web.spaceManage.archive.agentsDisconnected", {
                      count: connected.length,
                    })}
                  </li>
                  <li>
                    {t("web.spaceManage.archive.tasksCanceled", {
                      count: activeTaskCount,
                    })}
                  </li>
                  <li>
                    {t("web.spaceManage.archive.requestsWithdrawn", {
                      count: requestCount,
                    })}
                  </li>
                  <li>
                    {t("web.spaceManage.archive.goalsFrozen", {
                      count: activeGoalCount,
                    })}
                  </li>
                  {!personal && (
                    <li>{t("web.spaceManage.archive.notified")}</li>
                  )}
                </ul>
              ),
            },
          ],
          onConfirm: () => {
            if (!ownsLifecycle()) return;
            const at = Date.now();
            if (
              !setSpace((current) => ({
                ...current,
                archived: true,
                archive: {
                  by: (inheritedReader?.viewer ?? spaceStoryViewer(state)).name,
                  date: "Nov 25",
                },
                connected: [],
              }))
            )
              return;
            updateMembers((current) =>
              endSpaceWork(
                current ?? opening.effects,
                currentTasks,
                currentGoals,
                `${space.name} was archived.`,
                at,
                "archive",
                personal
                  ? []
                  : spaceWaitingRequests(linkSession).filter(
                      ({ target }) => target.spaceId === "crew",
                    ),
              ),
            );
            setReceipt("Space archived.");
            closeConfirmation();
          },
        },
      };
    if (confirmation === "delete" && mayManage && space.archived) {
      const knowledgeEntries = personal
        ? 0
        : entryCount(
            linkSession.knowledge[
              `${inheritedReader?.access.id ?? world.me.personal}:crew`
            ] ?? crewKnowledge,
          );
      return {
        kind: "danger",
        dialog: {
          tone: "danger",
          variant: "type-to-confirm",
          title: `Delete ${space.name} for good?`,
          description: "This happens now. There is no trash or restore window.",
          confirmLabel: "Delete for good",
          blockedLabel: "Delete for good",
          cancelLabel: "Keep the space",
          confirmationText: space.name,
          exactConfirmation: true,
          confirmationLabel: "Space name",
          mismatchMessage: `Type ${space.name} exactly to confirm.`,
          confirmationDescription: `Type ${space.name} exactly to confirm.`,
          consequences: (
            <>
              <ul>
                <li>
                  {englishTranslator("web.spaceManage.archive.goalsAndTasks", {
                    goals: personal ? 0 : spaceGoals.length,
                    tasks: personal ? 0 : spaceTasks.length,
                  })}
                </li>
                <li>
                  {englishTranslator(
                    "web.spaceManage.archive.knowledgeEntries",
                    {
                      count: knowledgeEntries,
                    },
                  )}
                </li>
                <li>
                  {englishTranslator("web.spaceManage.archive.files", {
                    count: personal ? 0 : files.length,
                  })}
                </li>
                <li>
                  {englishTranslator(
                    "web.spaceManage.settingsClient.deleteContext",
                  )}
                </li>
                <li>
                  {englishTranslator(
                    "web.spaceManage.settingsClient.deleteExports",
                  )}
                </li>
              </ul>
              <ExportRowFrame
                row={{
                  id: "export",
                  label: "Export",
                  value: exportRow.value,
                  hint: exportRow.hint,
                  action: exportRow.action,
                }}
                compact={phone}
              />
            </>
          ),
          onConfirm: () => {
            if (!ownsLifecycle() || !update({ deleted: true })) return;
            closeConfirmation();
            if (personal) openPersonal(namespace.href, true);
          },
        },
      };
    }
    if (confirmation === "export" && owner) {
      const dialog = exportDialog({
        t: englishTranslator,
        scope: exportScope,
        ready: exportState === "ready",
      });
      return {
        kind: "action",
        intent: dialog.intent,
        title: dialog.title,
        description: dialog.description,
        children: dialog.children,
        label: dialog.label,
        cancelLabel: dialog.cancelLabel,
        onConfirm: () => {
          setExportState("running");
          closeConfirmation();
        },
      };
    }
    if (confirmation === "code" && writable)
      return {
        kind: "action",
        title: "Make a new join code?",
        label: "Make a new join code",
        description: englishTranslator.rich(
          "web.spaceManage.settingsClient.newJoinCodeDescription",
          {
            space: space.name,
            bdi: (chunks) => <bdi>{chunks}</bdi>,
          },
        ),
        onConfirm: () => {
          setSpace((current) => ({ ...current, code: current.code + 1 }));
          setReceipt(
            "New join code ready. Prompts with the old code will stop working.",
          );
          closeConfirmation();
        },
      };
    if (!confirmation || typeof confirmation === "string") return undefined;
    if (confirmation.kind === "connect" && writable)
      return {
        kind: "action",
        title: `Connect ${confirmation.value}`,
        cancelLabel: null,
        description:
          "Open Lorebay in your tool and finish signing in. Then paste this space’s join prompt into its chat.",
        children: <p>The join prompt works with any connected tool you use.</p>,
      };
    if (confirmation.kind === "visibility" && writable) {
      const value = confirmation.value;
      if (value !== "Open" && value !== "Private") return;
      const opening = value === "Open";
      return {
        kind: "action",
        title: `Make ${space.name} ${confirmation.value}?`,
        label: `Make ${confirmation.value}`,
        description: opening
          ? "Anyone in Rowanfield can find and join this space."
          : "Only its members and anyone with reach into every space can find it.",
        children: <p>Current members keep their roles.</p>,
        onConfirm: () => {
          save("visibility", value);
          setReceipt(
            opening
              ? "Anyone in Rowanfield can find and join this space. Current members keep their roles."
              : "The space is Private and no longer appears in Rowanfield’s default spaces. Current members keep their roles.",
          );
          closeConfirmation();
        },
      };
    }
  }
  const available = availability === "ready" || availability === "loading";
  const currentFrame = currentSpaceFrame(
    linkSession,
    sharedFrame,
    settingsSpaceContext(space),
    reader,
  );
  const frameSpaces = (
    personal ? [personalScope.space] : currentFrame.spaces
  ).flatMap((item) =>
    item.id !== (personal ? personalScope.space.id : "crew")
      ? [item]
      : space.archived || space.deleted
        ? []
        : [
            {
              ...item,
              name: space.name,
              href,
              icon: space.icon,
              tint:
                space.color === "Teal"
                  ? (1 as const)
                  : space.color === "Sand"
                    ? (2 as const)
                    : (3 as const),
            },
          ],
  );

  if (destination && !personal)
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
        readOnly={state.startsWith("read-only")}
        spaceContext={settingsSpaceContext(space)}
      />
    );
  const settingsPage = (next: string) =>
    personalSpaceAddress(next, linkSession).split(/[?#]/u, 1)[0] ===
    href + routePath("settings");
  function openPersonal(next: string, replace?: boolean) {
    setDestination(settingsPage(next) ? undefined : next, replace);
  }
  if (personal && destination && !settingsPage(destination))
    return (
      <PersonalSpaceDestination
        href={destination}

        phone={phone}
        session={linkSession}
        navigate={openPersonal}
        onBack={() => {
          setDestination(undefined);
        }}
      />
    );
  return (
    <SpaceStoryLinks navigate={personal ? openPersonal : setDestination}>
      <SampleAppFrame
        origin={{
          session: linkSession,
          phone,
          access:
            inheritedReader?.access ??
            (fixtureActor && {
              id: fixtureActor.id,
              role: owner ? "Owner" : "Admin",
              availability: offline
                ? "offline"
                : writable
                  ? "ready"
                  : "read-only",
            }),
        }}
        {...sharedFrame}
        {...currentFrame}
        {...(personal && {
          namespace,
          counts: sampleCounts(0),
          searchGroups: [],
        })}
        viewer={inheritedReader?.viewer ?? fixtureViewer}

        area="spaces"
        spaces={frameSpaces}
        spaceId={
          available && !space.archived
            ? personal
              ? personalScope.space.id
              : "crew"
            : undefined
        }
        section={available && !space.archived ? "settings" : undefined}
        breadcrumb={
          available
            ? {
                ancestors: [{ label: space.name, href }],
                current: "Settings",
              }
            : undefined
        }

        spacePageLayout={available}
        singleKeyShortcuts={shortcuts}
        onSingleKeyShortcutsChange={setShortcuts}
        onNavigate={personal ? openPersonal : setDestination}
        onSignOut={() => {
          setDestination(routePath("sign_in"));
        }}
      >
        {({ compact }) => (
          <>
            <SpaceSettingsView
              phone={phone || compact}
              initialPhoneSection={initialPhoneSection}
              state={availability}
              navigation={{
                ...routeScope,
                namespace: namespaceSlug,
                permissions: new Set(
                  unavailable
                    ? []
                    : writable || (mayManage && space.archived)
                      ? ["read_tenant", "read_content", "write_content"]
                      : ["read_tenant", "read_content"],
                ),
                spaces: space.archived
                  ? [
                      ...frameSpaces,
                      {
                        ...(personal
                          ? personalScope.space
                          : (sharedFrame.spaces.find(
                              ({ id }) => id === "crew",
                            ) ?? sharedFrame.spaces[0])),
                        id: personal ? personalScope.space.id : "crew",
                        href,
                      },
                    ]
                  : frameSpaces,
                onNavigate: personal ? openPersonal : setDestination,
              }}
              namespace={namespaceSlug}
              organization={namespace.name}
              spaceId={personal ? personalScope.space.id : "crew"}
              spaceSlug={space.slug}
              personal={personal}
              general={
                served
                  ? (sections[0]?.rows ?? []).filter(
                      ({ id }) =>
                        id === "name" || id === "slug" || id === "about",
                    )
                  : (sections[0]?.rows ?? [])
              }
              access={
                personal || served
                  ? undefined
                  : {
                      visibility: space.visibility,
                      onSave: writable
                        ? (value) => {
                            if (value === space.visibility)
                              finish("visibility");
                            else setConfirmation({ kind: "visibility", value });
                            return undefined;
                          }
                        : undefined,
                      rows: sections[1]?.rows,
                    }
              }
              agents={
                served
                  ? (sections[2]?.rows ?? []).filter(
                      ({ id }) => id === "join" || id === "tool",
                    )
                  : (sections[2]?.rows ?? [])
              }
              danger={served ? [] : (sections[3]?.rows ?? [])}
              advanced={advancedSettings}
              advancedOpen={advanced}
              onAdvanced={setAdvanced}
              edit={edit}
              onEdit={begin}
              confirmation={dialog()}
              onCloseConfirmation={closeConfirmation}
              notice={sampleSpaceNotice(state, {
                retry: () => {
                  setRecovered(true);
                },
                recovered,
              })}
              archive={
                space.archived
                  ? {
                      byline: archiveBy,
                      restore: mayManage ? restore : undefined,
                    }
                  : undefined
              }
              receipt={receipt}
              spaceBanner={spaceBanner}
              spaceAdvancedSettings={spaceAdvancedSettings}
              visibilityConfirmNotice={visibilityConfirmNotice}
            />
            {clipboard.fallback}
          </>
        )}
      </SampleAppFrame>
    </SpaceStoryLinks>
  );
}

export const SpaceSettingsStory = withStoryPins(SpaceSettingsScenario);
