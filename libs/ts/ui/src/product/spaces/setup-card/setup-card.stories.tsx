"use client";

import type { Meta, StoryObj } from "@storybook/react-vite";
import { ChevronRight, Target } from "lucide-react";
import { useEffect, useState } from "react";
import { expect, within } from "storybook/test";
import { Icon } from "../../../icon";
import { Button } from "../../../primitives/button";
import { Card } from "../../../primitives/card";
import { SlotPlaceholder } from "../../../primitives/slot-placeholder";
import { Tray, TrayHeader } from "../../../primitives/tray";
import { GoalStatus } from "../../goals/goal-status";
import {
  exampleAgentJoinPrompt,
  exampleJoinCodes,
} from "../../story-data/agent-join-prompt";
import { PhoneStoryShell } from "../../story-data/phone-story-shell";
import { agent, goalChecks, space, world } from "../../story-data/world";
import { SetupCard, type SetupCardProps } from "./setup-card";
import { SetupSteps } from "./setup-steps";
import styles from "./setup-card-stories.module.css";

const meta = {
  title: "Product/Spaces/SetupCard",
  component: SetupCard,
  parameters: { layout: "fullscreen", controls: { include: ["step"] } },
} satisfies Meta<typeof SetupCard>;

export default meta;
type Story = StoryObj<{ step?: SetupCardProps["step"] }>;

const research = space("research");
const harbor = agent("harbor");
const tide = agent("tide");
if (!research || !harbor || !tide) {
  throw new Error(
    "Setup stories need a destination Space, a joining agent and the connection tool.",
  );
}
const researchSlug = research.id;
const sample = { tool: tide.vendor, space: research.name, agent: harbor.name };
const worst = {
  tool: `${sample.tool} on ${world.worstCase.long.email}`,
  space: world.worstCase.spaceName,
  agent: world.worstCase.agent.name,
};
const goals = world.goals.filter((goal) => goal.space === "research");
function GoalsContext() {
  return (
    <Tray className={styles.goals} aria-label="Goals">
      <TrayHeader icon={Target} heading={<h2>Goals · {goals.length}</h2>} />
      <Card>
        {goals.map((goal) => (
          <GoalStatus
            key={goal.key}
            goal={{
              name: goal.name,
              space: sample.space,
              due: goal.due,
              state: goal.state,
              checks: goalChecks(goal),
            }}
          />
        ))}
      </Card>
    </Tray>
  );
}

type SetupSceneOptions = {
  phone?: boolean;
  bringYourOwn?: boolean;
  connected?: boolean;
  showSetupCardLine?: boolean;
  long?: boolean;
  failConnect?: boolean;
  joinAfterCopy?: boolean;
};

function SetupScene({
  initialStep,
  phone = false,
  bringYourOwn = false,
  connected: initiallyConnected = false,
  showSetupCardLine = false,
  long = false,
  failConnect = false,
  joinAfterCopy = true,
}: SetupSceneOptions & { initialStep: SetupCardProps["step"] }) {
  const [step, setStep] = useState(initialStep);
  const [connected, setConnected] = useState(initiallyConnected);
  const [joined, setJoined] = useState(false);
  const [destination, setDestination] = useState("");
  const [completePending, setCompletePending] = useState(false);
  const data = long ? worst : sample;
  const title = phone ? "My agents" : "Home";

  useEffect(() => {
    if (!completePending) return;
    const reduced = window.matchMedia(
      "(prefers-reduced-motion: reduce)",
    ).matches;
    const timer = window.setTimeout(
      () => {
        setJoined(true);
      },
      reduced ? 0 : 1800,
    );
    return () => {
      window.clearTimeout(timer);
    };
  }, [completePending]);

  const Scene = phone ? "div" : "main";
  const scene = (
    <Scene
      className={styles.scene}
      data-phone={phone ? "" : undefined}
      onClick={(event) => {
        const link =
          event.target instanceof Element &&
          event.target.closest<HTMLAnchorElement>("a[href^='#']");
        if (!link) return;
        event.preventDefault();
        setDestination(link.hash);
      }}
    >
      {!phone && (
        <header className={styles.top}>
          <span className={styles.crumb}>
            {world.me.first}
            <Icon icon={ChevronRight} />
            <strong>{title}</strong>
          </span>
        </header>
      )}
      <div className={styles.body}>
        {!phone && <h1>{title}</h1>}
        {!joined && (
          <SetupCard
            data={data}
            step={step}
            size={phone ? "S" : "L"}
            connected={connected}
            joinPrompt={exampleAgentJoinPrompt(
              { name: data.space, slug: researchSlug },
              world.org,
              exampleJoinCodes.research,
            )}
            connectHref="#connect-tool"
            goalHref="#new-goal"
            setupCardLine={
              showSetupCardLine && <SlotPlaceholder name="setupCardLine" />
            }
            defaultBringYourOwnOpen={bringYourOwn}
            onConnect={async () => {
              const reduced = window.matchMedia(
                "(prefers-reduced-motion: reduce)",
              ).matches;
              await new Promise<void>((resolve) =>
                window.setTimeout(resolve, reduced ? 0 : 700),
              );
              if (failConnect) throw new Error("Connection unavailable");
              if (step === "connect") setStep("join");
              else setConnected(true);
            }}
            onJoinPromptCopied={() => {
              if (joinAfterCopy) setCompletePending(true);
            }}
          />
        )}
        {phone ? (
          <p className={styles.empty}>
            {joined
              ? `${data.agent} joined ${data.space}.`
              : "No agents yet. Yours show up here once they join."}
          </p>
        ) : (
          <GoalsContext />
        )}
        {destination && (
          <section
            aria-label="Setup destination"
            className={styles.destination}
          >
            <h2>
              {destination === "#new-goal" ? "Set a goal" : "Connect your AI"}
            </h2>
          </section>
        )}
      </div>
    </Scene>
  );

  return phone ? (
    <div className={styles.phone}>
      <PhoneStoryShell tab="Home" push={{ back: "Me", title: "My agents" }}>
        {scene}
      </PhoneStoryShell>
    </div>
  ) : (
    scene
  );
}

