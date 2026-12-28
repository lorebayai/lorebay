import { Button } from "@lorebay/ui/button";
import { SlotPlaceholder } from "@lorebay/ui/slot-placeholder";
import type { Meta, StoryObj } from "@storybook/react-vite";
import { world } from "@lorebay/ui/story-data";
import { expect, waitFor, within } from "storybook/test";
import { useContext, useState, type ReactNode } from "react";
import { routePath, type RouteId } from "../../../routes";
import { FrameWebBase } from "../../../shell/app-frame";
import { LostAccessBanner } from "../../../shell/lost-access-banner";
import {
  everySurface,
  noSpacesFrame,
  sampleNavigation,
} from "../../../sample/frame";
import { personalSpaceNamespace } from "../../../sample/personal-space";
import { mountedStoryFrame } from "../../../sample/frame-search";
import { PersonalNamespaceStory } from "../../../sample/personal-first-space-story";
import {
  personalLandingUpdates,
  personalSpaceData,
  type PersonalStart,
} from "../../../sample/personal-space";
import { requiredFixture } from "../../../sample/required-fixture";
import {
  currentPersonalSpace,
  PersonalSpaceDestination,
} from "../../../sample/personal-space-route";
import {
  intersectSampleRouteScope,
  packageRouteAddress,
  SampleRouteScope,
} from "../../../sample/sample-destination";
import { personalSettingsLinks } from "../../../sample/personal-settings-links";
import { sampleReader } from "../../../sample/story-account";
import { refuseClipboard } from "../../../sample/story-clipboard";
import { useSpaceStorySession } from "../../../sample/story-session";
import { framePerson } from "../../../sample/space-access";
import type { PersonalLandingState } from "./personal-namespace-model";
import { PersonalLandingView } from "./personal-landing-view";

type Scenario =
  | "empty"
  | "home-setup"
  | "personal-space"
  | "personal-home"
  | "loading"
  | "unknown"
  | "no-access"
  | "offline"
  | "offline-cached"
  | "read-only"
  | "updates"
  | "worst-case"
  | "other-reader"
  | "stale-create";

const withoutPersonalSpaces = new Set(
  [...everySurface].filter((surface) => surface !== "personal_spaces"),
);

