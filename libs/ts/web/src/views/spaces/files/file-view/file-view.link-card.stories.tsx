import { flushSync } from "react-dom";
import { Button } from "@lorebay/ui/button";
import { useRef, useState } from "react";
import {
  useFileSession,
  type FileSession,
} from "../../../../sample/space-file-session";
import { storyLinkHref } from "../../../../sample/story-pin-records";
import {
  FileOperations,
  useFileOperations,
  type FileActionResult,
} from "./file-view-activity";
import type { FileActionSubject } from "./file-view";
import type { FileCopy } from "./file-record";
import type { ComponentProps } from "react";
import { sampleNavigation, sharedFrame } from "../../../../sample/frame";
import { world } from "@lorebay/ui/story-data";
import { LinkCardView } from "../link-card/link-card-view";
import { expect, within } from "storybook/test";
import {
  crewAddress,
  linkRecord,
  stagedLinkRecord,
} from "../../../../sample/space-files";
import { trackClipboardRefusal } from "../../../../sample/story-clipboard";
import type { Meta, StoryObj } from "@storybook/react-vite";
import { FileViewStory } from "../../../../sample/file-view-story";
function LinkFileStory({
  state,
  phone,
  fileSession,
  fileState,
}: Pick<ComponentProps<typeof FileViewStory>, "state" | "phone"> & {
  fileSession?: FileSession;
  fileState?: FileCopy["state"];
}) {
  const link = stagedLinkRecord(state);
  return (
    <FileViewStory
      state={state}
      phone={phone}
      fileSession={fileSession}
      records={[
        {
          id: link.id,
          href: link.recordHref,
          title: link.title,
          filename: link.title,
          kind: link.kind,
          task: link.task,
          versions: [
            {
              number: link.version,
              basis: link.version,
              date: link.date,
              size: "",
              author: link.author,
              state: fileState,
            },
          ],
        },
      ]}
      recordLink={link}
    />
  );
}
const meta = {
  title: "Spaces/Files/Link card",
  component: LinkFileStory,
  parameters: { layout: "fullscreen" },
  args: { state: "default" },
} satisfies Meta<typeof LinkFileStory>;
export default meta;
type Story = StoryObj<typeof meta>;
function story(state: string, phone = false): Story {
  return {
    args: { state, phone },
    globals: phone
      ? { viewport: { value: "phone", isRotated: false } }
      : undefined,
  };
}
export const LinkCard: Story = {
  ...story("link-card"),
  name: "Saved copy",
  tags: ["rtl"],
};
export const LinkCardPhone: Story = {
  ...story("link-card", true),
  name: "Saved copy on a phone",
};
export const LinkReported: Story = {
  ...story("link-reported"),
  name: "Reported by others",
};
export const LinkReportedPhone: Story = {
  ...story("link-reported", true),
  name: "Reported by others on a phone",
};
export const LinkPins: Story = {
  ...story("link-card"),
  name: "Pin a link card",
};
export const LinkPinsPhone: Story = {
  ...story("link-card", true),
  name: "Pin a link card on a phone",
};

const clipboard = trackClipboardRefusal();
const recorded = linkRecord(false);

export const RecordedLinkCopyRefused: Story = {
  ...story("link-card"),
  name: "Recorded link copy refused",
  beforeEach: clipboard.beforeEach,
  play: async ({ canvas, canvasElement, userEvent }) => {
    const page = within(canvasElement.ownerDocument.body);
    await userEvent.click(
      canvas.getByRole("button", { name: "More link actions" }),
    );
    await userEvent.click(await page.findByText("Copy link"));
    const manual = await page.findByLabelText("Recorded link to copy by hand");
    await expect(manual).toHaveTextContent(recorded.href);
    await expect(clipboard.writes).toEqual([recorded.href]);
    await expect(manual.ownerDocument.getSelection()?.toString()).toBe(
      recorded.href,
    );
  },
};

