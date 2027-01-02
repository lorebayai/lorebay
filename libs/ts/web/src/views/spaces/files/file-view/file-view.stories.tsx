import { flushSync } from "react-dom";
import { Button } from "@lorebay/ui/button";
import { useRef, useState } from "react";
import { sampleNavigation, sharedFrame } from "../../../../sample/frame";
import { world } from "@lorebay/ui/story-data";
import { fileFixtures } from "../../../../sample/space-files";
import type { FileAction } from "./file-record";
import { requiredFixture } from "../../../../sample/required-fixture";
import { useFileSession } from "../../../../sample/space-file-session";
import {
  FileView,
  type FileActionSubject,
  type FileViewProps,
} from "./file-view";
import {
  FileOperations,
  useFileOperations,
  type FileActionResult,
} from "./file-view-activity";
import { expect, waitFor, within } from "storybook/test";
import { KnowledgeEntryStory } from "../../../../sample/knowledge-entry-story";
import { fileHref } from "../../../../sample/space-files";
import { trackClipboardRefusal } from "../../../../sample/story-clipboard";
import { FrameWebBase } from "../../../../shell/app-frame";
import type { Meta, StoryObj } from "@storybook/react-vite";
import { FileViewStory } from "../../../../sample/file-view-story";
import {
  faultedFile,
  faultedPreview,
  plainMarkdownFile,
  plainMarkdownPreview,
  plainMarkdownSource,
} from "../../../../sample/plain-file-preview";

