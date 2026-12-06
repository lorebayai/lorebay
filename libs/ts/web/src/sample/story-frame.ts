import type { AppFrameProps } from "../shell/app-frame";
import type { SettingsFrameData } from "../shell/settings-frame";
import type { CommandPaletteItem } from "@lorebay/ui/command-palette";
import { world } from "@lorebay/ui/story-data";
import { matchRoute, routePath } from "../routes";
import type { DestinationOrigin } from "./sample-destination";
import { sampleCounts } from "./frame";
import { contentWritable, spaceLead } from "./space-access";
import { rosterFixtures } from "./space-members";
import {
  currentStoryReader,
  sampleReader,
  signedInCanCreateSpace,
  storyOrganizationRole,
  storySpaceMembership,
} from "./story-account";
import type { SignedInStoryReader } from "./space-story-route";
import type { StorySession } from "./story-session";

type FrameScope = Pick<
  AppFrameProps,
  | "viewer"
  | "namespace"
  | "spaces"
  | "spaceId"
  | "section"
  | "accountLinks"
  | "counts"
> &
  Pick<SettingsFrameData, "settingsNamespace">;

const orgHref = routePath("namespace", { namespace: world.org.slug });

export function storyFrameNamespaceSettings(
  frame: Pick<FrameScope, "namespace" | "viewer" | "spaceId">,
  origin: DestinationOrigin & { session: StorySession },
) {
  const match = matchRoute(frame.namespace.href);
  if (match?.id !== "namespace") return;
  const slug = match.params.namespace;
  const reader =
    origin.signedIn ?? sampleReader(frame.viewer, origin.access, frame.spaceId);
  if (!slug || !reader) return;
  if (slug === reader.personal)
    return {
      slug,
      kind: "personal",
      permissions: new Set(["read_tenant"]),
    } satisfies SettingsFrameData["settingsNamespace"];
  const role = storyOrganizationRole(origin.session, reader, slug);
  if (!role) return;
  return {
    slug,
    kind: "org",
    permissions: new Set(
      role === "Admin"
        ? [
            "read_tenant",
            "manage_tenant",
            "manage_members",
            "manage_agents",
            "read_audit_log",
            "export_org",
          ]
        : ["read_tenant"],
    ),
  } satisfies SettingsFrameData["settingsNamespace"];
}

function liveSpaces(
  frame: FrameScope,
  session: StorySession,
  reader: SignedInStoryReader,
) {
  const memberStates = [
    session.members.state,
    session.opsMembers.state,
    session.researchMembers.state,
    session.partnerMembers.state,
  ];
  const actor = reader.access.id;
  const changedMembership =
    session.account.roles[`${world.org.slug}:${actor}`] !== undefined;
  return frame.spaces.flatMap((space) => {
    const access = storySpaceMembership(session, reader, space.id);
    if (!access) return [];
    const changedRole =
      changedMembership ||
      memberStates.some(
        (state) =>
          state?.spaceId === space.id && state.changedRoles?.has(actor),
      );
    return changedRole
      ? [{ ...space, lead: contentWritable(access) && spaceLead(access) }]
      : [space];
  });
}

export function storyFrameScope(
  frame: FrameScope,
  session: StorySession,
  reader: SignedInStoryReader,
): FrameScope {
  const spaces =
    frame.namespace.href === orgHref
      ? liveSpaces(frame, session, reader)
      : frame.spaces;
  const spaceId = spaces.some(({ id }) => id === frame.spaceId)
    ? frame.spaceId
    : undefined;
  return {
    ...frame,
    viewer: reader.viewer,
    spaces,
    spaceId,
    section: spaceId ? frame.section : undefined,
    counts: {
      ...frame.counts,
      spaces: sampleCounts(0, spaces).spaces,
    },
    settingsNamespace: storyFrameNamespaceSettings(frame, {
      session,
      signedIn: reader,
    }),
  };
}

type CatalogFrame = FrameScope &
  Pick<
    AppFrameProps,
    "searchGroups" | "searchRecent" | "onCreateSpace" | "onNavigate"
  >;

export function sampleSearchFrame<T extends CatalogFrame>(
  frame: T,
  origin?: DestinationOrigin,
) {
  const reader =
    origin?.signedIn ??
    sampleReader(frame.viewer, origin?.access, frame.spaceId);
  if (!reader) return frame;
  const session = origin?.session;
  const current = session ? currentStoryReader(session, reader) : reader;
  const membershipChanged = Object.keys(session?.account.roles ?? {}).some(
    (key) => key.endsWith(`:${reader.access.id}`),
  );
  const scope = session ? storyFrameScope(frame, session, current) : undefined;
  if (frame.namespace.href !== orgHref)
    return scope ? { ...frame, ...scope } : frame;
  const spaces =
    scope?.spaces ??
    frame.spaces.filter(
      ({ id }) =>
        id === reader.fixtureSpace ||
        !world.spaces.some((space) => space.id === id) ||
        Boolean(
          reader.organizationRole &&
          rosterFixtures("default", id).some(
            (row) => row.id === reader.access.id && !row.left,
          ),
        ),
    );
  const allowSpace = (item: CommandPaletteItem & { space?: string }) =>
    !item.space || spaces.some(({ id }) => id === item.space);
  return {
    ...frame,
    ...scope,
    spaces,
    ...(frame.spaceId &&
      frame.spaces.some(({ id }) => id === frame.spaceId) &&
      !spaces.some(({ id }) => id === frame.spaceId) && {
        spaceId: undefined,
        section: undefined,
      }),
    onCreateSpace:
      membershipChanged && !signedInCanCreateSpace(current)
        ? undefined
        : frame.onCreateSpace,
    searchGroups: frame.searchGroups?.map((group) => ({
      ...group,
      items: group.items.filter(allowSpace),
    })),
    searchRecent: frame.searchRecent?.filter(allowSpace),
  };
}
