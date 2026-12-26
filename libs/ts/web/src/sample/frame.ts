import { surfaces } from "../api/discovery";
import { matchRoute, routePath } from "../routes";
import type { RouteNavigation } from "../shell/route-navigation";
import { world } from "@lorebay/ui/story-data";
import type { AppFrameProps, FrameSpace } from "../shell/app-frame";
import { frameSearchGroups } from "./frame-search-data";
import { pinnedFirst } from "./space-order";

/** Every release gate the shared web knows, for stories of a server that releases them all. */
export const everySurface: ReadonlySet<string> = new Set(surfaces);

type FrameSample = Omit<
  AppFrameProps,
  | "children"
  | "onSearchSelect"
  | "onCreateSpace"
  | "onNavigate"
  | "onSignOut"
  | "singleKeyShortcuts"
  | "onSingleKeyShortcutsChange"
> &
  Required<Pick<AppFrameProps, "searchGroups">>;

const namespace = {
  id: "ns-rowanfield",
  name: world.org.name,
  initial: world.org.initial,
  href: routePath("namespace", { namespace: world.org.slug }),
};
const viewer = {
  name: world.me.name,
  initial: world.me.initial,
  email: world.me.email,
};
const waiting = world.requests.filter(({ id }) =>
  ["r1", "r2", "r3"].includes(id),
);
const spaces: readonly FrameSpace[] = world.spaces.map((space) => ({
  id: space.id,
  name: space.name,
  icon: space.icon,
  tint: space.tint,
  lead: space.lead ?? false,
  href: routePath("space", { namespace: world.org.slug, space: space.id }),
  waiting: waiting.filter((request) => request.space === space.id).length,
  changed: space.id === "ops",
}));

const namespaceCrumb = { label: namespace.name, href: namespace.href };
const researchCrumb = {
  label: "Customer research",
  href: routePath("space", { namespace: world.org.slug, space: "research" }),
};

export const sharedFrame: FrameSample = {
  released: everySurface,
  rail: ["home", "search", "inbox", "feed", "spaces", "agents"],
  namespace,
  viewer,
  area: "spaces",
  counts: sampleCounts(waiting.length, spaces),
  searchGroups: frameSearchGroups(everySurface),
  spaces,
  spaceId: "research",
  section: "overview",
  breadcrumb: { ancestors: [researchCrumb], current: "Overview" },
};

const hiddenSpaceSections: ReadonlySet<string> = new Set([
  "overview",
  "files_page",
  "activity",
  "space_settings",
]);

export const fewerSectionsFrame: FrameSample = {
  ...sharedFrame,
  released: new Set(
    [...everySurface].filter((surface) => !hiddenSpaceSections.has(surface)),
  ),
  section: "goals",
  breadcrumb: { ancestors: [researchCrumb], current: "Goals" },
};

export function sampleCounts(
  waiting: number,
  spaces: readonly FrameSpace[] = [],
) {
  return {
    waiting,
    unread: waiting,
    spaces: Object.fromEntries(spaces.map(({ id, waiting }) => [id, waiting])),
  };
}

export function spaceReaderFrame(
  frame: FrameSample,
  state: { space: string; lead: boolean; waiting: number },
) {
  const spaces = frame.spaces.map((space) => ({
    ...space,
    lead: space.id === state.space ? state.lead : space.lead,
    waiting: space.id === state.space ? state.waiting : 0,
  }));
  return { spaces, counts: sampleCounts(state.waiting, spaces) };
}

export function adjustTaskWaiting(
  frame: Pick<FrameSample, "spaces" | "counts">,
  spaceId: string,
  delta: number,
) {
  if (!delta) return frame;
  const spaces = frame.spaces.map((space) =>
    space.id === spaceId
      ? { ...space, waiting: Math.max(0, space.waiting + delta) }
      : space,
  );
  return {
    spaces,
    counts: {
      ...frame.counts,
      waiting: Math.max(0, frame.counts.waiting + delta),
      spaces: sampleCounts(0, spaces).spaces,
    },
  };
}

const additionalSpaces = [
  "Partnerships",
  "Field service operations",
  "Adoption research",
  "Sales enablement",
  "Customer advisory board",
  "Dispatch workflows",
  "Onboarding",
  "Lakeshore pilot",
  "Partner training",
  "Launch readiness",
  "Operations, Procurement and Partnerships · Müller GmbH",
] as const;

export const manySpacesFrame: FrameSample = {
  ...sharedFrame,
  spaces: [
    ...spaces,
    ...additionalSpaces.map((name, index): FrameSpace => {
      const id = `team-${String(index + 1)}`;
      return {
        id,
        name,
        icon: "wrench",
        tint: 3,
        href: routePath("space", { namespace: world.org.slug, space: id }),
        waiting: 0,
        changed: false,
        lead: false,
      };
    }),
  ],
};

export const noSpacesFrame: FrameSample = {
  ...sharedFrame,
  counts: sampleCounts(0),
  spaces: [],
  searchGroups: frameSearchGroups(everySurface, { allowedSpaces: [] }),
  spaceId: undefined,
  section: undefined,
  breadcrumb: { ancestors: [namespaceCrumb], current: "All spaces" },
};

export const sampleHelpEmail = "help@lorebay.example.com";

export const phoneFrame: FrameSample = {
  ...sharedFrame,
  spaceId: "ops",
  searchGroups: frameSearchGroups(everySurface, { spaceId: "ops" }),
  section: "tasks",
  breadcrumb: {
    ancestors: [
      {
        label: "Ops & support",
        href: routePath("space", { namespace: world.org.slug, space: "ops" }),
      },
    ],
    current: "Tasks",
  },
};

export const arrangeFrame: FrameSample = {
  ...sharedFrame,
  spaceId: "crew",
  section: "overview",
  searchGroups: frameSearchGroups(everySurface, { spaceId: "crew" }),
  spaces: pinnedFirst(spaces, ["crew"]),
  breadcrumb: {
    ancestors: [
      {
        label: "Crew launch",
        href: routePath("space", { namespace: world.org.slug, space: "crew" }),
      },
    ],
    current: "Overview",
  },
};

export const arrangeManyFrame: FrameSample = {
  ...arrangeFrame,
  spaces: pinnedFirst(manySpacesFrame.spaces, ["crew", "team-8"]),
};

const opsSpace = spaces.find(({ id }) => id === "ops");
if (!opsSpace)
  throw new Error("Ops & support is missing from the Rowanfield cast.");
export const joinableSpace = opsSpace;

export const joinableFrame: FrameSample = {
  ...arrangeFrame,
  spaceId: undefined,
  section: undefined,
  breadcrumb: undefined,
  spaces: arrangeFrame.spaces.filter(({ id }) => id !== joinableSpace.id),
};

export function logoFrame(frame: FrameSample, logo: string): FrameSample {
  return { ...frame, namespace: { ...frame.namespace, logo } };
}

export function sampleNavigation(
  frame: Pick<
    AppFrameProps,
    "namespace" | "spaces" | "released" | "restrictedTo"
  >,
  onNavigate?: (href: string) => void,
  writable = false,
): RouteNavigation {
  const namespace = matchRoute(frame.namespace.href)?.params.namespace;
  const permissions = new Set(
    frame.spaces.length ? ["read_tenant", "read_content"] : ["read_tenant"],
  );
  if (writable && frame.spaces.length) permissions.add("write_content");
  return {
    namespace,
    permissions,
    spaces: frame.spaces,
    released: frame.released,
    restrictedTo: frame.restrictedTo,
    onNavigate,
  };
}
