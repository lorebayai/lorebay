import { useRef, useState } from "react";
import { world } from "@lorebay/ui/story-data";
import type { AppearancePreferences } from "../views/account/accounts/appearance/appearance-view";
import type {
  BrowserSession,
  SecurityMethod,
} from "../views/account/accounts/sign-in-and-security/security-model";
import type { AppFrameProps } from "../shell/app-frame";
import type { TokenRecord } from "../views/account/accounts/tokens/token-model";
import type { SpaceAccess } from "./space-access";
import type { SignedInStoryReader, StorySession } from "./space-story-route";
import { rosterFixtures } from "./space-members";
import {
  accountTerminals,
  accountTokens,
  accountProviders,
  appearanceFor,
} from "./account";

type Credential = {
  record: TokenRecord;
  namespaceId: string;
  spaceId?: string;
};

type MembershipChange = (typeof world.members)[number]["role"] | null;
export type StoryAdminGrant = Readonly<{
  namespaceId: string;
  actorId: string;
  targetId: string;
  role: "Admin";
  revision: number;
}>;

type StorySecurity = {
  password?: "Used to sign in" | "today";
  google: boolean;
  github: boolean;
  authenticator?: { since: string; backupCodesLeft: number };
  browsers: readonly BrowserSession[];
};

export type StoryAppearance = AppearancePreferences & {
  themeSelected: boolean;
};

const defaultAppearance: StoryAppearance = {
  ...appearanceFor("default"),
  themeSelected: false,
};

export function useStoryAccount() {
  const [appearances, setAppearances] = useState<
    ReadonlyMap<string, StoryAppearance>
  >(() => new Map());
  const [security, setSecurity] = useState<ReadonlyMap<string, StorySecurity>>(
    () => new Map(),
  );
  function updateAppearance(
    reader: SignedInStoryReader,
    update: (current: StoryAppearance) => StoryAppearance,
  ) {
    const id = reader.access.id;
    setAppearances((current) =>
      new Map(current).set(id, update(current.get(id) ?? defaultAppearance)),
    );
  }
  function updateSecurity(
    reader: SignedInStoryReader,
    update: (current: StorySecurity) => StorySecurity,
  ) {
    const id = reader.access.id;
    setSecurity((current) =>
      new Map(current).set(id, update(current.get(id) ?? seedSecurity(reader))),
    );
  }
  const [roles, setRoles] = useState<
    Readonly<Record<string, MembershipChange>>
  >({});
  const currentRoles = useRef(roles);
  const revisions = useRef<Readonly<Record<string, number>>>({});
  const [credentials, setCredentials] = useState<
    Readonly<Record<string, readonly Credential[]>>
  >({});
  function currentRole(namespace: string, memberId: string) {
    if (namespace !== world.org.slug) return;
    const key = `${namespace}:${memberId}`;
    return Object.hasOwn(currentRoles.current, key)
      ? currentRoles.current[key]
      : world.members.find(({ id }) => id === memberId)?.role;
  }
  function roleRevision(namespace: string, memberId: string) {
    return revisions.current[`${namespace}:${memberId}`] ?? 1;
  }
  function setRole(
    namespace: string,
    memberId: string,
    role: MembershipChange,
  ) {
    if (currentRole(namespace, memberId) === role) return;
    const key = `${namespace}:${memberId}`;
    const next = { ...currentRoles.current, [key]: role };
    currentRoles.current = next;
    revisions.current = {
      ...revisions.current,
      [key]: roleRevision(namespace, memberId) + 1,
    };
    setRoles(next);
  }
  function grantAdmin({
    namespaceId,
    actorId,
    targetId,
    role,
    revision,
  }: StoryAdminGrant) {
    if (
      actorId === targetId ||
      currentRole(namespaceId, actorId) !== "Admin" ||
      currentRole(namespaceId, targetId) !== "Member" ||
      roleRevision(namespaceId, targetId) !== revision
    )
      return false;
    setRole(namespaceId, targetId, role);
    return true;
  }
  function updateCredentials(
    reader: SignedInStoryReader,
    update: (current: readonly Credential[]) => readonly Credential[],
  ) {
    setCredentials((current) => ({
      ...current,
      [reader.access.id]: update(
        Object.hasOwn(current, reader.access.id)
          ? (current[reader.access.id] ?? [])
          : seedCredentials(reader),
      ),
    }));
  }
  function stopCredentials(
    reader: SignedInStoryReader,
    namespaceId: string,
    name: string,
    spaceId?: string,
  ) {
    updateCredentials(reader, (records) =>
      records.flatMap((entry) =>
        entry.namespaceId === namespaceId &&
        (!spaceId || entry.spaceId === spaceId)
          ? stopCredential(entry, name)
          : [entry],
      ),
    );
  }
  function signOutOtherSessions(reader: SignedInStoryReader) {
    updateSecurity(reader, (current) => ({
      ...current,
      browsers: current.browsers.filter(({ current }) => current),
    }));
    updateCredentials(reader, (records) =>
      records.filter(({ record }) => record.kind === "token"),
    );
  }
  return {
    appearances,
    updateAppearance,
    security,
    updateSecurity,
    roles,
    setRole,
    roleRevision,
    grantAdmin,
    credentials,
    updateCredentials,
    stopCredentials,
    signOutOtherSessions,
  };
}

