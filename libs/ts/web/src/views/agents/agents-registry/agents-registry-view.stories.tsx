import { refuseClipboard } from "../../../sample/story-clipboard";
import { person, world } from "@lorebay/ui/story-data";
import type { Meta, StoryObj } from "@storybook/react-vite";
import { useState } from "react";
import { expect, waitFor, within } from "storybook/test";
import { routePath } from "../../../routes";
import { sharedFrame } from "../../../sample/frame";
import { requiredFixture } from "../../../sample/required-fixture";
import { settingsStoryFrame } from "../../../sample/settings";
import { storyFrameNamespaceSettings } from "../../../sample/story-frame";
import { useSpaceStorySession } from "../../../sample/story-session";
import { SettingsFrame } from "../../../shell/settings-frame";
import {
  AgentsRegistryView,
  type AgentsRegistryViewProps,
} from "./agents-registry-view";
import type { RegistryAgentRecord, RegistryFilters } from "./model";

const jordan = requiredFixture(person("jordan"), "Jordan Ellis");
const namespace = { id: world.org.slug, name: world.org.name };
const asOf = Date.parse("2026-11-30T10:02:00Z");
const items = world.agents.map((agent): RegistryAgentRecord => {
  const sponsor = requiredFixture(
    world.people.find(({ name }) => name === agent.sponsor),
    agent.sponsor,
  );
  const space = requiredFixture(
    world.spaces.find(({ id }) => id === agent.space),
    agent.space,
  );
  return {
    id: agent.id,
    name: agent.name,
    vendor: { code: agent.harness, name: agent.vendor },
    sponsor: { id: sponsor.id, name: sponsor.name },
    spaces: [{ id: space.id, name: space.name }],
    private_spaces: agent.id === "scout" ? 1 : 0,
    status:
      agent.id === "quill"
        ? "working"
        : agent.id === "lark"
          ? "waiting_on_you"
          : "idle",
    last_task_at: "2026-11-30T09:00:00Z",
    sign_ins: [{ last_used_at: "2026-11-30T10:00:00Z" }],
    disconnected:
      agent.id === "tide"
        ? {
            by: null,
            reason: "An admin disconnected this agent",
            at: "2026-11-12T16:10:00Z",
          }
        : null,
  };
});

function RegistryStory({
  phone = false,
  empty = false,
  refuse = false,
}: {
  phone?: boolean;
  empty?: boolean;
  refuse?: boolean;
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
      return Promise.resolve({
        stops: picked.some(({ id }) => id === "quill")
          ? [
              "G-12 Pricing page v2 loses its agent.",
              "1 working task canceled · T-65",
              "1 planned task returned · T-68",
              "2 requests withdrawn",
            ]
          : ["No active work to end."],
        stopPrompt: "Finish the work you are on in Rowanfield, then stop.",
      });
    },
    confirm: (targets) =>
      Promise.resolve(
        targets.map(({ id }) => ({
          id,
          disconnected: {
            by: jordan.id,
            reason: "Disconnected by its administrator",
            at: "2026-11-30T10:02:00Z",
          },
        })),
      ),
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
          navigation={{ namespace: namespace.id, onNavigate: frame.onNavigate }}
          onBack={() => {
            showSettings(true);
          }}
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
    await expect(await canvas.findByRole("alert")).toBeVisible();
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
