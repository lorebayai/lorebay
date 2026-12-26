import type { Meta, StoryObj } from "@storybook/react-vite";
import { matchesFoldedText } from "../../../format/search-text";
import { Bot } from "lucide-react";
import { useRef, useState } from "react";
import { within } from "storybook/test";
import { BulkAction, BulkActionBar } from "../../../patterns/bulk-action-bar";
import {
  SettingsLayout,
  SettingsOrganizationIndex,
} from "../../../patterns/settings-layout";
import { Checkbox, CheckboxIndicator } from "../../../primitives/checkbox";
import { Input } from "../../../primitives/input";
import {
  Select,
  SelectContent,
  SelectTrigger,
} from "../../../primitives/select";
import { SlotPlaceholder } from "../../../primitives/slot-placeholder";
import { registryScenario } from "../../story-data/registry";
import { world } from "../../story-data/world";
import type { RegistryAgentActivity } from "./agent-registry";
import {
  AgentDepartureDialog,
  RegistryAgentMark,
  RegistryAgentStatus,
  RegistryAgentRow,
  RegistryList,
  RegistryListRow,
  RegistryVendorChoice,
} from "./index";
import css from "./agent-registry-stories.module.css";

const meta = {
  title: "Product/Agents/Registry",
  parameters: { layout: "fullscreen" },
} satisfies Meta;
export default meta;
type Story = StoryObj;

const phone = { viewport: { value: "phone", isRotated: false } };
const { departure } = registryScenario;
const activityById: Readonly<Record<string, RegistryAgentActivity>> = {
  harbor: { state: { kind: "working" }, seen: { minutes: 0 } },
  quill: { state: { kind: "working" }, seen: { minutes: 2 } },
  lark: { state: { kind: "idle", minutes: 180 }, seen: { minutes: 25 } },
  moss: { state: { kind: "waiting", person: "Dana" }, seen: { minutes: 60 } },
  ledger: {
    state: { kind: "idle", minutes: 1_440 },
    seen: { yesterday: true },
  },
  briar: {
    state: { kind: "disconnected" },
    seen: { day: "2026-11-12" },
    disconnected: { by: "Lorebay", on: "2026-11-12" },
  },
};
const rows = registryScenario.rows.map((agent) => {
  const activity = activityById[agent.id];
  if (!activity)
    throw new Error("The registry story needs activity for each row");
  return { ...agent, ...activity, disconnected: activity.disconnected };
});
const selectedIds = departure.agents.map(({ id }) => id);
const settingsTitle = `${world.org.name} settings`;

const manyAgents = {
  ...departure,
  agents: Array.from({ length: 10 }, (_, index) => {
    const source = departure.agents[index % departure.agents.length];
    return {
      ...source,
      id: String(index),
      name:
        index === 0
          ? world.worstCase.longNonLatinName
          : `${source?.name ?? ""} ${String(index + 1)}`,
      stops: source?.stops ?? [],
    };
  }),
};

type RegistryStoryRow = (typeof rows)[number];

function stateLabel({ status, state, disconnected }: RegistryStoryRow) {
  if (disconnected) return "Disconnected";
  if (state.kind === "idle") return "Idle";
  return status;
}

const filters = [
  {
    label: "Sponsor",
    any: "Anyone",
    values: rows.map(({ sponsor }) => sponsor),
  },
  { label: "Vendor", any: "Any", values: rows.map(({ vendor }) => vendor) },
  {
    label: "Space",
    any: "Any",
    values: rows.flatMap(({ visibleSpaces }) => visibleSpaces),
  },
  { label: "Status", any: "Any", values: rows.map(stateLabel) },
] as const;

function RegistrySummary({ agents }: { agents: readonly RegistryStoryRow[] }) {
  const live = agents.filter(({ disconnected }) => !disconnected);
  const vendors = new Map<string, number>();
  const states = new Map<string, number>();
  for (const { vendor } of live)
    vendors.set(vendor, (vendors.get(vendor) ?? 0) + 1);
  for (const agent of agents) {
    const state = stateLabel(agent);
    states.set(state, (states.get(state) ?? 0) + 1);
  }
  const sponsors = new Set(live.map(({ sponsor }) => sponsor));
  const vendorSummary = Array.from(
    vendors,
    ([vendor, count]) => `${vendor} ${String(count)}`,
  );
  const stateSummary = Array.from(states, ([state, count]) =>
    state === "Disconnected"
      ? `${String(count)} disconnected in the last 30 days`
      : `${String(count)} ${state.charAt(0).toLowerCase()}${state.slice(1)}`,
  );
  return (
    <div className={css.summary}>
      <p>{`${String(live.length)} agents run by ${String(sponsors.size)} people\u00a0· ${vendorSummary.join("\u00a0· ")}`}</p>
      <p>{stateSummary.join("\u00a0· ")}</p>
    </div>
  );
}