const people = [...world.people, world.worstCase.long, world.commentAuthor];

export function storyAppearance(
  session: StorySession,
  reader: SignedInStoryReader,
) {
  return session.account.appearances.get(reader.access.id) ?? defaultAppearance;
}

function seedSecurity(reader: SignedInStoryReader): StorySecurity {
  return {
    password: reader.authMethod === "password" ? "Used to sign in" : undefined,
    google: reader.authMethod === "google",
    github: reader.authMethod === "github",
    browsers: reader.fixture
      ? []
      : [
          {
            id: "current",
            name: "This browser",
            lastSignIn: "This sign-in",
            current: true,
          },
        ],
  };
}

export function storySecurity(
  session: StorySession,
  reader: SignedInStoryReader,
) {
  return session.account.security.get(reader.access.id) ?? seedSecurity(reader);
}

export function storySecurityMethods(
  security: StorySecurity,
  email: string,
): SecurityMethod[] {
  const { password, google, github } = security;
  const available = Number(Boolean(password)) + Number(google) + Number(github);
  return [
    {
      method: { kind: "password" },
      value: password,
      change: password ? "change" : "set",
    },
    ...(["google", "github"] as const).map((method): SecurityMethod => {
      const provider = {
        kind: "provider",
        provider: accountProviders[method],
      } as const;
      if (!security[method]) return { method: provider, change: "link" };
      return available === 1
        ? {
            method: provider,
            value: email,
            blockedReason: "You can't unlink your only way to sign in.",
          }
        : { method: provider, value: email, change: "unlink" };
    }),
  ];
}

export function sampleActor(viewer: AppFrameProps["viewer"]) {
  return people.find(({ email }) => email === viewer.email);
}

export function sampleReader(
  viewer: AppFrameProps["viewer"],
  access?: SpaceAccess,
  spaceId?: string,
): SignedInStoryReader | undefined {
  const actor = sampleActor(viewer);
  const id = access?.id ?? actor?.id;
  if (!id) return;
  const organizationRole = world.members.find((entry) => entry.id === id)?.role;
  return {
    viewer,
    access: access ?? {
      id,
      role: spaceId
        ? (rosterFixtures("default", spaceId).find(
            (row) => row.id === id && !row.left,
          )?.role ?? "Viewer")
        : "Viewer",
      availability: "ready",
    },
    organizationRole,
    personal:
      id === world.worstCase.long.id ? world.worstCase.long.personal : id,
    fixture: true,
    fixtureSpace: access ? spaceId : undefined,
  };
}

export function leftStoryOrganization(
  session: StorySession,
  reader: SignedInStoryReader,
  namespaceId = world.org.slug,
) {
  return session.account.roles[`${namespaceId}:${reader.access.id}`] === null;
}

export function storyOrganizationRole(
  session: StorySession,
  reader: SignedInStoryReader,
  namespaceId = world.org.slug,
) {
  if (namespaceId !== world.org.slug) return;
  const id = reader.access.id;
  const override = session.account.roles[`${namespaceId}:${id}`];
  return override === undefined
    ? world.members.find((row) => row.id === id)?.role
    : (override ?? undefined);
}

export function currentStoryReader(
  session: StorySession,
  reader: SignedInStoryReader,
): SignedInStoryReader {
  return {
    ...reader,
    organizationRole: storyOrganizationRole(session, reader),
  };
}

export function signedInCanCreateSpace(reader: SignedInStoryReader) {
  return (
    reader.organizationRole === "Admin" || reader.organizationRole === "Member"
  );
}

export function storyOrganizations(
  session: StorySession,
  reader: SignedInStoryReader,
) {
  const role = storyOrganizationRole(session, reader);
  return role ? [{ id: world.org.slug, name: world.org.name, role }] : [];
}

