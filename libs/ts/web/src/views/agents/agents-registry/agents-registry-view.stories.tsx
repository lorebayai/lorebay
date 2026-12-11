import { refuseClipboard } from "../../../sample/story-clipboard";
import {
  registryAsOf as asOf,
  registryDisconnectPreview,
  registryDisconnectRecords,
  registryItems as items,
  registryNamespace as namespace,
  registryViewer as jordan,
} from "../../../sample/agent-registry";
import { SlotPlaceholder } from "@lorebay/ui/slot-placeholder";
import type { Meta, StoryObj } from "@storybook/react-vite";
import { useState, type ReactNode } from "react";
import { expect, waitFor, within } from "storybook/test";
import { routePath } from "../../../routes";
import { sharedFrame } from "../../../sample/frame";
import { settingsStoryFrame } from "../../../sample/settings";
import { storyFrameNamespaceSettings } from "../../../sample/story-frame";
import { useSpaceStorySession } from "../../../sample/story-session";
import { SettingsFrame } from "../../../shell/settings-frame";
import {
  AgentsRegistryView,
  type AgentsRegistryViewProps,
} from "./agents-registry-view";
import type { RegistryFilters } from "./model";

function RegistryStory({
  phone = false,
  empty = false,
  refuse = false,
  agentRegistryTop,
  agentRegistryRowEnd,
}: {
  phone?: boolean;
  empty?: boolean;
  refuse?: boolean;
  agentRegistryTop?: ReactNode;
  agentRegistryRowEnd?: Readonly<Record<string, ReactNode>>;
}) {
  const session = useSpaceStorySession();
  const [query, setQuery] = useState("");
  const [filters, setFilters] = useState<RegistryFilters>({});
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
          result={{ items: empty ? [] : items }}
          query={query}
          onQueryChange={setQuery}
          filters={filters}
          onFiltersChange={setFilters}
          disconnect={disconnect}
          navigation={{
            namespace: namespace.id,
            released: frame.released,
            onNavigate: frame.onNavigate,
          }}
          onBack={() => {
            showSettings(true);
          }}
          agentRegistryTop={agentRegistryTop}
          agentRegistryRowEnd={agentRegistryRowEnd}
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
      canvas.getByRole("checkbox", { name: "Select Quill" }),
    ).toBeVisible();
    await expect(
      canvas.queryByRole("checkbox", { name: "Select Scout" }),
    ).toBeNull();
    await userEvent.clear(
      canvas.getByRole("searchbox", { name: "Search agents" }),
    );
  },
};

export const RegistryOnAPhone: Story = {
  name: "Agents registry on a phone",
  args: { phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const NoAgentsYet: Story = {
  name: "No agents yet",
  args: { empty: true },
};

const openDisconnect: NonNullable<Story["play"]> = async ({
  canvas,
  canvasElement,
  userEvent,
}) => {
  await userEvent.click(canvas.getByRole("checkbox", { name: "Select Quill" }));
  await userEvent.click(canvas.getByRole("checkbox", { name: "Select Lark" }));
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
      canvas.getByRole("checkbox", { name: "Select Quill" }),
    );
    await userEvent.click(canvas.getByRole("button", { name: "Disconnect" }));
    await expect(
      await canvas.findByText(/Couldn’t check what disconnecting changes/u),
    ).toBeVisible();
    await expect(
      canvas.getByRole("checkbox", { name: "Select Quill" }),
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