function RegistryExample({ state }: { state?: "selected" | "disconnected" }) {
  const [disconnected, setDisconnected] = useState(state === "disconnected");
  const [selection, setSelection] = useState<readonly string[]>(
    state === "selected" ? selectedIds : [],
  );
  const [query, setQuery] = useState("");
  const [filterValues, setFilterValues] = useState<
    Partial<Record<(typeof filters)[number]["label"], string>>
  >({});
  const [open, setOpen] = useState<string>();
  const [confirming, setConfirming] = useState(state === "selected");
  const trigger = useRef<HTMLButtonElement>(null);

  const agents = rows.map((agent) =>
    disconnected && selectedIds.includes(agent.id)
      ? { ...agent, disconnected: {} }
      : agent,
  );
  const visible = agents.filter(
    (agent) =>
      matchesFoldedText(agent.name, query) &&
      (!filterValues.Sponsor || agent.sponsor === filterValues.Sponsor) &&
      (!filterValues.Vendor || agent.vendor === filterValues.Vendor) &&
      (!filterValues.Space ||
        agent.visibleSpaces.includes(filterValues.Space)) &&
      (!filterValues.Status || stateLabel(agent) === filterValues.Status),
  );
  const canConfirm =
    selection.length === selectedIds.length &&
    selectedIds.every((id) => selection.includes(id));

  return (
    <main className={css.stage}>
      <h1 className={css.title}>{settingsTitle} › Agents</h1>
      <SlotPlaceholder name="agentRegistryTop" />
      <RegistrySummary agents={agents} />
      <div className={css.filters}>
        <Input
          aria-label="Search agents"
          placeholder="Search agents"
          value={query}
          onValueChange={setQuery}
          size="sm"
        />
        {filters.map(({ label, any, values }) => {
          const value = filterValues[label] ?? "";
          const labelWithValue = `${label}: ${value || any}`;
          return (
            <Select
              key={label}
              items={[
                { value: "", label: any },
                ...Array.from(new Set<string>(values), (option) => ({
                  value: option,
                  label: option,
                })),
              ]}
              value={value}
              onValueChange={(next) => {
                setFilterValues({ ...filterValues, [label]: next ?? "" });
              }}
            >
              <SelectTrigger className={css.filter} aria-label={labelWithValue}>
                {labelWithValue}
              </SelectTrigger>
              <SelectContent />
            </Select>
          );
        })}
      </div>
      <RegistryList>
        {visible.map((agent) => (
          <RegistryListRow
            key={agent.id}
            selected={selection.includes(agent.id)}
            selection={
              agent.disconnected ? undefined : (
                <Checkbox
                  aria-label={`Select ${agent.name}`}
                  checked={selection.includes(agent.id)}
                  onCheckedChange={(checked) => {
                    setSelection((selected) =>
                      checked
                        ? [...selected, agent.id]
                        : selected.filter((id) => id !== agent.id),
                    );
                  }}
                >
                  <CheckboxIndicator />
                </Checkbox>
              )
            }
            end={<SlotPlaceholder name="agentRegistryRowEnd" />}
          >
            <RegistryAgentRow
              agent={agent}
              open={open === agent.id}
              onOpen={() => {
                setOpen(open === agent.id ? undefined : agent.id);
              }}
            />
          </RegistryListRow>
        ))}
        {visible.length === 0 && (
          <p className={css.empty}>No matching agents.</p>
        )}
      </RegistryList>
      <BulkActionBar
        selectedCount={selection.length}
        actions={
          <>
            <BulkAction
              variant="ghost"
              onClick={() => {
                setSelection([]);
              }}
            >
              Cancel
            </BulkAction>
            <BulkAction
              ref={trigger}
              disabled={!canConfirm}
              onClick={() => {
                setConfirming(true);
              }}
            >
              Disconnect
            </BulkAction>
          </>
        }
      />
      {confirming && (
        <AgentDepartureDialog
          departure={departure}
          finalFocus={() => trigger.current}
          onClose={() => {
            setConfirming(false);
          }}
          onConfirm={() => {
            setConfirming(false);
            setDisconnected(true);
            setSelection([]);
            return Promise.resolve(true);
          }}
        />
      )}
    </main>
  );
}