export function storySpaceMembership(
  session: StorySession,
  reader: SignedInStoryReader,
  spaceId: string,
): SpaceAccess | undefined {
  const role = storyOrganizationRole(session, reader);
  if (
    leftStoryOrganization(session, reader) ||
    (!role && reader.fixtureSpace !== spaceId)
  )
    return;
  const members = {
    crew: session.members,
    ops: session.opsMembers,
    research: session.researchMembers,
    "partner-launch": session.partnerMembers,
  }[spaceId];
  if (
    !members ||
    (spaceId === "partner-launch" && !members.state) ||
    (spaceId === "crew" && session.settings?.deleted)
  )
    return;
  const row = (members.state?.rows ?? rosterFixtures("default", spaceId)).find(
    ({ id }) => id === reader.access.id,
  );
  const fixtureRole =
    reader.fixtureSpace === spaceId ? reader.access.role : undefined;
  if (row?.left || (!row && !fixtureRole)) return;
  const membershipRole = members.state?.changedRoles?.has(reader.access.id)
    ? row?.role
    : (fixtureRole ?? row?.role);
  return {
    ...reader.access,
    role: membershipRole ?? "Viewer",
    availability:
      spaceId === "crew" && session.settings?.archived
        ? "read-only"
        : reader.access.availability,
  };
}

export const partnerSpace = { id: "partner-launch", name: "Partner launch" };

export function membersOf(session: StorySession, space: string) {
  if (space === partnerSpace.id) return session.partnerMembers;
  if (space === "ops") return session.opsMembers;
  if (space === "research") return session.researchMembers;
  return session.members;
}

export function mayReadSpace(
  session: StorySession,
  space: string,
  actorId: string,
) {
  if (space === "crew" && session.settings?.deleted) return false;
  const members = membersOf(session, space);
  const prior = members.state?.rows.find((row) => row.id === actorId);
  if (prior) return !prior.left;
  if (
    space === "research" ||
    (space === "crew" && session.settings?.visibility === "Private")
  ) {
    return rosterFixtures("default", space).some((row) => row.id === actorId);
  }
  return true;
}

export function storySpaceMemberships(
  session: StorySession,
  reader: SignedInStoryReader,
) {
  return [
    ...world.spaces,
    ...(session.partnerMembers.state ? [partnerSpace] : []),
  ].flatMap(({ id, name }) => {
    const access = storySpaceMembership(session, reader, id);
    return access
      ? [
          {
            id,
            name: id === "crew" ? (session.settings?.name ?? name) : name,
            access,
          },
        ]
      : [];
  });
}

function stopCredential(entry: Credential, name: string): Credential[] {
  const { record } = entry;
  if (record.kind !== "token") return [];
  if (record.state === "stopped") return [entry];
  return [
    {
      ...entry,
      record: {
        ...record,
        state: "stopped",
        reason: `stopped: you left ${name}`,
      },
    },
  ];
}

function seedCredentials(reader: SignedInStoryReader): Credential[] {
  if (reader.access.id !== world.me.personal) return [];
  const scopes: Record<string, { namespaceId: string; spaceId?: string }> = {
    "ci-export": { namespaceId: world.org.slug },
    "ops-digest": { namespaceId: world.org.slug, spaceId: "ops" },
    "work-laptop": { namespaceId: world.org.slug },
    "notes-sync": { namespaceId: reader.personal },
    "build-box": { namespaceId: reader.personal },
  };
  return [...accountTokens("default"), ...accountTerminals].flatMap(
    (record) => {
      const scope = scopes[record.id];
      return scope ? [{ record, ...scope }] : [];
    },
  );
}

export function storyCredentials(
  session: StorySession,
  reader: SignedInStoryReader,
) {
  const { credentials } = session.account;
  const records = Object.hasOwn(credentials, reader.access.id)
    ? (credentials[reader.access.id] ?? [])
    : seedCredentials(reader);
  return records.flatMap((entry): Credential[] => {
    const { record, namespaceId, spaceId } = entry;
    const organization =
      namespaceId !== reader.personal
        ? storyOrganizationRole(session, reader, namespaceId)
        : undefined;
    if (namespaceId !== reader.personal && !organization)
      return stopCredential(entry, record.namespace);
    if (
      spaceId &&
      namespaceId === world.org.slug &&
      !storySpaceMembership(session, reader, spaceId)
    )
      return stopCredential(
        entry,
        record.kind === "token" ? (record.space ?? "the space") : "the space",
      );
    return [entry];
  });
}
