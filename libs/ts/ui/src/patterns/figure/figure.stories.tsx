import type { Meta, StoryObj } from "@storybook/react-vite";
import { Coins, Eye, HardDrive } from "lucide-react";
import {
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
  type CSSProperties,
  type ReactNode,
} from "react";
import { expect, waitFor, within } from "storybook/test";
import { Figure, type FigureProps, type FigureTableData } from "./figure";
import { FigureMark, FigureMarks } from "./figure-marks";
import styles from "./figure-stories.module.css";
import { FigureTray } from "./figure-tray-story";

const days = [
  { weekday: "Sun", day: 15, spend: 29.6 },
  { weekday: "Mon", day: 16, spend: 33.4 },
  { weekday: "Tue", day: 17, spend: 41.2 },
  { weekday: "Wed", day: 18, spend: 26.7 },
  { weekday: "Thu", day: 19, spend: 30.5 },
  { weekday: "Fri", day: 20, spend: 24.9 },
  { weekday: "Sat", day: 21, spend: 38.1, today: true },
];
const worstSpends = [0, 41.2, 0, 12.3, 9.8, 0, 1240000];
const worstDays = days.map((day, index) => ({
  ...day,
  spend: worstSpends[index] ?? 0,
}));
const money = new Intl.NumberFormat("en-US", {
  style: "currency",
  currency: "USD",
});

function SpendPlot({
  points,
  maximum,
}: {
  points: typeof days;
  maximum: number;
}) {
  return (
    <>
      <FigureMarks
        name="Spend per day"
        initialMark="21"
        className={styles.columns}
      >
        {points.map(({ weekday, day, spend, today }) => (
          <FigureMark
            key={day}
            value={String(day)}
            label={`${weekday} ${String(day)}${today ? " · today" : ""}`}
            detail={money.format(spend)}
            className={styles.column}
            style={
              {
                "--bar-height": `${((spend / maximum) * 100).toFixed(1)}%`,
              } as CSSProperties
            }
          >
            {today && (
              <b className={styles.value} aria-hidden="true">
                {money.format(spend)}
              </b>
            )}
            <span
              className={styles.bar}
              data-figure-anchor=""
              data-zero={spend ? undefined : ""}
            />
          </FigureMark>
        ))}
      </FigureMarks>
      <div className={styles.axis} aria-hidden="true">
        {points.map(({ weekday, day, today }) => (
          <span key={day}>{today ? "Today" : weekday}</span>
        ))}
      </div>
    </>
  );
}

function spendTable(points: typeof days): FigureTableData {
  return {
    caption: "Agent spend per day",
    columns: [
      { id: "day", label: "Day" },
      { id: "spend", label: "Spend", numeric: true },
    ],
    rows: points.map(({ weekday, day, spend, today }) => ({
      id: String(day),
      cells: {
        day: `${weekday}, Nov ${String(day)}${today ? " · today" : ""}`,
        spend: money.format(spend),
      },
    })),
  };
}

function RetryFigure(args: FigureProps) {
  const [retrying, setRetrying] = useState(false);
  const [ready, setReady] = useState(false);
  const timer = useRef<ReturnType<typeof setTimeout> | undefined>(undefined);

  useEffect(
    () => () => {
      clearTimeout(timer.current);
    },
    [],
  );

  return (
    <Figure
      {...args}
      state={
        ready
          ? { kind: "ready" }
          : {
              kind: "failed",
              retrying,
              onRetry: () => {
                setRetrying(true);
                timer.current = setTimeout(() => {
                  setReady(true);
                }, 700);
              },
            }
      }
    />
  );
}