function RegistryPhoneExample() {
  const [index, setIndex] = useState(true);
  if (!index) return <RegistryExample />;
  return (
    <SettingsLayout
      className={css.phoneStage}
      composition="organization"
      compact
      title={settingsTitle}
    >
      <SettingsOrganizationIndex
        label={settingsTitle}
        sections={[
          { id: "agents", label: "Agents", icon: Bot, href: "#agents" },
        ]}
        onFollow={(event) => {
          event.preventDefault();
          setIndex(false);
        }}
      />
    </SettingsLayout>
  );
}

export const Registry: Story = { render: () => <RegistryExample /> };
export const RegistryOnPhone: Story = {
  globals: phone,
  render: () => <RegistryPhoneExample />,
};
export const DisconnectSelected: Story = {
  render: () => <RegistryExample state="selected" />,
};
export const StopPromptCopyFailed: Story = {
  render: () => <RegistryExample state="selected" />,
  beforeEach: () => {
    const saved = Object.getOwnPropertyDescriptor(navigator, "clipboard");
    Object.defineProperty(navigator, "clipboard", {
      configurable: true,
      value: {
        writeText: () => Promise.reject(new Error("Clipboard denied")),
      },
    });
    return () => {
      if (saved) Object.defineProperty(navigator, "clipboard", saved);
      else Reflect.deleteProperty(navigator, "clipboard");
    };
  },
  play: async ({ canvasElement, userEvent }) => {
    const page = within(canvasElement.ownerDocument.body);
    const [disconnect] = await page.findAllByRole("button", {
      name: /^Disconnect/u,
    });
    if (disconnect) await userEvent.click(disconnect);
    await userEvent.click(
      await page.findByRole("button", { name: /Copy a stop prompt/u }),
    );
  },
};
export const DisconnectManyAgents: Story = {
  render: () => (
    <AgentDepartureDialog
      departure={manyAgents}
      finalFocus={() => null}
      onClose={() => undefined}
      onConfirm={() => Promise.resolve(false)}
    />
  ),
};
export const SomeAgentsStay: Story = {
  render: () => (
    <AgentDepartureDialog
      departure={{
        ...manyAgents,
        agents: manyAgents.agents.slice(0, 2).map((agent, index) => ({
          ...agent,
          name: "Harbor",
          sponsor: ["Sam Ortiz", "Dana Kim"][index],
        })),
      }}
      outcome={{
        kind: "refused",
        message:
          "8 agents disconnected. Your role can’t disconnect these agents.",
      }}
      finalFocus={() => null}
      onClose={() => undefined}
      onConfirm={() => Promise.resolve(false)}
    />
  ),
};
export const DisconnectedByYou: Story = {
  render: () => <RegistryExample state="disconnected" />,
};

function PolicyHistoryExample() {
  const [selected, setSelected] = useState(true);
  const [open, setOpen] = useState(false);
  const agent = rows.find(({ id }) => id === "quill");
  if (!agent) return null;

  return (
    <main className={css.stage} data-compact="">
      <RegistryVendorChoice
        vendor={agent.harness}
        label={agent.vendor}
        selected={selected}
        onToggle={() => {
          setSelected(!selected);
        }}
      />
      <RegistryAgentRow
        agent={{
          ...agent,
          name: world.worstCase.longNonLatinName,
          state: { kind: "approved" },
          seen: { minutes: 0 },
        }}
        view="history"
        open={open}
        onOpen={() => {
          setOpen(!open);
        }}
      />
    </main>
  );
}

export const PolicyAndHistory: Story = {
  globals: phone,
  render: () => <PolicyHistoryExample />,
};

export const PaneIdentity: Story = {
  render: () => (
    <main className={css.stage}>
      <RegistryAgentMark
        agent={{ letter: "Q", harness: "codex" }}
        variant="pane"
      />
      <RegistryAgentStatus state="working" status="Working" />
      <RegistryAgentStatus state="waiting" status="Waiting for OK" />
      <RegistryAgentStatus state="disconnected" status="Disconnected" />
    </main>
  ),
};
