import type { CommandPaletteItem } from "@lorebay/ui/command-palette";
import { Tag } from "@lorebay/ui/tag";
import type { UserMenuTheme } from "@lorebay/ui/user-menu";
import { crewJoinPrompt } from "../sample/crew-join-prompt";
import { isFrameSearchItem, scopedStorySearch } from "../sample/frame-search";
import { AppFrame } from "./app-frame";
import { Button } from "@lorebay/ui/button";
import {
  Dialog,
  DialogBackdrop,
  DialogBody,
  DialogClose,
  DialogContent,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@lorebay/ui/dialog";
import { Field, FieldLabel } from "@lorebay/ui/field";
import { Input } from "@lorebay/ui/input";
import { Link } from "@lorebay/ui/link";
import { MenuItem } from "@lorebay/ui/menu";
import { PageHeader } from "@lorebay/ui/page-header";
import { SlotPlaceholder } from "@lorebay/ui/slot-placeholder";
import { brokenStoryLogo, orgLogos, world } from "@lorebay/ui/story-data";
import type { Meta, StoryObj } from "@storybook/react-vite";
import { useState, useSyncExternalStore } from "react";
import { expect, waitFor, within } from "storybook/test";
import { Blocks, BookOpen, ListChecks, Target } from "lucide-react";
import { routePath, type RouteId } from "../routes";
import {
  arrangeFrame,
  arrangeManyFrame,
  everySurface,
  fewerSectionsFrame,
  joinableFrame,
  joinableSpace,
  logoFrame,
  manySpacesFrame,
  noSpacesFrame,
  phoneFrame,
  sampleHelpEmail,
  sharedFrame,
} from "../sample/frame";
import { SampleAppFrame } from "../sample/frame-search";
import type { SpaceAccess } from "../sample/space-access";
import { useSpaceMenu } from "../sample/space-menu";
import { joinedSpaces, withSavedOrder } from "../sample/space-order";
import { membersOf, SpaceStoryDestination } from "../sample/space-story-route";
import {
  SpaceStorySession,
  useSpaceStorySession,
} from "../sample/story-session";
import { refuseClipboard } from "../sample/story-clipboard";
import {
  FrameWebBase,
  useNamespaceMenuButton,
  type AppFrameProps,
} from "./app-frame";
import { basedRouteHref } from "./route-navigation";
import { DeletedBanner, PageListState } from "./state-view";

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
  hideShortcutSwitch?: boolean;
};

function FrameStory({
  role = "Owner",
  phone = false,
  canJoin,
  singleKeyShortcutsRefused,
  hideShortcutSwitch,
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
        spaces={menuFrame.spaces ?? spaces}
        singleKeyShortcuts={shortcuts}
        onSingleKeyShortcutsChange={
          hideShortcutSwitch
            ? undefined
            : (next) => {
                if (singleKeyShortcutsRefused) setRefused(true);
                else setShortcuts(next);
              }
        }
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

export const InboxSelected: Story = {
  name: "The Inbox selected",
  args: {
    ...inbox,
    navItems: [{ id: "navItems", label: "‹navItems›", href: "#navItems" }],
    namespaceMenuEnd: (
      <SlotPlaceholder name="namespaceMenuEnd" layout="block" />
    ),
  },
};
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
  canvasElement,
  userEvent,
}) => {
  const trigger = [
    ...canvasElement.querySelectorAll<HTMLElement>("[data-scope-switcher]"),
  ].find((node) => node.getClientRects().length > 0);
  if (!trigger) throw new Error("Missing the active space switcher.");
  await userEvent.click(trigger);
};

const openArrange: NonNullable<Story["play"]> = async (context) => {
  await openSwitcher(context);
  const item = context.canvasElement.ownerDocument.querySelector<HTMLElement>(
    "[data-scope-arrange]",
  );
  if (!item) throw new Error("Missing Arrange spaces menu item.");
  await context.userEvent.click(item);
};