function PersonalLandingStory({
  initial,
  phone = false,
  webBase: suppliedBase,
  location: suppliedLocation,
  homeEmpty,
  spacesTabEmpty,
}: {
  initial: Scenario;
  phone?: boolean;
  webBase?: string;
  location?: "home" | "spaces";
  homeEmpty?: ReactNode;
  spacesTabEmpty?: ReactNode;
}) {
  const inheritedBase = useContext(FrameWebBase);
  const webBase = suppliedBase ?? inheritedBase;
  const inheritedScope = useContext(SampleRouteScope);
  const sourceScope = intersectSampleRouteScope(inheritedScope, {
    released: initial === "updates" ? withoutPersonalSpaces : undefined,
  });
  const personalStart: PersonalStart =
    initial === "home-setup"
      ? "first-space"
      : initial === "personal-space" || initial === "personal-home"
        ? "field-notes"
        : "no-space";
  const alternate =
    initial === "other-reader"
      ? framePerson("dana")
      : initial === "worst-case"
        ? framePerson(world.worstCase.long.id)
        : undefined;
  const reader = alternate && sampleReader(alternate);
  const session = useSpaceStorySession([], undefined, personalStart, reader);
  const { space } = currentPersonalSpace(session);
  const initialHref =
    initial === "personal-space"
      ? space.href
      : initial === "personal-home" || initial === "home-setup"
        ? routePath("home")
        : session.personalNamespace.href;
  const [visit, setVisit] = useState<{
    href: string;
    scope: typeof sourceScope;
  }>();
  const [state, setState] = useState(initial);
  const retainedScope = intersectSampleRouteScope(sourceScope, visit?.scope);
  const retained = visit && packageRouteAddress(visit.href, retainedScope);
  const href = retained?.href ?? initialHref;
  const scope = retained ? retainedScope : sourceScope;
  const path = href.split("?", 1)[0];
  function navigate(next: string) {
    const target = packageRouteAddress(next, scope);
    if (target) setVisit({ href: target.href, scope });
  }
  const retry = () => {
    setState("empty");
  };
  const frame = {
    ...noSpacesFrame,
    namespace: session.personalNamespace,
    viewer: session.personalIdentity?.viewer ?? noSpacesFrame.viewer,
    accountLinks: { personal: personalSettingsLinks },
    singleKeyShortcuts: session.shortcuts,
    onSignOut: () => {
      navigate(routePath("sign_in"));
    },
    ...scope,
    onNavigate: navigate,
  };
  const directLanding =
    href === session.personalNamespace.href || path === routePath("home");
  const landingState: PersonalLandingState | undefined = !directLanding
    ? undefined
    : state === "loading"
      ? { state }
      : state === "unknown" || state === "no-access"
        ? { state, backHref: session.personalNamespace.href }
        : state === "offline"
          ? { state, onRetry: retry }
          : state === "offline-cached"
            ? { state, onRetry: retry, onCreateSpace: retry }
            : state === "read-only"
              ? { state: "ready" }
              : initial === "updates"
                ? {
                    state: "ready",
                    updates: personalLandingUpdates(),
                  }
                : undefined;
  const mounted = mountedStoryFrame(
    {
      ...frame,
      onNavigate: (next) => {
        if (state === "unknown" || state === "no-access") retry();
        navigate(next);
      },
    },
    webBase,
  );
  const navigation = sampleNavigation(frame, mounted.onNavigate);
  const location =
    suppliedLocation ?? (path === routePath("home") ? "home" : "spaces");
  return (
    <FrameWebBase.Provider value={webBase}>
      <SampleRouteScope.Provider value={scope}>
        {webBase && <output aria-label="Current address">{href}</output>}
        {webBase && (
          <output aria-label="Delivered address">{visit?.href}</output>
        )}
        {state === "stale-create" && (
          <Button
            onClick={() => {
              session.setPersonalSettings(() => ({
                ...personalSpaceData("Field draft"),
                deleted: true,
              }));
            }}
          >
            Refresh the space list
          </Button>
        )}
        {landingState ? (
          <PersonalLandingView
            {...landingState}
            frame={mounted}
            navigation={navigation}
            phone={phone}
            location={location}
            homeEmpty={homeEmpty}
            spacesTabEmpty={spacesTabEmpty}
          />
        ) : href === session.personalNamespace.href ||
          (initial === "home-setup" && path === routePath("home")) ? (
          <PersonalNamespaceStory
            session={session}
            phone={phone}
            navigate={navigate}
            location={location}
            homeEmpty={homeEmpty}
            spacesTabEmpty={spacesTabEmpty}
          />
        ) : (
          <PersonalSpaceDestination
            href={href}
            phone={phone}
            session={session}
            navigate={navigate}
            onBack={() => {
              navigate(session.personalNamespace.href);
            }}
          />
        )}
      </SampleRouteScope.Provider>
    </FrameWebBase.Provider>
  );
}

const meta = {
  title: "Catch-up/Catch up/Home/Personal namespace",
  component: PersonalLandingStory,
  parameters: { layout: "fullscreen" },
  args: { initial: "empty" },
} satisfies Meta<typeof PersonalLandingStory>;
export default meta;
type Story = StoryObj<typeof meta>;

function story(initial: Scenario, name: string, phone = false): Story {
  return {
    name: phone ? `${name} on a phone` : name,
    args: { initial, phone },
    globals: phone
      ? { viewport: { value: "phone", isRotated: false } }
      : undefined,
    render: (args) => <PersonalLandingStory key={args.initial} {...args} />,
  };
}

