import type { Meta, StoryObj } from "@storybook/react-vite";
import { Bot } from "lucide-react";
import { type ReactNode, useRef, useState } from "react";
import { expect, userEvent, within } from "storybook/test";
import { PhoneSheet, PhoneSheetContent } from "../../../patterns/phone-sheet";
import { Card } from "../../../primitives/card";
import {
  SegmentedControl,
  SegmentedControlItem,
} from "../../../primitives/segmented-control";
import { Tile } from "../../../primitives/tile";
import { Tray, TrayHeader } from "../../../primitives/tray";
import { cx } from "../../../styles/cx";
import { PhoneStoryShell } from "../../story-data/phone-story-shell";
import { agent, space, world } from "../../story-data/world";
import {
  HarnessLogo,
  resolveHarness,
  type HarnessLogoProps,
} from "./harness-logo";
import styles from "./harness-logo-stories.module.css";

const meta = {
  title: "Product/Agents/HarnessLogo",
  component: HarnessLogo,
  args: { namedBy: null },
  parameters: { layout: "fullscreen" },
} satisfies Meta<typeof HarnessLogo>;

export default meta;
type Story = StoryObj<typeof meta>;

function agentName(harness: string) {
  return world.agents.find((entry) => entry.harness === harness)?.name;
}

function Gallery({ brand = false }: { brand?: boolean }) {
  return (
    <div className={styles.stage}>
      <Card className={styles.sheet}>
        <div className={styles.gallery}>
          {world.harnesses.map(({ id, name }) => {
            const credit = agentName(id);
            return (
              <div className={styles.item} key={id}>
                <HarnessLogo
                  harness={id}
                  namedBy={null}
                  variant={brand ? "brand" : "monochrome"}
                  size="header"
                />
                <span>{name}</span>
                {credit && <span className={styles.credit}>{credit}</span>}
              </div>
            );
          })}
        </div>
      </Card>
    </div>
  );
}

export const Monochrome: Story = { render: () => <Gallery /> };
export const BrandColors: Story = { render: () => <Gallery brand /> };

const agentTones = { 1: "tint-1", 2: "tint-2", 3: "tint-3" } as const;

function AgentLabel({
  name,
  letter = name.slice(0, 1),
  tint = agent(name)?.tint ?? 1,
  size = "sm",
  children,
}: {
  name: string;
  letter?: string;
  tint?: 1 | 2 | 3;
  size?: "sm" | "md";
  children?: ReactNode;
}) {
  return (
    <span className={styles.agent}>
      <Tile letter={letter} tone={agentTones[tint]} size={size} />
      <strong>{name}</strong>
      {children}
    </span>
  );
}

const rowCases = [
  [
    "Logo only",
    <AgentLabel name="Harbor">
      <HarnessLogo harness="claude-app" namedBy="Harbor" />
      <span className={styles.meta}>for Miles</span>
    </AgentLabel>,
  ],
  [
    "Header",
    <AgentLabel name="Scout">
      <HarnessLogo harness="cursor" presentation="named" size="header" />
      <span className={styles.meta}>for Alex</span>
    </AgentLabel>,
  ],
  [
    "Same logo, two names",
    <>
      <HarnessLogo harness="claude-app" namedBy={null} size="header" />
      <HarnessLogo harness="claude-code" namedBy={null} size="header" />
      <HarnessLogo harness="chatgpt" namedBy={null} size="header" />
      <HarnessLogo harness="codex" namedBy={null} size="header" />
      <span className={styles.meta}>hover each</span>
    </>,
  ],
] as const;

const customCases = [
  [
    "Custom client",
    <AgentLabel name="Scout">
      <HarnessLogo harness="Scout CLI" namedBy="Scout" />
      <span className={styles.meta}>for you</span>
    </AgentLabel>,
  ],
  [
    "Unnamed",
    <AgentLabel name="Courier">
      <HarnessLogo namedBy="Courier" />
    </AgentLabel>,
  ],
  [
    "Subject",
    <HarnessLogo harness="Scout CLI" presentation="named" size="header" />,
  ],
] as const;

const worstCases = [
  [
    "Long name",
    <AgentLabel
      name="Reconciliation helper for EMEA, every vendor batch since October"
      letter="Q"
    >
      <HarnessLogo
        harness="claude-code"
        namedBy="Reconciliation helper for EMEA, every vendor batch since October"
      />
    </AgentLabel>,
  ],
  [
    "Long client",
    <HarnessLogo
      harness="Überweisung Desktop Client 请求书 build 0.98.1-beta"
      presentation="named"
      size="header"
    />,
  ],
] as const;

const cases = {
  row: { name: "Logo and name", rows: rowCases },
  custom: { name: "Custom client", rows: customCases },
  worst: { name: "Worst case", rows: worstCases },
} as const;

