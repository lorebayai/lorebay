"use client";

import { PhoneStoryShell } from "../../story-data/phone-story-shell";
import type { Meta, StoryObj } from "@storybook/react-vite";
import { Bot } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { Card } from "../../../primitives/card";
import { Tray, TrayHeader } from "../../../primitives/tray";
import {
  exampleServerOrigin,
  namespaceMcpAddress,
} from "../../story-data/agent-connection";
import {
  exampleAgentJoinPrompt,
  exampleConnectMessage,
  exampleJoinCodes,
} from "../../story-data/agent-join-prompt";
import { agent, space, world } from "../../story-data/world";
import { AgentRow } from "../agent-row";
import { SetupPicture, type SetupPictureProps } from "./setup-picture";
import styles from "./setup-picture.stories.module.css";

const harbor = agent("harbor");
const tide = agent("tide");
const crew = space("crew");
if (!harbor || !tide || !crew) {
  throw new Error(
    "Setup needs the joining agent, the roster agent and their shared Space context.",
  );
}

const { name: tideName, harness: tideHarness } = tide;
const { name: harborName, harness: harborHarness } = harbor;
const org = world.org.name;
const crewAddress = { name: crew.name, slug: crew.id };

function connectionExample(namespace: { name: string; slug: string }) {
  const { slug } = namespace;
  const message = (tool: "claude-code" | "codex") =>
    exampleConnectMessage(tool, crewAddress, namespace, exampleJoinCodes.crew);
  return {
    connectorName: `Lorebay · ${slug}`,
    connectorAddress: namespaceMcpAddress(exampleServerOrigin, slug),
    adminLink: `${exampleServerOrigin}/auth/connector/claude-app?namespace=${slug}`,
    messages: {
      "claude-code": message("claude-code"),
      codex: message("codex"),
    },
  };
}

const defaults = {
  space: crew.name,
  agent: harborName,
  ...connectionExample(world.org),
  joinPrompt: exampleAgentJoinPrompt(
    crewAddress,
    world.org,
    exampleJoinCodes.crew,
  ),
  connectHref: "#connect-a-tool",
  skillHref: "#lorebay-skill",
  agentsHref: "#my-agents",
  defaultOpen: true,
} satisfies SetupPictureProps;

function SetupScene({
  phone,
  ...props
}: SetupPictureProps & { phone?: boolean }) {
  const [rosterJoined, setRosterJoined] = useState(Boolean(props.joined));
  const [attemptJoined, setAttemptJoined] = useState(Boolean(props.joined));
  const timer = useRef<number | undefined>(undefined);

  useEffect(
    () => () => {
      window.clearTimeout(timer.current);
    },
    [],
  );

  const Scene = phone ? "div" : "main";
  const scene = (
    <Scene className={styles.scene} data-phone={phone || undefined}>
      <header className={styles.header}>
        <div className={styles.summary}>
          {!phone && <h1>My agents</h1>}
          <p>
            {rosterJoined
              ? "2 agents. One waits on you."
              : "1 agent. It waits on you."}
          </p>
        </div>
        <SetupPicture
          {...props}
          joined={attemptJoined}
          onJoinPromptCopied={() => {
            window.clearTimeout(timer.current);
            timer.current = window.setTimeout(() => {
              setAttemptJoined(false);
              timer.current = window.setTimeout(() => {
                setAttemptJoined(true);
                setRosterJoined(true);
              }, 800);
            }, 400);
          }}
        />
      </header>
      <Tray>
        <TrayHeader icon={Bot} heading={<h2>Your agents in {org}</h2>} />
        <Card>
          <ul className={styles.roster} id="my-agents">
            <AgentRow
              variant="compact"
              name={tideName}
              harness={tideHarness}
              tone="tint-1"
              status={{ state: "waiting-you", since: "5 h" }}
            />
            {rosterJoined && (
              <AgentRow
                className={styles.joined}
                variant="compact"
                name={harborName}
                harness={harborHarness}
                tone="tint-3"
                connection="joined just now"
                status={{ state: "idle" }}
              />
            )}
          </ul>
        </Card>
      </Tray>
    </Scene>
  );

  return phone ? (
    <div className={styles.phone}>
      <PhoneStoryShell tab="Me" push={{ back: "Me", title: "My agents" }}>
        {scene}
      </PhoneStoryShell>
    </div>
  ) : (
    scene
  );
}

const meta = {
  title: "Product/Agents/SetupPicture",
  component: SetupPicture,
  render: (args) => <SetupScene {...args} />,
  args: defaults,
  parameters: { layout: "fullscreen" },
} satisfies Meta<typeof SetupPicture>;

export default meta;
type Story = StoryObj<typeof meta>;

export const SideBySide: Story = {};
export const Closed: Story = { args: { defaultOpen: false } };
export const CantAddConnectors: Story = { args: { initialState: "admin" } };
export const WaitingForAdmin: Story = { args: { initialState: "waiting" } };
export const Connected: Story = { args: { initialState: "connected" } };
export const Joined: Story = {
  args: { initialState: "connected", joined: true },
};
export const CodingTool: Story = { args: { initialTool: "claude-code" } };

export const OpenOnPhone: Story = {
  globals: { viewport: { value: "phone", isRotated: false } },
  render: (args) => <SetupScene {...args} phone />,
};
export const WorstCase: Story = {
  args: {
    ...connectionExample(world.worstCase.org),
    joinPrompt: exampleAgentJoinPrompt(
      crewAddress,
      world.worstCase.org,
      exampleJoinCodes.longNamespaceCrew,
    ),
  },
  globals: { viewport: { value: "phone", isRotated: false } },
};