export const NoSpace: Story = {
  ...story("empty", "A personal namespace with no space"),
  name: "A personal namespace with no space",
  args: {
    initial: "empty",
    location: "home",
    homeEmpty: <SlotPlaceholder name="homeEmpty" layout="block" />,
  },
};
export const NoSpaceAlone: Story = {
  ...story("empty", "A personal namespace with no space and nothing else"),
  tags: ["rtl"],
};
export const NoSpaceAlonePhone: Story = {
  ...story(
    "empty",
    "A personal namespace with no space and nothing else",
    true,
  ),
  tags: ["rtl"],
};
export const NoSpacePhone: Story = {
  ...story("empty", "A personal namespace with no space", true),
  name: "A personal namespace with no space on a phone",
  args: {
    initial: "empty",
    phone: true,
    spacesTabEmpty: <SlotPlaceholder name="spacesTabEmpty" layout="block" />,
  },
};
export const HomeSetup: Story = {
  ...story("home-setup", "Set up with your agent"),
  name: "Set up with your agent",
};
export const HomeSetupPhone: Story = {
  ...story("home-setup", "Set up with your agent", true),
  name: "Set up with your agent on a phone",
};
export const FromPersonalSpace: Story = {
  ...story("personal-space", "Return from your space"),
  name: "Return from your space",
};
export const FromPersonalSpacePhone: Story = {
  ...story("personal-space", "Return from your space", true),
  name: "Return from your space on a phone",
};
export const PersonalHome: Story = {
  ...story("personal-home", "Personal Home"),
  name: "Personal Home",
};
export const PersonalHomePhone: Story = {
  ...story("personal-home", "Personal Home", true),
  name: "Personal Home on a phone",
};
export const Loading: Story = {
  ...story("loading", "Loading"),
  name: "Loading",
};
export const LoadingPhone: Story = {
  ...story("loading", "Loading", true),
  name: "Loading on a phone",
};
export const NotFound: Story = {
  ...story("unknown", "Not found"),
  name: "Not found",
};
export const NotFoundPhone: Story = {
  ...story("unknown", "Not found", true),
  name: "Not found on a phone",
};
export const NoAccess: Story = {
  ...story("no-access", "No access"),
  name: "No access",
};
export const NoAccessPhone: Story = {
  ...story("no-access", "No access", true),
  name: "No access on a phone",
};
export const Offline: Story = {
  ...story("offline", "Offline"),
  name: "Offline",
};
export const OfflinePhone: Story = {
  ...story("offline", "Offline", true),
  name: "Offline on a phone",
};
export const OfflineCached: Story = {
  ...story("offline-cached", "Offline with the last view"),
  name: "Offline with the last view",
};
export const OfflineCachedPhone: Story = {
  ...story("offline-cached", "Offline with the last view", true),
  name: "Offline with the last view on a phone",
};
export const Updates: Story = {
  ...story("updates", "Inbox updates"),
  name: "Inbox updates",
  args: { initial: "updates", location: "home" },
};
export const UpdatesPhone: Story = {
  ...story("updates", "Inbox updates", true),
  name: "Inbox updates on a phone",
  args: { initial: "updates", phone: true, location: "home" },
};
export const WorstCase: Story = {
  ...story("worst-case", "Long names and address"),
  name: "Long names and address",
};
export const WorstCasePhone: Story = {
  ...story("worst-case", "Long names and address", true),
  name: "Long names and address on a phone",
};

async function createSpace({
  canvas,
  canvasElement,
  userEvent,
}: Parameters<NonNullable<Story["play"]>>[0]) {
  await userEvent.click(canvas.getByRole("button", { name: "Create a space" }));
  const page = within(canvasElement.ownerDocument.body);
  await userEvent.type(
    await page.findByRole("textbox", { name: "Name" }),
    "Field draft",
  );
  await userEvent.click(page.getByRole("button", { name: "Create space" }));
}

export const CreatePersonalSpace: Story = {
  ...story("other-reader", "Create a space in Dana’s namespace"),
  play: async (context) => {
    await createSpace(context);
    const { canvas } = context;
    await expect(
      await canvas.findByRole("heading", { name: "Field draft" }),
    ).toBeVisible();
    const { userEvent } = context;
    await userEvent.click(canvas.getByRole("button", { name: "More" }));
    await userEvent.click(
      await canvas.findByRole("button", { name: "Cursor" }),
    );
    await expect(
      await canvas.findByText(/join my Lorebay space field-draft/),
    ).toHaveTextContent("/dana");
  },
};

async function openCreateForm(
  {
    canvas,
    canvasElement,
    userEvent,
  }: Parameters<NonNullable<Story["play"]>>[0],
  phone: boolean,
) {
  const page = within(canvasElement.ownerDocument.body);
  await userEvent.click(canvas.getByRole("button", { name: "Create a space" }));
  const name = await page.findByRole("textbox", { name: "Name" });
  await waitFor(() => expect(name).toBeVisible());
  if (phone)
    await expect(name.closest("form")).toHaveAttribute("data-phone", "true");
  else await expect(name.closest("form")).not.toHaveAttribute("data-phone");
  await expect(
    page.getByRole("button", { name: "Create space" }),
  ).toBeVisible();
}

