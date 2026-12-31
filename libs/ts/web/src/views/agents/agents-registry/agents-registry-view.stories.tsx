import { EnlargedText } from "@lorebay/ui/story-data";
import { SidePanel } from "@lorebay/ui/side-panel";
import { formats } from "@lorebay/ui/format";
import { refuseClipboard } from "../../../sample/story-clipboard";
import {
  registryAsOf as asOf,
  registryBlockedDetails,
  registryDisconnectPreview,
  registryDisconnectRecords,
  registryFailedAndBlocked,
  registryItems,
  registryFull,
  registryFullDetails,
  registryLargeItems,
  registryStatusDetails,
  registryNamespace as namespace,
  registryViewer as jordan,
} from "../../../sample/agent-registry";
import { SlotPlaceholder } from "@lorebay/ui/slot-placeholder";
import type { Meta, StoryObj } from "@storybook/react-vite";
import { useState } from "react";
import { expect, waitFor, within } from "storybook/test";
import { routePath } from "../../../routes";
import { sampleNavigation, sharedFrame } from "../../../sample/frame";
import { blockingAgentTask } from "../../../sample/agent-status";
import { settingsStoryFrame } from "../../../sample/settings";
import { storyFrameNamespaceSettings } from "../../../sample/story-frame";
import { useSpaceStorySession } from "../../../sample/story-session";
import { AgentView } from "../agent-view/agent-view";
import { SettingsFrame } from "../../../shell/settings-frame";
import {
  AgentsRegistryView,
  type AgentsRegistryViewProps,
} from "./agents-registry-view";
import {
  matchingRegistryAgents,
  registryChoices,
  agentRegistryStatusLabel,
  type RegistryAgentRecord,
  type RegistryFilters,
} from "./model";

type StoryProps = Pick<
  AgentsRegistryViewProps,
  | "agentRegistryTop"
  | "membersAction"
  | "membersWaiting"
  | "agentRegistryRowEnd"
  | "availability"
  | "initialSelection"
  | "statusDetails"
> & {
  phone?: boolean;
  items?: readonly RegistryAgentRecord[];
  initialFilters?: RegistryFilters;
  search?: string;
  refuse?: boolean;
  /** Reads the registry in pages, with the next page in this state. */
  more?: "more" | "failed";
};

const registryPages = (
  items: readonly RegistryAgentRecord[],
  kind: NonNullable<StoryProps["more"]>,
) => {
  const live = items.filter(({ disconnected }) => !disconnected);
  return {
    total: live.length,
    choices: registryChoices(items, formats("en").compare),
    continuation: { kind, onLoadMore: () => undefined },
  };
};

