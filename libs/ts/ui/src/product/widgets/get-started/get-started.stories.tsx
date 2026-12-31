import type { Meta, StoryObj } from "@storybook/react-vite";
import { ListChecks, Pin } from "lucide-react";
import { useState } from "react";
import { fn } from "storybook/test";
import { WidgetFrame } from "../../../patterns/widget-frame";
import { CardGrid, CardGridItem } from "../../../patterns/widget-grid";
import { SlotPlaceholder } from "../../../primitives/slot-placeholder";
import { PhoneStoryShell } from "../../story-data/phone-story-shell";
import { GetStartedCopyExample } from "./get-started-copy.example";
import { useGetStartedVisibility } from "./get-started-visibility";
import {
  storyGetStartedGallery,
  storyGetStartedHome,
  storyGetStartedWorstCase,
} from "./get-started.fixtures";
import styles from "./get-started.stories.module.css";
import {
  GetStarted,
  isGetStartedHidden,
  type GetStartedProps,
} from "./get-started";

function GetStartedStory({
  size = "M",
  worst,
  ...args
}: GetStartedProps & { worst?: boolean }) {
  return (
    <div
      className={styles.story}
      data-size={size}
      data-worst={worst || undefined}
    >
      <GetStartedCopyExample {...args} size={size} />
    </div>
  );
}

const meta = {
  title: "Product/Widgets/GetStarted",
  component: GetStarted,
  args: {
    ...storyGetStartedHome,
    onConnect: fn(),
    menu: { remove: { label: "Remove from Home", onRemove: fn() } },
  },
  render: (args) => <GetStartedStory {...args} />,
} satisfies Meta<typeof GetStarted>;

export default meta;
type Story = StoryObj<typeof meta>;

export const Small: Story = { args: { size: "S" } };
export const Medium: Story = { args: { size: "M" } };
export const Large: Story = { args: { size: "L" } };

export const Phone: Story = {
  args: { size: "phone", menu: undefined },
  globals: { viewport: { value: "phone", isRotated: false } },
  render: (args) => (
    <div className={styles.phone}>
      <PhoneStoryShell>
        <GetStartedStory {...args} />
      </PhoneStoryShell>
    </div>
  ),
};

const setupCardLine = <SlotPlaceholder name="setupCardLine" />;
export const WithSetupCardLine: Story = { args: { setupCardLine } };
export const PhoneWithSetupCardLine: Story = {
  ...Phone,
  args: { ...Phone.args, setupCardLine },
};

export const NoSponsoredAgent: Story = {
  args: { size: "S", step: "optional" },
};
export const OptionalWithSetupCardLine: Story = {
  args: { ...NoSponsoredAgent.args, setupCardLine },
};

export const ConnectYourTool: Story = {
  args: { size: "M", step: "connect" },
};

export const Hidden: Story = {
  args: { size: "S" },
  render: (args) => (
    <div className={styles.story} data-size={args.size}>
      <GetStarted {...args} step="complete" />
      <GetStarted {...args} viewer />
      <p className={styles.hidden}>
        Once both required steps are done, Get started leaves Home. A Viewer
        never sees it.
      </p>
    </div>
  ),
};

export const WorstCase: Story = {
  args: { ...storyGetStartedWorstCase, size: "M" },
  render: (args) => <GetStartedStory {...args} worst />,
};

export const Loading: Story = {
  args: { size: "S", state: { kind: "loading" } },
};

function Retry(args: GetStartedProps) {
  const [ready, setReady] = useState(false);
  return (
    <GetStartedStory
      {...args}
      state={
        ready
          ? { kind: "ready" }
          : {
              kind: "failed",
              onRetry: () => {
                setReady(true);
              },
            }
      }
    />
  );
}

export const FailedThenRetry: Story = { args: { size: "S" }, render: Retry };

export const GalleryPreview: Story = { args: storyGetStartedGallery };

function HomeBoard(args: GetStartedProps) {
  const visibility = useGetStartedVisibility({
    eligible: !isGetStartedHidden(args),
  });
  const showSetup = !isGetStartedHidden({
    ...args,
    hidden: visibility.hidden,
  });
  return (
    <>
      <CardGrid count={showSetup ? 2 : 1}>
        {showSetup && (
          <CardGridItem>
            <GetStartedCopyExample
              {...args}
              title="Get started"
              icon={ListChecks}
              size="S"
              visibility={visibility}
            />
          </CardGridItem>
        )}
        <CardGridItem>
          <WidgetFrame title="Pinned" icon={Pin} size="M">
            Refund policy
          </WidgetFrame>
        </CardGridItem>
      </CardGrid>
      {visibility.feedback}
    </>
  );
}

export const BoardControls: Story = { render: HomeBoard };