export const CreatePersonalSpaceForm: Story = {
  ...story("empty", "Create a personal space"),
  name: "Create a personal space",
  play: async (context) => openCreateForm(context, false),
};

export const CreatePersonalSpaceFormPhone: Story = {
  ...story("empty", "Create a personal space", true),
  name: "Create a personal space on a phone",
  play: async (context) => openCreateForm(context, true),
};

async function readOnlyLanding({
  canvas,
}: Parameters<NonNullable<Story["play"]>>[0]) {
  await expect(
    canvas.getByRole("heading", { name: /no spaces yet/i }),
  ).toBeVisible();
  await expect(
    canvas.queryByRole("button", { name: "Create a space" }),
  ).not.toBeInTheDocument();
  await expect(canvas.queryByText(/offline/i)).not.toBeInTheDocument();
}

export const ReadOnly: Story = {
  ...story("read-only", "Read only"),
  name: "Read only",
  play: readOnlyLanding,
};

export const ReadOnlyPhone: Story = {
  ...story("read-only", "Read only", true),
  name: "Read only on a phone",
  play: readOnlyLanding,
};

function ScopedPersonalLanding() {
  const [routes, setRoutes] = useState<readonly RouteId[]>([
    "namespace",
    "home",
  ]);
  return (
    <FrameWebBase.Provider value="/rowanfield">
      <SampleRouteScope.Provider value={{ restrictedTo: routes }}>
        <Button
          onClick={() => {
            setRoutes(["namespace", "home", "inbox"]);
          }}
        >
          Allow Inbox
        </Button>
        <PersonalLandingStory initial="updates" location="home" />
      </SampleRouteScope.Provider>
    </FrameWebBase.Provider>
  );
}

export const ScopedUpdates: Story = {
  ...story("updates", "Keep personal landing scope when routes change"),
  name: "Keep personal landing scope when routes change",
  render: () => <ScopedPersonalLanding />,
  play: async ({ canvas, userEvent }) => {
    const home = canvas.getByRole("link", { name: "Home" });
    await expect(home).toHaveAttribute("href", "/rowanfield/home");
    await expect(
      canvas.queryByRole("link", { name: "Inbox" }),
    ).not.toBeInTheDocument();
    await expect(
      canvas.getByRole("heading", { name: "Inbox updates" }),
    ).toBeVisible();
    await expect(
      canvas.queryByRole("button", { name: "Create a space" }),
    ).not.toBeInTheDocument();
    await userEvent.click(canvas.getByRole("button", { name: "Allow Inbox" }));
    await expect(canvas.getByRole("link", { name: "Inbox" })).toHaveAttribute(
      "href",
      "/rowanfield/inbox",
    );
    await expect(
      canvas.getByRole("heading", { name: "Inbox updates" }),
    ).toBeVisible();
    await expect(
      canvas.queryByRole("button", { name: "Create a space" }),
    ).not.toBeInTheDocument();
  },
};

export const StaleCreate: Story = {
  ...story("stale-create", "Refuse a stale create form"),
  play: async ({ canvas, canvasElement, userEvent }) => {
    const page = within(canvasElement.ownerDocument.body);
    await userEvent.click(
      canvas.getByRole("button", { name: "Create a space" }),
    );
    const name = await page.findByRole("textbox", { name: "Name" });
    await userEvent.type(name, "Field draft");
    canvas.getByText("Refresh the space list").click();
    await userEvent.click(page.getByRole("button", { name: "Create space" }));
    await expect(
      await canvas.findByText(
        "This space changed. Close the form and open it again.",
      ),
    ).toBeInTheDocument();
    await expect(name).toHaveValue("Field draft");
  },
};

