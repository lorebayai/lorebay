import { agentServer, joinTools } from "./people";
import { sampleNavigation } from "./frame";
import { sampleCounts } from "./frame";
import { routePath } from "../routes";
import { SpaceOverviewView } from "../views/spaces/spaces/space-overview/space-overview-view";
import { AppFrame, FrameWebBase, type FrameSpace } from "../shell/app-frame";
import { AddressStateView } from "../shell/not-found/address-state-view";
import { PageListState } from "../shell/state-view";
import { PageHeader } from "@lorebay/ui/page-header";
import { world } from "@lorebay/ui/story-data";
import { lazy, Suspense, useContext, useState, type ReactNode } from "react";
import { sharedFrame } from "./frame";
import {
  fieldNotesSpace,
  personalSpace,
  personalSpaceHolder,
  personalSpaceId,
  personalSpaceJoinCode,
  personalSpaceJoinPrompt,
} from "./personal-space";
import { RoutedReader, useSpaceStoryReader } from "./story-reader";
import { SampleRouteScope } from "./sample-destination";
import { contentWritable, type SpaceAccess } from "./space-access";
import { useSpaceMenu } from "./space-menu";
import { personalSettingsLinks, SettingsStoryDestination } from "./settings";
import { emptyHomeWidgets } from "./space-home";
import { mountedStoryFrame } from "./frame-search";
import type { SpaceData } from "./space-settings-story";
import {
  RoutedSpaceStory,
  spaceColors,
  spaceGlyphs,
  SpaceStoryDestination,
  type StorySession,
} from "./space-story-route";

const PersonalNamespace = lazy(() =>
  import("./personal-first-space-story").then(({ PersonalNamespaceStory }) => ({
    default: PersonalNamespaceStory,
  })),
);
const WaysIn = lazy(() =>
  import("./ways-in-story").then(({ WaysInStory }) => ({
    default: WaysInStory,
  })),
);

const Members = lazy(() =>
  import("./members-story").then(({ MembersStory }) => ({
    default: MembersStory,
  })),
);
const Settings = lazy(() =>
  import("./space-settings-story").then(({ SpaceSettingsStory }) => ({
    default: SpaceSettingsStory,
  })),
);
const Home = lazy(() =>
  import("./home-story").then(({ HomeStory }) => ({ default: HomeStory })),
);
const Agents = lazy(() =>
  import("./people-agents-story").then(({ PeopleAgentsStory }) => ({
    default: PeopleAgentsStory,
  })),
);

const tints = { Teal: 1, Sand: 2, Clay: 3 } as const;
const namespacePageAddresses: Readonly<Record<string, NamespacePage>> = {
  [personalSettingsLinks.inbox]: "inbox",
  [personalSettingsLinks.feed]: "feed",
};
const signInHref = routePath("sign_in");

const noSpace: SpaceData = { ...fieldNotesSpace, connected: [], deleted: true };

export function currentPersonalSpace(
  session?: Pick<
    StorySession,
    | "personalSettings"
    | "personalMembers"
    | "personalHolder"
    | "personalNamespace"
  >,
) {
  const record = session
    ? (session.personalSettings ?? noSpace)
    : fieldNotesSpace;
  const space: FrameSpace = {
    ...personalSpace,
    id: personalSpaceId(record),
    name: record.name,
    icon: record.icon,
    tint: tints[record.color],
    href: routePath("space", {
      namespace: session?.personalNamespace.slug ?? world.me.personal,
      space: record.slug,
    }),
  };
  const holder =
    session?.personalMembers.state?.rows.find(
      ({ id }) => id === session.personalHolder.id,
    ) ??
    session?.personalHolder ??
    personalSpaceHolder;
  return {
    record,
    space,
    listed: !record.archived && !record.deleted,
    holder,
    agents: holder.agents.filter(({ name }) => record.connected.includes(name)),
    code: personalSpaceJoinCode(record),
  };
}

function personalSpaceAccess(
  session: StorySession,
  actorId: string,
  availability: SpaceAccess["availability"],
): SpaceAccess {
  const member = session.personalMembers.state?.rows.find(
    ({ id, left }) => id === actorId && !left,
  );
  return { id: actorId, role: member?.role ?? "Viewer", availability };
}

export type PersonalSpaceScope = ReturnType<typeof currentPersonalSpace>;

