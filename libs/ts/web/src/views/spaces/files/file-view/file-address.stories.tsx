import { useState } from "react";
import {
  SpaceStoryDestination,
  useSpaceStorySession,
} from "../../../../sample/space-story-route";
import { FrameWebBase } from "../../../../shell/app-frame";
import type { RouteId } from "../../../../routes";
import { expect, within } from "storybook/test";
import { routePath } from "../../../../routes";
import type { Meta, StoryObj } from "@storybook/react-vite";
import { sampleFileAddress } from "../../../../sample/file-address";
import { FileViewStory } from "../../../../sample/file-view-story";
import { requiredFixture } from "../../../../sample/required-fixture";
import { fileFixtures, fileHref } from "../../../../sample/space-files";
import { listTaskFixtures } from "../../../../sample/space-tasks";
import { world } from "@lorebay/ui/story-data";

const meta = {
  title: "Spaces/Files/File view/Addresses and permissions",
  component: FileViewStory,
  parameters: { layout: "fullscreen" },
  args: { state: "default" },
} satisfies Meta<typeof FileViewStory>;
export default meta;
type Story = StoryObj<typeof meta>;

function story(state: string, name: string, phone = false): Story {
  return {
    name: name + (phone ? " on a phone" : ""),
    args: { state, phone },
    globals: phone
      ? { viewport: { value: "phone", isRotated: false } }
      : undefined,
  };
}

const faqAddress = fileHref("crew-faq.md", "T-19");
function addressed(name: string, suffix: string, phone = false): Story {
  const value = story("default", name, phone);
  return { ...value, args: { ...value.args, recordHref: faqAddress + suffix } };
}
export const CopiedComparison = addressed(
  "Copied comparison address",
  "?compare=1..2",
);
export const CopiedComparisonPhone = addressed(
  "Copied comparison address",
  "?compare=1..2",
  true,
);
export const MissingVersion: Story = {
  ...addressed("Missing version address", "?v=99"),
  name: "Missing version address",
  play: async ({ canvas }) => {
    await expect(
      canvas.getByRole("heading", {
        name: "This doesn’t exist or you don’t have access",
      }),
    ).toBeVisible();
    await expect(
      canvas.queryByRole("button", { name: "More file actions" }),
    ).not.toBeInTheDocument();
  },
};
export const MissingVersionPhone = addressed(
  "Missing version address",
  "?v=99",
  true,
);
const activeAttempt = {
  records: listTaskFixtures("default", {
    name: world.me.name,
    role: "Owner",
    writable: true,
  })
    .filter(({ key }) => key === "T-19")
    .map((item) => ({
      ...item,
      group: "working" as const,
      status: "working" as const,
      version: 3,
      mayReview: false,
      mayAccept: false,
    })),
  results: {},
  onVerdict: () => false,
  onTested: () => {},
};
const activeRecord = fileFixtures("default").filter(
  ({ href }) => href === faqAddress,
);
function onActiveAttempt(phone: boolean): Story {
  const value = addressed("Older file during an active attempt", "?v=1", phone);
  return {
    ...value,
    args: { ...value.args, records: activeRecord, taskReview: activeAttempt },
  };
}
export const ActiveAttempt = onActiveAttempt(false);
export const ActiveAttemptPhone = onActiveAttempt(true);

function readOnlyWithComments(phone: boolean): Story {
  const value = story("read-only", "Read-only with comments", phone);
  const records = fileFixtures("read-only").map((record) =>
    record.href === faqAddress
      ? {
          ...record,
          comments: [
            {
              id: "review-note",
              author: { id: "priya", name: "Priya Nair" },
              age: "yesterday",
              dateTime: "2026-11-24T12:00:00Z",
              text: "Support approved this copy yesterday.",
            },
          ],
        }
      : record,
  );
  return { ...value, args: { ...value.args, records } };
}
export const ReadOnlyWithComments = readOnlyWithComments(false);
export const ReadOnlyWithCommentsPhone = readOnlyWithComments(true);

export const WrongFileScope: Story = {
  name: "File address in the wrong space",
  args: {
    state: "default",
    recordHref: routePath("file", {
      namespace: world.org.slug,
      space: "ops",
      path: "T-19/crew-faq.md",
    }),
  },
  play: MissingVersion.play,
};

export const ReadOnlyAction: Story = {
  ...story("read-only", "File mutation in a read-only space"),
  name: "File mutation in a read-only space",
  play: async ({ canvas, userEvent }) => {
    await expect(canvas.getByText("This space is read-only.")).toBeVisible();
    await userEvent.click(
      canvas.getByRole("button", { name: "More file actions" }),
    );
    await expect(
      canvas.queryByText(/^Restore v|^Delete v/),
    ).not.toBeInTheDocument();
  },
};

export const RepeatedVersion: Story = {
  ...addressed("File address with a repeated version", "?v=1&v=1"),
  name: "File address with a repeated version",
  play: MissingVersion.play,
};

const overlappingBase = fileHref("preview", "T-19");
const previewTitle = "Crew launch preview";
const previewAddress = sampleFileAddress(
  requiredFixture(
    world.files.find(({ id }) => id === "crew-launch-preview"),
    previewTitle,
  ),
);
const previewTask = routePath("task", {
  namespace: world.org.slug,
  space: "crew",
  key: "T-29",
});

function MountedFileAddress({ routes }: { routes: readonly RouteId[] }) {
  const session = useSpaceStorySession();
  const [href, setHref] = useState(previewAddress);
  return (
    <FrameWebBase.Provider value={overlappingBase}>
      <SpaceStoryDestination
        href={href}
        session={session}
        phone={false}
        restrictedTo={routes}
        navigate={setHref}
        onBack={() => {
          setHref(previewAddress);
        }}
      />
    </FrameWebBase.Provider>
  );
}

export const FileOnlyRoute: Story = {
  name: "File-only navigation with task and goal withheld",
  render: () => <MountedFileAddress routes={["file"]} />,
  play: async ({ canvas }) => {
    const file = await canvas.findByRole("article", { name: previewTitle });
    await expect(file).toBeVisible();
    const details = within(file);
    await expect(details.getByText("Task", { exact: true })).toBeVisible();
    await expect(
      details.getByText("Crew launch", { exact: true }),
    ).toBeVisible();
    await expect(
      details.queryByRole("link", { name: previewTitle }),
    ).not.toBeInTheDocument();
    await expect(
      details.queryByRole("link", { name: "Crew launch" }),
    ).not.toBeInTheDocument();
  },
};

export const FileTaskAtOverlappingMount: Story = {
  name: "Open the file’s task at an overlapping mount",
  render: () => <MountedFileAddress routes={["file", "task", "goal"]} />,
  play: async ({ canvas, userEvent }) => {
    const file = await canvas.findByRole("article", { name: previewTitle });
    const details = within(file);
    await expect(
      details.getByRole("link", { name: "Crew launch" }),
    ).toBeVisible();
    const link = details.getByRole("link", {
      name: previewTitle,
    });
    await expect(link).toHaveAttribute("href", overlappingBase + previewTask);
    await userEvent.click(link);
    await expect(
      await canvas.findByRole("heading", { name: previewTitle }),
    ).toBeVisible();
    await expect(file).not.toBeInTheDocument();
  },
};