export const PersonalSpaceMountedHome: Story = {
  ...story("personal-space", "Home from a mounted personal space"),
  args: { initial: "personal-space", webBase: "/rowanfield" },
  play: async ({ canvas, userEvent }) => {
    const home = await canvas.findByRole("link", { name: "Home" });
    await expect(home).toHaveAttribute(
      "href",
      "/rowanfield/home?namespace=elena",
    );
    await userEvent.click(home);
    await expect(canvas.getByLabelText("Delivered address")).toHaveTextContent(
      /^\/home\?namespace=elena$/,
    );
  },
};

export const PersonalHomeMountedHome: Story = {
  ...story("personal-home", "Home in a mounted personal namespace"),
  args: { initial: "personal-home", webBase: "/rowanfield" },
  play: async ({ canvas, userEvent }) => {
    const home = await canvas.findByRole("link", { name: "Home" });
    await expect(home).toHaveAttribute("href", "/rowanfield/home");
    await userEvent.click(home);
    await expect(canvas.getByLabelText("Delivered address")).toHaveTextContent(
      /^\/home$/,
    );
  },
};

export const JoinPromptCopyRefused: Story = {
  ...story("home-setup", "Join prompt copy refused"),
  beforeEach: refuseClipboard,
  play: async ({ canvas, canvasElement, userEvent }) => {
    await userEvent.click(canvas.getByRole("button", { name: "More" }));
    await userEvent.click(
      await canvas.findByRole("button", { name: "Cursor" }),
    );
    await userEvent.click(
      await canvas.findByRole("button", { name: /copy a prompt/i }),
    );
    await expect(
      await canvas.findByText(/Copy the selected prompt/),
    ).toBeVisible();
    await waitFor(() =>
      expect(canvasElement.ownerDocument.getSelection()?.toString()).toMatch(
        /join my Lorebay space/u,
      ),
    );
  },
};

function toolCopy(
  name: string,
  tool: RegExp,
  label: string,
  value: RegExp,
  options: { more?: boolean; admin?: boolean } = {},
): Story {
  return {
    ...story("home-setup", name),
    beforeEach: refuseClipboard,
    play: async ({ canvas, canvasElement, userEvent }) => {
      if (options.more)
        await userEvent.click(canvas.getByRole("button", { name: "More" }));
      await userEvent.click(await canvas.findByRole("button", { name: tool }));
      if (options.admin)
        await userEvent.click(
          canvas.getByRole("button", { name: "My company manages Claude" }),
        );
      await userEvent.click(canvas.getByRole("button", { name: label }));
      // The admin link is the one value the page doesn't already show.
      if (options.admin)
        await expect(
          await canvas.findByLabelText("Text to copy by hand"),
        ).toHaveTextContent(value);
      else
        await waitFor(() =>
          expect(
            canvasElement.ownerDocument.getSelection()?.toString(),
          ).toMatch(value),
        );
    },
  };
}

export const ConnectorNameCopyRefused = toolCopy(
  "Connector name copy refused",
  /^Claude$/u,
  "Copy name",
  /Lorebay/u,
);
export const ConnectorAddressCopyRefused = toolCopy(
  "Connector address copy refused",
  /^Claude$/u,
  "Copy address",
  /lorebay\.example\.com/u,
);
export const AdminLinkCopyRefused = toolCopy(
  "Connector admin link copy refused",
  /^Claude$/u,
  "Copy admin link",
  /namespace=/u,
  { admin: true },
);
export const ToolAddressCopyRefused = toolCopy(
  "Tool address copy refused",
  /^Other compatible tool$/u,
  "Copy address",
  /lorebay\.example\.com/u,
  { more: true },
);
export const SetupMessageCopyRefused = toolCopy(
  "Setup message copy refused",
  /^Claude Code$/u,
  "Copy the message",
  /claude mcp add --transport http/u,
);
export const CodexMessageCopyRefused = toolCopy(
  "Codex message copy refused",
  /^Codex$/u,
  "Copy the message",
  /codex mcp add lorebay/u,
);

