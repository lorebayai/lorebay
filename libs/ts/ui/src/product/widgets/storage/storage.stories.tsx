import type { Meta, StoryObj } from "@storybook/react-vite";
import { useEffect, useState } from "react";
import { expect, fn, waitFor, within } from "storybook/test";
import type { WidgetFrameDesktopSize } from "../../../patterns/widget-frame";
import { SlotPlaceholder } from "../../../primitives/slot-placeholder";
import { PhoneStoryShell } from "../../story-data/phone-story-shell";
import { world } from "../../story-data/world";
import {
  storyStorageInOps,
  storyStorageInput,
  storyStorageNearLimit,
  storyStorageNoLimit,
  storyStoragePastLimit,
  storyStorageWorstCase,
} from "./storage.fixtures";
import { Storage, type StorageProps } from "./storage";
import styles from "./storage.stories.module.css";
import {
  TrimOlderVersionsDialog,
  type StorageTrimPreview,
  type StorageTrimStatus,
} from "./trim";

function WidgetStory({ wide, ...props }: StorageProps & { wide?: boolean }) {
  const [chosenSize, setChosenSize] = useState<WidgetFrameDesktopSize>();
  const size = chosenSize ?? props.size ?? "M";
  return (
    <div
      className={styles.story}
      data-size={size}
      data-wide={wide || undefined}
    >
      <Storage
        {...props}
        size={size}
        menu={{
          ...props.menu,
          layout: { onResize: setChosenSize, ...props.menu?.layout },
        }}
      />
    </div>
  );
}

const meta = {
  title: "Product/Widgets/Storage",
  component: Storage,
  args: {
    ...storyStorageInOps,
    menu: { onAddToHome: fn() },
  },
  render: (args) => <WidgetStory {...args} />,
} satisfies Meta<typeof Storage>;

export default meta;
type Story = StoryObj<StorageProps>;

export const Small: Story = { args: { size: "S" } };
export const Medium: Story = { args: { size: "M" } };
export const Large: Story = { args: { size: "L" } };

function PhoneStory(args: StorageProps) {
  return (
    <div className={styles.phone}>
      <PhoneStoryShell space="research">
        <WidgetStory {...args} />
      </PhoneStoryShell>
    </div>
  );
}

export const Phone: Story = {
  args: { size: "phone" },
  globals: { viewport: { value: "phone", isRotated: false } },
  render: PhoneStory,
};
export const PhoneNearLimit: Story = {
  ...Phone,
  args: { ...storyStorageNearLimit, size: "phone" },
};

const nothingStored = {
  usage: { ...world.storage, usedGb: 0 },
  breakdowns: [],
  projection: undefined,
};
export const NothingStored: Story = { args: { ...nothingStored, size: "S" } };
export const PhoneNothingStored: Story = {
  ...Phone,
  args: { ...nothingStored, size: "phone" },
};
export const NearLimit: Story = {
  args: { ...storyStorageNearLimit, size: "S" },
};
export const PastLimit: Story = {
  args: {
    ...storyStoragePastLimit,
    size: "M",
    onTrimOlderVersions: fn(),
  },
};
export const PhonePastLimit: Story = {
  ...Phone,
  args: {
    ...storyStoragePastLimit,
    size: "phone",
    onTrimOlderVersions: fn(),
  },
};
export const WithFooter: Story = {
  args: { footer: <SlotPlaceholder name="storageFooter" layout="block" /> },
};
export const NoLimit: Story = {
  args: storyStorageNoLimit,
};
export const PhoneNoLimit: Story = {
  ...Phone,
  args: { ...storyStorageNoLimit, size: "phone" },
};
export const TrimOffered: Story = {
  args: { ...storyStorageNearLimit, onTrimOlderVersions: fn() },
};

const trimPreview: StorageTrimPreview = {
  gb: 1.4,
  versions: 84,
  newest: 37,
  protected: 3,
  more: false,
};

function TrimStory({
  args,
  plan,
  status,
  conflict,
}: {
  args: StorageProps;
  plan?: StorageTrimPreview;
  status?: StorageTrimStatus;
  conflict?: boolean;
}) {
  const [open, setOpen] = useState(Boolean(plan) || conflict === true);
  const usage =
    args.usage && status
      ? { ...args.usage, usedGb: args.usage.usedGb - status.freedGb }
      : args.usage;
  const widget: StorageProps = {
    ...args,
    usage: usage ?? world.storage,
    trimStatus: status,
    onTrimOlderVersions: () => {
      setOpen(true);
    },
  };
  return (
    <>
      {args.size === "phone" ? (
        <PhoneStory {...widget} />
      ) : (
        <WidgetStory {...widget} />
      )}
      {open && (
        <TrimOlderVersionsDialog
          phone={args.size === "phone" ? true : undefined}
          preview={plan ?? trimPreview}
          error={conflict ? "running" : undefined}
          onClose={() => {
            setOpen(false);
          }}
          onConfirm={() => {
            setOpen(false);
          }}
        />
      )}
    </>
  );
}

