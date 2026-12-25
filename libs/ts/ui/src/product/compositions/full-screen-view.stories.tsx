import type { Meta, StoryObj } from "@storybook/react-vite";
import { X } from "lucide-react";
import { useRef, useState } from "react";
import { Icon } from "../../icon";
import { FullScreenView } from "../../patterns/full-screen-view/full-screen-view";
import { Button } from "../../primitives/button";
import { DialogClose } from "../../primitives/dialog";
import { IconButton } from "../../primitives/icon-button";
import { Textarea } from "../../primitives/textarea";
import { FullScreenViewPreview } from "../../patterns/full-screen-view/full-screen-view-preview";
import { HarnessLogo } from "../agents/harness-logo";
import { AgentMark } from "../shared/agent-mark";
import { world } from "../story-data/world";

const scout = world.agents.find(({ id }) => id === "scout");
if (!scout) throw new Error("The full-screen view needs a sample agent.");

const meta = {
  component: FullScreenViewPreview,
  title: "Product/Compositions/FullScreenView",
  args: {
    harness: <HarnessLogo harness={scout.harness} namedBy={scout.name} />,
    mark: <AgentMark name={scout.name} tone="tint-2" />,
  },
} satisfies Meta<typeof FullScreenViewPreview>;

export default meta;
type Story = StoryObj<typeof meta>;

export const PairedApproval: Story = {};

function WorkingDraft({ expanded = false }: { expanded?: boolean }) {
  const [active, setActive] = useState(expanded);
  const opener = useRef<HTMLButtonElement>(null);
  const title = `Review notes for ${world.worstCase.longNonLatinName}`;
  const close = () => {
    setActive(false);
  };
  return (
    <main>
      {!active && <h1>{title}</h1>}
      <Button
        size="page-action"
        ref={opener}
        onClick={() => {
          setActive(true);
        }}
      >
        Full screen
      </Button>
      <FullScreenView
        title={title}
        active={active}
        onDismiss={close}
        finalFocus={() => opener.current}
        closeAction={
          <DialogClose
            render={
              <IconButton
                icon={X}
                size="page-action"
                label="Exit full screen"
              />
            }
          >
            <Icon icon={X} />
          </DialogClose>
        }
      >
        <Textarea
          aria-label="Review draft"
          defaultValue="The plan limits need one more check."
        />
      </FullScreenView>
    </main>
  );
}

export const Embedded: Story = { render: () => <WorkingDraft /> };
export const Expanded: Story = { render: () => <WorkingDraft expanded /> };
