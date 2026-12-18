import { routePath } from "../routes";
import { requiredFixture } from "./required-fixture";
import type { DirectorySpace } from "@lorebay/ui/space-card";
import { world } from "@lorebay/ui/story-data";

type Space = Omit<DirectorySpace, "href">;
type Health = Space["goals"][number];
const healthOrder = [
  "off-track",
  "blocked",
  "at-risk",
  "update-missing",
  "on-track",
  "proposed",
] as const;
const ownerName = requiredFixture(
  world.people.find(({ id }) => id === "jordan"),
  "Jordan Ellis",
).name;
export const orgName = world.org.name;
export const orgPath = routePath("namespace", { namespace: world.org.slug });
export const directoryHref = (id: string, namespace = orgPath) =>
  `${namespace}/${id}`;

const about: Record<string, string> = {
  crew: "The Crew plan, help center and launch.",
  ops: "Day-to-day operations and field support.",
  research: "Customer calls, trials and what we learn.",
};
export const spaceMemberFaces: Record<string, readonly string[]> = {
  crew: ["Elena Ortiz", "Miles Carter", "Priya Nair", "Dana Brooks"],
  ops: ["Elena Ortiz", "Alex Novak", "Dana Brooks"],
  research: ["Elena Ortiz", "Miles Carter", "Alex Novak"],
};
const worldHealth: Readonly<Record<string, Health>> = {
  off: "off-track",
  risk: "at-risk",
  on: "on-track",
};
const yours: Space[] = world.spaces
  .slice()
  .sort(
    (first, second) =>
      ["crew", "ops", "research"].indexOf(first.id) -
      ["crew", "ops", "research"].indexOf(second.id),
  )
  .map((space) => ({
    ...space,
    joined: true,
    visibility: space.id === "research" ? "Private" : "Open",
    about: about[space.id],
    faces: spaceMemberFaces[space.id],
    goals: world.goals
      .filter((goal) => goal.space === space.id)
      .flatMap((goal) => worldHealth[goal.state] ?? []),
    entries: 120,
    waiting: 0,
    changed: false,
  }));

const handbook: Space = {
  id: "company-handbook",
  name: "Company handbook",
  icon: "layers",
  tint: 2,
  about: "How we work at Rowanfield.",
  people: 9,
  agents: 2,
  entries: 120,
  joined: false,
  visibility: "Open",
  goals: [],
  waiting: 0,
  changed: false,
};
const training: Space = {
  id: "partner-training",
  name: "Partner training",
  icon: "flag",
  tint: 3,
  about: "Training and rollout notes for field-service partners.",
  people: 5,
  agents: 1,
  entries: 36,
  joined: false,
  visibility: "Open",
  goals: [],
  waiting: 0,
  changed: false,
};
const privateSpace: Space = {
  id: "commercial-planning",
  name: "Commercial planning",
  icon: "lock",
  tint: 1,
  joined: false,
  visibility: "Private",
  goals: [],
  waiting: 0,
  changed: false,
};
const archivedSpace: Space = {
  id: "field-pilot",
  name: "Field pilot",
  icon: "flag",
  tint: 2,
  about: "Notes and outcomes from the first field trial.",
  people: 6,
  agents: 0,
  joined: true,
  visibility: "Open",
  archived: { by: ownerName, date: "Nov 19" },
  goals: ["on-track", "at-risk"],
  waiting: 0,
  changed: false,
  faces: ["Jordan Ellis", "Elena Ortiz", "Alex Novak"],
};