export const LongCopy: Story = {
  ...story("link-long"),
  name: "Long saved copy and title",
  tags: ["rtl"],
  play: async ({ canvas, userEvent }) => {
    const showAll = await canvas.findByRole("button", { name: "Show all" });
    await expect(showAll).toHaveAttribute("aria-expanded", "false");
    await userEvent.click(showAll);
    await expect(
      canvas.getByRole("button", { name: "Show less" }),
    ).toHaveAttribute("aria-expanded", "true");
  },
};
export const LongCopyPhone: Story = {
  ...LongCopy,
  ...story("link-long", true),
  name: "Long saved copy and title on a phone",
};
export const LongCopyReported: Story = {
  ...story("link-long-reported"),
  name: "Long saved copy with access reports",
};
export const LongCopyReportedPhone: Story = {
  ...story("link-long-reported", true),
  name: "Long saved copy with access reports on a phone",
};
export const DetailsOpen: Story = {
  ...story("link-card"),
  name: "See details open",
  play: async ({ canvas, userEvent }) => {
    await userEvent.click(
      await canvas.findByRole("button", { name: "See details" }),
    );
    await expect(canvas.getByText("Status checked")).toBeVisible();
  },
};
export const DetailsOpenPhone: Story = {
  ...DetailsOpen,
  ...story("link-card", true),
  name: "See details open on a phone",
};
export const SummaryOnly: Story = {
  ...story("link-summary"),
  name: "Summary only",
};
export const SummaryOnlyPhone: Story = {
  ...story("link-summary", true),
  name: "Summary only on a phone",
};
export const DeclinedLink: Story = {
  args: { state: "link-summary", fileState: "declined" },
  name: "Linked document from declined work",
  play: async ({ canvas }) => {
    await expect(
      canvas.getByText("Work declined", { exact: true }),
    ).toBeVisible();
  },
};
export const CanceledLinkPhone: Story = {
  ...story("link-summary", true),
  args: { state: "link-summary", phone: true, fileState: "canceled" },
  name: "Linked document from canceled work on a phone",
  play: async ({ canvas, userEvent }) => {
    await expect(
      canvas.getByText("Work canceled", { exact: true }),
    ).toBeVisible();
    await userEvent.click(canvas.getByRole("button", { name: "See details" }));
    await expect(
      canvas.getByRole("heading", { name: "Details" }),
    ).toBeVisible();
    await expect(
      canvas.getByText("Work canceled", { exact: true }),
    ).toBeVisible();
  },
};
export const ReportedByReader: Story = {
  ...story("link-reported-reader"),
  name: "Reported by the reader",
  play: async ({ canvas }) => {
    await expect(
      canvas.getByText("and you can’t open this", { exact: false }),
    ).toHaveTextContent("Priya Nair, Dana Brooks, and you can’t open this");
  },
};
export const ReportedByReaderPhone: Story = {
  ...ReportedByReader,
  ...story("link-reported-reader", true),
  name: "Reported by the reader on a phone",
};
export const NothingRecorded: Story = {
  ...story("link-empty"),
  name: "Nothing recorded",
  play: async ({ canvas }) => {
    await expect(canvas.getByText("Nothing else was recorded.")).toBeVisible();
    await expect(
      canvas.queryByRole("button", { name: "See details" }),
    ).not.toBeInTheDocument();
  },
};
export const NothingRecordedPhone: Story = {
  ...NothingRecorded,
  ...story("link-empty", true),
  name: "Nothing recorded on a phone",
};

export const ReportAndWithdraw: Story = {
  ...story("link-card"),
  name: "Report and withdraw access on the same recorded link",
  play: async ({ canvas, userEvent }) => {
    const report = canvas.getByRole("button", { name: "I can’t open this" });
    await userEvent.click(report);
    const withdraw = await canvas.findByRole("button", {
      name: "I can open it now",
    });
    await expect(withdraw).toBeEnabled();
    await expect(canvas.getByRole("link", { name: /^Open\b/ })).toHaveAttribute(
      "href",
      recorded.href,
    );
    await userEvent.click(withdraw);
    await expect(
      await canvas.findByRole("button", { name: "I can’t open this" }),
    ).toBeEnabled();
  },
};

export const StandaloneLink: Story = {
  name: "Recorded link on its own",
  render: () => (
    <LinkCardView
      record={recorded}
      navigation={sampleNavigation(sharedFrame)}
      namespace="rowanfield"
      namespaceId={world.org.id}
      spaceId="crew"
      spaceSlug="crew"
      phone={false}
      viewerId={world.me.personal}
      onReport={() => ({ kind: "refused" })}
      onRetry={() => undefined}
    />
  ),
};

export const LinkReportReadOnly: Story = {
  ...story("read-only"),
  name: "Link reporting in a read-only space",
  play: async ({ canvas }) => {
    await expect(canvas.getByRole("link", { name: /^Open\b/ })).toHaveAttribute(
      "href",
      recorded.href,
    );
    await expect(
      canvas.queryByRole("button", { name: "I can’t open this" }),
    ).not.toBeInTheDocument();
  },
};

