import { person, world } from "@lorebay/ui/story-data";
import { useMedia } from "@lorebay/ui/goal-live-road";
import { routePath } from "../routes";
import { settingsCompactViewport } from "../shell/settings-frame";
import { SpaceStorySession } from "./story-session";
import type { StoryAdminGrant } from "./story-account";
import { OrgMembersStory } from "./members-story";
import { initialMemberState, useMemberSession } from "./space-access";
import {
  SpaceStoryDestination,
  type SignedInStoryReader,
  type StorySession,
  useSpaceStoryNavigation,
  useSpaceStorySession,
} from "./space-story-route";
import { sampleUsernameError } from "./profile";
import { personalNamespaceId } from "./personal-space";
import { waysInFixture, type WaysInFixture } from "./ways-in";

const castPeople = [...world.people];
const personalHandles = new Set([
  ...castPeople.map(({ id }) => id),
  world.worstCase.long.id,
  world.worstCase.long.personal,
  world.worstCase.nonLatin.id,
  world.worstCase.org.slug,
]);
const guestHandles = new Map<string, string>();

function guestHandle(email: string, localPart: string) {
  const existing = guestHandles.get(email);
  if (existing) return existing;
  const stem =
    localPart
      .toLowerCase()
      .normalize("NFKD")
      .replace(/\p{Mark}/gu, "")
      .replace(/[^a-z0-9]+/gu, "-")
      .replace(/^-|-$/gu, "") || "account";
  let handle = stem;
  for (
    let index = 2;
    sampleUsernameError(handle) || personalHandles.has(handle);
    index += 1
  ) {
    const suffix = `-${String(index)}`;
    handle = stem.slice(0, 60 - suffix.length).replace(/-+$/u, "") + suffix;
  }
  guestHandles.set(email, handle);
  personalHandles.add(handle);
  return handle;
}

export function waysInIdentity(
  cast: WaysInFixture,
  email = cast.email,
  name?: string,
  authMethod?: SignedInStoryReader["authMethod"],
) {
  const address = email.trim().toLowerCase();
  const fixtureEmail = cast.email.toLowerCase();
  const alias =
    address === fixtureEmail || address === cast.otherEmail.toLowerCase();
  const person =
    alias && cast === waysInFixture.worst
      ? world.worstCase.long
      : castPeople.find(
          (record) =>
            record.email.toLowerCase() === (alias ? fixtureEmail : address),
        );
  const localPart = address.slice(0, address.indexOf("@"));
  const id = person?.id ?? guestHandle(address, localPart);
  const personal =
    id === world.worstCase.long.id ? world.worstCase.long.personal : id;
  const displayName = person?.name ?? name ?? localPart;
  return {
    id,
    personal,
    authMethod,
    name: displayName,
    initial: person?.initial ?? Array.from(displayName)[0] ?? cast.initial,
    email,
  };
}

export type WaysInIdentity = ReturnType<typeof waysInIdentity>;

export function waysInSignedIn(identity: WaysInIdentity): SignedInStoryReader {
  const organizationRole = world.members.find(
    ({ id }) => id === identity.id,
  )?.role;
  return {
    viewer: identity,
    access: {
      id: identity.id,
      role: !organizationRole ? "Viewer" : "Contributor",
      availability: "ready",
    },
    organizationRole,
    authMethod: identity.authMethod,
    personal: identity.personal,
  };
}

export function WaysInSpaceDestination({
  href,

  onBack,
  identity,
  joinedResearch = false,
  session: suppliedSession,
}: {
  href: string;

  onBack: () => void;
  identity?: WaysInIdentity;
  joinedResearch?: boolean;
  session?: StorySession;
}) {
  const [destination, navigate] = useSpaceStoryNavigation(href);
  const signedIn = identity && waysInSignedIn(identity);
  const ownSession = useSpaceStorySession([], undefined, undefined, signedIn);
  const session =
    suppliedSession &&
    (!signedIn ||
      (suppliedSession.personalHolder.id === signedIn.access.id &&
        suppliedSession.personalNamespace.id ===
          personalNamespaceId(signedIn.access.id)))
      ? suppliedSession
      : ownSession;
  const researchMembers = useMemberSession(() => {
    if (!identity || !signedIn || !joinedResearch) return;
    const state = initialMemberState("default", undefined, "research");
    if (!state.rows.some(({ id }) => id === identity.id))
      state.rows.push({
        id: identity.id,
        name: identity.name,
        role: signedIn.access.role,
        joined: "Today",
        tasks: [],
        agents: [],
      });
    return state;
  });
  const phone = useMedia(settingsCompactViewport);
  return (
    <SpaceStoryDestination
      href={destination ?? href}

      phone={phone}
      session={joinedResearch ? { ...session, researchMembers } : session}
      navigate={navigate}
      onBack={onBack}
      signedIn={signedIn}
    />
  );
}

export function WaysInPersonalDestination({
  identity,
}: {
  identity: WaysInIdentity;
}) {
  return (
    <WaysInSpaceDestination
      key={identity.id}
      href={routePath("namespace", { namespace: identity.personal })}

      identity={identity}
      onBack={() => {
        history.back();
      }}
    />
  );
}

export function WaysInFreshMembers({
  session,
  actorId,
  receipt,
}: {
  session: StorySession;
  actorId: string;
  receipt?: StoryAdminGrant;
}) {
  const target = receipt && person(receipt.targetId);
  return (
    <SpaceStorySession.Provider value={session}>
      <OrgMembersStory
        state="default"
        actorId={actorId}
        addressedUsername={target?.id}
        receipt={target ? `${target.name} is now an admin.` : undefined}
      />
    </SpaceStorySession.Provider>
  );
}
