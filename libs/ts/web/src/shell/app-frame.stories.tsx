import { Button } from "@lorebay/ui/button";
import { Link } from "@lorebay/ui/link";
import { PageHeader } from "@lorebay/ui/page-header";
import { brokenStoryLogo, orgLogos, world } from "@lorebay/ui/story-data";
import type { Meta, StoryObj } from "@storybook/react-vite";
import { useState } from "react";
import { expect, waitFor, within } from "storybook/test";
import { everySurface } from "../release";
import { routePath, type RouteId } from "../routes";
import {
  arrangeFrame,
  arrangeManyFrame,
  fewerSectionsFrame,
  joinableFrame,
  joinableSpace,
  logoFrame,
  manySpacesFrame,
  noSpacesFrame,
  phoneFrame,
  sharedFrame,
} from "../sample/frame";
import { SampleAppFrame } from "../sample/frame-search";
import { ProfileStory } from "../sample/me-page";
import type { SpaceAccess } from "../sample/space-access";
import { useSpaceMenu } from "../sample/space-menu";
import { joinedSpaces, withSavedOrder } from "../sample/space-order";
import { membersOf, SpaceStoryDestination } from "../sample/space-story-route";
import {
  SpaceStorySession,
  useSpaceStorySession,
} from "../sample/story-session";
import { refuseClipboard } from "../sample/story-clipboard";
import { FrameWebBase, type AppFrameProps } from "./app-frame";
import { basedRouteHref } from "./route-navigation";
import { PageListState } from "./state-view";

type FrameStoryProps = Omit<
  AppFrameProps,
  | "onNavigate"
  | "onSignOut"
  | "singleKeyShortcuts"
  | "onSingleKeyShortcutsChange"
> & {
  role?: "Owner" | "Contributor";
  phone?: boolean;
  canJoin?: boolean;
  singleKeyShortcutsRefused?: boolean;
};

function FrameStory({
  role = "Owner",
  phone = false,
  canJoin,
  singleKeyShortcutsRefused,
  ...props
}: FrameStoryProps) {
  const session = useSpaceStorySession();
  const [memberships, setMemberships] = useState(props.spaces);
  const [destination, setDestination] = useState<string>();
  const [shortcuts, setShortcuts] = useState(true);
  const [refused, setRefused] = useState(false);
  const spaces = withSavedOrder(memberships, session.spaceOrder);
  const spaceId = props.spaceId ?? "crew";
  const access: SpaceAccess = {
    id: world.me.personal,
    role,
    availability: "ready",
  };
  const spaceMenu = useSpaceMenu({
    phone,
    access,
    session: membersOf(session, spaceId),
    visible: props.spaceId !== undefined,
    spaceId,
    spaceName: spaces.find(({ id }) => id === spaceId)?.name,
    navigate: setDestination,
  });
  const menuFrame = spaceMenu.frame(spaces, setDestination);
  const joined = spaces.some(({ id }) => id === joinableSpace.id);

  if (spaceMenu.route) return spaceMenu.route;
  if (destination) {
    return (
      <SpaceStoryDestination
        href={destination}
        session={session}
        phone={phone}
        released={props.released}
        onBack={() => {
          setDestination(undefined);
        }}
        navigate={setDestination}
      />
    );
  }
  return (
    <SpaceStorySession.Provider value={session}>
      <SampleAppFrame
        {...props}
        {...menuFrame}
        onNavigate={menuFrame.onNavigate ?? setDestination}
        origin={{ phone, access, session }}
        spaces={spaces}
        singleKeyShortcuts={shortcuts}
        onSingleKeyShortcutsChange={(next) => {
          if (singleKeyShortcutsRefused) setRefused(true);
          else setShortcuts(next);
        }}
        onSpaceOrderChange={session.setSpaceOrder}
        onSignOut={() => {
          setDestination(routePath("sign_in"));
        }}
      >
        {canJoin && !joined ? (
          <PageHeader
            title={joinableSpace.name}
            description="An open space in Rowanfield."
            actions={
              <Button
                onClick={() => {
                  setMemberships((current) =>
                    joinedSpaces(current, joinableSpace),
                  );
                }}
              >
                Join
              </Button>
            }
          />
        ) : typeof props.children === "function" ? undefined : (
          props.children
        )}
        {refused && <p role="alert">Couldn’t save the shortcut preference.</p>}
        {spaceMenu.overlay}
      </SampleAppFrame>
    </SpaceStorySession.Provider>
  );
}