const meta = {
  title: "Spaces/Files/File view/File record",
  component: FileViewStory,
  parameters: { layout: "fullscreen" },
  args: { state: "default" },
} satisfies Meta<typeof FileViewStory>;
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
export const Default: Story = {
  ...story("default"),
  name: "File view",
  tags: ["rtl"],
};
export const DefaultPhone: Story = {
  ...story("default", true),
  name: "Crew FAQ on a phone",
  tags: ["rtl"],
};
export const Hidden: Story = {
  ...story("hidden"),
  name: "Hidden text in a file",
};
export const HiddenPhone: Story = {
  ...story("hidden", true),
  name: "Hidden text in a file on a phone",
};
export const NotScanned: Story = {
  ...story("not-scanned"),
  name: "Not Scanned",
};
export const NotScannedPhone: Story = {
  ...story("not-scanned", true),
  name: "Not Scanned Phone",
};
export const Preparing: Story = { ...story("preparing"), name: "Preparing" };
export const PreparingPhone: Story = {
  ...story("preparing", true),
  name: "Preparing on a phone",
};
export const NoPreview: Story = {
  ...story("no-preview"),
  name: "No preview",
  tags: ["rtl"],
};
export const NoPreviewPhone: Story = {
  ...story("no-preview", true),
  name: "No preview on a phone",
};
export const NoPreviewMinimum: Story = {
  ...story("no-preview-minimum"),
  name: "No preview with only storage facts",
};
export const NoPreviewMinimumPhone: Story = {
  ...story("no-preview-minimum", true),
  name: "No preview with only storage facts on a phone",
};
export const NoPreviewFull: Story = {
  ...story("no-preview-full"),
  name: "No preview with a long filename and version history",
};
export const NoPreviewFullPhone: Story = {
  ...story("no-preview-full", true),
  name: "No preview with a long filename and version history on a phone",
};
export const PreviewsOff: Story = {
  ...story("previews-off"),
  name: "Previews off on this server",
};
export const WorkDeclined: Story = {
  ...story("declined"),
  name: "Work declined",
};
export const WorkDeclinedPhone: Story = {
  ...story("declined", true),
  name: "Work declined on a phone",
};
export const OlderVersion: Story = {
  ...story("older-version"),
  name: "Older file version",
};
export const OlderVersionPhone: Story = {
  ...story("older-version", true),
  name: "Older file version on a phone",
};
export const Compare: Story = {
  ...story("compare"),
  name: "Compare two versions",
  tags: ["rtl"],
  play: async ({ canvas, userEvent }) => {
    await expect(canvas.getByText("Support for your crew")).toBeVisible();
    const source = canvas.getByRole("button", { name: "Source" });
    await userEvent.click(source);
    await expect(
      canvas.getByRole("region", { name: "From version" }),
    ).toBeVisible();
    await expect(
      canvas.getByRole("region", { name: "To version" }),
    ).toBeVisible();
    await userEvent.click(source);
    await expect(canvas.getByText("Support for your crew")).toBeVisible();
  },
};
export const CompareCsv: Story = {
  ...story("compare-csv"),
  name: "Compare CSV versions",
  play: async ({ canvas }) => {
    const preview = canvas.getByRole("region", { name: "File preview" });
    await expect(preview).toHaveTextContent(/- .*Troubleshooting,.*phone/u);
    await expect(preview).toHaveTextContent(/\+ .*Troubleshooting,.*email/u);
    await expect(preview).not.toHaveTextContent("[U+000D]");
    await expect(within(preview).getByRole("deletion")).toHaveTextContent(
      /^removed: phone$/u,
    );
    await expect(within(preview).getByRole("insertion")).toHaveTextContent(
      /^added: email$/u,
    );
  },
};
export const CompareHidden: Story = {
  ...story("compare-hidden"),
  name: "Markdown comparison with hidden text",
  play: async ({ canvas }) => {
    await expect(
      canvas.queryByRole("button", { name: "Source" }),
    ).not.toBeInTheDocument();
    await expect(
      canvas.getByRole("region", { name: "File preview" }),
    ).toHaveTextContent("center[U+200B] reach");
  },
};
export const CompareLarge: Story = {
  ...story("compare-large"),
  name: "Comparison exceeds the limit",
};
export const CompareDeleted: Story = {
  ...story("compare-deleted"),
  name: "Comparison with a deleted version",
};
async function openFileSection(
  article: HTMLElement,
  section: "Versions" | "Details",
  userEvent: Parameters<NonNullable<Story["play"]>>[0]["userEvent"],
) {
  const file = within(article);
  const page = within(article.ownerDocument.body);
  const trigger =
    section === "Versions"
      ? file.queryByRole("button", { name: /^Versions [0-9]+$/u })
      : null;
  if (trigger) await userEvent.click(trigger);
  else {
    await userEvent.click(
      file.getByRole("button", { name: "More file actions" }),
    );
    await userEvent.click(await page.findByText(section, { exact: true }));
  }
  return page.findByRole("dialog", { name: section });
}

export const RestoredVersionListPhone: Story = {
  ...story("restored-list", true),
  name: "Version history on a phone",
  play: async ({ canvas, canvasElement, userEvent }) => {
    const versions = await openFileSection(
      canvas.getByRole("article"),
      "Versions",
      userEvent,
    );
    await expect(
      within(versions).queryByRole("button", {
        name: /^(?:Use this version again|Delete|More actions for file)/u,
      }),
    ).not.toBeInTheDocument();
    await openPhoneRestore(canvas.getByRole("article"), versions, userEvent);
    const dialog = within(canvasElement.ownerDocument.body).getByRole(
      "alertdialog",
      { name: "Use this version again?" },
    );
    await userEvent.click(
      within(dialog).getByRole("button", { name: "Cancel" }),
    );
    await waitFor(() =>
      expect(
        canvas.getByRole("button", { name: "More file actions" }),
      ).toHaveFocus(),
    );
  },
};

async function openPhoneRestore(
  article: HTMLElement,
  versions: HTMLElement,
  userEvent: Parameters<NonNullable<Story["play"]>>[0]["userEvent"],
) {
  const file = within(article);
  const page = within(article.ownerDocument.body);
  const rows = within(versions);
  const name = /^Version 1\b/u;
  await userEvent.click(
    rows.queryByRole("link", { name }) ?? rows.getByRole("button", { name }),
  );
  await waitFor(() => expect(versions).not.toBeInTheDocument());
  await userEvent.click(
    file.getByRole("button", { name: "More file actions" }),
  );
  await userEvent.click(
    await page.findByText("Use this version again", { exact: true }),
  );
}