export function personalSpaceAddress(
  href: string,
  session?: Pick<StorySession, "personalSettings" | "personalNamespace">,
) {
  const record = session?.personalSettings;
  const url = new URL(href, location.origin);
  const [, namespace = "", slug = "", ...rest] = url.pathname.split("/");
  if (
    !record ||
    `/${namespace}` !== session.personalNamespace.href ||
    !record.formerSlugs.includes(slug)
  )
    return href;
  return (
    ["", namespace, record.slug, ...rest].join("/") + url.search + url.hash
  );
}

const namespaceAreas = [
  "",
  "home",
  "inbox",
  "feed",
  "agents",
  "settings",
  "spaces",
];

function namesOrganization(href: string) {
  const url = new URL(href, location.origin);
  const [, area = ""] = url.pathname.split("/");
  const namespace = url.searchParams.get("namespace") ?? area;
  return namespace === world.org.slug;
}

export function inDefaultOrganization(href: string) {
  const url = new URL(href, location.origin);
  const [, area = ""] = url.pathname.split("/");
  if (!namespaceAreas.includes(area) || url.searchParams.has("namespace"))
    return href;
  url.searchParams.set("namespace", world.org.slug);
  return url.pathname + url.search + url.hash;
}

function addressPath(href: string) {
  return (href.split(/[?#]/u, 1)[0] ?? href).replace(/(.)\/$/u, "$1");
}

function accountSettings(path: string) {
  return (
    path === personalSettingsLinks.settings ||
    path.startsWith(personalSettingsLinks.settings + "/")
  );
}

function PersonalHome({
  session,

  phone,
  navigate,
}: {
  session: StorySession;

  phone: boolean;
  navigate: (href: string) => void;
}) {
  const { space, listed } = currentPersonalSpace(session);
  const frame = { ...sharedFrame, ...useContext(SampleRouteScope) };
  return (
    <Home
      state="empty"
      phone={phone}
      linked={{
        frame: {
          released: frame.released,
          restrictedTo: frame.restrictedTo,
          viewer: session.personalIdentity?.viewer ?? frame.viewer,
          counts: sampleCounts(0),
          spaces: listed ? [space] : [],

          namespace: session.personalNamespace,
          accountLinks: {
            personal: personalSettingsLinks,
          },
          appearance: session.previewAppearance,
          searchGroups: [],
          settingsNavigation: {
            sidebar: null,
            current: false,
            onOpenMe: () => {
              navigate(personalSettingsLinks.settings);
            },
          },
        },
        writable: true,
        viewer: false,
        queue: { requests: [] },
        changes: [],
        widgets: emptyHomeWidgets(session.personalHolder.id),
        spaceWidgets: {},
        onLayoutChange: session.setHomeLayout,
        layout: session.homeLayout,
        onNavigate: navigate,
      }}
    />
  );
}

type EmptyPage = {
  label: string;
  title: string;
  line: string;
};

const nothingHappened = {
  title: "Nothing happened yet",
  line: "Changes that people and agents make in your spaces will appear here.",
};

const sectionPages = {
  goals: {
    label: "Goals",
    title: "No goals yet",
    line: "Goals that space members set will appear here.",
  },
  tasks: {
    label: "Tasks",
    title: "No tasks yet",
    line: "Agents add tasks as they work.",
  },
  knowledge: {
    label: "Knowledge",
    title: "No entries yet",
    line: "Ask your agent to bring in the first entry.",
  },
  files: {
    label: "Files",
    title: "No results yet",
    line: "Your agents’ results show here.",
  },
  feed: { label: "Feed", ...nothingHappened },
} satisfies Record<string, EmptyPage>;

type SectionPage = keyof typeof sectionPages;

const namespacePages = {
  inbox: {
    label: "Inbox",
    title: "Nothing is waiting on you",
    line: "Questions, approvals, and reviews will appear here when they need you.",
  },
  feed: { label: "Feed", ...nothingHappened },
} satisfies Record<string, EmptyPage>;

type NamespacePage = keyof typeof namespacePages;

type PersonalPage =
  | { kind: "overview" }
  | { kind: "rules" }
  | { kind: "section"; section: SectionPage }
  | { kind: "namespace"; area: NamespacePage };

function spaceSection(path: string): SectionPage | undefined {
  const [first = ""] = path.split("/", 1);
  if (first === "activity") return "feed";
  return first in sectionPages && first !== "feed"
    ? (first as SectionPage)
    : undefined;
}

function PersonalSpacePage({
  session,
  page,

  phone,
  navigate,
}: {
  session: StorySession;
  page: PersonalPage;

  phone: boolean;
  navigate: (href: string) => void;
}) {
  const frame = { ...sharedFrame, ...useContext(SampleRouteScope) };
  const webBase = useContext(FrameWebBase);
  const reader = useSpaceStoryReader();
  const [shortcuts, setShortcuts] = useState(true);
  const { record, space, listed, holder, agents, code } =
    currentPersonalSpace(session);
  const joinPrompt = personalSpaceJoinPrompt(
    space,
    code,
    session.personalNamespace.slug,
  );
  const setupKey = `${space.id}:${holder.name}`;
  const spaceMenu = useSpaceMenu({
    phone,

    access: reader?.access ?? personalSpaceAccess(session, holder.id, "ready"),
    session: session.personalMembers,
    visible: listed,
    spaceId: space.id,
    spaceName: record.name,
    navigate,
    counts: { peopleCount: 1, agentCount: agents.length },
    routeMembers: false,
    join: {
      target: { id: space.id, name: record.name, prompt: joinPrompt },
      namespace: session.personalNamespace,
    },
    leave: false,
  });
  const inSpace = page.kind !== "namespace";
  const empty: EmptyPage | undefined =
    page.kind === "section"
      ? sectionPages[page.section]
      : page.kind === "namespace"
        ? namespacePages[page.area]
        : undefined;
  return (
    <>
      <AppFrame
        {...mountedStoryFrame(
          {
            ...frame,
            namespace: session.personalNamespace,
            spaces: listed ? [space] : [],
            breadcrumb:
              page.kind === "namespace"
                ? undefined
                : page.kind === "overview"
                  ? { ancestors: [], current: space.name }
                  : {
                      ancestors: [{ label: space.name, href: space.href }],
                      current: empty?.label ?? "Knowledge",
                    },
            onNavigate: navigate,
            ...spaceMenu.frame(listed ? [space] : [], navigate),
          },
          webBase,
        )}
        viewer={session.personalIdentity?.viewer ?? sharedFrame.viewer}
        counts={sampleCounts(0)}
        searchGroups={[]}
        area={page.kind === "namespace" ? page.area : "spaces"}
        spaceId={listed && inSpace ? space.id : undefined}
        section={
          listed && inSpace
            ? page.kind === "section"
              ? page.section
              : page.kind === "rules"
                ? "knowledge"
                : "overview"
            : undefined
        }
        title={page.kind === "namespace" ? empty?.label : undefined}
        spacePageLayout={inSpace}
        singleKeyShortcuts={shortcuts}
        onSingleKeyShortcutsChange={setShortcuts}
        onSearchSelect={({ id }) => {
          navigate(id);
        }}
        onSignOut={() => {
          navigate(routePath("sign_in"));
        }}
      >
        {({ compact }) =>
          empty ? (
            <>
              <PageHeader title={empty.label} />
              <PageListState title={empty.title} line={empty.line} />
            </>
          ) : page.kind === "rules" ? (
            <>
              <PageHeader title="Knowledge" />
              <PageListState
                title="No rules yet"
                line="Rules added to this space appear here."
                action={{
                  label: "Back to Space settings",
                  onClick: () => {
                    navigate(space.href + routePath("settings"));
                  },
                }}
              />
            </>
          ) : (
            <SpaceOverviewView
              navigation={sampleNavigation(
                {
                  ...frame,
                  namespace: session.personalNamespace,
                  spaces: listed ? [space] : [],
                },
                navigate,
                listed && (reader?.writable ?? false),
              )}
              namespace={session.personalNamespace.slug}
              spaceId={space.id}
              spaceSlug={record.slug}

              phone={phone || compact}
              state={record.deleted ? "unknown" : "ready"}
              title={record.name}
              mark={{
                icon: spaceGlyphs[record.icon],
                tone: spaceColors[record.color],
              }}
              headline={
                record.archived ? "This space is archived." : record.about
              }
              layout={{ items: [] }}
              widgets={{}}
              setup={
                listed && !agents.length && !session.setupHidden[setupKey]
                  ? {
                      data: {
                        space: record.name,
                        agent: "Your agent",
                        tool: "your tool",
                      },
                      step: session.setupConnected[setupKey]
                        ? "join"
                        : "connect",
                      joinPrompt,

                      goalHref: routePath("goals", {
                        namespace: session.personalNamespace.slug,
                        space: record.slug,
                      }),
                      tools: joinTools(agentServer),
                      onSelectTool: () => {
                        session.setSetupConnected((current) => ({
                          ...current,
                          [setupKey]: true,
                        }));
                      },
                      onHide: () => {
                        session.setSetupHidden((current) => ({
                          ...current,
                          [setupKey]: true,
                        }));
                      },
                    }
                  : undefined
              }
              onCloseRecord={() => {
                navigate(space.href);
              }}
            />
          )
        }
      </AppFrame>
      {spaceMenu.overlay}
    </>
  );
}

export function PersonalSpaceDestination({
  href,

  phone,
  session,
  navigate,
  onBack,
  canWrite = true,
}: {
  href: string;

  phone: boolean;
  session: StorySession;
  navigate: (href: string, replace?: boolean) => void;
  onBack: () => void;
  canWrite?: boolean;
}) {
  const inherited = useSpaceStoryReader();
  const address = personalSpaceAddress(href, session);
  if (namesOrganization(address))
    return (
      <SpaceStoryDestination
        session={session}
        href={address}
        phone={phone}

        onBack={onBack}
        navigate={(next, replace) => {
          navigate(inDefaultOrganization(next), replace);
        }}
      />
    );
  const { record, space } = currentPersonalSpace(session);
  const identity = inherited?.signedIn ?? session.personalIdentity;
  const actorId =
    identity?.access.id ?? inherited?.access.id ?? session.personalHolder.id;
  const access = personalSpaceAccess(
    session,
    actorId,
    inherited?.access.availability ?? "ready",
  );
  const reader = {
    viewer: identity?.viewer ?? inherited?.viewer ?? sharedFrame.viewer,
    access,
    writable: canWrite && !inherited?.namespaceHeld && contentWritable(access),
    namespaceHeld: inherited?.namespaceHeld ?? false,
    spaceId: space.id,
    signedIn: identity,
  };
  const path = addressPath(address);
  const section =
    path === space.href
      ? "overview"
      : path.startsWith(space.href + "/")
        ? path.slice(space.href.length + 1)
        : undefined;
  const agentsPath =
    path === personalSettingsLinks.agents ||
    path.startsWith(personalSettingsLinks.agents + "/");
  const sectionPage = section && spaceSection(section);
  const namespacePage = namespacePageAddresses[path];
  const spacePage = (kind: PersonalPage) => (
    <PersonalSpacePage
      session={session}
      page={kind}

      phone={phone}
      navigate={navigate}
    />
  );
  let page: ReactNode;
  if (
    record.deleted &&
    (path === session.personalNamespace.href ||
      path === personalSettingsLinks.home)
  )
    page = (
      <PersonalNamespace
        phone={phone}
        session={session}
        navigate={navigate}
        location={path === personalSettingsLinks.home ? "home" : "spaces"}
      />
    );
  else if (record.deleted && section && section !== "settings")
    page = spacePage({ kind: "overview" });
  else if (section === "members")
    page = <Members state="personal" phone={phone} />;
  else if (section === "settings")
    page = <Settings state="personal" phone={phone} />;
  else if (path === session.personalNamespace.href)
    page = <Members state="personal-spaces" phone={phone} />;
  else if (agentsPath)
    page = (
      <Agents
        mode={
          session.personalAccount === "field-notes"
            ? "other-namespaces-personal"
            : "personal-namespace"
        }

        phone={phone}
      />
    );
  else if (path === personalSettingsLinks.home)
    page = (
      <PersonalHome
        session={session}

        phone={phone}
        navigate={navigate}
      />
    );
  else if (namespacePage)
    page = spacePage({ kind: "namespace", area: namespacePage });
  else if (path === signInHref) page = <WaysIn state="sign-in:default" />;
  else if (section === "overview") page = spacePage({ kind: "overview" });
  else if (
    section === "knowledge" &&
    new URL(address, location.origin).searchParams.get("view") === "rules"
  )
    page = spacePage({ kind: "rules" });
  else if (sectionPage)
    page = spacePage({ kind: "section", section: sectionPage });
  else if (accountSettings(path))
    page = (
      <SpaceStoryDestination
        href={address}
        phone={phone}
        session={session}
        navigate={navigate}
        onBack={onBack}
      />
    );
  else page = <SettingsStoryDestination href={address} onBack={onBack} />;
  return (
    <RoutedReader.Provider value={reader}>
      <RoutedSpaceStory session={session} navigate={navigate}>
        <Suspense fallback={<AddressStateView state="loading" />}>
          {page}
        </Suspense>
      </RoutedSpaceStory>
    </RoutedReader.Provider>
  );
}
