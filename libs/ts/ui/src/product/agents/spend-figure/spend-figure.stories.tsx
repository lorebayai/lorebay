import type { Meta, StoryObj } from "@storybook/react-vite";
import { ChevronRight, Coins } from "lucide-react";
import { useState } from "react";
import { Icon } from "../../../icon";
import type { BarSeriesPoint } from "../../../patterns/bar-series";
import { Figure, type FigureTableData } from "../../../patterns/figure";
import { FigureTray } from "../../../patterns/figure/figure-tray-story";
import { agent, world } from "../../story-data/world";
import {
  SpendFigure,
  type SpendFigureAgent,
  type SpendReport,
} from "./spend-figure";
import styles from "./spend-figure-stories.module.css";

const meta = {
  title: "Product/Agents/SpendFigure",
  component: SpendFigure,
  parameters: { layout: "padded" },
} satisfies Meta<typeof SpendFigure>;

export default meta;
type Story = StoryObj;

const tones = { 1: "tint-1", 2: "tint-2", 3: "tint-3" } as const;
const dollars = new Intl.NumberFormat("en-US", {
  style: "currency",
  currency: "USD",
});

function identity(name: string): SpendFigureAgent {
  const match = agent(name);
  return match
    ? {
        name,
        harness: match.harness,
        vendor: match.vendor,
        tone: tones[match.tint],
      }
    : { name };
}

function daily(values: readonly number[]): readonly BarSeriesPoint[] {
  return world.spend.map(({ d }, index) => ({
    id: d,
    label: d,
    tick: d,
    value: values[index] ?? 0,
  }));
}

const scoutDays = daily([
  13.2, 16.6, 12.6, 16.7, 33.6, 10, 7.3, 16.7, 17.8, 24.4, 16.9, 20, 15, 16.4,
]);
const quillDays = daily([
  6.1, 10.4, 4.3, 7.3, 1, 1.5, 1.6, 8.9, 10.5, 11.2, 9.8, 10.5, 9.9, 21.7,
]);

interface Example {
  agent: SpendFigureAgent;
  report: SpendReport;
  days?: readonly BarSeriesPoint[];
}

const scout = {
  agent: identity("Scout"),
  report: { kind: "reported", amount: 16.4, age: "12 min" },
  days: scoutDays,
} satisfies Example;
const harbor = {
  agent: identity("Harbor"),
  report: { kind: "subscription" },
} satisfies Example;
const tide = {
  agent: identity("Tide"),
  report: { kind: "stopped", lastReported: "Nov 17", age: "4 d" },
} satisfies Example;

const reports: readonly Example[] = [
  scout,
  {
    agent: identity("Quill"),
    report: { kind: "reported", amount: 21.7, age: "1 h", basis: "estimated" },
    days: quillDays,
  },
  harbor,
  tide,
];

const longReports: readonly Example[] = [
  {
    agent: { name: "Reconciliation helper for EMEA" },
    report: { kind: "reported", amount: 1_240_000, age: "1 min" },
  },
  {
    agent: identity("Quill"),
    report: { kind: "reported", amount: 0, age: "3 h", basis: "estimated" },
  },
  {
    agent: { name: "Payments helper for Überweisung an Müller GmbH" },
    report: { kind: "stopped", lastReported: "Oct 2", age: "50 d" },
  },
];

function reportsTable(rows: readonly Example[]): FigureTableData {
  return {
    caption: "Agent spend today",
    columns: [
      { id: "agent", label: "Agent" },
      { id: "today", label: "Today", numeric: true },
      { id: "reported", label: "Reported" },
    ],
    rows: rows.map(({ agent, report }) => ({
      id: agent.name,
      cells: {
        agent: agent.name,
        today:
          report.kind === "reported"
            ? dollars.format(report.amount)
            : report.kind === "subscription"
              ? "No daily report"
              : "Not reporting",
        reported:
          report.kind === "stopped"
            ? `Stopped ${report.age} ago`
            : report.kind === "reported"
              ? `${report.age} ago`
              : "",
      },
    })),
  };
}