export const ScopedOfflineRetry: Story = {
  ...story("offline-cached", "Retry a restricted personal landing"),
  name: "Retry a restricted personal landing",
  render: () => (
    <FrameWebBase.Provider value="/rowanfield">
      <SampleRouteScope.Provider
        value={{
          released: withoutPersonalSpaces,
          restrictedTo: ["namespace", "home"],
        }}
      >
        <PersonalLandingStory initial="offline-cached" location="home" />
      </SampleRouteScope.Provider>
    </FrameWebBase.Provider>
  ),
  play: async ({ canvas, userEvent }) => {
    await expect(canvas.getByRole("link", { name: "Home" })).toHaveAttribute(
      "href",
      "/rowanfield/home",
    );
    await expect(
      canvas.queryByRole("link", { name: "Inbox" }),
    ).not.toBeInTheDocument();
    await userEvent.click(canvas.getByRole("button", { name: "Try again" }));
    await expect(
      await canvas.findByRole("heading", { name: "Inbox updates" }),
    ).toBeVisible();
    await expect(canvas.queryByText(/offline/i)).not.toBeInTheDocument();
    await expect(
      canvas.queryByRole("link", { name: "Inbox" }),
    ).not.toBeInTheDocument();
    await expect(
      canvas.queryByRole("button", { name: "Create a space" }),
    ).not.toBeInTheDocument();
  },
};

function LostAccessLanding({
  message,
  phone = false,
}: {
  message?: string;
  phone?: boolean;
}) {
  const [closed, setClosed] = useState(false);
  const frame = {
    ...noSpacesFrame,
    namespace: {
      id: personalSpaceNamespace.id,
      name: `${world.me.name}'s org`,
      person: world.me.name,
      initial: world.me.initial,
      href: routePath("namespace", { namespace: world.me.personal }),
    },
    accountLinks: { personal: personalSettingsLinks },
    singleKeyShortcuts: false,
    onSignOut: () => {},
    onNavigate: () => {},
  };
  const navigation = sampleNavigation(frame, frame.onNavigate);
  return (
    <PersonalLandingView
      state="ready"
      frame={frame}
      navigation={navigation}
      location="home"
      phone={phone}
      updates={personalLandingUpdates()}
      onCreateSpace={() => {}}
      hasBanner={!closed}
      inboxBanner={
        <LostAccessBanner
          message={message}
          onDismiss={() => {
            setClosed(true);
          }}
        />
      }
    />
  );
}

const lostActor = requiredFixture(world.people[1], "world.people[1]");
const lostTaskA = requiredFixture(world.tasks[1], "world.tasks[1]");
const lostTaskB = requiredFixture(world.tasks[2], "world.tasks[2]");
const lostSpaceA = requiredFixture(
  world.spaces.find((space) => space.id === lostTaskA.space),
  "lostTaskA space",
);
const lostSpaceB = requiredFixture(
  world.spaces.find((space) => space.id === lostTaskB.space),
  "lostTaskB space",
);
const lostMomentMessage = `You were removed from ${world.org.name} by ${lostActor.name} · ${lostTaskA.key} in ${lostSpaceA.name} and ${lostTaskB.key} in ${lostSpaceB.name} canceled`;

export const LostAccessWithMoment: Story = {
  name: "Lost access · with moment",
  render: () => <LostAccessLanding message={lostMomentMessage} />,
};

export const LostAccessWithMomentPhone: Story = {
  name: "Lost access · with moment on a phone",
  globals: { viewport: { value: "phone", isRotated: false } },
  render: () => <LostAccessLanding message={lostMomentMessage} phone />,
};

export const LostAccessFallback: Story = {
  name: "Lost access · fallback",
  render: () => <LostAccessLanding />,
};

export const LostAccessFallbackPhone: Story = {
  name: "Lost access · fallback on a phone",
  globals: { viewport: { value: "phone", isRotated: false } },
  render: () => <LostAccessLanding phone />,
};

export const LostAccessClosed: Story = {
  name: "Lost access · closed",
  render: () => <LostAccessLanding message={lostMomentMessage} />,
  play: async ({ canvas, userEvent }) => {
    const notice = canvas
      .getByText(lostMomentMessage)
      .closest("[data-lost-access-notice]");
    const createSpace = canvas.getByRole("button", { name: "Create a space" });
    await expect(createSpace).toHaveAttribute("data-variant", "secondary");
    await userEvent.click(canvas.getByRole("button", { name: "Close notice" }));
    await expect(notice).toHaveAttribute("data-dismissed", "true");
    await expect(createSpace).toHaveAttribute("data-variant", "primary");
  },
};