export const RestoreWithDeletedLatest: Story = {
  ...story("restore-deleted-latest"),
  name: "Restore the newest live copy after the latest version was deleted",
  play: async ({ canvas, canvasElement, userEvent }) => {
    const versions = await openFileSection(
      canvas.getByRole("article"),
      "Versions",
      userEvent,
    );
    await expect(
      within(versions).getByRole("button", { name: /^Version 2\b/u }),
    ).toHaveTextContent("Now");
    await userEvent.click(
      within(versions).getByRole("button", { name: /^Compare$/u }),
    );
    const comparison = await canvas.findByRole("complementary", {
      name: "Versions",
    });
    await userEvent.click(
      within(comparison).getByRole("button", { name: /^Version 2\b/u }),
    );
    await waitFor(() => expect(comparison).not.toBeInTheDocument());
    const reopened = await openFileSection(
      canvas.getByRole("article"),
      "Versions",
      userEvent,
    );
    await userEvent.click(
      within(reopened).getByRole("button", {
        name: "Use this version again, version 2",
      }),
    );
    const dialog = within(canvasElement.ownerDocument.body).getByRole(
      "alertdialog",
      { name: "Use this version again?" },
    );
    await userEvent.click(
      within(dialog).getByRole("button", { name: "Use this version again" }),
    );
    await expect(
      await openFileSection(canvas.getByRole("article"), "Details", userEvent),
    ).toHaveTextContent(/Restored by .+ from version 2/u);
  },
};
export const RefusedRestore: Story = {
  ...story("restore-refused"),
  name: "Restore refused by a storage limit",
  play: async ({ args, canvas, canvasElement, userEvent }) => {
    const versions = await openFileSection(
      canvas.getByRole("article"),
      "Versions",
      userEvent,
    );
    if (args.phone) {
      await openPhoneRestore(canvas.getByRole("article"), versions, userEvent);
    } else {
      await userEvent.click(
        within(versions).getByRole("button", {
          name: "Use this version again, version 1",
        }),
      );
    }
    const dialog = await within(canvasElement.ownerDocument.body).findByRole(
      "alertdialog",
      { name: "Use this version again?" },
    );
    await userEvent.click(
      within(dialog).getByRole("button", { name: "Use this version again" }),
    );
    const consequence = await within(dialog).findByText(
      "Free up space or request a higher limit.",
    );
    await waitFor(() => expect(consequence).toBeVisible());
    await expect(dialog).toHaveTextContent(/isn’t enough storage/u);
    await expect(dialog).toHaveTextContent("2 GB");
  },
};
export const ComparePhone: Story = {
  ...story("compare", true),
  name: "Compare two versions · phone",
  play: Compare.play,
};
export const ComparePicture: Story = {
  ...story("compare-picture"),
  name: "Compare pictures",
  tags: ["rtl"],
  play: async ({ canvas }) => {
    await expect(
      canvas.getByRole("slider", { name: "Compare pictures" }),
    ).toHaveValue("50");
  },
};
export const ComparePicturePhone: Story = {
  ...story("compare-picture", true),
  name: "Compare pictures on a phone",
};
export const Attached: Story = {
  ...story("attached"),
  name: "A file people attached",
};
export const AttachedPhone: Story = {
  ...story("attached", true),
  name: "Attached Phone",
};
export const DeleteVersion: Story = {
  ...story("delete-version"),
  name: "Delete a file version",
};
export const DeleteVersionEmpty: Story = {
  ...story("delete-version-empty"),
  name: "Delete a file version with no references",
};
export const DeleteVersionFull: Story = {
  ...story("delete-version-full"),
  name: "Delete a file version with check, result, and pin",
};
export const DeleteVersionPhone: Story = {
  ...story("delete-version", true),
  name: "Delete a file version on a phone",
};
export const DeleteVersionHeld: Story = {
  ...story("delete-version-held"),
  name: "Delete a file version in a held read-only space",
};
export const DeleteVersionArchivedOwner: Story = {
  ...story("delete-version-archived-owner"),
  name: "Delete a file version in an archived space as Owner",
};
export const DeleteVersionArchivedAdmin: Story = {
  ...story("delete-version-archived-admin"),
  name: "Archived space hides Delete from Admin",
};
export const DeleteVersionContributor: Story = {
  ...story("delete-version-contributor"),
  name: "Contributor sees no Delete control",
};
export const DeletedVersionGone: Story = {
  ...story("deleted-version-gone"),
  name: "Deleted file version gone page",
};
export const DeletedVersionGonePhone: Story = {
  ...story("deleted-version-gone", true),
  name: "Deleted file version gone page on a phone",
};
export const RemoveAttachment: Story = {
  ...story("remove-attachment"),
  name: "Remove Attachment",
};
export const RemoveAttachmentPhone: Story = {
  ...story("remove-attachment", true),
  name: "Remove an attachment on a phone",
};
export const PhoneView: Story = { ...story("phone"), name: "Crew FAQ" };
export const PhoneViewPhone: Story = {
  ...story("phone", true),
  name: "Phone, a file on a phone",
};
export const Loading: Story = { ...story("loading"), name: "Loading" };
export const LoadingPhone: Story = {
  ...story("loading", true),
  name: "Loading on a phone",
};
export const NotFound: Story = { ...story("not-found"), name: "Not found" };
export const NotFoundPhone: Story = {
  ...story("not-found", true),
  name: "Not found on a phone",
};
export const NoAccess: Story = { ...story("no-access"), name: "No access" };
export const NoAccessPhone: Story = {
  ...story("no-access", true),
  name: "No access on a phone",
};
export const Offline: Story = { ...story("offline"), name: "Offline" };
export const OfflinePhone: Story = {
  ...story("offline", true),
  name: "Offline on a phone",
};
export const ReadOnly: Story = {
  ...story("read-only"),
  name: "Read-only space",
};
export const ReadOnlyPhone: Story = {
  ...story("read-only", true),
  name: "Read-only space on a phone",
};
export const WorstCase: Story = { ...story("worst-case"), name: "Worst case" };
export const WorstCasePhone: Story = {
  ...story("worst-case", true),
  name: "Worst case on a phone",
};
export const Pins: Story = {
  ...story("older-version"),
  name: "Pin a physical file version",
};
export const PinsPhone: Story = {
  ...story("older-version", true),
  name: "Pin a physical file version on a phone",
};

