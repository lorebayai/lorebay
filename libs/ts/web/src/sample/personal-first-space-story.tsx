"use client";

import { Notice } from "@lorebay/ui/notice";
import { world } from "@lorebay/ui/story-data";
import { useContext, useState, type ReactNode } from "react";
import { routePath, type RouteId } from "../routes";
import { FrameWebBase } from "../shell/app-frame";
import { OverlayPresence } from "../shell/overlay-presence";
import { PersonalLandingView } from "../views/home/personal-namespace/personal-landing-view";
import { CreateASpaceView } from "../views/spaces/spaces/create-a-space/create-a-space-view";
import { FirstSpaceStory } from "./first-space-story";
import { noSpacesFrame } from "./frame";
import { mountedStoryFrame } from "./frame-search";
import { personalSpaceJoinPrompt } from "./personal-space";
import {
  intersectSampleRouteScope,
  SampleRouteScope,
} from "./sample-destination";
import {
  currentPersonalSpace,
  PersonalSpaceDestination,
} from "./personal-space-route";
import { personalSettingsLinks } from "./personal-settings-links";
import {
  type PersonalCreateSubject,
  type StorySession,
  useSpaceStorySession,
} from "./story-session";

function spaceTarget(session: StorySession) {
  const { space, code } = currentPersonalSpace(session);
  return {
    id: space.id,
    name: space.name,
    prompt: personalSpaceJoinPrompt(
      space,
      code,
      session.personalNamespace.slug,
    ),
  };
}

const routes = {
  overview: "space",
  members: "space_members",
  settings: "space_settings",
} as const satisfies Record<string, RouteId>;

export function PersonalFirstSpaceStory({
  page,
  phone = false,
}: {
  page: keyof typeof routes | "agents";
  phone?: boolean;
}) {
  const session = useSpaceStorySession([], undefined, "first-space");
  const { record } = currentPersonalSpace(session);
  const initial =
    page === "agents"
      ? personalSettingsLinks.agents
      : routePath(routes[page], {
          namespace: world.me.personal,
          space: record.slug,
        });
  const [href, setHref] = useState(initial);
  return (
    <PersonalSpaceDestination
      href={href}
      phone={phone}
      session={session}
      navigate={setHref}
      onBack={() => {
        setHref(initial);
      }}
    />
  );
}

export function personalFirstSpaceStory(
  page: keyof typeof routes | "agents",
  name: string,
  phone = false,
) {
  return {
    name: phone ? `${name} · phone` : name,
    render: () => <PersonalFirstSpaceStory page={page} phone={phone} />,
    globals: phone
      ? { viewport: { value: "phone", isRotated: false } }
      : undefined,
  };
}

export function PersonalNamespaceStory({
  phone = false,
  session,
  navigate,
  location = "spaces",
  homeEmpty,
  spacesTabEmpty,
}: {
  phone?: boolean;
  session: StorySession;
  navigate: (href: string) => void;
  location?: "spaces" | "home";
  homeEmpty?: ReactNode;
  spacesTabEmpty?: ReactNode;
}) {
  const [opening, setOpening] = useState<PersonalCreateSubject>();
  const [refused, setRefused] = useState(false);
  const { space, listed } = currentPersonalSpace(session);
  const namespace = session.personalNamespace.slug;
  const scope = intersectSampleRouteScope(useContext(SampleRouteScope));
  const webBase = useContext(FrameWebBase);
  const frame = {
    ...noSpacesFrame,
    ...scope,
    namespace: session.personalNamespace,
    viewer: session.personalIdentity?.viewer ?? noSpacesFrame.viewer,
    onNavigate: navigate,
    onSignOut: () => {
      navigate(routePath("sign_in"));
    },
    singleKeyShortcuts: session.shortcuts,
    onSingleKeyShortcutsChange: session.setShortcuts,
    accountLinks: { personal: personalSettingsLinks },
  };
  if (listed)
    return (
      <FirstSpaceStory
        space={space}
        target={spaceTarget(session)}
        frame={frame}
        area={location}
        phone={phone}
      />
    );

  const navigation = {
    ...scope,
    namespace,
    permissions: new Set(["read_tenant"]),
    onNavigate: navigate,
  };
  const mountedFrame = mountedStoryFrame(frame, webBase);
  return (
    <>
      <PersonalLandingView
        state="ready"
        location={location}
        navigation={{ ...navigation, onNavigate: mountedFrame.onNavigate }}
        frame={mountedFrame}
        phone={phone}
        homeEmpty={homeEmpty}
        spacesTabEmpty={spacesTabEmpty}
        onCreateSpace={() => {
          setRefused(false);
          setOpening({
            namespace,
            actorId: session.personalHolder.id,
            revision: session.personalRevision,
          });
        }}
      />
      {refused && (
        <Notice role="alert">
          This space changed. Close the form and open it again.
        </Notice>
      )}
      <OverlayPresence
        selection={opening}
        selectionKey={
          opening &&
          `${opening.namespace}:${opening.actorId}:${String(opening.revision)}`
        }
      >
        {(opening, lifecycle) => (
          <CreateASpaceView
            lifecycle={lifecycle}
            phone={phone}
            navigation={navigation}
            namespace={opening.namespace}
            personal
            organization={session.personalNamespace.name}
            addressUnavailable={(slug) =>
              slug === "settings" ? "reserved" : undefined
            }
            onClose={() => {
              setOpening(undefined);
              setRefused(false);
            }}
            onCreate={(draft) => {
              if (session.createPersonalSpace(draft, opening)) {
                setOpening(undefined);
                setRefused(false);
              } else setRefused(true);
            }}
          />
        )}
      </OverlayPresence>
    </>
  );
}