const crew = { ...arrangeFrame, children: crewHeader };

export const SpaceActions: Story = {
  name: "Space actions",
  args: crew,
  play: async (context) => {
    await openSwitcher(context);
    const page = within(context.canvasElement.ownerDocument.body);
    const copy = await page.findByRole("menuitem", { name: "Copy prompt" });
    const leave = await page.findByRole("menuitem", { name: "Leave" });
    await waitFor(async () => {
      await expect(copy).toBeVisible();
      await expect(leave).toBeVisible();
    });
  },
};

export const CopyJoinPrompt: Story = {
  name: "Copy prompt",
  args: crew,
  play: async (context) => {
    await openSwitcher(context);
    const page = within(context.canvasElement.ownerDocument.body);
    const copy = await page.findByRole("menuitem", {
      name: "Copy prompt",
    });
    await waitFor(async () => {
      await expect(copy).toBeVisible();
    });
    await context.userEvent.click(copy);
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
      await page.findByRole("button", { name: "Copy prompt" }),
    );
    await expect(
      await page.findByText(/Press (Ctrl\+|⌘)C to copy/u),
    ).toBeVisible();
    await expect(
      context.canvasElement.ownerDocument.getSelection()?.toString(),
    ).toMatch(/space crew-launch in rowanfield/u);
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
    await expect(
      await page.findByRole("menuitem", { name: "Copy prompt" }),
    ).toBeVisible();
    await expect(
      page.getByRole("menuitem", { name: /\d+ people/u }),
    ).toBeVisible();
    await expect(page.getByText(/\d+ agents/u)).toBeVisible();
  },
};

export const SpaceSheetOnAPhoneAsALead: Story = {
  name: "Space sheet on a phone, as a lead",
  args: { ...crew, phone: true },
  globals: phone,
  play: async (context) => {
    await openSwitcher(context);
    const page = within(context.canvasElement.ownerDocument.body);
    await expect(
      await page.findByRole("menuitem", { name: "Settings" }),
    ).toBeVisible();
    await expect(
      await page.findByRole("menuitem", { name: "Leave" }),
    ).toBeVisible();
  },
};