function setupStory(
  initialStep: SetupCardProps["step"],
  options?: SetupSceneOptions,
): Story {
  return {
    args: { step: initialStep },
    render: ({ step = initialStep }) => (
      <SetupScene key={step} initialStep={step} {...options} />
    ),
  };
}

export const ZeroOfTwo: Story = {
  ...setupStory("connect"),
  play: async ({ canvasElement, userEvent }) => {
    const canvas = within(canvasElement);
    await userEvent.click(
      canvas.getByRole("button", { name: "Paste the join prompt" }),
    );
    await expect(
      canvas.getByRole("button", { name: "Copy prompt" }),
    ).toBeEnabled();
    await expect(
      canvas.getByRole("button", { name: "Connect your AI", expanded: false }),
    ).toBeVisible();
  },
};
export const ZeroOfTwoOnPhone: Story = {
  ...setupStory("connect", { phone: true }),
  globals: { viewport: { value: "phone" } },
};
export const OneOfTwo = setupStory("join");
export const NoRequiredStep = setupStory("optional");
export const NoRequiredStepToolConnected = setupStory("optional", {
  connected: true,
});
export const NoRequiredStepOnPhone: Story = {
  ...setupStory("optional", { phone: true }),
  globals: { viewport: { value: "phone" } },
};
export const BringYourOwnAgentOpened = setupStory("optional", {
  bringYourOwn: true,
});
export const BringYourOwnAgentToolConnected = setupStory("optional", {
  bringYourOwn: true,
  connected: true,
});
export const WithSetupCardLine = setupStory("optional", {
  showSetupCardLine: true,
});
function PromptReplacementScene() {
  const [alternate, setAlternate] = useState(false);
  const [completedCopies, setCompletedCopies] = useState(0);
  return (
    <main className={styles.scene}>
      <div className={styles.body}>
        <Button
          onClick={() => {
            setAlternate(!alternate);
          }}
        >
          Replace join prompt
        </Button>
        <p>Completed copies: {completedCopies}</p>
        <SetupCard
          data={sample}
          step="join"
          connectHref="#connect-tool"
          goalHref="#new-goal"
          joinPrompt={exampleAgentJoinPrompt(
            { name: sample.space, slug: researchSlug },
            world.org,
            alternate ? exampleJoinCodes.crew : exampleJoinCodes.research,
          )}
          onJoinPromptCopied={() => {
            setCompletedCopies((count) => count + 1);
          }}
        />
      </div>
    </main>
  );
}

