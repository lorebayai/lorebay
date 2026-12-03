import type { Meta, StoryObj } from "@storybook/react-vite";
import { InfoTip, type InfoTipProps } from "../../primitives/info-tip";
import {
  InfoTipExample,
  InfoTipPhoneExample,
  sharedTip,
} from "../../primitives/info-tip/info-tip.examples";
import { ConnectedToolRow } from "../agents/connected-tool-row";
import { AgentMark } from "../shared/agent-mark";
import { PhoneStoryShell } from "../story-data/phone-story-shell";
import { world } from "../story-data/world";
import styles from "./interactive-phone-stories.module.css";

const harbor = world.agents.find(({ id }) => id === "harbor");
const harborMark = {
  name: harbor?.name ?? "Harbor",
  harness: harbor?.harness ?? "claude-code",
  tone: "tint-3",
} as const;

function HarborSignIns({ tip }: { tip: InfoTipProps }) {
  return (
    <>
      <ConnectedToolRow
        variant="sign-in"
        name="Claude Code"
        agent={harborMark}
        timing="Used 4 min ago"
        status={null}
      />
      <ConnectedToolRow
        variant="sign-in"
        name="Google Drive"
        agent={harborMark}
        note={world.me.email}
        status={<InfoTip {...tip} />}
      />
    </>
  );
}

const meta = {
  title: "Product/Compositions/InfoTip",
  component: InfoTip,
  parameters: { layout: "fullscreen" },
  args: sharedTip,
} satisfies Meta<typeof InfoTip>;
export default meta;
type Story = StoryObj<typeof meta>;

export const HarborSignInsWithAction: Story = {
  args: { presentation: "popover", defaultOpen: true },
  render: (args) => (
    <InfoTipExample
      {...world.storage}
      tip={args}
      rows={(tip) => <HarborSignIns tip={tip} />}
    />
  ),
};

export const HarborSignInsOnPhone: Story = {
  args: { presentation: "sheet", defaultOpen: true },
  globals: { viewport: { value: "phone", isRotated: false } },
  render: (args) => (
    <InfoTipPhoneExample
      mark={<AgentMark {...harborMark} variant="header" stacked={false} />}
      rows={<HarborSignIns tip={args} />}
      renderFrame={(body) => (
        <div className={styles.frame}>
          <PhoneStoryShell
            tab="Me"
            push={{ back: "Agents", title: harborMark.name }}
          >
            {body}
          </PhoneStoryShell>
        </div>
      )}
    />
  ),
};
