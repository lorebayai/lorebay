import { FrameWebBase } from "../shell/app-frame";
import { basedRouteHref } from "../shell/route-navigation";
import { sampleNavigation } from "./frame";
import { matchRoute, routePath } from "../routes";
import { Banner } from "@lorebay/ui/banner";
import { Button } from "@lorebay/ui/button";
import { Notice } from "@lorebay/ui/notice";
import { PageHeader } from "@lorebay/ui/page-header";
import { ProvenanceHistory } from "@lorebay/ui/provenance-line";
import { world } from "@lorebay/ui/story-data";
import { FolderInput, History } from "lucide-react";
import {
  useContext,
  useLayoutEffect,
  useRef,
  useState,
  type ReactNode,
} from "react";
import { KnowledgeView } from "../views/spaces/knowledge/library/knowledge-view";
import {
  knowledgeHref,
  levelsAt,
  type Entry,
  type Folder,
  type Location,
} from "../views/spaces/knowledge/library/model";
import { SampleAppFrame, useSampleCopy } from "./frame-search";
import styles from "../shell/not-found/address-state-view.module.css";
import { SetupLinkView } from "../views/account/accounts/setup-link/setup-link-view";
import { AddressStateView } from "../shell/not-found/address-state-view";
import { fewerSectionsFrame, sharedFrame } from "./frame";
import { requiredFixture } from "./required-fixture";
import { sampleBases, waysInAddresses, waysInFixture } from "./ways-in";
import { WaysInStory } from "./ways-in-story";
import {
  mayReadSignedInSpace,
  signedInCanCreateSpace,
  signedInSearchGroups,
  signedInStoryFrame,
  SpaceStoryDestination,
  SpaceStoryLinks,
  useSpaceStoryNavigation,
  useSpaceStorySession,
} from "./space-story-route";
import { goalAddress } from "./space-goals";
import { taskAddress, taskShortLink } from "./task-address";
import {
  waysInIdentity,
  waysInSignedIn,
  WaysInSpaceDestination,
  type WaysInIdentity,
} from "./ways-in-destination";
import { DirectoryStory } from "./directory-story";

export type AddressState =
  | "unknown"
  | "no-access"
  | "outside"
  | "signed-out"
  | "task-signed-out"
  | "moved"
  | "removed-space"
  | "removed"
  | "version"
  | "error"
  | "offline"
  | "loading"
  | "worst-case";

type Target = "open" | "moved" | "removed" | "version";
const policyRecord = requiredFixture(
  world.knowledge.find(({ id }) => id === "refund-policy"),
  "Refund policy",
);
const record = policyRecord.title;
const effectiveVersion = "v4";
const actor = waysInFixture.demo.jordan;
const shortTask = { key: "T-19", space: "crew" };
const taskLink = new URL(taskShortLink(shortTask.key)).pathname;
const actionDate = "Nov 19";
const oldPolicyPath = "Guides › Refunds";
const policyFolder = "Refunds";
const policyParent = "Policies";
const policyPath = policyRecord.path.split("/").slice(0, -1);
const requestedEntry = { path: policyPath, entryId: policyRecord.id };
const policyBody =
  "Refunds up to $500 go through without a second look.\n\nAnything larger waits for a person to approve it.";
const ops = fewerSectionsFrame.spaces.find(({ id }) => id === "ops");
if (!ops)
  throw new Error("Ops & support is missing from the Rowanfield fixture.");
const scope = ops;
const knowledgeBaseHref = scope.href + "/knowledge";
const policy: Entry = {
  id: requestedEntry.entryId,
  name: record,
  summary: "Refund approval thresholds",
  body: policyBody,
  dailyReads: [],
  approver: { name: actor.name, initials: actor.initial, date: "Nov 12" },
};
const canonical = knowledgeHref(
  knowledgeBaseHref,
  levelsAt(library("open"), requestedEntry.path),
  policy,
);
const destinations = {
  inbox: waysInAddresses.inbox,
  canonical,
  short: waysInAddresses.link,
  knowledge: knowledgeBaseHref,
  history: canonical + "/history",
  review: knowledgeBaseHref + "/review",
  health: knowledgeBaseHref + "/health",
  scope: scope.href,
  createSpace: routePath("namespace", { namespace: world.org.slug }),
  signOut: routePath("sign_in"),
} as const;

function isPolicyAddress(href: string) {
  return href === destinations.short || href === destinations.canonical;
}