export const ReplacedJoinPrompt: Story = {
  render: () => <PromptReplacementScene />,
  play: async ({ canvasElement, userEvent }) => {
    const original = Object.getOwnPropertyDescriptor(navigator, "clipboard");
    const retired = Promise.withResolvers<undefined>();
    const current = Promise.withResolvers<undefined>();
    const writes = [retired.promise, current.promise];
    Object.defineProperty(navigator, "clipboard", {
      configurable: true,
      value: {
        writeText: () =>
          writes.shift() ?? Promise.reject(new Error("Unexpected copy")),
      },
    });
    try {
      const canvas = within(canvasElement);
      const copy = () => canvas.getByRole("button", { name: "Copy prompt" });
      await userEvent.click(copy());
      await userEvent.click(
        canvas.getByRole("button", { name: "Replace join prompt" }),
      );
      await userEvent.click(
        canvas.getByRole("button", { name: "Replace join prompt" }),
      );
      await userEvent.click(copy());
      await expect(copy()).toHaveAttribute("aria-busy", "true");
      retired.resolve(undefined);
      await retired.promise;
      await Promise.resolve();
      await expect(canvas.getByText("Completed copies: 0")).toBeVisible();
      await expect(copy()).toHaveAttribute("aria-busy", "true");
      current.resolve(undefined);
      await canvas.findByText("Completed copies: 1");
    } finally {
      if (original) Object.defineProperty(navigator, "clipboard", original);
      else Reflect.deleteProperty(navigator, "clipboard");
    }
  },
};

export const CopyFailed: Story = {
  ...setupStory("join", { joinAfterCopy: false }),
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
    await userEvent.click(
      await within(canvasElement).findByRole("button", {
        name: "Copy prompt",
      }),
    );
    await within(canvasElement).findByText(/Waiting for your agent to join/u);
    await within(canvasElement).findByLabelText("Join prompt to copy by hand");
  },
};
export const WorstCase = setupStory("join", { long: true });
export const OnPhone: Story = {
  ...setupStory("join", { phone: true }),
  globals: { viewport: { value: "phone" } },
};
export const ConnectionUnavailable = setupStory("connect", {
  failConnect: true,
});

export const CompactSteps: Story = {
  parameters: { controls: { disable: true } },
  render: () => (
    <main className={styles.scene}>
      <Card aria-label="Connect a tool">
        <SetupSteps
          size="S"
          data={sample}
          step="connect"
          goalHref="#new-goal"
          connectHref="#connect-tool"
        />
      </Card>
      <Card aria-label="Join an agent">
        <SetupSteps
          size="S"
          data={sample}
          step="join"
          goalHref="#new-goal"
          connectHref="#connect-tool"
        />
      </Card>
    </main>
  ),
};

export const MissingSetupDestination: Story = {
  parameters: { controls: { disable: true } },
  render: () => (
    <main className={styles.scene}>
      <Card aria-label="Connect a tool">
        <SetupSteps
          data={sample}
          step="optional"
          goalHref=""
          connectHref="#connect-tool"
          defaultBringYourOwnOpen
        />
      </Card>
      <Card aria-label="Set a goal">
        <SetupSteps
          data={sample}
          step="optional"
          goalHref="#new-goal"
          connectHref=""
          defaultBringYourOwnOpen
        />
      </Card>
    </main>
  ),
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    const connection = within(canvas.getByLabelText("Connect a tool"));
    const goal = within(canvas.getByLabelText("Set a goal"));
    await expect(
      connection.getByRole("link", { name: "Connect your AI" }),
    ).toHaveAttribute("href", "#connect-tool");
    await expect(
      connection.queryByRole("link", { name: "Set a goal" }),
    ).not.toBeInTheDocument();
    await expect(
      goal.getByRole("link", { name: "Set a goal" }),
    ).toHaveAttribute("href", "#new-goal");
    await expect(
      goal.queryByRole("link", { name: "Connect your AI" }),
    ).not.toBeInTheDocument();
  },
};

export const Plain: Story = {
  parameters: { controls: { disable: true } },
  render: () => (
    <main className={styles.scene}>
      <SetupCard
        plain
        step="connect"
        data={{ tool: "your tool", space: research.name, agent: "Your agent" }}
      />
    </main>
  ),
  play: async ({ canvasElement }) => {
    const card = within(
      within(canvasElement).getByRole("region", { name: "First steps" }),
    );
    await expect(card.getByText("Connect your AI")).toBeVisible();
    await expect(card.getByText("Paste the join prompt")).toBeVisible();
    await expect(card.getByText(/Set a goal/)).toBeVisible();
    await expect(card.queryAllByRole("button")).toHaveLength(0);
    await expect(card.queryAllByRole("link")).toHaveLength(0);
  },
};