export const ProposalFile: Story = {
  name: "A file in an open proposal",
  render: () => <KnowledgeEntryStory state="proposal-file-pin" />,
  play: openProposalFile,
};
export const ProposalFilePhone: Story = {
  ...ProposalFile,
  name: "A file in an open proposal on a phone",
  render: () => <KnowledgeEntryStory state="proposal-file-pin" phone />,
  globals: { viewport: { value: "phone", isRotated: false } },
};

async function openProposalFile({
  canvas,
  userEvent,
}: Parameters<NonNullable<Story["play"]>>[0]) {
  const attachment = await canvas.findByText("partner-terms.pdf");
  await userEvent.click(attachment);
  await expect(
    await canvas.findByRole("button", { name: "More file actions" }),
  ).toBeVisible();
  await expect(
    canvas.getByText("No preview for this kind of file."),
  ).toBeVisible();
  await expect(canvas.queryByText(/\(\.pdf,\s*\)/u)).not.toBeInTheDocument();
}

const copy = trackClipboardRefusal();
const comparisonBase = "/preview/team";
const faq = fileHref("crew-faq.md", "T-19");

export const ComparisonCopyRefused: Story = {
  ...story("compare"),
  name: "Comparison link copy refused",
  beforeEach: copy.beforeEach,
  render: (args) => (
    <FrameWebBase.Provider value={comparisonBase}>
      <FileViewStory {...args} />
    </FrameWebBase.Provider>
  ),
  play: async ({ canvas, canvasElement, userEvent }) => {
    await userEvent.click(
      canvas.getByRole("button", { name: "More file actions" }),
    );
    const page = within(canvasElement.ownerDocument.body);
    await userEvent.click(await page.findByText("Copy link"));
    const selected = await page.findByLabelText("File link to copy by hand");
    const expected = new URL(
      comparisonBase + faq + "?compare=1..2",
      selected.ownerDocument.location.origin,
    ).href;
    await expect(selected).toHaveTextContent(expected);
    await expect(copy.writes).toEqual([expected]);
    await expect(selected.ownerDocument.getSelection()?.toString()).toBe(
      expected,
    );
  },
};