function RegistryStory({
  phone = false,
  items = registryItems,
  initialFilters,
  search = "",
  refuse = false,
  more,
  ...states
}: StoryProps) {
  const session = useSpaceStorySession();
  const [query, setQuery] = useState(search);
  const [filters, setFilters] = useState<RegistryFilters>(initialFilters ?? {});
  const [settings, showSettings] = useState(false);
  const [opened, setOpened] = useState<string>();
  const [shortcuts, setShortcuts] = useState(false);
  const frame = {
    ...settingsStoryFrame(undefined, {
      singleKeyShortcuts: shortcuts,
      onSingleKeyShortcutsChange: setShortcuts,
      onNavigate: (href) => {
        if (
          href === routePath("namespace_settings", { namespace: namespace.id })
        )
          showSettings(true);
      },
    }),
    viewer: jordan,
  };
  const disconnect: AgentsRegistryViewProps["disconnect"] = {
    preview: (targets) => {
      const picked = targets.flatMap(({ id, sponsorId }) =>
        items.filter((item) => item.id === id && item.sponsor.id === sponsorId),
      );
      if (refuse || picked.length !== targets.length)
        return Promise.reject(new Error("Agent access changed."));
      return Promise.resolve(registryDisconnectPreview(picked));
    },
    confirm: (targets) => Promise.resolve(registryDisconnectRecords(targets)),
  };
  const navigation = sampleNavigation(sharedFrame, frame.onNavigate);
  const record = items.find(({ id }) => id === opened);
  const role = "Contributor";
  const status = record && agentRegistryStatusLabel(record.status);
  const signIns =
    record?.sign_ins.flatMap(({ last_used_at }) =>
      last_used_at
        ? [
            {
              id: last_used_at,
              name: record.vendor.name,
              summary: formats("en").monthDay(Date.parse(last_used_at)),
              detail: formats("en").time(Date.parse(last_used_at)),
            },
          ]
        : [],
    ) ?? [];
  return (
    <>
      {!settings ? (
        <AgentsRegistryView
          renderFrame={(body, headerAction) => (
            <SettingsFrame
              {...frame}
              settingsNamespace={storyFrameNamespaceSettings(
                { ...sharedFrame, viewer: jordan },
                { session },
              )}
              composition="organization"
              title="Members"
              screen="agents"
              width="list"
              headerAction={headerAction}
            >
              {body}
            </SettingsFrame>
          )}
          onOpenAgent={setOpened}
          activePeopleCount={
            new Set(items.map(({ sponsor }) => sponsor.id)).size
          }
          namespace={namespace}
          viewerId={jordan.id}
          phone={phone}
          asOf={asOf}
          statusDetails={registryStatusDetails}
          {...(more
            ? {
                result: {
                  items: matchingRegistryAgents(
                    items.slice(0, 8),
                    query,
                    filters,
                  ),
                  page: registryPages(items, more),
                },
              }
            : { result: { items } })}
          query={query}
          onQueryChange={setQuery}
          filters={filters}
          onFiltersChange={setFilters}
          disconnect={disconnect}
          bringInHref={routePath("my_agents")}
          navigation={navigation}
          {...states}
        />
      ) : null}
      {record && status && (
        <SidePanel
          variant="record"
          open
          label={record.name}
          closeLabel="Close agent"
          onOpenChange={(open) => {
            if (!open) setOpened(undefined);
          }}
        >
          <AgentView
            phone={phone}
            layout="panel"
            released={sharedFrame.released}
            navigation={navigation}
            state="ready"
            record={{
              identity: {
                id: record.id,
                name: record.name,
                vendor: record.vendor.name,
                harness:
                  record.vendor.harness ?? record.vendor.code ?? undefined,
                sponsor: record.sponsor.name,
                spaces: record.spaces.map((space) => ({ ...space, role })),
                connection: "live",
                status,
                line: record.work ?? "",
                signsIn: [],
                blockingTask: states.statusDetails?.[record.id]?.blockingTask,
              },
              disconnected: Boolean(record.disconnected),
              workWord: status,
              spaces: record.spaces.map((space) => ({ ...space, role })),
              privateSpacesCount: record.private_spaces,
              spaceCount: String(record.spaces.length + record.private_spaces),
              signIns,
              signInCount: String(signIns.length),
            }}
          />
        </SidePanel>
      )}
    </>
  );
}

const meta = {
  title: "Agents/Agents registry",
  component: RegistryStory,
  parameters: { layout: "fullscreen" },
} satisfies Meta<typeof RegistryStory>;
export default meta;
type Story = StoryObj<typeof meta>;

export const Registry: Story = {
  name: "Agents registry",
};

export const RegistryWithSlots: Story = {
  name: "Agents registry with organization controls",
  args: {
    agentRegistryTop: (
      <SlotPlaceholder name="agentRegistryTop" layout="block" />
    ),
    membersAction: <SlotPlaceholder name="membersAction" />,
    membersWaiting: <SlotPlaceholder name="membersWaiting" layout="block" />,
    agentRegistryRowEnd: {
      quill: <SlotPlaceholder name="agentRegistryRowEnd" />,
    },
  },
};