const inbox = {
  ...sharedFrame,
  area: "inbox",
  spaceId: undefined,
  breadcrumb: undefined,
  section: undefined,
  children: <PageHeader title="Inbox" description="Waiting on you" />,
} satisfies FrameStoryProps;

const crewHeader = <PageHeader title="Crew launch" />;
const meta = {
  title: "Shell/App shell",
  component: FrameStory,
  parameters: { layout: "fullscreen" },
  args: { ...sharedFrame, children: <PageHeader title="Customer research" /> },
} satisfies Meta<typeof FrameStory>;

export default meta;
type Story = StoryObj<typeof meta>;
const phone = { viewport: { value: "phone", isRotated: false } };

export const InboxSelected: Story = { name: "The Inbox selected", args: inbox };
export const EverySection: Story = { name: "Space shell, every section" };
export const FewerSections: Story = {
  name: "Space shell, fewer sections",
  args: { ...fewerSectionsFrame, children: <PageHeader title="Goals" /> },
};
export const Contributor: Story = {
  name: "A contributor's space shell",
  args: {
    ...phoneFrame,
    role: "Contributor",
    spaces: phoneFrame.spaces.map((space) => ({ ...space, lead: false })),
    children: <PageHeader title="Tasks" />,
  },
};
export const OrganizationLogo: Story = {
  name: "Organization logo",
  args: { ...inbox, ...logoFrame(inbox, orgLogos.busy) },
};
export const OrganizationLogoFails: Story = {
  name: "A logo that fails to load",
  args: { ...inbox, ...logoFrame(inbox, brokenStoryLogo) },
};
export const OrganizationLogoTransparent: Story = {
  name: "Transparent organization logo",
  args: { ...inbox, ...logoFrame(inbox, orgLogos.transparent) },
};
export const OrganizationLogoDark: Story = {
  name: "Dark organization logo",
  args: { ...inbox, ...logoFrame(inbox, orgLogos.dark) },
};
export const OrganizationLogoWide: Story = {
  name: "Wide organization logo",
  args: { ...inbox, ...logoFrame(inbox, orgLogos.wide) },
};
export const OrganizationLogoOnAPhone: Story = {
  ...OrganizationLogo,
  name: "Organization logo on a phone",
  args: { ...OrganizationLogo.args, phone: true },
  globals: phone,
};
export const ManySpaces: Story = { args: manySpacesFrame };
export const NoSpaces: Story = {
  name: "No spaces",
  args: {
    ...noSpacesFrame,
    children: (
      <PageListState
        title="You’re in no spaces yet"
        line="Find an open space in Rowanfield."
        action={{
          href: routePath("namespace", { namespace: world.org.slug }),
          label: "Browse Rowanfield’s spaces",
        }}
      />
    ),
  },
};

const openSwitcher: NonNullable<Story["play"]> = async ({
  canvas,
  userEvent,
}) => {
  const trigger = canvas
    .getAllByRole("button")
    .find(
      (node) =>
        node.getAttribute("aria-description")?.endsWith("switch space") &&
        node.getClientRects().length > 0,
    );
  if (!trigger) throw new Error("Missing the active space switcher.");
  await userEvent.click(trigger);
};

const openArrange: NonNullable<Story["play"]> = async (context) => {
  await openSwitcher(context);
  const page = within(context.canvasElement.ownerDocument.body);
  await context.userEvent.click(
    await page.findByRole("menuitem", { name: "Arrange spaces" }),
  );
};

const crew = { ...arrangeFrame, children: crewHeader };

export const SpaceActions: Story = {
  name: "Space actions",
  args: crew,
  play: async ({ canvas, userEvent }) => {
    await userEvent.click(
      canvas.getByRole("button", { name: "Space actions" }),
    );
  },
};
export const CopyJoinPrompt: Story = {
  name: "Copy the join prompt",
  args: crew,
  play: async ({ canvas, userEvent }) => {
    await userEvent.click(
      canvas.getByRole("button", { name: "Copy the join prompt" }),
    );
  },
};
export const CopyingRefused: Story = {
  ...CopyJoinPrompt,
  name: "Copying refused",
  beforeEach: refuseClipboard,
  play: async (context) => {
    await CopyJoinPrompt.play?.(context);
    const page = within(context.canvasElement.ownerDocument.body);
    await context.userEvent.click(
      await page.findByRole("button", { name: "Copy a prompt for your agent" }),
    );
    await expect(
      await page.findByText(/Copy the selected prompt/),
    ).toBeVisible();
    await expect(
      context.canvasElement.ownerDocument.getSelection()?.toString(),
    ).toMatch(/Crew launch.*Rowanfield/u);
  },
};