export const RestoreTheOlderCopy: Story = {
  ...story("older-version"),
  name: "Restore the selected older file version",
  play: async ({ canvas, canvasElement, userEvent }) => {
    const page = within(canvasElement.ownerDocument.body);
    await userEvent.click(
      canvas.getByRole("button", { name: "More file actions" }),
    );
    await userEvent.click(
      await page.findByText("Use this version again", { exact: true }),
    );
    await userEvent.click(
      await page.findByRole("button", { name: "Use this version again" }),
    );
    await expect(await canvas.findByText("Restored v1 as v3")).toBeVisible();
    await expect(
      await openFileSection(
        canvas.getByRole("article", { name: "Crew FAQ" }),
        "Details",
        userEvent,
      ),
    ).toHaveTextContent(/Restored by .+ from version 1/u);
  },
};

const sampleFiles = fileFixtures("default");
const opening = requiredFixture(
  sampleFiles.find(({ href }) => href === faq),
  "Crew FAQ",
);
const other = requiredFixture(
  sampleFiles.find(({ id }) => id !== opening.id),
  "another Crew file",
);
const olderAddress = { record: opening.id, version: 1 };

function FileActionLifetime({
  changeOnAccept = false,
}: {
  changeOnAccept?: boolean;
}) {
  const session = useFileSession();
  const operations = useFileOperations();
  const [address, setAddress] =
    useState<FileViewProps["address"]>(olderAddress);
  const [dialog, setDialog] = useState<FileViewProps["dialog"]>();
  const [deliveries, setDeliveries] = useState<
    readonly {
      subject: FileActionSubject;
      action: FileAction;
      href: string;
      reason: string;
    }[]
  >([]);
  const complete = useRef<() => void>(undefined);
  const [settled, setSettled] = useState(false);
  return (
    <FileOperations.Provider value={operations}>
      <Button
        onClick={() => {
          setAddress({
            record: other.id,
            version: other.versions[0]?.number ?? 1,
          });
        }}
      >
        Review another file
      </Button>
      <Button
        onClick={() => {
          setAddress(olderAddress);
        }}
      >
        Return to the older copy
      </Button>
      <Button
        onClick={() => {
          setAddress({ record: opening.id, version: 2 });
        }}
      >
        Open the newer version
      </Button>
      <Button
        onClick={() => {
          setAddress({ record: opening.id, version: 3 });
        }}
      >
        Open the restored version
      </Button>
      {deliveries.length > 0 && !settled && (
        <Button
          onClick={() => {
            complete.current?.();
          }}
        >
          Settle the accepted restore
        </Button>
      )}
      <output aria-label="File action deliveries">{deliveries.length}</output>
      {deliveries.map(({ subject, action, href, reason }, index) => (
        <output key={index} aria-label="Delivered file subject">
          {subject.namespace}/{subject.spaceId}/{subject.recordId} · v
          {subject.version} · {action.kind}
          {"version" in action && ` v${String(action.version)}`} · {href} ·{" "}
          {reason || "no reason"}
        </output>
      ))}
      <FileView
        navigation={sampleNavigation(sharedFrame, undefined, true)}
        namespace="rowanfield"
        spaceId="crew"
        spaceSlug="crew"
        phone={false}
        address={address}
        files={sampleFiles.map((file) => session.records[file.href] ?? file)}
        namespaceId={world.org.id}
        viewer={sharedFrame.viewer.name}
        viewerId={world.me.personal}
        permissions={{ restore: true }}
        dialog={dialog}
        onAddress={setAddress}
        onDialog={setDialog}
        onRetry={() => undefined}
        onBack={() => undefined}
        onReportLink={() => ({ kind: "refused" })}
        onAction={(file, action, reason, subject) => {
          setDeliveries((prior) => [
            ...prior,
            { subject, action, href: file.href, reason },
          ]);
          if (action.kind !== "restore") return { kind: "refused" };
          if (changeOnAccept)
            setAddress({
              record: other.id,
              version: other.versions[0]?.number ?? 1,
            });
          return new Promise<FileActionResult>((resolve) => {
            complete.current = () => {
              const changed = session.changeFile(file, (current) => {
                const earlier = current.versions.find(
                  ({ number, deleted }) =>
                    number === subject.version && !deleted,
                );
                if (current.id !== subject.recordId || !earlier) return;
                const number =
                  Math.max(...current.versions.map((copy) => copy.number)) + 1;
                return {
                  versions: [
                    {
                      ...earlier,
                      number,
                      restoredFrom: subject.version,
                      author: { name: sharedFrame.viewer.name },
                      verdict: undefined,
                      result: undefined,
                      checkIds: undefined,
                      verified: undefined,
                    },
                    ...current.versions,
                  ],
                };
              });
              setSettled(true);
              resolve(changed ? undefined : { kind: "refused" });
            };
          });
        }}
      />
    </FileOperations.Provider>
  );
}

