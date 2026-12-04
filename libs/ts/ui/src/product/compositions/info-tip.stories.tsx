import type { Meta, StoryObj } from "@storybook/react-vite";
import { InfoTip, type InfoTipProps } from "../../primitives/info-tip";
import {
  InfoTipExample,
  InfoTipPhoneExample,
  sharedTip,
} from "../../primitives/info-tip/info-tip.examples";
import { ConnectedToolRow } from "../agents/connected-tool-row";
import { AgentMark } from "../shared/agent-mark";
import {
  connectionSamples,
  sharedDriveSignIn,
} from "../story-data/connection-examples";
import { PhoneStoryShell } from "../story-data/phone-story-shell";
import { world } from "../story-data/world";
import styles from "./interactive-phone-stories.module.css";

const harborCode = connectionSamples.find(
  ({ id }) => id === "harbor-code-laptop",
);
if (!harborCode)
  throw new Error("The shared sign-in example needs a sample tool.");
const { name: codeTool, lastUsed: codeLastUsed } = harborCode;
const harborMark = sharedDriveSignIn.agent;

function HarborSignIns({ tip }: { tip: InfoTipProps }) {
  return (
    <>
      <ConnectedToolRow
        variant="sign-in"
        name={codeTool}
        agent={harborMark}
        timing={`Used ${codeLastUsed}`}
        status={null}
      />
      <ConnectedToolRow
        variant="sign-in"
        name={sharedDriveSignIn.tool}
        agent={harborMark}
        note={sharedDriveSignIn.account}
        status={<InfoTip {...tip} />}
      />
    </>
  );
}

const meta = {
  title: "Product/Compositions/InfoTip",
  component: InfoTip,
  parameters: { layout: "fullscreen" },
  args: {
    ...sharedTip,
    label: `Shared with ${sharedDriveSignIn.sharedWith.name}`,
    description: `${sharedDriveSignIn.sharedWith.name} uses your ${sharedDriveSignIn.tool} sign-in too.`,
  },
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
