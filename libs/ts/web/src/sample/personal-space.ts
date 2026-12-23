import { routePath } from "../routes";
import { sampleBases } from "./ways-in";
import type { RosterPerson } from "../views/spaces/spaces/members/members-model";
import type { FrameSpace } from "../shell/app-frame";
import { agent, world } from "@lorebay/ui/story-data";
import { requiredFixture } from "./required-fixture";
import { initialMemberState, type MemberState } from "./space-access";
import type { SpaceData } from "./space-settings-story";

export const personalSpaceNamespace = {
  name: `${world.me.name}'s org`,
  person: world.me.name,
  initial: world.me.initial,
  href: routePath("namespace", { namespace: world.me.personal }),
};

export const personalSpace = {
  id: "field-notes",
  name: "Field notes",
  icon: "tag",
  tint: 1,
  lead: true,
  waiting: 0,
  changed: false,
  href: routePath("space", {
    namespace: world.me.personal,
    space: "field-notes",
  }),
} satisfies FrameSpace;

export const personalSpaceAbout = "Collect notes from field research.";

export type PersonalStart = "field-notes" | "no-space" | "first-space";

export const firstPersonalSpaceName = "Launch notes";

export function personalSpaceData(
  name: string,
  about = "",
  connected: readonly string[] = [],
): SpaceData {
  return {
    name,
    slug:
      name
        .trim()
        .toLowerCase()
        .normalize("NFKD")
        .replace(/\p{Mark}/gu, "")
        .replace(/[^a-z0-9]+/gu, "-")
        .replace(/^-|-$/gu, "") || "space",
    formerSlugs: [],
    about,
    icon: "tag",
    color: "Teal",
    visibility: "Open",
    personRole: "Contributor",
    invites: "Owners and admins",
    agentRole: "Contributor",
    approval: "Joins at once",
    tool: connected.length ? "Claude Code" : "",
    code: 0,
    archived: false,
    deleted: false,
    connected,
  };
}

export function personalSpaceId(
  record: Pick<SpaceData, "slug" | "formerSlugs">,
) {
  return record.formerSlugs[0] ?? record.slug;
}

export function personalSpaceJoinCode(
  record: Pick<SpaceData, "slug" | "formerSlugs" | "code">,
) {
  const id = personalSpaceId(record).slice(0, 24);
  return record.code === 0 ? `${id}-48q` : `${id}-${String(62 + record.code)}h`;
}

export function personalSpaceJoinPrompt(
  { name }: Pick<FrameSpace, "name">,
  code: string,
  namespace = world.me.personal,
) {
  return [
    `Join ${name} in ${personalSpaceNamespace.name} at ${sampleBases.mcp}/${namespace}. Join code ${code}.`,
    "Keep this space’s material in this space.",
  ].join("\n");
}

export const personalSpaceHolder: RosterPerson = {
  id: world.me.personal,
  name: world.me.name,
  role: "Owner",
  joined: "Nov 25",
  tasks: [],
  agents: [
    {
      id: "fern",
      name: "Fern",
      harness: "Claude Code",
      tint: 1,
      role: "Contributor",
      status: "Idle",
      reason: "No current work",
      joined: "Nov 25",
    },
  ],
};

export const personalSpaceOwner: RosterPerson = {
  ...personalSpaceHolder,
  joined: "Today",
  agents: [],
};

export const fieldNotesSpace: SpaceData = {
  ...personalSpaceData(
    personalSpace.name,
    personalSpaceAbout,
    personalSpaceHolder.agents.map(({ name }) => name),
  ),
  slug: personalSpace.id,
};

export function personalMemberState(
  space: Pick<SpaceData, "slug" | "formerSlugs">,
  holder: RosterPerson,
): MemberState {
  return {
    ...initialMemberState("default", undefined, personalSpaceId(space)),
    rows: [holder],
  };
}

export function personalLandingUpdates() {
  const harbor = requiredFixture(agent("harbor"), "Harbor");
  return [
    {
      id: "launch-notes",
      title: "Launch notes prepared",
      detail: `${harbor.name} prepared the launch notes you approved.`,
    },
  ];
}