type FilePlay = Parameters<NonNullable<Story["play"]>>[0];

async function offerRestore({ canvas, canvasElement, userEvent }: FilePlay) {
  const page = within(canvasElement.ownerDocument.body);
  await userEvent.click(
    canvas.getByRole("button", { name: "More file actions" }),
  );
  await userEvent.click(
    await page.findByText("Use this version again", { exact: true }),
  );
  return page.findByRole("button", { name: "Use this version again" });
}

export const AcceptedRestoreSurvivesRecordChange: Story = {
  name: "Keep one accepted restore when the reader opens another file",
  render: () => <FileActionLifetime changeOnAccept />,
  play: async (context) => {
    const { canvas, userEvent } = context;
    const restore = await offerRestore(context);
    flushSync(() => {
      restore.click();
      restore.click();
    });
    await expect(
      await canvas.findByRole("article", { name: other.title }),
    ).toBeVisible();
    await expect(
      canvas.getByLabelText("File action deliveries"),
    ).toHaveTextContent(/^1$/);
    await expect(
      canvas.getByLabelText("Delivered file subject"),
    ).toHaveTextContent(
      `rowanfield/crew/${opening.id} · v1 · restore v1 · ${faq} · no reason`,
    );
    await userEvent.click(
      canvas.getByRole("button", { name: "Settle the accepted restore" }),
    );
    await expect(
      canvas.getByRole("article", { name: other.title }),
    ).toBeVisible();
    await expect(
      canvas.getByRole("article", { name: other.title }),
    ).not.toHaveTextContent(/Restored by .+ from version 1/u);
    await userEvent.click(
      canvas.getByRole("button", { name: "Open the restored version" }),
    );
    const original = await canvas.findByRole("article", {
      name: opening.title,
    });
    await expect(
      await openFileSection(original, "Details", userEvent),
    ).toHaveTextContent(/Restored by .+ from version 1/u);
    await expect(
      canvas.getByLabelText("File action deliveries"),
    ).toHaveTextContent(/^1$/);
  },
};