export const TrimPreview: Story = {
  render: (args: StorageProps) => <TrimStory args={args} plan={trimPreview} />,
  async play({ canvasElement }: { canvasElement: HTMLElement }) {
    const dialog = within(
      await within(canvasElement.ownerDocument.body).findByRole("alertdialog"),
    );
    const confirm = dialog.getByRole("button", { name: "Delete 84" });
    await expect(confirm).toHaveAttribute("aria-disabled", "true");
  },
};

export const TrimPreviewPhone: Story = {
  ...TrimPreview,
  args: { size: "phone" },
  globals: Phone.globals,
};

export const TrimMore: Story = {
  render: (args: StorageProps) => (
    <TrimStory args={args} plan={{ ...trimPreview, more: true }} />
  ),
};

export const TrimNothing: Story = {
  render: (args: StorageProps) => (
    <TrimStory args={args} plan={{ ...trimPreview, gb: 0, versions: 0 }} />
  ),
  async play({ canvasElement }: { canvasElement: HTMLElement }) {
    const dialog = within(
      await within(canvasElement.ownerDocument.body).findByRole("alertdialog"),
    );
    await waitFor(() =>
      expect(dialog.getByRole("button", { name: "Close" })).toBeVisible(),
    );
  },
};

export const TrimRunning: Story = {
  render: (args: StorageProps) => (
    <TrimStory
      args={args}
      status={{ state: "running", freedGb: 0.6, deleted: 36, kept: 0 }}
    />
  ),
};

export const TrimFinished: Story = {
  render: (args: StorageProps) => (
    <TrimStory
      args={args}
      status={{ state: "done", freedGb: 1.3, deleted: 83, kept: 1 }}
    />
  ),
};

export const TrimStopped: Story = {
  render: (args: StorageProps) => (
    <TrimStory
      args={args}
      status={{ state: "stopped", freedGb: 0.9, deleted: 57, kept: 0 }}
    />
  ),
};

export const TrimConflict: Story = {
  render: (args: StorageProps) => <TrimStory args={args} conflict />,
};
export const WorstCase: Story = {
  args: { ...storyStorageWorstCase, size: "M" },
  render: (args: StorageProps) => <WidgetStory {...args} wide />,
};

export const Loading: Story = {
  args: { size: "S", usage: undefined, state: { kind: "loading" } },
};

function Retry(args: StorageProps) {
  const [attempt, setAttempt] = useState<"failed" | "retrying" | "ready">(
    "failed",
  );
  useEffect(() => {
    if (attempt !== "retrying") return;
    const timer = window.setTimeout(() => {
      setAttempt("ready");
    }, 700);
    return () => {
      window.clearTimeout(timer);
    };
  }, [attempt]);

  return (
    <WidgetStory
      {...args}
      {...(attempt === "ready"
        ? { state: { kind: "ready" }, usage: args.usage ?? world.storage }
        : {
            usage: undefined,
            state: {
              kind: "failed",
              retrying: attempt === "retrying",
              onRetry: () => {
                setAttempt("retrying");
              },
            },
          })}
    />
  );
}

export const FailedThenRetry: Story = {
  args: { size: "S" },
  render: Retry,
};
export const Stale: Story = {
  args: { size: "S", state: { kind: "stale", age: "2 h" } },
};

function SavedScope(args: StorageProps) {
  const [spaceIds, setSpaceIds] = useState(["research"]);
  return (
    <WidgetStory
      {...args}
      scopeIds={spaceIds}
      scope={spaceIds.map((id) => ({
        id,
        label: "Customer research",
        onClear: () => {
          setSpaceIds([]);
        },
      }))}
    />
  );
}

export const Scoped: Story = {
  args: {
    ...storyStorageInput,
    breakdowns: storyStorageInput.breakdowns.filter(
      ({ spaceIds }) => spaceIds.length > 0,
    ),
    size: "M",
    spaceId: undefined,
    headingLevel: 2,
  },
  render: SavedScope,
};
