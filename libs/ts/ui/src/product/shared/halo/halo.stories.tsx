import type { Meta, StoryObj } from "@storybook/react-vite";
import { Target } from "lucide-react";
import { useState } from "react";
import { Button } from "../../../primitives/button";
import { Card } from "../../../primitives/card";
import {
  SegmentedControl,
  SegmentedControlItem,
} from "../../../primitives/segmented-control";
import { Tray, TrayHeader } from "../../../primitives/tray";
import { PhoneStoryShell } from "../../story-data/phone-story-shell";
import { space, world } from "../../story-data/world";
import { Halo, type HaloChange, type HaloProps } from "./halo";
import styles from "./halo-stories.module.css";

function fixture<T>(entry: T | undefined): T {
  if (entry === undefined)
    throw new Error(
      "A halo needs its goal, check or task so it can identify the highlighted work.",
    );
  return entry;
}

function goal(name: string) {
  return fixture(world.goals.find((goal) => goal.name === name));
}

const onboarding = goal("Crew launch");
const payments = goal("Vendor payments");
const support = goal("Q4 customer stories");
const partnerCheck = fixture(
  onboarding.checks.find(({ key }) => key === "C-2"),
);
const partnerKit = fixture(world.tasks.find(({ key }) => key === "T-29"));

const items = [
  {
    goal: onboarding,
    changes: [
      {
        id: "onboarding-status",
        status: { object: "goal", state: onboarding.state },
        previousStatus: "At risk",
        actor: onboarding.agent,
        time: "2 d",
      },
      {
        id: partnerCheck.key,
        text: `${partnerCheck.key} failed: ${partnerCheck.text}`,
        actor: onboarding.agent,
        time: "2 d",
      },
      {
        id: partnerKit.key,
        text: `${partnerKit.key} failed: ${partnerKit.now}`,
        actor: partnerKit.agent,
        time: partnerKit.age,
      },
    ],
  },
  {
    goal: payments,
    changes: [
      {
        id: "payments-status",
        status: { object: "goal", state: payments.state },
        previousStatus: "On track",
        actor: payments.agent,
        time: "2 h",
      },
    ],
  },
  {
    goal: support,
    changes: [
      {
        id: "support-status",
        status: { object: "goal", state: support.state },
        previousStatus: "At risk",
        actor: support.owner,
        time: "20 min",
      },
    ],
  },
] as const satisfies readonly {
  goal: (typeof world.goals)[number];
  changes: readonly HaloChange[];
}[];

const modes = [
  ["one", "One change"],
  ["three", "Three changes"],
  ["seen", "All seen"],
] as const;
type Mode = (typeof modes)[number][0];
type Actions = Pick<HaloProps, "onOpen" | "onSeen">;

function HaloRows({
  mode,
  phone,
  actions,
}: {
  mode: Mode;
  phone?: boolean;
  actions: Actions;
}) {
  return (
    <Card size="tight" className={styles.storyCard}>
      <div className={styles.rows}>
        {items.map(({ goal, changes }) => {
          if (phone && goal.space !== "research") return null;
          return (
            <Halo
              key={goal.name}
              name={goal.name}
              detail={`${fixture(space(goal.space)).name} · ${goal.key}`}
              changes={
                mode === "seen"
                  ? []
                  : mode === "one"
                    ? changes.slice(0, 1)
                    : changes
              }
              onOpen={actions.onOpen}
              onSeen={actions.onSeen}
            />
          );
        })}
      </div>
    </Card>
  );
}

function HaloExample({
  initialMode,
  actions,
}: {
  initialMode: Mode;
  actions: Actions;
}) {
  const [selected, setSelected] = useState(initialMode);
  const [visibleMode, setVisibleMode] = useState(initialMode);
  const [resetCount, setResetCount] = useState(0);

  function show(mode: Mode) {
    setVisibleMode(mode);
    setResetCount((count) => count + 1);
  }

  return (
    <div className={styles.example}>
      <div className={styles.controls}>
        <SegmentedControl
          className={styles.modes}
          aria-label="Halo state"
          value={selected}
          onValueChange={(value) => {
            const mode = modes.find(([mode]) => mode === value)?.[0];
            if (mode) {
              setSelected(mode);
              show(mode);
            }
          }}
        >
          {modes.map(([value, label]) => (
            <SegmentedControlItem
              key={value}
              value={value}
              className={styles.mode}
              onClick={() => {
                if (value === selected) show(value);
              }}
            >
              {label}
            </SegmentedControlItem>
          ))}
        </SegmentedControl>
        <Button
          size="sm"
          onClick={() => {
            show(selected === "seen" ? "one" : selected);
          }}
        >
          Reset
        </Button>
      </div>
      <HaloRows key={resetCount} mode={visibleMode} actions={actions} />
    </div>
  );
}

const meta = {
  title: "Product/Shared/Halo",
  component: Halo,
  args: {
    name: onboarding.name,
    detail: `Customer research · ${onboarding.key}`,
    changes: items[0].changes,
    onOpen: () => {},
  },
  argTypes: {
    onOpen: { action: "open" },
    onSeen: { action: "seen" },
  },
} satisfies Meta<typeof Halo>;

export default meta;
type Story = StoryObj<typeof meta>;

export const OneChange: Story = {
  render: (args) => <HaloExample initialMode="one" actions={args} />,
};

export const ThreeChanges: Story = {
  render: (args) => <HaloExample initialMode="three" actions={args} />,
};

export const AllSeen: Story = {
  render: (args) => <HaloExample initialMode="seen" actions={args} />,
};

export const OnPhone: Story = {
  name: "On a phone",
  globals: { viewport: { value: "phone", isRotated: false } },
  render: (args) => (
    <PhoneStoryShell space="research" section="Goals">
      <Tray className={styles.phoneTray}>
        <TrayHeader icon={Target} heading={<h3>Goals</h3>} />
        <HaloRows mode="three" phone actions={args} />
      </Tray>
    </PhoneStoryShell>
  ),
};

export const WorstCase: Story = {
  globals: { viewport: { value: "phone", isRotated: false } },
  args: {
    name: "Crew launch for Müller GmbH and the EMEA operations team",
    detail:
      "Customer research · G-1 · Rechnungsprüfung und Lieferantenfreigabe",
    changes: [
      {
        id: "partner-kit-worst",
        text: "T-29 failed: Can't open PartnerOnboardingAndReconciliationKitForTheNovemberFinanceReviewAndSupplierList.key",
        actor: "Reconciliation helper for EMEA",
        time: "99+ d",
      },
      ...items[0].changes,
    ],
  },
  render: (args) => (
    <div className={styles.example}>
      <Card size="tight" className={styles.storyCard}>
        <Halo {...args} />
      </Card>
    </div>
  ),
};