export const LeadSpaceSheet: Story = {
  name: "The space sheet for a lead",
  args: { ...crew, phone: true },
  globals: phone,
  play: openSwitcher,
};

export const ContributorSpaceSheet: Story = {
  ...Contributor,
  name: "The space sheet for a contributor",
  args: { ...Contributor.args, phone: true },
  globals: phone,
  play: openSwitcher,
};

export const SpaceMenuRowOnAPhone: Story = {
  ...LeadSpaceSheet,
  name: "The space menu row on a phone",
  play: async (context) => {
    await openSwitcher(context);
    const page = within(context.canvasElement.ownerDocument.body);
    await context.userEvent.click(
      await page.findByRole("button", { name: "Space actions" }),
    );
  },
};

export const ArrangeSpaces: Story = {
  name: "Arrange spaces",
  args: crew,
  play: openArrange,
};
export const FourteenSpaces: Story = {
  name: "Fourteen spaces",
  args: { ...arrangeManyFrame, children: crewHeader },
  play: openArrange,
};
export const ArrangeSpacesOnAPhone: Story = {
  ...LeadSpaceSheet,
  name: "On a phone",
  play: openArrange,
};
export const NewlyJoinedSpace: Story = {
  name: "A newly joined space",
  args: { ...joinableFrame, canJoin: true },
  play: async ({ canvas, userEvent }) => {
    await userEvent.click(canvas.getByRole("button", { name: "Join" }));
  },
};
export const MeOnAPhone: Story = {
  name: "Me on a phone",
  globals: phone,
  render: () => <ProfileStory initial="me-index" />,
};

export const SearchRecentVisits: Story = {
  name: "Search, recent visits",
  args: { initialPanel: "search" },
};
export const SearchNoMatch: Story = {
  ...SearchRecentVisits,
  name: "Search, no match",
  args: { ...SearchRecentVisits.args, initialSearch: "no such record" },
};
export const SearchByName: Story = {
  ...SearchRecentVisits,
  name: "Search by name",
  args: { ...SearchRecentVisits.args, initialSearch: "launch" },
};
export const SearchArchived: Story = {
  ...SearchRecentVisits,
  name: "Search archived records",
  args: { ...SearchRecentVisits.args, initialSearch: "T-12" },
};
export const SearchNonLatin: Story = {
  ...SearchRecentVisits,
  name: "Search non-Latin names",
  args: { ...SearchRecentVisits.args, initialSearch: "インタビュー" },
};
export const ShortcutsSaveRefused: Story = {
  name: "Shortcut preference save refused",
  args: {
    ...inbox,
    initialPanel: "shortcuts",
    singleKeyShortcutsRefused: true,
  },
};
export const ShortcutsSaveRefusedOnAPhone: Story = {
  ...ShortcutsSaveRefused,
  name: "Shortcut preference save refused on a phone",
  args: { ...ShortcutsSaveRefused.args, phone: true },
  globals: phone,
};

const crewRoute = { namespace: world.org.slug, space: "crew" };
const crewHref = routePath("space", crewRoute);
const limited = ["home", "space"] satisfies RouteId[];
const withoutOverview = new Set(
  [...everySurface].filter((surface) => surface !== "space_pages"),
);