function StopHelp({ name }: { name: string | undefined }) {
  return name ? (
    <p className={styles.help} role="status">
      To stop {name}, use the stop control in its own tool.
    </p>
  ) : null;
}

function SpendList({
  rows = reports,
  long = false,
  stale = false,
  history = false,
  infoOpen = false,
  phone = false,
}: {
  rows?: readonly Example[];
  long?: boolean;
  stale?: boolean;
  history?: boolean;
  infoOpen?: boolean;
  phone?: boolean;
}) {
  const [help, setHelp] = useState<string>();
  const width = phone ? "phone" : history ? "wide" : "compact";
  return (
    <div className={styles.stage} data-width={width}>
      <FigureTray icon={Coins} title="Agent spend" cardClassName={styles.card}>
        <Figure
          name="Agent spend today"
          title="Agent spend"
          takeaway={
            long ? (
              "$1,240,000.00 today"
            ) : (
              <span className={styles.takeaway}>
                <span>$38.10 today</span>
                <span>1 has no daily report</span>
                <span>1 not reporting</span>
              </span>
            )
          }
          continuation={long ? "· 1 not reporting" : undefined}
          state={stale ? { kind: "stale", age: "2 h" } : { kind: "ready" }}
          table={infoOpen ? undefined : reportsTable(rows)}
        >
          <div className={styles.rows} data-info-open={infoOpen || undefined}>
            {rows.map(({ agent, report, days }) => {
              const anchor = `${agent.name.replaceAll(" ", "-").toLowerCase()}-report`;
              return (
                <SpendFigure
                  id={anchor}
                  key={agent.name}
                  agent={agent}
                  report={report}
                  days={history ? days : undefined}
                  agentHref={`#${anchor}`}
                  onHowToStop={() => {
                    setHelp(agent.name);
                  }}
                />
              );
            })}
          </div>
          <p className={styles.footer}>
            <span>
              Reported by agents<span aria-hidden="true">·</span>
            </span>
            <button
              type="button"
              onClick={() => {
                setHelp("an agent");
              }}
            >
              How to stop an agent
              <Icon className={styles.chevron} icon={ChevronRight} />
            </button>
          </p>
          <StopHelp name={help} />
        </Figure>
      </FigureTray>
    </div>
  );
}

function SpendStat({ example }: { example: Example }) {
  const [help, setHelp] = useState<string>();
  return (
    <div className={styles.stage} data-width="stat">
      <FigureTray
        icon={Coins}
        title={`${example.agent.name} · spend`}
        cardClassName={styles.card}
      >
        <SpendFigure
          {...example}
          variant="stat"
          onHowToStop={() => {
            setHelp(example.agent.name);
          }}
        />
        <StopHelp name={help} />
      </FigureTray>
    </div>
  );
}

export const Row: Story = { render: () => <SpendList /> };

export const InfoPopover: Story = {
  render: () => <SpendList infoOpen />,
  play: async ({ canvas, userEvent }) => {
    await userEvent.click(
      canvas.getByRole("button", {
        name: "How \u2068Scout\u2069's spend is reported",
      }),
    );
  },
};

export const Stale: Story = { render: () => <SpendList stale /> };

export const WorstCase: Story = {
  render: () => <SpendList long rows={longReports} />,
};

export const WithFourteenDays: Story = {
  render: () => <SpendList history />,
};

export const ReportedStat: Story = {
  render: () => <SpendStat example={scout} />,
};

export const SubscriptionStat: Story = {
  render: () => <SpendStat example={harbor} />,
};

export const StoppedStat: Story = {
  render: () => <SpendStat example={tide} />,
};

export const Phone: Story = {
  render: () => <SpendList history phone />,
  globals: { viewport: { value: "phone", isRotated: false } },
};