export const RegistryOnAPhone: Story = {
  tags: ["rtl"],
  name: "Agents registry on a phone",
  args: { phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const LargeTextOnAPhone: Story = {
  name: "Large text on a phone",
  args: { phone: true, items: registryLargeItems },
  globals: { viewport: { value: "phone", isRotated: false } },
  render: (args) => (
    <EnlargedText>
      <RegistryStory {...args} />
    </EnlargedText>
  ),
};

export const FailedAndBlocked: Story = {
  name: "Failed and blocked agents",
  args: {
    items: registryFailedAndBlocked,
    statusDetails: registryBlockedDetails,
  },
  play: async ({ canvas }) => {
    await expect(canvas.getByText("Failed", { exact: true })).toBeVisible();
    await expect(
      canvas.getByText("Blocked by a task", { exact: true }),
    ).toBeVisible();
    await expect(
      canvas.getByRole("link", { name: blockingAgentTask.key }),
    ).toHaveAttribute("href", blockingAgentTask.href);
  },
};

export const FailedAndBlockedPhone: Story = {
  ...FailedAndBlocked,
  name: "Failed and blocked agents on a phone",
  args: { ...FailedAndBlocked.args, phone: true },
  globals: RegistryOnAPhone.globals,
  play: async ({ canvas, canvasElement, userEvent }) => {
    await expect(canvas.getByText("Failed", { exact: true })).toBeVisible();
    await expect(
      canvas.getAllByText("Blocked by a task", { exact: true }),
    ).toHaveLength(2);
    await expect(
      canvas.queryByRole("link", { name: blockingAgentTask.key }),
    ).toBeNull();
    await userEvent.click(
      canvas.getByRole("button", {
        name: /Quill.*Blocked by a task/u,
      }),
    );
    const page = within(canvasElement.ownerDocument.body);
    await expect(
      await page.findByRole("dialog", { name: /Quill/u }),
    ).toBeVisible();
  },
};

export const RegistryNarrowedOnAPhone: Story = {
  name: "Agents registry narrowed on a phone",
  args: { phone: true, initialFilters: { sponsor: "miles" } },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const RegistryFiltersOnAPhone: Story = {
  name: "Agents registry filters on a phone",
  args: { phone: true, items: registryFull },
  globals: { viewport: { value: "phone", isRotated: false } },
  play: async ({ canvas, canvasElement, userEvent }) => {
    await userEvent.click(canvas.getByRole("button", { name: /^Filter$/u }));
    const page = within(canvasElement.ownerDocument.body);
    const sheet = await page.findByRole("dialog", { name: "Filters" });
    await waitFor(() => expect(sheet).toBeVisible());
  },
};

export const SelectedAgentsOnAPhone: Story = {
  name: "Selected agents on a phone",
  args: { phone: true, initialSelection: ["quill", "lark"] },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const LongNamesOnAPhone: Story = {
  name: "Long names on a phone",
  args: { phone: true, items: registryLargeItems },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const NoAgentsYet: Story = {
  name: "No agents yet",
  args: { items: [] },
  tags: ["rtl"],
};

export const NoAgentsYetPhone: Story = {
  name: "No agents yet on a phone",
  args: { items: [], phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
  tags: ["rtl"],
};

export const LongNames: Story = {
  name: "Agents registry with long names and many spaces",
  args: { items: registryLargeItems },
};

export const TenSelectedAgents: Story = {
  name: "Ten selected agents",
  args: {
    items: registryLargeItems,
    initialSelection: registryLargeItems.slice(0, 10).map(({ id }) => id),
  },
};

export const NoMatch: Story = {
  name: "No matching agents",
  args: { search: "Nightjar" },
};

export const Loading: Story = {
  name: "Agents registry loading",
  args: { items: [], availability: "loading" },
};

export const CouldNotLoad: Story = {
  name: "Agents registry couldn’t load",
  args: { items: [], availability: "failed" },
};

export const Offline: Story = {
  name: "Agents registry offline",
  args: { availability: "stale" },
};

export const MoreAgents: Story = {
  name: "Agents registry with more agents",
  args: { items: registryLargeItems, more: "more" },
};

export const MoreAgentsFailed: Story = {
  name: "Agents registry’s next page failed",
  args: { items: registryLargeItems, more: "failed" },
};

const startSelection: NonNullable<Story["play"]> = async ({
  canvas,
  canvasElement,
  userEvent,
}) => {
  await userEvent.click(
    canvas.getByRole("button", { name: "More agent actions" }),
  );
  await userEvent.click(
    await within(canvasElement.ownerDocument.body).findByRole("menuitem", {
      name: "Select",
    }),
  );
};

export const SelectionMode: Story = {
  name: "Selection mode with no picks",
  play: async (context) => {
    await startSelection(context);
    const cancel = context.canvas.getByRole("button", { name: "Cancel" });
    await expect(cancel).toBeVisible();
    await context.userEvent.click(cancel);
    await expect(
      context.canvas.queryByRole("checkbox", { name: /Select.*Quill/u }),
    ).toBeNull();
  },
};

export const OneAgent: Story = {
  name: "One agent",
  args: { items: registryItems.slice(0, 1) },
};

export const DisplayOpen: Story = {
  name: "Display open",
  play: async ({ canvas, canvasElement, userEvent }) => {
    await userEvent.click(canvas.getByRole("button", { name: "Display" }));
    const menu = await within(canvasElement.ownerDocument.body).findByRole(
      "menu",
      {
        name: "Display",
      },
    );
    await waitFor(() => expect(menu).toBeVisible());
  },
};

export const DisplayOpenOnPhone: Story = {
  name: "Display open on a phone",
  args: { phone: true },
  globals: RegistryOnAPhone.globals,
  play: async ({ canvas, canvasElement, userEvent }) => {
    const page = within(canvasElement.ownerDocument.body);
    await userEvent.click(
      canvas.getByRole("button", { name: "More agent actions" }),
    );
    await userEvent.click(
      await page.findByRole("menuitem", { name: "Display" }),
    );
    const display = await page.findByRole("dialog", { name: "Display" });
    await waitFor(() => expect(display).toBeVisible());
  },
};

export const AgentPanelOpen: Story = {
  name: "Agent panel open",
  play: async ({ canvas, canvasElement, userEvent }) => {
    await userEvent.click(
      canvas.getByRole("button", { name: /Quill.*Working/u }),
    );
    await expect(
      await within(canvasElement.ownerDocument.body).findByRole("dialog", {
        name: "Quill",
      }),
    ).toBeVisible();
  },
};

export const FullRegistry: Story = {
  name: "Full registry",
  args: { items: registryFull, statusDetails: registryFullDetails },
  play: async ({ canvas, canvasElement, userEvent }) => {
    await userEvent.click(canvas.getByRole("button", { name: "Display" }));
    const page = within(canvasElement.ownerDocument.body);
    await userEvent.click(
      await page.findByRole("menuitemcheckbox", { name: "Disconnected" }),
    );
    await userEvent.keyboard("{Escape}");
    await expect(
      canvas.getByRole("heading", { name: "Disconnected" }),
    ).toBeVisible();
  },
};

export const FullRegistryOnAPhone: Story = {
  name: "Full registry on a phone",
  args: { ...FullRegistry.args, phone: true },
  globals: RegistryOnAPhone.globals,
  play: async ({ canvas, canvasElement, userEvent }) => {
    const page = within(canvasElement.ownerDocument.body);
    await userEvent.click(
      canvas.getByRole("button", { name: "More agent actions" }),
    );
    await userEvent.click(
      await page.findByRole("menuitem", { name: "Display" }),
    );
    const sheet = within(await page.findByRole("dialog", { name: "Display" }));
    await userEvent.click(sheet.getByRole("switch", { name: "Disconnected" }));
    await userEvent.click(sheet.getByRole("button", { name: "Done" }));

    const heading = await canvas.findByRole("heading", {
      name: "Disconnected",
    });
    const group = heading.closest("section");
    if (!group) throw new Error("Disconnected agents have no section.");
    const list = within(group).getByRole("list");
    await waitFor(async () => {
      await expect(list.scrollWidth).toBeLessThanOrEqual(list.clientWidth);
      await expect(list.getBoundingClientRect().right).toBeLessThanOrEqual(
        canvasElement.ownerDocument.documentElement.clientWidth,
      );
    });
  },
};

export const FilterOpen: Story = {
  name: "Filter open",
  args: {
    items: registryFull
      .filter(({ disconnected }) => !disconnected)
      .slice(0, 20),
  },
  play: async ({ canvas, canvasElement, userEvent }) => {
    await userEvent.click(canvas.getByRole("button", { name: /^Filter$/u }));
    const menu = await within(canvasElement.ownerDocument.body).findByRole(
      "menu",
      {
        name: "Filters",
      },
    );
    await waitFor(() => expect(menu).toBeVisible());
  },
};

const openDisconnect: NonNullable<Story["play"]> = async (context) => {
  const { canvas, canvasElement, userEvent } = context;
  await startSelection(context);
  await userEvent.click(
    canvas.getByRole("checkbox", { name: "Select \u2068Quill\u2069" }),
  );
  await userEvent.click(
    canvas.getByRole("checkbox", { name: "Select \u2068Lark\u2069" }),
  );
  await userEvent.click(canvas.getByRole("button", { name: "Disconnect" }));
  const dialog = await within(canvasElement.ownerDocument.body).findByRole(
    "alertdialog",
    { name: /Disconnect .*Quill.*|Disconnect .*Lark.*/u },
  );
  await waitFor(async () => {
    await expect(dialog).toBeVisible();
  });
};

export const DisconnectSelectedAgents: Story = {
  name: "Disconnect selected agents",
  play: openDisconnect,
};

export const DisconnectSelectedAgentsOnAPhone: Story = {
  name: "Disconnect selected agents on a phone",
  args: { phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
  play: openDisconnect,
};

export const ConfirmSelectedDisconnection: Story = {
  name: "Confirm disconnection of the selected agents",
  play: async (context) => {
    await openDisconnect(context);
    const page = within(context.canvasElement.ownerDocument.body);
    await context.userEvent.click(
      page.getByRole("button", { name: "Disconnect 2 agents" }),
    );
    await waitFor(async () => {
      await expect(
        within(context.canvas.getByRole("toolbar")).getByText(
          /2 agents disconnected/i,
        ),
      ).toBeVisible();
    });
  },
};

export const StaleSelection: Story = {
  name: "Disconnect preview refused",
  args: { refuse: true },
  play: async (context) => {
    const { canvas, userEvent } = context;
    await startSelection(context);
    await userEvent.click(
      canvas.getByRole("checkbox", { name: "Select \u2068Quill\u2069" }),
    );
    await userEvent.click(canvas.getByRole("button", { name: "Disconnect" }));
    const refused = await canvas.findByText(
      /Couldn’t check what disconnecting changes/u,
    );
    await waitFor(async () => {
      await expect(refused).toBeVisible();
    });
    await expect(
      canvas.getByRole("checkbox", { name: "Select \u2068Quill\u2069" }),
    ).toBeChecked();
  },
};

export const RegistryStopPromptCopyRefused: Story = {
  ...DisconnectSelectedAgents,
  name: "Registry stop prompt copy refused",
  beforeEach: refuseClipboard,
  play: async (context) => {
    await openDisconnect(context);
    const page = within(context.canvasElement.ownerDocument.body);
    const copy = await page.findByRole("button", {
      name: /Copy a stop prompt for/u,
    });
    await waitFor(async () => {
      await expect(copy).toBeVisible();
    });
    await context.userEvent.click(copy);
    await expect(
      await page.findByLabelText("Stop prompt to copy by hand"),
    ).toHaveTextContent("Finish the work you are on in Rowanfield, then stop.");
  },
};