type Case = keyof typeof cases;
const caseOrder = ["row", "custom", "worst"] as const;

function Cases({ initial }: { initial: Case }) {
  const [selected, setSelected] = useState(initial);
  return (
    <div className={styles.stage}>
      <Card className={styles.sheet}>
        <div className={styles.cases}>
          <div className={styles.controls}>
            <span className={styles.caseLabel} aria-hidden="true">
              Case
            </span>
            <SegmentedControl
              aria-label="Case"
              className={styles.control}
              value={selected}
              onValueChange={(value) => {
                const next = caseOrder.find((key) => key === value);
                if (next) setSelected(next);
              }}
            >
              {caseOrder.map((key) => (
                <SegmentedControlItem
                  className={styles.choice}
                  key={key}
                  value={key}
                >
                  {cases[key].name}
                </SegmentedControlItem>
              ))}
            </SegmentedControl>
          </div>
          <div className={styles.caseList}>
            {cases[selected].rows.map(([label, example]) => (
              <div className={styles.case} key={label}>
                <span className={styles.caseName}>{label}</span>
                <div className={styles.example}>{example}</div>
              </div>
            ))}
          </div>
        </div>
      </Card>
    </div>
  );
}

export const LogoAndName: Story = { render: () => <Cases initial="row" /> };
export const CustomClient: Story = { render: () => <Cases initial="custom" /> };
export const WorstCase: Story = { render: () => <Cases initial="worst" /> };

const phoneHarnesses = world.agents.filter(({ id }) => id !== "scout");

export const Phone: Story = {
  globals: { viewport: { value: "phone", isRotated: false } },
  render: () => (
    <PhoneStoryShell>
      <Tray className={styles.phone} aria-label="Your agents">
        <TrayHeader icon={Bot} heading={<h2>Your agents</h2>} />
        <Card className={styles.phoneSheet}>
          {phoneHarnesses.map(({ name, harness }) => (
            <div className={styles.phoneRow} key={harness}>
              <AgentLabel name={name}>
                <HarnessLogo harness={harness} namedBy={name} />
              </AgentLabel>
            </div>
          ))}
        </Card>
      </Tray>
    </PhoneStoryShell>
  ),
};

export const SameName: Story = {
  render: () => {
    const codex = world.harnesses.find(({ id }) => id === "codex");
    if (!codex) throw new Error("Sample harnesses must include Codex.");
    return (
      <div className={styles.stage}>
        <Card className={styles.sheet}>
          <div className={styles.caseList}>
            <div className={styles.case}>
              <span className={styles.caseName}>Same name</span>
              <div className={styles.example}>
                <AgentLabel name={codex.name} tint={1}>
                  <HarnessLogo harness={codex.id} namedBy={codex.name} />
                </AgentLabel>
              </div>
            </div>
            <div className={styles.case}>
              <span className={styles.caseName}>Same name, verified</span>
              <div className={styles.example}>
                <AgentLabel name={codex.name} tint={1}>
                  <HarnessLogo
                    harness={codex.id}
                    namedBy={codex.name}
                    provenance="verified"
                  />
                </AgentLabel>
              </div>
            </div>
            <div className={styles.case}>
              <span className={styles.caseName}>
                Same name, verified, nested
              </span>
              <div className={styles.example}>
                <AgentLabel name={codex.name} tint={1}>
                  <HarnessLogo
                    harness={codex.id}
                    namedBy={codex.name}
                    provenance="verified"
                    presentation="nested"
                  />
                </AgentLabel>
              </div>
            </div>
            <div className={styles.case}>
              <span className={styles.caseName}>Different name</span>
              <div className={styles.example}>
                <AgentLabel name={scout.name} tint={scout.tint}>
                  <HarnessLogo harness={scout.harness} namedBy={scout.name} />
                </AgentLabel>
              </div>
            </div>
          </div>
        </Card>
      </div>
    );
  },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    const otherTool = resolveHarness(scout.harness).name;
    const otherButton = canvas.getByRole("button", { name: otherTool });
    await expect(otherButton).toBeVisible();
    await expect(canvas.queryByRole("button", { name: "Codex" })).toBeNull();
    await expect(canvas.queryByRole("img")).toBeNull();
    const verified = canvas.getByRole("button", { name: "Verified tool" });
    await expect(verified).toBeVisible();
    verified.focus();
    await expect(verified).toHaveFocus();
    await userEvent.hover(otherButton);
  },
};

export const InsideLink: Story = {
  render: () => (
    <div className={styles.stage}>
      <Card className={styles.sheet}>
        <a className={styles.agent} href="#scout">
          Scout{" "}
          <HarnessLogo harness="cursor" namedBy="Scout" presentation="nested" />
        </a>
      </Card>
    </div>
  ),
};