const stressNames = [
  "Operations, Procurement and Partnerships · Müller GmbH",
  "Исследования клиентов и поддержка партнёров",
  "Recherche, accompagnement et déploiement international",
  "أبحاث العملاء وتدريب الشركاء في المناطق الميدانية",
  "Έρευνα πελατών και εκπαίδευση συνεργατών",
  "Regional dispatch",
  "Service reliability",
  "Partner onboarding",
];
const stressRoster = [
  "Éléonore de Saint-Jean",
  "Олександра Коваленко",
  "ريم السعدي",
  "Miles Carter",
];
const stressSpaces: Space[] = Array.from({ length: 118 }, (_, index) => ({
  id: `field-team-${String(index + 1)}`,
  name:
    index < stressNames.length
      ? (stressNames[index] ?? "Crew launch")
      : `${String(stressNames[5 + (index % 3)])} · Team ${String(index + 1)}`,
  icon: (["wrench", "layers", "flag"] as const)[index % 3] ?? "layers",
  tint: index % 3 === 0 ? 1 : index % 3 === 1 ? 2 : 3,
  about:
    index === 0
      ? "Keep procurement, field operations and partner rollout aligned across regions."
      : "Plans and notes for the field teams.",
  people: index ? 3 + (index % 10) : 42,
  agents: index === 0 ? 40 : 0,
  faces: stressRoster,
  joined: true,
  visibility: index % 7 === 0 ? "Private" : "Open",
  goals: Array.from(
    { length: index === 0 ? 28 : index <= 38 ? 3 : 2 },
    (_, goal) => {
      if (index < 5 && goal === 0) return "off-track";
      if (index === 0 && goal < 3) return "blocked";
      return (
        healthOrder[[2, 3, 4, 4, 4, 4, 5][(index + goal) % 7] ?? 4] ??
        "on-track"
      );
    },
  ),
  waiting: index === 0 ? 12 : 0,
  changed: index === 0,
}));

const joinableSpaces: Space[] = [
  ...stressNames,
  "Accounts payable",
  "Benefits and wellbeing",
  "Customer onboarding",
  "Design system",
  "Hiring",
  "Quarterly planning",
].map((name, index) => ({
  ...training,
  id: `joinable-${String(index + 1)}`,
  name,
  icon: (["wrench", "layers", "flag"] as const)[index % 3] ?? "layers",
  tint: index % 3 === 0 ? 1 : index % 3 === 1 ? 2 : 3,
  people: index ? 3 + index : 1240,
  agents: index ? index % 4 : 340,
}));

export function afterJoining(space: Space, viewer: string): Space {
  const former = yours.find(({ id }) => id === space.id);
  return {
    ...space,
    joined: true,
    icon: space.icon === "lock" ? "flag" : space.icon,
    about: space.about ?? "Planning and notes for commercial work.",
    people: (space.people ?? 7) + 1,
    agents: space.agents ?? 2,
    goals: former?.goals ?? [],
    entries: former?.entries ?? space.entries ?? 54,
    faces: [
      viewer,
      ...(
        former?.faces ??
        (space.id === "company-handbook"
          ? [ownerName, "Priya Nair"]
          : ["Miles Carter", "Dana Brooks"])
      ).filter((name) => name !== viewer),
    ],
  };
}

export function initialSpaces(state: string, worst: boolean): Space[] {
  if (state === "empty" || state === "empty-member" || state === "loading")
    return [];
  if (state === "no-memberships") return [handbook, training];
  if (state === "many-joinable") return [...yours, ...joinableSpaces];
  if (worst) return [...stressSpaces, handbook, training];
  const memberSpaces = yours
    .map((space) => {
      if (state === "no-goals" && space.id === "research")
        return { ...space, goals: [], entries: 120 };
      if (state === "off-track-blocked" && space.id === "crew")
        return { ...space, goals: [...space.goals, "blocked" as const] };
      if (state === "changes-waiting" && space.id === "ops")
        return { ...space, changed: true, waiting: 2 };
      if (
        (state === "left-crew" && space.id === "crew") ||
        (state === "viewer" && space.id !== "crew")
      )
        return withoutMembership(space);
      return space;
    })
    .filter((space) => space.joined || space.visibility === "Open");
  if (state === "three") return [...memberSpaces, archivedSpace];
  if (
    state === "served" ||
    state === "creating" ||
    state === "address-taken-elsewhere"
  )
    return yours;

  const discoverable = [
    state === "joined" || state === "joined-switcher"
      ? afterJoining(handbook, world.me.name)
      : handbook,
    training,
  ];
  return [
    ...memberSpaces,
    ...discoverable,
    ...(state === "viewer" ? [] : [archivedSpace]),
    ...(["owner", "owner-join", "owner-join-refused"].includes(state)
      ? [privateSpace]
      : []),
  ];
}

function withoutMembership(space: Space): Space {
  if (!space.joined) return space;
  return {
    ...space,
    joined: false,
    faces: undefined,
    people:
      space.people === undefined ? undefined : Math.max(0, space.people - 1),
    agents:
      space.agents === undefined ? undefined : Math.max(0, space.agents - 1),
    goals: [],
    entries: undefined,
    waiting: 0,
    changed: false,
  };
}
