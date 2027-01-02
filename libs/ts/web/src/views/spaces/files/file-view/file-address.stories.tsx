import { Button } from "@lorebay/ui/button";
import { useState } from "react";
import {
  SpaceStoryDestination,
  useSpaceStorySession,
} from "../../../../sample/space-story-route";
import { FrameWebBase } from "../../../../shell/app-frame";
import type { RouteId } from "../../../../routes";
import { expect, waitFor, within } from "storybook/test";
import { routePath } from "../../../../routes";
import type { Meta, StoryObj } from "@storybook/react-vite";
import { sampleFileAddress } from "../../../../sample/file-address";
import { FileViewStory } from "../../../../sample/file-view-story";
import { requiredFixture } from "../../../../sample/required-fixture";
import {
  fileFixtures,
  fileHref,
  readOnlyFileRecordsWithComments,
} from "../../../../sample/space-files";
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
        name: "We can't open this page",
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
  const records = readOnlyFileRecordsWithComments(faqAddress);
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
  play: async ({ canvas, canvasElement, userEvent }) => {
    await expect(canvas.getByText("This space is read-only.")).toBeVisible();
    await userEvent.click(
      canvas.getByRole("button", { name: "More file actions" }),
    );
    const page = within(canvasElement.ownerDocument.body);
    await expect(await page.findByText("Copy link")).toBeVisible();
    await expect(
      page.queryByText(/^Use this version again/u),
    ).not.toBeInTheDocument();
    await expect(page.getByText(/^Delete version 2…$/u)).toBeVisible();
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

async function openDisclosure(
  scope: {
    queryByRole: (
      role: string,
      options?: { name?: RegExp; expanded?: boolean },
    ) => HTMLElement | null;
  },
  name: RegExp,
  userEvent: Parameters<NonNullable<Story["play"]>>[0]["userEvent"],
) {
  const trigger = scope.queryByRole("button", { name, expanded: false });
  if (trigger) await userEvent.click(trigger);
}

async function openDetails(
  article: HTMLElement,
  userEvent: Parameters<NonNullable<Story["play"]>>[0]["userEvent"],
) {
  const file = within(article);
  const fold = file.queryByRole("button", { name: "Details", expanded: false });
  if (fold) {
    await userEvent.click(fold);
    return file;
  }
  const page = within(article.ownerDocument.body);
  await userEvent.click(
    file.getByRole("button", { name: "More file actions" }),
  );
  await userEvent.click(await page.findByText("Details", { exact: true }));
  return within(await page.findByRole("dialog", { name: "Details" }));
}

export const FileOnlyRoute: Story = {
  name: "File-only navigation with task and goal withheld",
  render: () => <MountedFileAddress routes={["file"]} />,
  play: async ({ canvas, userEvent }) => {
    const file = await canvas.findByRole("article", {
      name: "crew-launch-preview.key",
    });
    await expect(file).toBeVisible();
    const details = within(file);
    await openDisclosure(details, /^See details\b/u, userEvent);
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
    const file = await canvas.findByRole("article", {
      name: "crew-launch-preview.key",
    });
    const details = within(file);
    await openDisclosure(details, /^See details\b/u, userEvent);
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

const faqVersions = [
  ["Version 1", "?v=1"],
  ["Repeated version", "?v=1&v=2"],
  ["Conflicting selections", "?v=1&compare=1..2"],
  ["Malformed comparison", "?compare=bad"],
  ["Missing version", "?v=99"],
] as const;
const catalogueOrigin = routePath("files", {
  namespace: world.org.slug,
  space: "crew",
});
const unavailableFile = "We can't open this page";
const missingFile = routePath("file", {
  namespace: world.org.slug,
  space: "crew",
  path: "T-19/missing.md",
});

function CatalogueAddress({
  withTask = false,
  versions = false,
}: {
  withTask?: boolean;
  versions?: boolean;
}) {
  const session = useSpaceStorySession();
  const [href, setHref] = useState(faqAddress);
  const [returns, setReturns] = useState(0);
  const [task, setTask] = useState(withTask);
  const routes: RouteId[] = task ? ["file", "task"] : ["file"];
  if (versions) routes.push("files");
  return (
    <FrameWebBase.Provider value={overlappingBase}>
      {withTask && (
        <Button
          onClick={() => {
            setTask(false);
          }}
        >
          Withhold the task
        </Button>
      )}
      {versions && (
        <div>
          <output aria-label="Catalogue origin returns">{returns}</output>
          {faqVersions.map(([label, query]) => (
            <Button
              key={label}
              onClick={() => {
                setHref(faqAddress + query);
              }}
            >
              {label}
            </Button>
          ))}
          <Button
            onClick={() => {
              setHref(missingFile);
            }}
          >
            Unknown file
          </Button>
        </div>
      )}
      <SpaceStoryDestination
        href={href}
        session={session}
        phone={false}
        restrictedTo={routes}
        navigate={setHref}
        onBack={() => {
          setReturns((count) => count + 1);
          setHref(versions ? catalogueOrigin : faqAddress);
        }}
      />
    </FrameWebBase.Provider>
  );
}

async function shownVersion(
  article: HTMLElement,
  userEvent: Parameters<NonNullable<Story["play"]>>[0]["userEvent"],
) {
  const file = within(article);
  const button = file.queryByRole("button", { name: /^Versions [0-9]+$/u });
  if (button && !button.hasAttribute("aria-expanded"))
    await userEvent.click(button);
  else await openDisclosure(file, /^Versions\b/u, userEvent);
  const inline = file.queryByRole("region", { name: "Versions" });
  const versions =
    inline ??
    (await within(article.ownerDocument.body).findByRole("region", {
      name: "Versions",
    }));
  return within(versions).getByRole("button", { current: true });
}

export const CatalogueFileOnly: Story = {
  name: "The Crew FAQ remains readable with only File admitted",
  render: () => <CatalogueAddress />,
  async play({ canvas, userEvent }) {
    const file = await canvas.findByRole("article", { name: "Crew FAQ" });
    await expect(await shownVersion(file, userEvent)).toHaveTextContent(
      "Version 2 ·",
    );
    await expect(
      within(file).queryByRole("link", { name: "Crew FAQ and emails" }),
    ).not.toBeInTheDocument();
    await expect(
      within(file).queryByRole("link", { name: "Crew launch" }),
    ).not.toBeInTheDocument();
    await expect(
      canvas.queryByRole("heading", { name: /^Files$/u }),
    ).not.toBeInTheDocument();
  },
};

export const CatalogueTaskRetires: Story = {
  name: "The Crew FAQ keeps its file while its Task link retires",
  render: () => <CatalogueAddress withTask />,
  async play({ canvas, userEvent }) {
    const article = await canvas.findByRole("article", { name: "Crew FAQ" });
    const details = await openDetails(article, userEvent);
    const task = details.getByRole("link", { name: "Crew FAQ and emails" });
    await expect(task).toHaveAttribute(
      "href",
      overlappingBase +
        routePath("task", {
          namespace: world.org.slug,
          space: "crew",
          key: "T-19",
        }),
    );
    let native = false;
    task.ownerDocument.addEventListener(
      "click",
      (event) => {
        native = !event.defaultPrevented;
        event.preventDefault();
      },
      { once: true },
    );
    task.dispatchEvent(
      new MouseEvent("click", {
        bubbles: true,
        cancelable: true,
        ctrlKey: true,
      }),
    );
    await expect(native).toBe(true);
    await userEvent.click(
      canvas.getByRole("button", { name: "Withhold the task" }),
    );
    const current = await canvas.findByRole("article", { name: "Crew FAQ" });
    await expect(await shownVersion(current, userEvent)).toHaveTextContent(
      "Version 2 ·",
    );
    await expect(
      within(current).queryByRole("link", { name: "Crew FAQ and emails" }),
    ).not.toBeInTheDocument();
  },
};

export const CataloguePhysicalVersions: Story = {
  name: "Crew catalogue file addresses bind a physical version",
  render: () => <CatalogueAddress versions />,
  async play({ canvas, userEvent }) {
    await userEvent.click(canvas.getByRole("button", { name: /^Version 1$/u }));
    const historical = await canvas.findByRole("article", { name: "Crew FAQ" });
    await expect(await shownVersion(historical, userEvent)).toHaveTextContent(
      "Version 1 ·",
    );
    const returns = canvas.getByLabelText("Catalogue origin returns");
    await userEvent.click(
      canvas.getByRole("button", { name: "Close the panel" }),
    );
    await waitFor(async () => {
      await expect(
        canvas.queryByRole("article", { name: "Crew FAQ" }),
      ).not.toBeInTheDocument();
    });
    await expect(returns).toHaveTextContent(/^0$/u);
    await userEvent.click(
      canvas.getByRole("button", { name: "Conflicting selections" }),
    );
    await expect(
      await canvas.findByRole("combobox", { name: "To version" }),
    ).toHaveTextContent("Version 2");
    await userEvent.click(
      canvas.getByRole("button", { name: "Malformed comparison" }),
    );
    await expect(
      await canvas.findByRole("article", { name: "Crew FAQ" }),
    ).toBeVisible();
    await expect(
      canvas.queryByRole("combobox", { name: "To version" }),
    ).not.toBeInTheDocument();
    for (const label of ["Repeated version", "Missing version"]) {
      await userEvent.click(canvas.getByRole("button", { name: label }));
      await expect(await canvas.findByText(unavailableFile)).toBeVisible();
      await expect(
        canvas.queryByRole("article", { name: "Crew FAQ" }),
      ).not.toBeInTheDocument();
    }
    await userEvent.click(
      canvas.getByRole("button", { name: "Back to Spaces" }),
    );
    await expect(
      await canvas.findByRole("heading", { name: /^Files$/u }),
    ).toBeVisible();
    await expect(canvas.queryByText(unavailableFile)).not.toBeInTheDocument();
    await expect(returns).toHaveTextContent(/^1$/u);

    await userEvent.click(canvas.getByRole("button", { name: "Unknown file" }));
    await expect(await canvas.findByText(unavailableFile)).toBeVisible();
    await userEvent.click(
      canvas.getByRole("button", { name: "Close the panel" }),
    );
    await expect(
      await canvas.findByRole("heading", { name: /^Files$/u }),
    ).toBeVisible();
    await expect(canvas.queryByText(unavailableFile)).not.toBeInTheDocument();
    await expect(returns).toHaveTextContent(/^2$/u);
  },
};