function library(state: Target): Folder {
  const entry =
    state === "removed"
      ? { ...policy, removed: { name: actor.name, date: actionDate } }
      : policy;
  return {
    id: "knowledge",
    name: "Knowledge",
    hue: "support",
    entries: [],
    folders: [
      {
        id: "policies",
        name: policyParent,
        hue: "support",
        entries: [],
        folders: [
          {
            id: "refunds",
            name: policyFolder,
            hue: "support",
            entries: [entry],
            folders: [],
          },
        ],
      },
    ],
  };
}

export function AddressHandoff({
  href,
  identity,
}: {
  href: string;
  identity?: WaysInIdentity;
}) {
  const address = new URL(href, sampleBases.web);
  if (
    identity &&
    address.origin === new URL(sampleBases.web).origin &&
    address.pathname === routePath("setup_link")
  ) {
    return (
      <SetupLinkView
        state="offer"
        offer={{
          organization: world.org.name,
          role: "member",
          expires: "Dec 18, 2026, 4:30 PM",
          email: identity.email,
        }}
        controls={{ action: () => {} }}
      />
    );
  }
  if (href === taskLink) return <TaskAddressHandoff identity={identity} />;
  return (
    <AddressScenario
      key={href}
      start={isPolicyAddress(href) ? "open" : "unknown"}
      identity={identity}
    />
  );
}

function TaskAddressHandoff({ identity }: { identity?: WaysInIdentity }) {
  const canonical = taskAddress(shortTask);
  const [destination, navigate] = useSpaceStoryNavigation();
  const session = useSpaceStorySession([]);
  useLayoutEffect(() => {
    if (!destination) navigate(canonical, true);
  }, [canonical, destination, navigate]);
  return (
    <SpaceStoryDestination
      href={destination ?? canonical}

      phone={window.matchMedia("(width <= 699px)").matches}
      session={session}
      navigate={navigate}
      signedIn={identity && waysInSignedIn(identity)}
      onBack={() => {
        navigate(routePath("inbox"));
      }}
    />
  );
}

export function AddressStory({ state }: { state: AddressState }) {
  if (state === "signed-out" || state === "task-signed-out") {
    const returnTo =
      state === "task-signed-out" ? taskLink : waysInAddresses.link;
    return (
      <WaysInStory
        state="sign-in:link"
        initialEntry={{ returnTo }}
        renderHandoff={({ entry, fixture, name, authMethod }) => (
          <AddressHandoff
            href={entry.returnTo ?? returnTo}
            identity={waysInIdentity(fixture, entry.email, name, authMethod)}
          />
        )}
      />
    );
  }
  return <AddressScenario key={state} start={state} />;
}