function RetainedNavigation({ base }: { base: string }) {
  const [restrictions, setRestrictions] = useState<readonly RouteId[]>(limited);
  const [released, setReleased] = useState(everySurface);
  const [receipts, setReceipts] = useState<string[]>([]);
  return (
    <FrameWebBase.Provider value={base}>
      <nav aria-label="Preview controls">
        <Button
          onClick={() => {
            setRestrictions([...limited, "tasks"]);
          }}
        >
          Show Tasks
        </Button>
        <Button
          onClick={() => {
            setRestrictions(["home"]);
          }}
        >
          Withhold the space
        </Button>
        <Button
          onClick={() => {
            setReleased(withoutOverview);
          }}
        >
          Withhold Overview
        </Button>
        <Button
          onClick={() => {
            setRestrictions(limited);
            setReleased(everySurface);
          }}
        >
          Restore access
        </Button>
        <Button
          onClick={() => {
            window.history.back();
          }}
        >
          Back to the source
        </Button>
      </nav>
      <output aria-label="Package navigation">{receipts.join(", ")}</output>
      <SampleAppFrame
        {...inbox}
        restrictedTo={restrictions}
        released={released}
        retainHref={crewHref}
        singleKeyShortcuts={false}
        onSignOut={() => {}}
        onNavigate={(href) => {
          setReceipts((previous) => [...previous, href]);
        }}
      >
        <PageHeader title="Navigation source" />
        <p>
          <Link href={basedRouteHref(base, "space", crewRoute)}>
            Open Crew launch
          </Link>
          {" · "}
          <Link href={basedRouteHref(base, "tasks", crewRoute)}>
            Withheld task list
          </Link>
          {" · "}
          <Link href={base + "/unhandled-address"}>An unhandled address</Link>
          {" · "}
          <Link href="https://example.com/handbook">External handbook</Link>
        </p>
      </SampleAppFrame>
    </FrameWebBase.Provider>
  );
}

function retainedStory(name: string, base: string): Story {
  return {
    name,
    render: () => <RetainedNavigation base={base} />,
    play: async ({ canvas, canvasElement, userEvent }) => {
      const document = canvasElement.ownerDocument;
      const home = canvas.getByRole("link", { name: "Home" });
      await expect(home).toHaveAttribute("href", basedRouteHref(base, "home"));
      await userEvent.click(home);
      await expect(
        canvas.getByLabelText("Package navigation"),
      ).toHaveTextContent(/^\/home$/u);

      const retained = canvas.getByRole("link", { name: "Open Crew launch" });
      await expect(retained).toHaveAttribute("href", base + crewHref);
      const nativeClicks: boolean[] = [];
      function captureNative(event: MouseEvent) {
        nativeClicks.push(!event.defaultPrevented);
        event.preventDefault();
      }
      document.addEventListener("click", captureNative, { once: true });
      try {
        await userEvent.keyboard("{Control>}");
        await userEvent.click(retained);
      } finally {
        await userEvent.keyboard("{/Control}");
        document.removeEventListener("click", captureNative);
      }
      for (const name of [
        "External handbook",
        "An unhandled address",
        "Withheld task list",
      ]) {
        document.addEventListener("click", captureNative, { once: true });
        try {
          await userEvent.click(canvas.getByRole("link", { name }));
        } finally {
          document.removeEventListener("click", captureNative);
        }
      }
      await expect(nativeClicks).toEqual([true, true, true, true]);
      await userEvent.click(retained);
      await waitFor(async () => {
        await expect(
          canvas.queryByRole("heading", { name: "Navigation source" }),
        ).toBeNull();
      });
      await userEvent.click(canvas.getByRole("button", { name: "Show Tasks" }));
      await expect(canvas.queryByRole("link", { name: "Tasks" })).toBeNull();
      await userEvent.click(
        canvas.getByRole("button", { name: "Withhold the space" }),
      );
      await expect(
        await canvas.findByRole("heading", { name: "Navigation source" }),
      ).toBeVisible();
      await userEvent.click(
        canvas.getByRole("button", { name: "Restore access" }),
      );
      await waitFor(async () => {
        await expect(
          canvas.queryByRole("heading", { name: "Navigation source" }),
        ).toBeNull();
      });
      await userEvent.click(
        canvas.getByRole("button", { name: "Withhold Overview" }),
      );
      await expect(
        await canvas.findByRole("heading", { name: "Navigation source" }),
      ).toBeVisible();
      await userEvent.click(
        canvas.getByRole("button", { name: "Back to the source" }),
      );
      await userEvent.click(
        canvas.getByRole("button", { name: "Restore access" }),
      );
      await expect(
        await canvas.findByRole("heading", { name: "Navigation source" }),
      ).toBeVisible();
    },
  };
}

export const RetainedNavigationAtRoot = retainedStory(
  "Retained navigation at the root",
  "",
);
export const RetainedNavigationAtMountedBase = retainedStory(
  "Retained navigation at a nested base",
  "/rowanfield",
);
