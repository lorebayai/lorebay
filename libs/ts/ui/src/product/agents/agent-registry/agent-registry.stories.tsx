import type { Meta, StoryObj } from "@storybook/react-vite";
import { Bot, Monitor } from "lucide-react";
import { useRef, useState } from "react";
import { within } from "storybook/test";
import {
  SettingsHandoff,
  SettingsLayout,
  SettingsOrganizationIndex,
} from "../../../patterns/settings-layout";
import {
  AlertDialog,
  AlertDialogBackdrop,
  AlertDialogClose,
  AlertDialogContent,
  AlertDialogDescription,
  AlertDialogHeader,
  AlertDialogTitle,
  AlertDialogTrigger,
} from "../../../primitives/alert-dialog";
import { Button } from "../../../primitives/button";
import { Checkbox, CheckboxIndicator } from "../../../primitives/checkbox";
import { DialogFooter } from "../../../primitives/dialog";
import { Input } from "../../../primitives/input";
import {
  Select,
  SelectContent,
  SelectTrigger,
} from "../../../primitives/select";
import { SlotPlaceholder } from "../../../primitives/slot-placeholder";
import { registryScenario } from "../../story-data/registry";
import { world } from "../../story-data/world";
import {
  AgentDepartureEffects,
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
const { rows, departure } = registryScenario;
const selectedIds = departure.agents.map(({ id }) => id);
const settingsTitle = `${world.org.name} settings`;
const departureNames = new Intl.ListFormat("en").format(
  departure.agents.map(({ name }) => name),
);

type RegistryStoryRow = (typeof rows)[number];

function stateLabel({ status, disconnected }: RegistryStoryRow) {
  if (disconnected) return "Disconnected";
  if (status.startsWith("Idle")) return "Idle";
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
  const vendors = new Map<string, number>();
  const states = new Map<string, number>();
  for (const agent of agents) {
    vendors.set(agent.vendor, (vendors.get(agent.vendor) ?? 0) + 1);
    const state = stateLabel(agent);
    states.set(state, (states.get(state) ?? 0) + 1);
  }
  const sponsors = new Set(agents.map(({ sponsor }) => sponsor));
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
      <p>{`${String(agents.length)} agents run by ${String(sponsors.size)} people\u00a0· ${vendorSummary.join("\u00a0· ")}`}</p>
      <p>{stateSummary.join("\u00a0· ")}</p>
    </div>
  );
}

function DisconnectConfirmation({
  initialOpen,
  disabled,
  onConfirm,
}: {
  initialOpen: boolean;
  disabled: boolean;
  onConfirm: () => void;
}) {
  const keep = useRef<HTMLButtonElement>(null);
  return (
    <AlertDialog
      defaultOpen={initialOpen}
      onOpenChange={(open, { returnValue }) => {
        if (!open && returnValue === "confirm") onConfirm();
      }}
    >
      <AlertDialogTrigger
        render={<Button disabled={disabled} />}
        aria-label={`Disconnect ${departureNames}`}
      >
        Disconnect
      </AlertDialogTrigger>
      <AlertDialogBackdrop />
      <AlertDialogContent initialFocus={() => keep.current}>
        <AlertDialogHeader>
          <AlertDialogTitle>
            Disconnect {departureNames} from {world.org.name}?
          </AlertDialogTitle>
        </AlertDialogHeader>
        <AgentDepartureEffects
          departure={{
            ...departure,
            access: (
              <AlertDialogDescription>
                {departure.access}
              </AlertDialogDescription>
            ),
          }}
        />
        <DialogFooter>
          <AlertDialogClose ref={keep} render={<Button />}>
            Keep {departureNames}
          </AlertDialogClose>
          <AlertDialogClose
            value="confirm"
            render={<Button variant="danger" />}
            aria-label={`Disconnect 2 agents: ${departureNames}`}
          >
            Disconnect 2 agents
          </AlertDialogClose>
        </DialogFooter>
      </AlertDialogContent>
    </AlertDialog>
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

  const agents = rows.map((agent) =>
    disconnected && selectedIds.includes(agent.id)
      ? { ...agent, disconnected: { by: "you" } }
      : agent,
  );
  const visible = agents.filter(
    (agent) =>
      agent.name.toLowerCase().includes(query.trim().toLowerCase()) &&
      (!filterValues.Sponsor || agent.sponsor === filterValues.Sponsor) &&
      (!filterValues.Vendor || agent.vendor === filterValues.Vendor) &&
      (!filterValues.Space ||
        agent.visibleSpaces.includes(filterValues.Space)) &&
      (!filterValues.Status || stateLabel(agent) === filterValues.Status),
  );
  const stagedSelection = state === "selected" && !disconnected;
  const canConfirm =
    selection.length === selectedIds.length &&
    selectedIds.every((id) => selection.includes(id));

  return (
    <main className={css.stage}>
      <h1 className={css.title}>{settingsTitle} › Agents</h1>
      <SlotPlaceholder name="agentRegistryTop" />
      {!stagedSelection && (
        <>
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
                  <SelectTrigger
                    className={css.filter}
                    aria-label={labelWithValue}
                  >
                    {labelWithValue}
                  </SelectTrigger>
                  <SelectContent />
                </Select>
              );
            })}
          </div>
        </>
      )}
      {(stagedSelection || canConfirm) && (
        <div className={css.selectionBar}>
          <span>{selection.length} selected</span>
          <DisconnectConfirmation
            initialOpen={stagedSelection}
            disabled={!canConfirm}
            onConfirm={() => {
              setDisconnected(true);
              setSelection([]);
            }}
          />
        </div>
      )}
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
    </main>
  );
}

function RegistryPhoneExample() {
  const [index, setIndex] = useState(false);
  return (
    <SettingsLayout
      className={css.phoneStage}
      composition="organization"
      compact
      title={index ? settingsTitle : "Agents"}
    >
      {index ? (
        <SettingsOrganizationIndex
          label={settingsTitle}
          sections={[
            { id: "agents", label: "Agents", icon: Bot, href: "#agents" },
          ]}
          computerOnly={["Agents"]}
          onFollow={(event) => {
            event.preventDefault();
            setIndex(false);
          }}
        />
      ) : (
        <SettingsHandoff
          icon={Monitor}
          message="Manage agents on a computer."
          backLabel={`Back to ${settingsTitle}`}
          onBack={() => {
            setIndex(true);
          }}
        />
      )}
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
          status: "Approved",
          seen: "just now",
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
      <RegistryAgentStatus status="Working" />
      <RegistryAgentStatus status="Waiting for OK" />
      <RegistryAgentStatus status="Disconnected" />
    </main>
  ),
};