function AddressScenario({
  start,

  identity,
}: {
  start: Exclude<AddressState, "signed-out" | "task-signed-out"> | "open";

  identity?: WaysInIdentity;
}) {
  const session = useSpaceStorySession();
  const signedIn = identity && waysInSignedIn(identity);
  const canReadPolicy =
    !signedIn || mayReadSignedInSpace(session, scope.id, signedIn);
  const [state, setState] = useState(
    !canReadPolicy && start === "open" ? "no-access" : start,
  );
  const [destination, setDestination] = useState<string>();
  const [linkStatus, setLinkStatus] = useState<string>();
  const [showHistory, setShowHistory] = useState(false);
  const [location, setLocation] = useState<Location>(requestedEntry);
  const [query, setQuery] = useState("");
  const [retries, setRetries] = useState(0);
  const [shortcuts, setShortcuts] = useState(true);
  const [phone, setPhone] = useState(() => window.innerWidth <= 640);
  const root = useRef<HTMLDivElement>(null);
  const arrived = useRef(false);
  const baseFrame = sharedFrame;
  const frame = signedIn
    ? { ...baseFrame, ...signedInStoryFrame(session, baseFrame, signedIn) }
    : baseFrame;
  const target: Target | undefined =
    state === "open" ||
    state === "moved" ||
    state === "removed" ||
    state === "version"
      ? state
      : undefined;
  const readingPolicy = location.entryId === requestedEntry.entryId;
  const webBase = useContext(FrameWebBase);
  const copyScope =
    readingPolicy && !showHistory && !destination
      ? webBase + destinations.short
      : undefined;
  const clipboard = useSampleCopy(phone, copyScope);

  useLayoutEffect(() => {
    const query = window.matchMedia("(width <= 640px)");
    function resize() {
      setPhone(query.matches);
    }
    query.addEventListener("change", resize);
    return () => {
      query.removeEventListener("change", resize);
    };
  }, []);
  useLayoutEffect(() => {
    if (arrived.current) {
      const heading = root.current?.querySelector("h1");
      if (heading) {
        heading.tabIndex = -1;
        heading.focus({ preventScroll: true });
      }
    }
    arrived.current = true;
  }, [state, destination, showHistory, location.entryId]);

  function retry() {
    if (state === "error" && retries === 0) {
      setRetries(1);
    } else {
      setState("open");
    }
  }

  function onNavigate(href: string) {
    if (isPolicyAddress(href)) {
      if (!canReadPolicy) {
        setState("no-access");
        return;
      }
      setShowHistory(false);
      if (!target) setState("open");
      setLocation(requestedEntry);
    } else if (href === destinations.history) {
      setShowHistory(true);
    } else if (href === destinations.knowledge) {
      setShowHistory(false);
      setLocation({ path: [] });
    } else {
      setDestination(href);
    }
  }

  function onSearchSelect(id: string) {
    if (id.startsWith("/")) {
      onNavigate(id);
      return;
    }
    const [space, key] = id.split(":");
    if (space && key?.startsWith("G-")) onNavigate(goalAddress(space, key));
    else if (space && key?.startsWith("T-"))
      onNavigate(taskAddress({ space, key }));
    else {
      const result = frame.spaces.find((entry) => entry.id === id);
      if (result) onNavigate(result.href);
    }
  }

  async function copyLink() {
    if (copyScope === undefined) return;
    const token = matchRoute(destinations.short)?.params.token;
    if (!token) return;
    const shareLink = basedRouteHref(webBase, "knowledge_link", { token });
    if (
      shareLink &&
      (await clipboard.copy(new URL(shareLink, sampleBases.web).href))
    )
      setLinkStatus(copyScope);
  }

  function onKnowledgeAction(action: string) {
    if (action === "/history") onNavigate(destinations.history);
    else if (action === "/copy-link") void copyLink();
    else if (action === "/spaces") onNavigate(destinations.scope);
    else onNavigate(action);
  }

  function content(): ReactNode {
    if (target) {
      if (showHistory) {
        return (
          <>
            <PageHeader title={record + " › History"} />
            <ProvenanceHistory
              record={
                target === "removed"
                  ? "Removed"
                  : "Current version · " + effectiveVersion
              }
              events={[
                ...(target === "removed"
                  ? [
                      {
                        id: "v5",
                        date: actionDate,
                        actor: actor.name,
                        action: "removed the entry",
                        channel: "On the web · v5",
                      },
                    ]
                  : []),
                {
                  id: "v4",
                  date: "Nov 12",
                  actor: actor.name,
                  action:
                    target === "moved"
                      ? `moved the entry from ${oldPolicyPath} to ${policyParent} › ${policyFolder}`
                      : "approved the refund threshold",
                  channel: "On the web · v4",
                },
                {
                  id: "v3",
                  date: "Nov 6",
                  actor: actor.name,
                  action: "clarified approval routing",
                  channel: "On the web · v3",
                },
                target === "version"
                  ? {
                      id: "v2",
                      date: actionDate,
                      actor: "v2",
                      action: "erased by " + actor.name,
                      channel: "On the web",
                    }
                  : {
                      id: "v2",
                      date: "Oct 28",
                      actor: actor.name,
                      action: "revised the approval note",
                      channel: "On the web · v2",
                    },
                {
                  id: "v1",
                  date: "Oct 18",
                  actor: actor.name,
                  action: "wrote the refund policy",
                  channel: "On the web · v1",
                },
              ]}
            />
            <Button
              size="lg"
              onClick={() => {
                setShowHistory(false);
              }}
            >
              Back to the entry
            </Button>
          </>
        );
      }
      return (
        <>
          {copyScope !== undefined && linkStatus === copyScope && (
            <Notice role="status" tone="success">
              Link copied.
            </Notice>
          )}
          {copyScope !== undefined && clipboard.fallback}
          {readingPolicy && target === "moved" && (
            <Banner
              className={styles.pageStart}
              tone="neutral"
              icon={FolderInput}
              title="Moved."
            >
              {record} moved from {oldPolicyPath} to {policyParent} ›{" "}
              {policyFolder}. Old links still open it.
            </Banner>
          )}
          {readingPolicy && target === "version" && (
            <Banner
              className={styles.pageStart}
              tone="neutral"
              icon={History}
              title="v2 isn't kept."
            >
              It was erased by {actor.name} · {actionDate}. You&apos;re reading{" "}
              {effectiveVersion}, the current version.
            </Banner>
          )}
          <KnowledgeView
            navigation={sampleNavigation(fewerSectionsFrame, onNavigate)}
            namespace={world.org.slug}
            spaceId={scope.id}
            spaceSlug={scope.id}
            root={library(target)}
            location={location}
            query={query}
            phone={phone}

            canEdit={false}
            canReview={false}
            canFix={false}
            spaceName={scope.name}
            onLocation={setLocation}
            onQuery={setQuery}
            onAction={onKnowledgeAction}
            onHealth={() => {
              onNavigate(destinations.health);
            }}
            onReview={() => {
              onNavigate(destinations.review);
            }}
            onFix={() => {
              onNavigate(destinations.health);
            }}
          />
        </>
      );
    }
    if (state === "error" || state === "offline") {
      return (
        <AddressStateView
          state={state}
          phone={phone}
          onRetry={retry}
          status={retries ? "Still not loading" : undefined}
        />
      );
    }
    if (state === "loading") return <AddressStateView state="loading" />;
    return (
      <AddressStateView
        state={
          state === "no-access" || state === "removed-space"
            ? "no-access"
            : "unknown"
        }
        phone={phone}
        backLabel="Go to the Inbox"
        onBack={() => {
          setDestination(destinations.inbox);
        }}
      />
    );
  }

  let page: ReactNode;
  if (destination === destinations.createSpace && !signedIn) {
    page = <DirectoryStory state="create" phone={phone} />;
  } else if (destination === destinations.signOut) {
    page = <WaysInStory state="sign-in:default" />;
  } else if (destination) {
    page = (
      <WaysInSpaceDestination
        href={destination}

        identity={identity}
        session={session}
        onBack={() => {
          setDestination(undefined);
        }}
      />
    );
  } else if (state === "outside") {
    page = (
      <AddressStateView
        state="unknown"
        outside
        backLabel="Go to the Inbox"
        onBack={() => {
          setDestination(destinations.inbox);
        }}
      />
    );
  } else {
    const unavailable =
      state === "unknown" ||
      state === "no-access" ||
      state === "removed-space" ||
      state === "worst-case";
    const spaces =
      !signedIn && state === "removed-space"
        ? frame.spaces.filter(({ id }) => id !== "crew")
        : !signedIn && state === "worst-case"
          ? frame.spaces.map((entry) =>
              entry.id === frame.spaceId
                ? { ...entry, name: waysInFixture.worst.org }
                : entry,
            )
          : frame.spaces;
    const searchGroups = signedIn
      ? signedInSearchGroups(session, spaces, signedIn)
      : state === "removed-space"
        ? frame.searchGroups.map((group) => ({
            ...group,
            items: group.items.filter(
              ({ id }) => id !== "crew" && !id.startsWith("crew:"),
            ),
          }))
        : frame.searchGroups;
    page = (
      <SampleAppFrame
        origin={{ session: session, phone }}
        {...frame}
        signedIn={signedIn}
        area={
          phone && unavailable && signedIn && spaces.length === 0
            ? "settings"
            : frame.area
        }
        spaces={spaces}
        searchGroups={searchGroups}
        spaceId={unavailable ? undefined : target ? scope.id : frame.spaceId}
        section={unavailable ? undefined : target ? "knowledge" : frame.section}
        breadcrumb={
          unavailable
            ? undefined
            : target
              ? readingPolicy
                ? {
                    ancestors: [
                      { label: scope.name, href: scope.href },
                      { label: "Knowledge", href: destinations.knowledge },
                    ],
                    current: showHistory ? "History" : record,
                  }
                : {
                    ancestors: [{ label: scope.name, href: scope.href }],
                    current: "Knowledge",
                  }
              : frame.breadcrumb
        }

        singleKeyShortcuts={shortcuts}
        onSingleKeyShortcutsChange={setShortcuts}
        onSearchSelect={({ id }) => {
          onSearchSelect(id);
        }}
        onCreateSpace={
          !signedIn || signedInCanCreateSpace(signedIn)
            ? () => {
                onNavigate(destinations.createSpace);
              }
            : undefined
        }
        onNavigate={onNavigate}
        onSignOut={() => {
          onNavigate(destinations.signOut);
        }}
      >
        {content()}
      </SampleAppFrame>
    );
  }
  return (
    <div ref={root}>
      {destination ? (
        page
      ) : (
        <SpaceStoryLinks navigate={onNavigate} localRoutes={["knowledge_link"]}>
          {page}
        </SpaceStoryLinks>
      )}
    </div>
  );
}