export const SpaceSheetOnAPhoneAsAMember: Story = {
  name: "Space sheet on a phone, as a member",
  args: {
    ...crew,
    phone: true,
    role: "Contributor",
    spaces: crew.spaces.map((space) =>
      space.id === "crew" ? { ...space, lead: false } : space,
    ),
  },
  globals: phone,
  play: async (context) => {
    await openSwitcher(context);
    const page = within(context.canvasElement.ownerDocument.body);
    await expect(
      await page.findByRole("menuitem", { name: "Leave" }),
    ).toBeVisible();
    await expect(page.queryByRole("menuitem", { name: "Settings" })).toBeNull();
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
const home = {
  ...sharedFrame,
  area: "home",
  spaceId: undefined,
  breadcrumb: undefined,
  section: undefined,
  children: <PageHeader title="Home" />,
} satisfies FrameStoryProps;

function visibleArea(root: HTMLElement, area: string): HTMLElement {
  const candidates = Array.from(
    root.querySelectorAll<HTMLElement>(`[data-area="${area}"]`),
  );
  const visible = candidates.find((el) => {
    const style = root.ownerDocument.defaultView?.getComputedStyle(el);
    return (
      style?.display !== "none" &&
      style?.visibility !== "hidden" &&
      el.getBoundingClientRect().width > 0
    );
  });
  if (!visible) throw new Error(`Visible [data-area="${area}"] not found`);
  return visible;
}

export const MeOnAPhone: Story = {
  name: "Me on a phone",
  args: { ...home, phone: true, helpEmail: sampleHelpEmail },
  globals: phone,
  play: async ({ canvasElement, userEvent }) => {
    const page = within(canvasElement.ownerDocument.body);
    await userEvent.click(visibleArea(canvasElement, "me"));
    await expect(
      await page.findByRole("link", { name: /^Profile\b/u }),
    ).toBeVisible();
    await expect(page.queryByRole("dialog")).not.toBeInTheDocument();
  },
};

export const HelpAndShortcuts: Story = {
  name: "Help and shortcuts",
  args: { ...home, initialPanel: "shortcuts", helpEmail: sampleHelpEmail },
};

export const HelpAndShortcutsOnAPhone: Story = {
  name: "Help and shortcuts on a phone",
  args: { ...HelpAndShortcuts.args, phone: true },
  globals: phone,
};

const recentStoryItems = sharedFrame.searchGroups
  .filter(({ id }) => id === "tasks" || id === "goals")
  .flatMap((group) =>
    group.items.slice(0, 2).map((item) => ({
      ...item,
      description: undefined,
      icon: group.id === "goals" ? Target : ListChecks,
    })),
  );

export const SearchRecentVisits: Story = {
  name: "Search, recent visits",
  args: { initialPanel: "search", searchRecent: recentStoryItems },
};
export const SearchRanked: Story = {
  name: "Search, ranked results",
  render: () => {
    const firstTask = sharedFrame.searchGroups
      .find(({ id }) => id === "tasks")
      ?.items.find(({ title }) => /launch/iu.test(title));
    const otherTasks =
      sharedFrame.searchGroups
        .find(({ id }) => id === "tasks")
        ?.items.filter((item) => item.id !== firstTask?.id)
        .slice(0, 2) ?? [];
    const goals =
      sharedFrame.searchGroups
        .find(({ id }) => id === "goals")
        ?.items.slice(0, 1) ?? [];
    const found = [
      ...(firstTask
        ? [
            {
              id: "tasks",
              label: "Tasks",
              items: [
                {
                  ...firstTask,
                  description: undefined,
                  trailing: undefined,
                  icon: ListChecks,
                },
                ...otherTasks.map((item, index) => ({
                  ...item,
                  description: undefined,
                  icon: index === 0 ? BookOpen : ListChecks,
                  trailing:
                    index === 0 ? world.worstCase.org.name : "Ops & support",
                })),
              ],
            },
          ]
        : []),
      ...(goals.length
        ? [
            {
              id: "goals",
              label: "Goals",
              items: goals.map((item) => ({
                ...item,
                description: undefined,
                icon: Target,
              })),
            },
          ]
        : []),
    ];
    return (
      <AppFrame
        {...sharedFrame}
        searchGroups={[]}
        initialPanel="search"
        initialSearch="launch"
        searchFound={found}
        singleKeyShortcuts={false}
        onSearchSelect={() => {}}
        onNavigate={() => {}}
        onSignOut={() => {}}
      >
        <PageHeader title="Customer research" />
      </AppFrame>
    );
  },
  play: async ({ canvasElement }) => {
    const page = within(canvasElement.ownerDocument.body);
    await expect(await page.findByText("Best match")).toBeVisible();
    await expect(await page.findByText("Also found")).toBeVisible();
  },
};
export const SearchHostPageMatch: Story = {
  name: "Search, host page match",
  render: () => {
    const found = [
      {
        id: "pages",
        label: "Pages",
        items: [
          {
            id: "host:reports:ops",
            title: "Reports",
            icon: Blocks,
            trailing: "Ops & support",
          },
          {
            id: "host:reports:current",
            title: "Reports",
            icon: Blocks,
          },
        ],
      },
    ];
    return (
      <AppFrame
        {...sharedFrame}
        searchGroups={[]}
        initialPanel="search"
        initialSearch="reports"
        searchFound={found}
        singleKeyShortcuts={false}
        onSearchSelect={() => {}}
        onNavigate={() => {}}
        onSignOut={() => {}}
      >
        <PageHeader title="Customer research" />
      </AppFrame>
    );
  },
};
export const PhoneMoreSheet: Story = {
  name: "Phone More sheet",
  args: { ...Contributor.args, phone: true },
  globals: phone,
  play: async ({ canvasElement, userEvent }) => {
    const trigger = canvasElement.querySelector<HTMLElement>("[data-more]");
    if (!trigger) throw new Error("Missing the phone More section trigger.");
    await userEvent.click(trigger);
    const page = within(canvasElement.ownerDocument.body);
    await expect(
      await page.findByRole("menuitem", { name: "Knowledge" }),
    ).toBeVisible();
  },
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
function ArchivedSearch() {
  const [picked, setPicked] = useState<ReturnType<typeof archivedRecord>>();
  function archivedRecord(item: CommandPaletteItem) {
    return isFrameSearchItem(item) && item.archived ? item : undefined;
  }
  return (
    <AppFrame
      {...sharedFrame}
      {...scopedStorySearch(sharedFrame)}
      initialPanel="search"
      initialSearch="T-12"
      singleKeyShortcuts={false}
      onSearchSelect={(item) => {
        setPicked(archivedRecord(item));
      }}
      onNavigate={() => {}}
      onSignOut={() => {}}
    >
      {picked ? (
        <PageHeader
          title={picked.title}
          recordKey={picked.key}
          status={<Tag>Archived</Tag>}
          metadata={picked.description}
        />
      ) : (
        <PageHeader title="Customer research" />
      )}
    </AppFrame>
  );
}

export const SearchArchived: Story = {
  name: "Search archived records",
  render: () => <ArchivedSearch />,
  play: async ({ canvas, canvasElement, userEvent }) => {
    const page = within(canvasElement.ownerDocument.body);
    const row = await page.findByRole("option", {
      name: /Launch checklist.*Archived|Archived.*Launch checklist/u,
    });
    await userEvent.click(row);
    await expect(
      await canvas.findByRole("heading", { name: /Launch checklist/u }),
    ).toBeVisible();
    await expect(canvas.getByText("Archived", { exact: true })).toBeVisible();
  },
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
const limited = ["home", "space", "task"] satisfies RouteId[];
const withoutOverview = new Set(
  [...everySurface].filter((surface) => surface !== "space_pages"),
);

function RetainedNavigation({ base }: { base: string }) {
  const [restrictions, setRestrictions] = useState<readonly RouteId[]>();
  const [released, setReleased] = useState(everySurface);
  const [receipts, setReceipts] = useState<string[]>([]);
  return (
    <FrameWebBase.Provider value={base}>
      <nav aria-label="Preview controls">
        <Button
          onClick={() => {
            setRestrictions(limited);
          }}
        >
          Apply opening restrictions
        </Button>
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
      const home = visibleArea(canvasElement, "home");
      await expect(home).toHaveAttribute("href", basedRouteHref(base, "home"));
      await userEvent.click(home);
      await expect(
        canvas.getByLabelText("Package navigation"),
      ).toHaveTextContent(/^\/home$/u);

      const page = within(document.body);
      await userEvent.click(visibleArea(canvasElement, "search"));
      const query = await page.findByRole("combobox");
      await userEvent.type(query, "T-89");
      await userEvent.click(await page.findByRole("option", { name: /T-89/u }));
      await expect(
        await canvas.findByRole(
          "heading",
          {
            name: /Crew Rule support example/u,
          },
          { timeout: 5000 },
        ),
      ).toBeVisible();
      const taskHref = routePath("task", { ...crewRoute, key: "T-89" });
      await expect(window.history.state).toMatchObject({
        sampleSearch: { hops: [expect.objectContaining({ href: taskHref })] },
      });
      await userEvent.click(
        canvas.getByRole("button", { name: "Back to the source" }),
      );
      await expect(
        await canvas.findByRole("heading", { name: "Navigation source" }),
      ).toBeVisible();

      await userEvent.click(
        canvas.getByRole("button", { name: "Apply opening restrictions" }),
      );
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

export const SearchJoinPromptCopyRefused: Story = {
  name: "Search join prompt copy refused",
  args: {
    ...crew,
    initialPanel: "search",
    initialSearch: "Copy the join prompt",
  },
  beforeEach: refuseClipboard,
  play: async ({ canvasElement, userEvent }) => {
    const page = within(canvasElement.ownerDocument.body);
    await userEvent.click(
      await page.findByRole("option", { name: /Copy the join prompt/u }),
    );
    const manual = await page.findByLabelText("Join prompt");
    await expect(manual.textContent).toBe(crewJoinPrompt());
  },
};

export const WithoutSearchOrShortcutSwitch: Story = {
  name: "Without search or the shortcut switch",
  args: {
    ...inbox,
    rail: ["inbox"],
    searchGroups: undefined,
    hideShortcutSwitch: true,
    initialPanel: "shortcuts",
  },
  play: async ({ canvas, canvasElement }) => {
    await expect(canvas.queryByRole("button", { name: "Search" })).toBeNull();
    const page = within(canvasElement.ownerDocument.body);
    await expect(
      page.queryByRole("switch", { name: /Single-key shortcuts/u }),
    ).toBeNull();
  },
};

function PhoneTheme() {
  const [value, onValueChange] = useState<UserMenuTheme>("system");
  return (
    <AppFrame
      {...phoneFrame}
      restrictedTo={["home", "space", "tasks", "settings_profile"]}
      appearance={{ value, onValueChange }}
      singleKeyShortcuts={false}
      onNavigate={() => {}}
      onSignOut={() => {}}
    >
      <PageHeader title="Tasks" />
      <output aria-label="Theme preference">{value}</output>
    </AppFrame>
  );
}

export const PhoneThemePreference: Story = {
  name: "Theme on a phone",
  globals: phone,
  render: () => <PhoneTheme />,
  play: async ({ canvas, canvasElement, userEvent }) => {
    const account = canvasElement.querySelector<HTMLElement>(
      "[data-account-menu] button",
    );
    if (!account) throw new Error("Missing the account menu button.");
    await userEvent.click(account);
    const dark = await waitFor(() => {
      const node = canvasElement.ownerDocument.querySelector<HTMLElement>(
        '[data-theme-choice="dark"]',
      );
      if (!node) throw new Error("Missing the dark theme choice.");
      return node;
    });
    await userEvent.click(dark);
    await expect(canvas.getByLabelText("Theme preference")).toHaveTextContent(
      "dark",
    );
  },
};

export const OrganizationNamespaceRail: Story = {
  ...InboxSelected,
  name: "Organization namespace and Home",
  play: async ({ canvas, canvasElement }) => {
    await expect(
      canvas.getByText(world.org.name, { exact: true }),
    ).toBeVisible();
    await expect(visibleArea(canvasElement, "home")).toHaveAttribute(
      "href",
      routePath("home"),
    );
  },
};

const longNamespace = {
  ...sharedFrame.namespace,
  name: world.worstCase.org.name,
  initial: world.worstCase.org.initial,
};
function serverEntry(label: string) {
  return { id: label, label, href: "#navItems" };
}
function numbered(label: string, count: number) {
  return Array.from(
    { length: count },
    (_, index) => `${label} ${String(index + 1)}`,
  );
}

export const LongNamespaceName: Story = {
  name: "A long namespace name",
  args: {
    ...InboxSelected.args,
    namespace: longNamespace,
    navItems: [
      "‹navItems›",
      "‹navItems› with a longer name",
      "‹navItemsAsOneUnbrokenWord›",
    ].map(serverEntry),
  },
};
export const LongNamespaceNamePhone: Story = {
  name: "A long namespace name on a phone",
  args: { ...LongNamespaceName.args, phone: true },
  globals: phone,
};
export const ManyServerEntries: Story = {
  name: "Many server entries",
  args: {
    ...InboxSelected.args,
    navItems: numbered("‹navItems›", 8).map(serverEntry),
  },
};
export const ManyServerEntriesPhone: Story = {
  name: "Many server entries on a phone",
  args: { ...ManyServerEntries.args, phone: true },
  globals: phone,
};
const namespaceWithSettings = {
  ...inbox.namespace,
  settingsHref: "#settings",
};
export const NamespaceMenu: Story = {
  name: "The namespace menu",
  args: {
    ...InboxSelected.args,
    namespace: namespaceWithSettings,
    initialPanel: "namespace",
    namespaceMenuEnd: undefined,
  },
  play: async ({ canvasElement }) => {
    const page = within(canvasElement.ownerDocument.body);
    const settings = await waitFor(() => {
      const node = canvasElement.ownerDocument.querySelector<HTMLElement>(
        "[data-namespace-settings]",
      );
      if (!node) throw new Error("Missing the namespace settings menu item.");
      return node;
    });
    await waitFor(async () => {
      await expect(settings).toBeVisible();
    });
    await expect(settings).toHaveAttribute("href", "#settings");
    await expect(page.queryByRole("separator")).toBeNull();
  },
};
export const NamespaceMenuPhone: Story = {
  name: "The namespace menu on a phone",
  args: { ...NamespaceMenu.args, phone: true },
  globals: phone,
};
export const NamespaceMenuManyEntries: Story = {
  name: "The namespace menu, many entries",
  args: {
    ...InboxSelected.args,
    namespace: namespaceWithSettings,
    initialPanel: "namespace",
    namespaceMenuEnd: numbered("‹namespaceMenuEnd›", 24).map((label, index) => (
      <MenuItem key={label} value={label}>
        {index === 1
          ? `${label} with a label longer than the menu is wide`
          : label}
      </MenuItem>
    )),
  },
};
export const NamespaceMenuManyEntriesPhone: Story = {
  name: "The namespace menu, many entries on a phone",
  args: { ...NamespaceMenuManyEntries.args, phone: true },
  globals: phone,
};
const hostDialogListeners = new Set<() => void>();
let hostDialogState = { open: false, saved: "" };

function subscribeHostDialog(listener: () => void) {
  hostDialogListeners.add(listener);
  return () => {
    hostDialogListeners.delete(listener);
  };
}

function getHostDialogState() {
  return hostDialogState;
}

function setHostDialogState(next: Partial<typeof hostDialogState>) {
  hostDialogState = { ...hostDialogState, ...next };
  for (const listener of hostDialogListeners) listener();
}

function HostNamespaceMenuItem() {
  return (
    <MenuItem
      label="Edit label"
      onSelect={() => {
        setHostDialogState({ open: true });
      }}
    >
      Edit label…
    </MenuItem>
  );
}

function HostFrameDialog() {
  const menuButton = useNamespaceMenuButton();
  const { open } = useSyncExternalStore(
    subscribeHostDialog,
    getHostDialogState,
    getHostDialogState,
  );
  const [name, setName] = useState(world.org.name);
  return (
    <Dialog
      open={open}
      onOpenChange={(next) => {
        setHostDialogState({ open: next });
      }}
    >
      <DialogBackdrop />
      <DialogContent finalFocus={menuButton}>
        <DialogHeader>
          <DialogTitle>Edit label</DialogTitle>
          <DialogClose />
        </DialogHeader>
        <form
          onSubmit={(event) => {
            event.preventDefault();
            setHostDialogState({ open: false, saved: name });
          }}
        >
          <DialogBody>
            <Field>
              <FieldLabel>Label</FieldLabel>
              <Input
                value={name}
                onValueChange={setName}
                aria-label="Label"
                autoFocus
              />
            </Field>
          </DialogBody>
          <DialogFooter>
            <Button
              type="button"
              variant="ghost"
              onClick={() => {
                setHostDialogState({ open: false });
              }}
            >
              Cancel
            </Button>
            <Button type="submit" variant="primary">
              Save
            </Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  );
}

function HostSavedDescription() {
  const { saved } = useSyncExternalStore(
    subscribeHostDialog,
    getHostDialogState,
    getHostDialogState,
  );
  return <>{saved || "Waiting on you"}</>;
}

const playNamespaceMenuDialog: NonNullable<Story["play"]> = async ({
  canvasElement,
  userEvent,
}) => {
  setHostDialogState({ open: false, saved: "" });
  const page = within(canvasElement.ownerDocument.body);
  const trigger = await waitFor(() => {
    const node = canvasElement.ownerDocument.querySelector<HTMLElement>(
      "[data-namespace-menu-trigger]",
    );
    if (!node) throw new Error("Missing the namespace menu trigger.");
    return node;
  });
  await userEvent.click(trigger);
  const item = await page.findByRole("menuitem", { name: "Edit label…" });
  await userEvent.click(item);
  const dialog = await page.findByRole("dialog", { name: "Edit label" });
  await waitFor(async () => {
    await expect(dialog).toBeVisible();
  });
  await waitFor(async () => {
    await expect(page.queryByRole("menu")).toBeNull();
  });
  const input = await within(dialog).findByRole("textbox", { name: "Label" });
  await userEvent.clear(input);
  await userEvent.type(input, "Team space");
  await userEvent.keyboard("{Home}");
  await expect(input).toHaveValue("Team space");
  await expect(input).toHaveProperty("selectionStart", 0);
  await expect(dialog).toBeVisible();
  await userEvent.keyboard("{Enter}");
  await waitFor(async () => {
    await expect(page.queryByRole("dialog")).toBeNull();
  });
  await expect(await page.findByText("Team space")).toBeVisible();
  await waitFor(async () => {
    await expect(trigger).toHaveFocus();
  });
};

export const NamespaceMenuDialog: Story = {
  name: "A host dialog opened from the namespace menu",
  args: {
    ...inbox,
    namespace: namespaceWithSettings,
    namespaceMenuEnd: <HostNamespaceMenuItem />,
    frameDialogs: <HostFrameDialog />,
    children: (
      <PageHeader title="Inbox" description={<HostSavedDescription />} />
    ),
  },
  play: playNamespaceMenuDialog,
};

export const NamespaceMenuDialogPhone: Story = {
  name: "A host dialog opened from the namespace menu on a phone",
  args: { ...NamespaceMenuDialog.args, phone: true },
  globals: phone,
  play: playNamespaceMenuDialog,
};

export const SearchNoMatchLongName: Story = {
  name: "Search, no match in a long namespace name",
  args: { ...SearchNoMatch.args, namespace: longNamespace },
};
export const SearchNoMatchLongNamePhone: Story = {
  name: "Search, no match in a long namespace name on a phone",
  args: { ...SearchNoMatchLongName.args, phone: true },
  globals: phone,
};

const [deletedSpace] = world.archivedSpaces;
if (!deletedSpace)
  throw new Error("An archived space is missing from the Rowanfield cast.");

export const AfterDeletion: Story = {
  name: "After a deletion",
  args: {
    ...sharedFrame,
    area: "spaces",
    spaceId: undefined,
    section: undefined,
    breadcrumb: undefined,
    children: (
      <>
        <DeletedBanner name={deletedSpace.name} />
        <PageHeader title="All spaces" />
      </>
    ),
  },
  play: async ({ canvasElement }) => {
    const notice = canvasElement.querySelector(
      '[data-deleted-notice] [role="status"]',
    );
    await expect(notice).toBeVisible();
    await expect(notice).toHaveTextContent(`${deletedSpace.name} is deleted.`);
  },
};

export const AfterDeletionPhone: Story = {
  ...AfterDeletion,
  name: "After a deletion on a phone",
  args: { ...AfterDeletion.args, phone: true },
  globals: phone,
};