function HeldLinkReport() {
  const operations = useFileOperations();
  const [version, setVersion] = useState(recorded.version);
  const [reports, setReports] = useState<ReadonlySet<number>>(new Set());
  const [deliveries, setDeliveries] = useState<
    readonly { reported: boolean; subject: FileActionSubject }[]
  >([]);
  const complete = useRef<() => void>(undefined);
  const nextVersion = recorded.version + 1;
  return (
    <FileOperations.Provider value={operations}>
      <Button
        onClick={() => {
          setVersion(recorded.version);
        }}
      >
        Open the original link version
      </Button>
      <Button
        onClick={() => {
          setVersion(nextVersion);
        }}
      >
        Open the newer link version
      </Button>
      <Button
        onClick={() => {
          complete.current?.();
        }}
      >
        Settle the accepted report
      </Button>
      <output aria-label="Report deliveries">{deliveries.length}</output>
      {deliveries.map(({ reported, subject }, index) => (
        <output key={index} aria-label="Delivered report subject">
          {subject.namespace}/{subject.spaceId}/{subject.recordId} · v
          {subject.version} · {reported ? "report" : "withdraw"}
        </output>
      ))}
      <LinkCardView
        record={{
          ...recorded,
          version,
          reporters: reports.has(version)
            ? [{ id: world.me.personal, name: sharedFrame.viewer.name }]
            : [],
        }}
        navigation={sampleNavigation(sharedFrame, undefined, true)}
        namespace="rowanfield"
        namespaceId={world.org.id}
        spaceId="crew"
        spaceSlug="crew"
        phone={false}
        viewerId={world.me.personal}
        mayReport
        onRetry={() => undefined}
        onReport={(reported, subject) => {
          setDeliveries((prior) => [...prior, { reported, subject }]);
          setVersion(nextVersion);
          return new Promise<FileActionResult>((resolve) => {
            complete.current = () => {
              if (
                subject.recordId !== recorded.id ||
                subject.version !== recorded.version
              ) {
                resolve({ kind: "refused" });
                return;
              }
              setReports((current) => {
                const next = new Set(current);
                if (reported) next.add(subject.version);
                else next.delete(subject.version);
                return next;
              });
              resolve(undefined);
            };
          });
        }}
      />
    </FileOperations.Provider>
  );
}

export const AcceptedReportSurvivesVersionChange: Story = {
  name: "Keep one accepted link report as its version changes",
  render: () => <HeldLinkReport />,
  play: async ({ canvas, userEvent }) => {
    const report = () =>
      canvas.getByRole("button", { name: "I can’t open this" });
    const original = report();
    flushSync(() => {
      original.click();
      original.click();
    });
    await expect(canvas.getByLabelText("Report deliveries")).toHaveTextContent(
      /^1$/,
    );
    await expect(
      canvas.getByLabelText("Delivered report subject"),
    ).toHaveTextContent(
      `rowanfield/crew/${recorded.id} · v${String(recorded.version)} · report`,
    );
    await expect(report()).not.toHaveAttribute("aria-disabled", "true");
    await userEvent.click(
      canvas.getByRole("button", { name: "Open the original link version" }),
    );
    await expect(report()).toHaveAttribute("aria-disabled", "true");
    await userEvent.click(
      canvas.getByRole("button", { name: "Open the newer link version" }),
    );
    await userEvent.click(
      canvas.getByRole("button", { name: "Settle the accepted report" }),
    );
    await expect(report()).not.toHaveAttribute("aria-disabled", "true");
    await userEvent.click(
      canvas.getByRole("button", { name: "Open the original link version" }),
    );
    await expect(
      await canvas.findByRole("button", { name: "I can open it now" }),
    ).toBeEnabled();
    await expect(canvas.getByLabelText("Report deliveries")).toHaveTextContent(
      /^1$/,
    );
  },
};

function ConcurrentLinkReport() {
  const session = useFileSession();
  const address = storyLinkHref(crewAddress, recorded.id);
  return (
    <LinkFileStory
      state="link-card"
      fileSession={{
        ...session,
        updateLinks: (update) =>
          session.updateLinks((current) => {
            const authoritative = {
              ...current,
              [address]: { ...recorded, version: recorded.version + 1 },
            };
            const next = update(authoritative);
            return next === authoritative ? current : next;
          }),
      }}
    />
  );
}

export const RefusedStaleReport: Story = {
  name: "Refuse a report after its recorded version changes",
  render: () => <ConcurrentLinkReport />,
  play: async ({ canvas, userEvent }) => {
    await userEvent.click(
      canvas.getByRole("button", { name: "I can’t open this" }),
    );
    await expect(
      await canvas.findByText("The change was refused."),
    ).toBeVisible();
    await expect(
      canvas.queryByRole("button", { name: "I can open it now" }),
    ).not.toBeInTheDocument();
  },
};