export const RetiredRestoreOffer: Story = {
  name: "Retire a restore offer when the selected version changes",
  render: () => <FileActionLifetime />,
  play: async (context) => {
    const { canvas, canvasElement } = context;
    const next = canvas.getByRole("button", { name: "Open the newer version" });
    const back = canvas.getByRole("button", {
      name: "Return to the older copy",
    });
    const restore = await offerRestore(context);
    flushSync(() => {
      next.click();
    });
    flushSync(() => {
      restore.click();
    });
    flushSync(() => {
      back.click();
    });
    const page = within(canvasElement.ownerDocument.body);
    await expect(
      page.queryByRole("button", { name: "Use this version again" }),
    ).not.toBeInTheDocument();
    await expect(
      canvas.getByLabelText("File action deliveries"),
    ).toHaveTextContent(/^0$/);
  },
};

function ConcurrentFileRestore() {
  const session = useFileSession();
  return (
    <FileViewStory
      state="older-version"
      fileSession={{
        ...session,
        changeFile: (file, change) =>
          session.changeFile(file, (current) =>
            change({
              ...current,
              versions: current.versions.map((copy) =>
                copy.number === 1
                  ? {
                      ...copy,
                      deleted: {
                        by: "Elena Ortiz",
                        date: "Nov 25",
                        reason: "Superseded",
                      },
                    }
                  : copy,
              ),
            }),
          ),
      }}
    />
  );
}

export const RefusedStaleRestore: Story = {
  name: "Refuse a restore when its source version was deleted",
  render: () => <ConcurrentFileRestore />,
  play: async (context) => {
    const { canvasElement, userEvent } = context;
    await userEvent.click(await offerRestore(context));
    const page = within(canvasElement.ownerDocument.body);
    await waitFor(async () => {
      const dialog = within(
        page.getByRole("alertdialog", { name: "Use this version again?" }),
      );
      await expect(dialog.getByText("The change was refused.")).toBeVisible();
    });
    await expect(page.queryByText("Restored v1 as v3")).not.toBeInTheDocument();
  },
};

const heldClipboard = trackClipboardRefusal();
let releaseClipboard: (() => Promise<undefined>) | undefined;

export const HeldCopyAfterFileChange: Story = {
  name: "Withhold late copy fallback after the reader changes file",
  render: () => <FileActionLifetime />,
  beforeEach() {
    const restore = heldClipboard.beforeEach();
    const write = navigator.clipboard.writeText.bind(navigator.clipboard);
    const held = Promise.withResolvers<undefined>();
    releaseClipboard = () => {
      held.resolve(undefined);
      return held.promise;
    };
    navigator.clipboard.writeText = async (value) => {
      const refusal = write(value).catch((error: unknown) => error);
      await held.promise;
      throw await refusal;
    };
    return () => {
      releaseClipboard = undefined;
      held.resolve(undefined);
      restore();
    };
  },
  play: async ({ canvas, canvasElement, userEvent }) => {
    const page = within(canvasElement.ownerDocument.body);
    await userEvent.click(
      canvas.getByRole("button", { name: "More file actions" }),
    );
    await userEvent.click(await page.findByText("Copy link"));
    const expected = new URL(
      faq + "?v=1",
      canvasElement.ownerDocument.location.origin,
    ).href;
    await expect(heldClipboard.writes).toEqual([expected]);
    await userEvent.click(
      canvas.getByRole("button", { name: "Review another file" }),
    );
    await expect(
      await canvas.findByRole("article", { name: other.title }),
    ).toBeVisible();
    await releaseClipboard?.();
    await new Promise<void>((resolve) => {
      canvasElement.ownerDocument.defaultView?.requestAnimationFrame(() => {
        resolve();
      });
    });
    await expect(
      canvas.queryByLabelText("File link to copy by hand"),
    ).not.toBeInTheDocument();
    await userEvent.click(
      canvas.getByRole("button", { name: "Return to the older copy" }),
    );
    await expect(
      canvas.queryByLabelText("File link to copy by hand"),
    ).not.toBeInTheDocument();
    await expect(heldClipboard.writes).toEqual([expected]);
  },
};