const meta = {
  title: "Patterns/Figures/Figure",
  component: Figure,
  tags: ["autodocs"],
  decorators: [
    (Story, { args, id }) => {
      const frame = id.split("--").at(-1);
      const icon =
        frame === "loading-rows"
          ? Eye
          : frame === "loading-stat"
            ? HardDrive
            : Coins;
      return (
        <div className={styles.stage} data-frame={frame}>
          <FigureTray
            title={args.title ?? args.name}
            icon={icon}
            cardClassName={styles.card}
          >
            <Story />
          </FigureTray>
        </div>
      );
    },
  ],
  args: {
    name: "Agent spend, last 7 days",
    title: "Agent spend",
    takeaway: "$38.10 today.",
    continuation: "Second highest this week.",
    table: spendTable(days),
    children: <SpendPlot points={days} maximum={45} />,
  },
} satisfies Meta<typeof Figure>;

export default meta;
type Story = StoryObj<typeof meta>;

export const Ready: Story = {};
export const Loading: Story = {
  args: { state: { kind: "loading" } },
};
export const LoadingRows: Story = {
  args: {
    name: "Results to review",
    title: "Results to review",
    state: { kind: "loading", shape: "rows" },
  },
};
export const LoadingStat: Story = {
  args: {
    name: "Storage used",
    title: "Storage used",
    state: { kind: "loading", shape: "stat" },
  },
};
export const FailedThenRetry: Story = {
  render: (args) => <RetryFigure {...args} />,
};
export const Empty: Story = {
  args: { state: { kind: "empty", message: "Nothing reported yet" } },
};
export const Stale: Story = {
  args: { state: { kind: "stale", age: "2 h" } },
};
export const TableTwinOpen: Story = {
  args: { defaultTableOpen: true },
};
export const WorstCase: Story = {
  args: {
    takeaway: "$1,240,000.00 today.",
    continuation:
      "Nearly all of it is Reconciliation helper for EMEA, on Überweisung an Müller GmbH.",
    table: spendTable(worstDays),
    children: <SpendPlot points={worstDays} maximum={1240000} />,
  },
  globals: { viewport: { value: "phone" } },
};
export const TakeawayAsFootnote: Story = {
  args: {
    takeaway: "$38.10 today, the second highest this week, after Tuesday.",
    continuation: null,
    takeawayPosition: "footnote",
  },
};
export const Phone: Story = {
  globals: { viewport: { value: "phone" } },
};

export const CommaInName: Story = {
  args: {
    name: "季度收入, 2026",
    title: undefined,
    state: { kind: "failed", onRetry: () => {} },
  },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await expect(
      canvas.getByRole("figure", { name: "季度收入, 2026." }),
    ).toBeVisible();
    await expect(canvas.getByText("This card didn't load.")).toBeVisible();
    await expect(
      canvas.getByRole("button", { name: "Load again" }),
    ).toHaveAccessibleDescription("季度收入, 2026.");
  },
};

export const Failed: Story = {
  args: { state: { kind: "failed", onRetry: () => {} } },
  globals: { viewport: { value: "laptop" } },
  tags: ["rtl"],
};

export const FailedPhone: Story = {
  ...Failed,
  globals: { viewport: { value: "phone" } },
};

export const FailedWide: Story = {
  ...Failed,
  globals: { viewport: { value: "desktop" } },
};

export const FailedRetrying: Story = {
  ...Failed,
  args: { state: { kind: "failed", onRetry: () => {}, retrying: true } },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await expect(
      canvas.getByRole("button", { name: "Retrying" }),
    ).toHaveAttribute("aria-busy", "true");
    await waitFor(() =>
      expect(canvas.getByText("Retrying", { exact: true })).toBeVisible(),
    );
  },
};

function LargerText({ children }: { children: ReactNode }) {
  useLayoutEffect(() => {
    const { style } = document.documentElement;
    const previous = style.fontSize;
    style.fontSize = "200%";
    return () => {
      style.fontSize = previous;
    };
  }, []);
  return children;
}

export const FailedEnlarged: Story = {
  ...FailedPhone,
  decorators: [
    (Story) => (
      <LargerText>
        <Story />
      </LargerText>
    ),
  ],
};
