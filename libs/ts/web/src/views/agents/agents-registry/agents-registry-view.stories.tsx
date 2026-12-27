import { EnlargedText } from "@lorebay/ui/story-data";
import { formats } from "@lorebay/ui/format";
import { refuseClipboard } from "../../../sample/story-clipboard";
import {
  registryAsOf as asOf,
  registryBlockedDetails,
  registryDisconnectPreview,
  registryDisconnectRecords,
  registryFailedAndBlocked,
  registryItems,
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
import { SettingsFrame } from "../../../shell/settings-frame";
import {
  AgentsRegistryView,
  type AgentsRegistryViewProps,
} from "./agents-registry-view";
import {
  matchingRegistryAgents,
  registryChoices,
  registryCounts,
  type RegistryAgentRecord,
  type RegistryFilters,
} from "./model";

type StoryProps = Pick<
  AgentsRegistryViewProps,
  | "agentRegistryTop"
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
    counts: {
      ...registryCounts(live, registryStatusDetails),
      disconnected: undefined,
    },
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
  return (
    <SettingsFrame
      {...frame}
      settingsNamespace={storyFrameNamespaceSettings(
        { ...sharedFrame, viewer: jordan },
        { session },
      )}
      composition="organization"
      title={settings ? "Rowanfield settings" : "Agents"}
      screen="agents"
      initialIndex={settings ? "namespace" : undefined}
      key={String(settings)}
    >
      {!settings && (
        <AgentsRegistryView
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
          navigation={sampleNavigation(sharedFrame, frame.onNavigate)}
          onBack={() => {
            showSettings(true);
          }}
          {...states}
        />
      )}
    </SettingsFrame>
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
  args: {
    agentRegistryTop: (
      <SlotPlaceholder name="agentRegistryTop" layout="block" />
    ),
    agentRegistryRowEnd: {
      quill: <SlotPlaceholder name="agentRegistryRowEnd" />,
    },
  },
  play: async ({ canvas, userEvent }) => {
    await userEvent.type(
      canvas.getByRole("searchbox", { name: "Search agents" }),
      "Quill",
    );
    await expect(
      canvas.getByRole("checkbox", { name: "Select \u2068Quill\u2069" }),
    ).toBeVisible();
    await expect(
      canvas.queryByRole("checkbox", { name: "Select \u2068Scout\u2069" }),
    ).toBeNull();
    await userEvent.clear(
      canvas.getByRole("searchbox", { name: "Search agents" }),
    );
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
  args: { phone: true },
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
        name: "Quill· Codex· Priya Nair Blocked by a task",
      }),
    );
    const page = within(canvasElement.ownerDocument.body);
    await expect(
      await page.findByRole("link", { name: blockingAgentTask.key }),
    ).toHaveAttribute("href", blockingAgentTask.href);
  },
};

export const RegistryNarrowedOnAPhone: Story = {
  name: "Agents registry narrowed on a phone",
  args: { phone: true, initialFilters: { sponsor: "miles" } },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const RegistryFiltersOnAPhone: Story = {
  name: "Agents registry filters on a phone",
  args: { phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
  play: async ({ canvas, canvasElement, userEvent }) => {
    await userEvent.click(canvas.getByRole("button", { name: "Filters" }));
    const page = within(canvasElement.ownerDocument.body);
    await expect(
      await page.findByText("Search and filter agents"),
    ).toBeVisible();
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

const openDisconnect: NonNullable<Story["play"]> = async ({
  canvas,
  canvasElement,
  userEvent,
}) => {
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
        context.canvas.getAllByText(/disconnected by you/i),
      ).toHaveLength(2);
    });
  },
};

export const StaleSelection: Story = {
  name: "Disconnect preview refused",
  args: { refuse: true },
  play: async ({ canvas, userEvent }) => {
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