export const VersionsPanel: Story = {
  ...story("default"),
  name: "Versions panel",
  play: async ({ canvas, userEvent, canvasElement }) => {
    const article = canvas.getByRole("article");
    const trigger = canvas.getByRole("button", { name: /^Versions [0-9]+$/u });
    const panel = await openFileSection(article, "Versions", userEvent);
    await expect(within(panel).getByText("Now")).toBeVisible();
    await userEvent.keyboard("{Escape}");
    await waitFor(() =>
      expect(
        within(canvasElement.ownerDocument.body).queryByRole("dialog"),
      ).not.toBeInTheDocument(),
    );
    await waitFor(() => expect(trigger).toHaveFocus());
  },
};
export const DetailsPanel: Story = {
  ...story("restored-list"),
  name: "Details panel",
  play: async ({ canvas, userEvent }) => {
    const panel = await openFileSection(
      canvas.getByRole("article"),
      "Details",
      userEvent,
    );
    await expect(panel).toHaveTextContent(/Restored by .+ from version 1/u);
  },
};
export const OneVersionOnly: Story = {
  ...story("one-version"),
  name: "One version",
};
export const LongName: Story = {
  ...story("long-name"),
  name: "Long file name",
};

export const RenderedMarkdown: Story = {
  name: "Rendered Markdown",
  args: {
    records: [plainMarkdownFile],
    plainPreview: plainMarkdownPreview,
    plainPreviewActions: { source: () => Promise.resolve(plainMarkdownSource) },
  },
  tags: ["rtl"],
  play: async ({ canvas, userEvent }) => {
    const source = canvas.getByRole("button", { name: "Source" });
    await userEvent.click(source);
    await expect(source).toHaveAttribute("aria-pressed", "true");
    await expect(canvas.getByText(/<!--/u)).toBeVisible();
    await expect(
      canvas.queryByRole("button", { name: /Show hidden text/u }),
    ).toBeNull();
  },
};

export const RenderedMarkdownPhone: Story = {
  ...RenderedMarkdown,
  name: "Rendered Markdown on a phone",
  args: { ...RenderedMarkdown.args, phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const PreviewLoadFailure: Story = {
  name: "Preview load failure",
  args: { records: [faultedFile], plainPreview: faultedPreview },
};

export const PreviewLoadFailurePhone: Story = {
  ...PreviewLoadFailure,
  name: "Preview load failure on a phone",
  args: { ...PreviewLoadFailure.args, phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

const emptyPreviewFacts = {
  width: null,
  height: null,
  pages: null,
  slide_hashes: null,
  duration_ms: null,
  rows: null,
  columns: null,
  sheets: null,
  entries: null,
  frame_interval_ms: null,
  plays_from_source: null,
};

const overLimitPreview = {
  kind: "document" as const,
  preview: {
    version_id: "00000000-0000-0000-0000-000000000001",
    state: "failed" as const,
    reason: "over_limit",
    detail: null,
    renditions: [],
    facts: emptyPreviewFacts,
    changed_slides: null,
  },
  overLimit: { size: 40_100_000, limit: 40_000_000 },
  fault: false,
};

export const OverLimitPreview: Story = {
  name: "Over-limit preview sheet",
  args: {
    records: [
      {
        ...faultedFile,
        versions: faultedFile.versions.map((copy) => ({
          ...copy,
          size: "38.2 MB",
        })),
      },
    ],
    plainPreview: overLimitPreview,
  },
};