interface ProvenanceExample {
  label: string;
  name: string;
  tint?: 1 | 2 | 3;
  harness?: string;
  provenance: NonNullable<HarnessLogoProps["provenance"]>;
}

const scoutAgent = agent("scout");
const harborAgent = agent("harbor");
const quill = agent("quill");
const tide = agent("tide");
const pricing = quill && space(quill.space);
if (!scoutAgent || !harborAgent || !quill || !tide || !pricing)
  throw new Error(
    "Harness provenance needs different agents and the Space where the recorded work happened.",
  );

const scout: ProvenanceExample = {
  label: "Codex",
  name: scoutAgent.name,
  harness: scoutAgent.harness,
  provenance: "verified",
};
const harbor: ProvenanceExample = {
  label: "Claude",
  name: harborAgent.name,
  harness: harborAgent.harness,
  provenance: "verified",
};
const unknown: ProvenanceExample = {
  label: "Unknown tool",
  name: "Scout",
  tint: 2,
  provenance: "unknown",
};
const missing: ProvenanceExample = {
  label: "Missing",
  name: "Scout",
  tint: 2,
  provenance: "missing",
};

const provenanceRows: readonly ProvenanceExample[] = [
  scout,
  harbor,
  {
    ...scout,
    label: "Verified",
    name: "Reconciliation helper for EMEA",
    tint: 2,
  },
  {
    label: "Self-declared",
    name: "Courier",
    tint: 2,
    harness: "codex",
    provenance: "declared",
  },
  unknown,
  missing,
];

const strengthRows: readonly ProvenanceExample[] = [
  { ...scout, label: "Verified" },
  {
    label: "Self-declared",
    name: quill.name,
    harness: quill.harness,
    provenance: "declared",
  },
  { ...unknown, name: tide.name, tint: tide.tint },
  { ...missing, name: tide.name, tint: tide.tint },
];

function ProvenanceMark({ name, harness, provenance }: ProvenanceExample) {
  return (
    <HarnessLogo
      harness={harness}
      namedBy={name}
      provenance={provenance}
      size="header"
    />
  );
}

function ProvenanceRows({ named = false }: { named?: boolean }) {
  return (
    <div className={cx(styles.stage, styles.provenanceStage)}>
      <Card className={styles.sheet}>
        <dl className={cx(styles.provenanceList, !named && styles.logoList)}>
          {(named ? strengthRows : provenanceRows).map((example) => (
            <div className={styles.provenanceRow} key={example.label}>
              <dt>{example.label}</dt>
              <dd className={styles.provenanceLine}>
                <AgentLabel
                  name={example.name}
                  tint={example.tint}
                  size={named ? "md" : "sm"}
                />
                {named ? (
                  <HarnessLogo
                    harness={example.harness}
                    provenance={example.provenance}
                    presentation="named"
                    size="header"
                  />
                ) : (
                  <ProvenanceMark {...example} />
                )}
              </dd>
            </div>
          ))}
        </dl>
      </Card>
    </div>
  );
}

export const Provenance: Story = { render: () => <ProvenanceRows /> };
export const SpelledProvenance: Story = {
  render: () => <ProvenanceRows named />,
};
export const ProvenanceOnPhone: Story = {
  globals: { viewport: { value: "phone", isRotated: false } },
  render: function ProvenancePhoneStory() {
    const agentsHeading = useRef<HTMLHeadingElement>(null);

    return (
      <PhoneStoryShell tab="Spaces">
        <PhoneSheet defaultOpen>
          <div className={styles.provenancePhone}>
            <Tray aria-label="Agents">
              <TrayHeader
                icon={Bot}
                heading={
                  <h2 ref={agentsHeading} tabIndex={-1}>
                    Agents
                  </h2>
                }
              />
              <Card className={styles.phoneSheet}>
                {[scout, harbor, unknown].map((example) => (
                  <div className={styles.phoneRow} key={example.label}>
                    <AgentLabel name={example.name} tint={example.tint} />
                    <ProvenanceMark {...example} />
                  </div>
                ))}
              </Card>
            </Tray>
          </div>
          <PhoneSheetContent
            className={styles.phoneOverlay}
            title={<AgentLabel name={quill.name} size="md" />}
            finalFocus={() => agentsHeading.current}
          >
            <dl className={cx(styles.provenanceList, styles.phoneDetails)}>
              <div>
                <dt>Tool</dt>
                <dd>
                  <HarnessLogo
                    harness={quill.harness}
                    provenance="declared"
                    presentation="named"
                    size="header"
                  />
                </dd>
              </div>
              <div>
                <dt>Sponsor</dt>
                <dd>{quill.sponsor}</dd>
              </div>
              <div>
                <dt>Space</dt>
                <dd>{pricing.name}</dd>
              </div>
            </dl>
          </PhoneSheetContent>
        </PhoneSheet>
      </PhoneStoryShell>
    );
  },
};
