import type { Meta, StoryObj } from "@storybook/react-vite";
import { Bot } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { Card } from "../../primitives/card";
import { CopyButton } from "../../primitives/copy-button";
import { ExampleAgentRow } from "../../primitives/copy-button/copy-button.examples";
import copyStyles from "../../primitives/copy-button/copy-button-stories.module.css";
import { createToaster, ToastRegion } from "../../primitives/toast";
import {
  Tooltip,
  TooltipContent,
  TooltipTrigger,
} from "../../primitives/tooltip";
import { Tray, TrayHeader } from "../../primitives/tray";
import { VisuallyHidden } from "../../primitives/visually-hidden";
import { AgentMark } from "../shared/agent-mark";
import { ManualCopy } from "../shared/manual-copy";
import { StatusLabel } from "../shared/status-label";
import {
  exampleAgentJoinPrompt,
  exampleJoinCodes,
} from "../story-data/agent-join-prompt";
import { agent, space, world } from "../story-data/world";
import styles from "./interactive-phone-stories.module.css";
import manualCopyStyles from "./manual-copy-stories.module.css";
import { PhoneToastShell } from "./toast.examples";

function CopyButtonComposition({
  phone = false,
  worst = false,
  copied = false,
}: {
  phone?: boolean;
  worst?: boolean;
  copied?: boolean;
}) {
  const [toaster] = useState(createToaster);
  const [failed, setFailed] = useState(false);
  const failureToast = useRef<string>(undefined);
  useEffect(() => {
    if (copied) {
      toaster.success("Copied the join prompt", {
        description: "Paste it in your agent's chat.",
        duration: Infinity,
      });
    }
    return () => {
      toaster.dismiss();
    };
  }, [copied, toaster]);

  const research = space("research");
  const harbor = agent("Harbor");
  const tide = agent("Tide");
  if (!research || !harbor || !tide)
    throw new Error("The copy example requires a sample space and its agents.");
  const spaceName = worst ? "Customer support and operations" : research.name;
  const prompt = exampleAgentJoinPrompt(
    { name: spaceName, slug: research.id },
    world.org,
    exampleJoinCodes.research,
  );
  const promptLabel = "Copy the join prompt";

  function dismissFailure() {
    if (!failureToast.current) return;
    toaster.dismiss(failureToast.current);
    failureToast.current = undefined;
  }

  function beginCopy() {
    dismissFailure();
    setFailed(false);
  }

  const copyProps = {
    text: prompt,
    persistFailure: true,
    onClick: beginCopy,
    onResult: (result: "copied" | "failed", retry: () => void) => {
      dismissFailure();
      if (phone) toaster.dismiss();
      setFailed(result === "failed");
      if (result === "copied") {
        toaster.success("Copied the join prompt", {
          description: "Paste it in your agent's chat.",
        });
      } else {
        failureToast.current = toaster.error("Couldn't copy the join prompt", {
          description: "Copy the selected prompt by hand.",
          duration: Infinity,
          action: {
            label: "Try again",
            onAction: () => {
              beginCopy();
              retry();
            },
          },
        });
      }
    },
  };
  const body = (
    <>
      <Tray>
        <TrayHeader
          heading={
            <h2 className={copyStyles.trayHeading}>Agents in {spaceName}</h2>
          }
          icon={Bot}
          actions={
            phone ? undefined : (
              <Tooltip>
                <TooltipTrigger
                  render={
                    <CopyButton
                      {...copyProps}
                      iconOnly
                      label={promptLabel}
                      size="sm"
                      announce={false}
                    />
                  }
                />
                <TooltipContent side="bottom">{promptLabel}</TooltipContent>
              </Tooltip>
            )
          }
        />
        <Card size="tight" className={copyStyles.agents}>
          <ExampleAgentRow
            identity={
              <AgentMark
                name={harbor.name}
                tone="tint-3"
                harness={harbor.harness}
              />
            }
            sponsor={
              harbor.sponsor === world.me.person
                ? "Run by you"
                : `Run by ${harbor.sponsor.split(" ", 1).join("")}`
            }
            status={<StatusLabel object="agent" state="working" />}
          />
          <ExampleAgentRow
            identity={
              <AgentMark
                name={tide.name}
                tone="tint-1"
                harness={tide.harness}
              />
            }
            sponsor={
              tide.sponsor === world.me.person
                ? "Run by you"
                : `Run by ${tide.sponsor.split(" ", 1).join("")}`
            }
            status={<StatusLabel object="agent" state="quiet" since="6 h" />}
          />
        </Card>
      </Tray>
      {phone && (
        <CopyButton
          {...copyProps}
          size="touch"
          className={copyStyles.fullWidth}
          label={promptLabel}
          copiedLabel={promptLabel}
          failedLabel={promptLabel}
          announce={false}
        />
      )}
      {failed && (
        <ManualCopy
          className={manualCopyStyles.manualCopy}
          value={prompt}
          label="Join prompt to copy by hand"
        />
      )}
    </>
  );
  const region = (
    <ToastRegion
      className={phone ? undefined : copyStyles.region}
      toaster={toaster}
      variant={phone ? "phone" : undefined}
    />
  );
  return phone ? (
    <PhoneToastShell
      className={styles.copyFrame}
      space="research"
      region={region}
    >
      <VisuallyHidden render={<h1 />}>{research.name}</VisuallyHidden>
      <div className={styles.copyBody}>{body}</div>
    </PhoneToastShell>
  ) : (
    <main className={copyStyles.stage}>
      {body}
      {region}
    </main>
  );
}

const meta = {
  title: "Product/Compositions/CopyButton",
  component: CopyButtonComposition,
} satisfies Meta<typeof CopyButtonComposition>;
export default meta;
type Story = StoryObj<typeof meta>;

export const WithAToast: Story = {};
export const Copied: Story = { args: { copied: true } };
export const OnPhone: Story = {
  args: { phone: true, copied: true },
  globals: { viewport: { value: "phone", isRotated: false } },
  parameters: { layout: "fullscreen" },
};
export const WorstCase: Story = {
  ...OnPhone,
  args: { ...OnPhone.args, worst: true },
};
