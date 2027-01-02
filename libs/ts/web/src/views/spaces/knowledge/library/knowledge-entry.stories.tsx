import { Button } from "@lorebay/ui/button";
import { Notice } from "@lorebay/ui/notice";
import { useTranslations } from "#translator";
import { world } from "@lorebay/ui/story-data";
import { cloneElement, useState } from "react";
import { expect, fireEvent, waitFor, within } from "storybook/test";
import type { Meta, StoryObj } from "@storybook/react-vite";
import { arrangeFrame, sampleNavigation } from "../../../../sample/frame";
import {
  knowledgeLinkSample,
  knowledgeSample,
  spaceKnowledgeRoot,
} from "../../../../sample/knowledge";
import { KnowledgeEntryStory } from "../../../../sample/knowledge-entry-story";
import { FrameWebBase } from "../../../../shell/app-frame";
import { ConfirmDialogPresence } from "../../../../shell/confirm-dialog-presence";
import {
  removeInterruption,
  removeTargetMatches,
  resolveKeptKnowledge,
  seedDraft,
  type KnowledgeDraftTarget,
  type RemoveTarget,
} from "../editor/entry-draft";
import {
  EntryConfirmation,
  EntryRemovalNotice,
  type EntryVersion,
} from "../editor/entry-workflow";
import { entriesIn } from "./model";
const meta = {
  title: "Spaces/Knowledge/Entry page/Entry record",
  component: KnowledgeEntryStory,
  parameters: { layout: "fullscreen" },
  args: { state: "default" },
} satisfies Meta<typeof KnowledgeEntryStory>;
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
export const Default: Story = { ...story("default"), name: "Entry page" };
export const DefaultPhone: Story = {
  ...story("default", true),
  name: "Entry page on a phone",
};
export const Rule: Story = {
  ...story("rule"),
  name: "Rule with a change waiting",
};
export const RulePhone: Story = {
  ...story("rule", true),
  name: "Rule with a change waiting on a phone",
};
export const Viewer: Story = { ...story("viewer"), name: "Viewer" };
export const ViewerPhone: Story = {
  ...story("viewer", true),
  name: "Viewer on a phone",
};
export const Remove: Story = { ...story("remove"), name: "Remove" };
export const RemovePhone: Story = {
  ...story("remove", true),
  name: "Remove on a phone",
};
export const History: Story = { ...story("history"), name: "Entry history" };
export const HistoryPhone: Story = {
  ...story("history", true),
  name: "Entry history on a phone",
};
export const HistoryEarlier: Story = {
  ...story("history-earlier"),
  name: "Entry history · earlier version",
};
export const HistoryEarlierPhone: Story = {
  ...story("history-earlier", true),
  name: "Entry history · earlier version on a phone",
};
export const RelayedApproval: Story = {
  ...story("relayed-approval"),
  name: "Relayed approval",
};
export const RelayedApprovalPhone: Story = {
  ...story("relayed-approval", true),
  name: "Relayed approval on a phone",
};
export const HistoryProvenance: Story = {
  ...story("history-provenance"),
  name: "Entry history · taken back and restored",
};
export const HistoryProvenancePhone: Story = {
  ...story("history-provenance", true),
  name: "Entry history · taken back and restored on a phone",
};
export const RestoredEntry: Story = {
  ...story("restored-entry"),
  name: "Restored entry",
};
export const RestoredEntryPhone: Story = {
  ...story("restored-entry", true),
  name: "Restored entry on a phone",
};
export const RemovedEntry: Story = {
  ...story("removed-entry"),
  name: "Removed entry",
};
export const RemovedEntryPhone: Story = {
  ...story("removed-entry", true),
  name: "Removed entry on a phone",
};
export const PhoneView: Story = { ...story("phone"), name: "Phone" };
export const PhoneViewPhone: Story = {
  ...story("phone", true),
  name: "Phone on a phone",
};
export const RuleViewer: Story = {
  ...story("rule-viewer"),
  name: "Rule change · Viewer",
};
export const RuleViewerPhone: Story = {
  ...story("rule-viewer", true),
  name: "Rule change · Viewer on a phone",
};
export const RuleOwn: Story = {
  ...story("rule-own"),
  name: "Own agent’s work",
};
export const RuleOwnPhone: Story = {
  ...story("rule-own", true),
  name: "Own agent’s work on a phone",
};
export const RuleSent: Story = {
  ...story("rule-sent"),
  name: "Rule change · Sender",
};
export const RuleSentPhone: Story = {
  ...story("rule-sent", true),
  name: "Rule change · Sender on a phone",
};
export const Provenance: Story = {
  ...story("provenance"),
  name: "Entry provenance",
};
export const ProvenancePhone: Story = {
  ...story("provenance", true),
  name: "Entry provenance on a phone",
};
export const Contents: Story = {
  ...story("contents"),
  name: "Contents and links",
};
export const ContentsPhone: Story = {
  ...story("contents", true),
  name: "Contents and links on a phone",
};
const linkSample = knowledgeLinkSample();

export const EntryLinkReferences: Story = {
  ...story("contents"),
  name: "Entry links by path, key, ID and last segment",
  args: {
    state: "contents",
    entryId: linkSample.entryId,
    linkedLibrary: {
      root: linkSample.root,
      space: linkSample.space,
      onChange: () => {},
    },
  },
  play: async ({ canvas }) => {
    for (const name of linkSample.labels) {
      await expect(canvas.getByRole("link", { name })).toHaveAttribute(
        "href",
        linkSample.targetHref,
      );
    }
    await expect(
      canvas.getByText(linkSample.ambiguousLabel, {
        selector: "s",
        exact: true,
      }),
    ).toBeVisible();
  },
};
export const Search: Story = { ...story("search"), name: "Folder search" };
export const SearchPhone: Story = {
  ...story("search", true),
  name: "Folder search on a phone",
};
export const SearchEmpty: Story = {
  ...story("search-empty"),
  name: "Folder search · no match",
};
export const SearchEmptyPhone: Story = {
  ...story("search-empty", true),
  name: "Folder search · no match on a phone",
};
export const RestoreTaken: Story = {
  ...story("restore-taken"),
  name: "Restore Taken",
};
export const RestoreTakenPhone: Story = {
  ...story("restore-taken", true),
  name: "Restore · path taken on a phone",
};
export const ReversingProposal: Story = {
  ...story("reversing-proposal"),
  name: "Relayed approval · later version",
};
export const ReversingProposalPhone: Story = {
  ...story("reversing-proposal", true),
  name: "Relayed approval · later version on a phone",
};
export const ContributorRestore: Story = {
  ...story("contributor-restore"),
  name: "Contributor · propose a restore",
};
export const ContributorRestorePhone: Story = {
  ...story("contributor-restore", true),
  name: "Contributor · propose a restore on a phone",
};
export const ContributorUpToDate: Story = {
  ...story("contributor-up-to-date"),
  name: "Contributor · mark up to date",
};
export const ContributorUpToDatePhone: Story = {
  ...story("contributor-up-to-date", true),
  name: "Contributor · mark up to date on a phone",
};
export const BrokenLinks: Story = {
  ...story("broken-links"),
  name: "Broken links",
};
export const BrokenLinksPhone: Story = {
  ...story("broken-links", true),
  name: "Broken links on a phone",
};
export const ReviewDate: Story = {
  ...story("review-date"),
  name: "Review date passed",
};
export const ReviewDatePhone: Story = {
  ...story("review-date", true),
  name: "Review date passed on a phone",
};
export const Attachment: Story = {
  ...story("attachment"),
  name: "Attached file",
};
export const AttachmentPhone: Story = {
  ...story("attachment", true),
  name: "Attached file on a phone",
};
export const Erase: Story = {
  ...story("erase"),
  name: "Erase an entry for good",
};
export const ErasePhone: Story = {
  ...story("erase", true),
  name: "Erase an entry for good on a phone",
};
export const ErasePreviewLoading: Story = {
  ...story("erase-preview-loading"),
  name: "Erase entry · checking effects",
};
export const ErasePreviewLoadingPhone: Story = {
  ...story("erase-preview-loading", true),
  name: "Erase entry · checking effects on a phone",
};
export const ErasePreviewLoaded: Story = {
  ...story("erase-preview-loaded"),
  name: "Erase entry · effects ready",
};
export const ErasePreviewLoadedPhone: Story = {
  ...story("erase-preview-loaded", true),
  name: "Erase entry · effects ready on a phone",
};
export const ErasePreviewChanged: Story = {
  ...story("erase-preview-changed"),
  name: "Erase entry · effects changed",
  async play({ canvasElement, userEvent }) {
    const page = within(canvasElement.ownerDocument.body);
    const dialog = within(
      await page.findByRole("alertdialog", { name: "Erase for good?" }),
    );
    const { root, initial } = knowledgeSample("reference");
    const entry = entriesIn(root).find(({ id }) => id === initial.entryId);
    if (!entry) throw new Error("Missing sample Knowledge entry.");
    const name = dialog.getByRole("textbox");
    await userEvent.type(name, entry.name);
    await userEvent.click(
      dialog.getByRole("button", { name: "Erase for good" }),
    );
    await expect(
      await dialog.findByText("This changed since you opened it."),
    ).toBeVisible();
    await expect(name).toHaveValue(entry.name);
  },
};
export const ErasePreviewChangedPhone: Story = {
  ...ErasePreviewChanged,
  ...story("erase-preview-changed", true),
  name: "Erase entry · effects changed on a phone",
};
export const EraseAdmin: Story = {
  ...story("erase-admin"),
  name: "Erase entry · Admin",
};
export const EraseAdminPhone: Story = {
  ...story("erase-admin", true),
  name: "Erase entry · Admin on a phone",
};
export const EraseHeld: Story = {
  ...story("erase-held"),
  name: "Erase entry · server hold",
};
export const EraseHeldPhone: Story = {
  ...story("erase-held", true),
  name: "Erase entry · server hold on a phone",
};
export const EraseVersion: Story = {
  ...story("erase-version"),
  name: "Erase a version",
  async play({ canvasElement }) {
    const page = within(canvasElement.ownerDocument.body);
    const dialog = within(
      await page.findByRole("alertdialog", { name: "Erase for good?" }),
    );
    await waitFor(() =>
      expect(
        dialog.getByText(/If this version is in force/u).checkVisibility({
          opacityProperty: true,
          visibilityProperty: true,
        }),
      ).toBe(true),
    );
  },
};
export const EraseVersionPhone: Story = {
  ...EraseVersion,
  ...story("erase-version", true),
  name: "Erase a version on a phone",
};
export const EraseProposal: Story = {
  ...story("erase-proposal"),
  name: "Erase Proposal",
};
export const EraseProposalPhone: Story = {
  ...story("erase-proposal", true),
  name: "Erase a decided proposal on a phone",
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
export const EraseArchived: Story = {
  ...story("erase-archived"),
  name: "Erase in an archived space",
};
export const EraseArchivedPhone: Story = {
  ...story("erase-archived", true),
  name: "Erase in an archived space on a phone",
};
export const Pins: Story = {
  ...story("contents"),
  name: "Pin a Knowledge entry",
};
export const PinsPhone: Story = {
  ...story("contents", true),
  name: "Pin a Knowledge entry on a phone",
};
export const ProposalFilePin: Story = {
  ...story("proposal-file-pin"),
  name: "A file in an open proposal",
};
export const ProposalFilePinPhone: Story = {
  ...story("proposal-file-pin", true),
  name: "A file in an open proposal on a phone",
};

function removeFixture() {
  const root = spaceKnowledgeRoot("crew");
  const [entry] = entriesIn(root);
  const space =
    world.spaces.find((item) => item.id === "crew") ?? world.spaces[0];
  if (!entry || !space) throw new Error("Missing sample Knowledge entry.");
  return { root, entry, space };
}
const {
  root: removeRoot,
  entry: removeEntry,
  space: removeSpace,
} = removeFixture();

function RemoveGuardStory({ phone }: { phone: boolean }) {
  const t = useTranslations();
  const draft = seedDraft(removeEntry, removeRoot.name);
  const [version, setVersion] = useState(1);
  const [target, setTarget] = useState<RemoveTarget>();
  const resolved: KnowledgeDraftTarget = {
    mode: "entry",
    path: removeEntry.canonicalPath ?? [],
    entry: removeEntry,
    version,
  };
  const open = removeTargetMatches(target, resolved, false, true);
  const warning =
    target && !open && removeInterruption(t, target, resolved, false, true);
  const confirmation =
    target && open ? (
      <EntryConfirmation
        namespace={world.org.slug}
        spaceId={removeSpace.id}
        spaceSlug={removeSpace.id}
        webBase="/preview/team"
        navigation={sampleNavigation(arrangeFrame, undefined, true)}
        dialog="remove"
        spaceName={removeSpace.name}
        name={removeEntry.name}
        base={draft}
        draft={draft}
        version={undefined}
        phone={phone}
        contributor={false}
        ruleLimit={{ used: 0, max: 0 }}
        recordId={target.entryId}
        revision={target.version}
        onClose={() => {
          setTarget(undefined);
        }}
        onConfirm={() => undefined}
      />
    ) : undefined;
  return (
    <FrameWebBase.Provider value="/preview/team">
      {!warning && (
        <div role="toolbar" aria-label="Simulate version change">
          <Button
            onClick={() => {
              setTarget({
                entryId: removeEntry.id,
                version,
                name: removeEntry.name,
              });
            }}
          >
            Open remove
          </Button>
          <Button
            onClick={() => {
              setVersion(2);
            }}
          >
            Publish newer version
          </Button>
        </div>
      )}
      <KnowledgeEntryStory
        state="default"
        entryId={removeEntry.id}
        phone={phone}
        entryNotice={warning && <EntryRemovalNotice message={warning} />}
      />
      <ConfirmDialogPresence
        selection={confirmation}
        presentation={phone ? "sheet" : "dialog"}
      >
        {(modal, presence) => cloneElement(modal, { presence })}
      </ConfirmDialogPresence>
    </FrameWebBase.Provider>
  );
}

const playRemoveClosed: Story["play"] = async ({
  canvas,
  canvasElement,
  userEvent,
}) => {
  const page = within(canvasElement.ownerDocument.body);
  await userEvent.click(canvas.getByRole("button", { name: "Open remove" }));
  await waitFor(async () => {
    await expect(
      page.getByRole("alertdialog", { name: "Remove this entry?" }),
    ).toBeVisible();
  });
  await fireEvent.click(
    canvas.getByRole("button", { name: "Publish newer version", hidden: true }),
  );
  await waitFor(async () => {
    await expect(
      page.queryByRole("alertdialog", { name: "Remove this entry?" }),
    ).not.toBeInTheDocument();
  });
  const notice = await canvas.findByText(/Nothing was removed/u);
  await expect(notice).toHaveTextContent("Nothing was removed.");
  await expect(notice).toHaveTextContent(removeEntry.name);
  await expect(notice).toHaveTextContent("changed to version 2.");
  await waitFor(async () => {
    await expect(notice.closest('[role="status"]')).toHaveFocus();
  });
};

export const RemoveClosesWhenChanged: Story = {
  name: "Remove dialog closes when entry changes",
  render: () => <RemoveGuardStory phone={false} />,
  play: playRemoveClosed,
};
export const RemoveClosesWhenChangedPhone: Story = {
  name: "Remove dialog closes when entry changes on a phone",
  globals: { viewport: { value: "phone", isRotated: false } },
  render: () => <RemoveGuardStory phone />,
  play: playRemoveClosed,
};

function EraseVersionGuardStory({
  mode,
}: {
  mode: "refused" | "unknown-two-versions";
}) {
  const draft = seedDraft(removeEntry, removeRoot.name);
  const [open, setOpen] = useState(true);
  const [erased, setErased] = useState(false);
  const versions: EntryVersion[] = [
    {
      n: 2,
      kind: "written",
      person: world.people[0]?.name ?? "",
      date: "Nov 20",
      draft,
    },
    {
      n: 1,
      kind: erased ? "erased" : "written",
      person: world.people[0]?.name ?? "",
      date: "Nov 18",
      draft: erased ? undefined : draft,
    },
  ];
  const remainingContent = versions.filter(
    (item) => item.kind !== "erased" && item.kind !== "removed",
  );
  const onlyVersion =
    remainingContent.length === 1 && remainingContent[0]?.n === 1;
  const selected = versions[1];
  return (
    <FrameWebBase.Provider value="/preview/team">
      <KnowledgeEntryStory
        state="history"
        entryId={removeEntry.id}
        initialVersion={selected?.n}
        phone={false}
      />
      {open && (
        <EntryConfirmation
          namespace={world.org.slug}
          spaceId={removeSpace.id}
          spaceSlug={removeSpace.id}
          webBase="/preview/team"
          navigation={sampleNavigation(arrangeFrame, undefined, true)}
          dialog="erase-version"
          canErase
          emailOffered
          onlyVersion={onlyVersion}
          spaceName={removeSpace.name}
          name={removeEntry.name}
          base={draft}
          draft={draft}
          version={selected}
          phone={false}
          contributor={false}
          ruleLimit={{ used: 0, max: 0 }}
          recordId={removeEntry.id}
          revision={1}
          onClose={() => {
            setOpen(false);
          }}
          onConfirm={() => {
            setErased(true);
            return mode === "refused"
              ? {
                  kind: "refused",
                  message: "This version is already erased.",
                }
              : {
                  kind: "unknown",
                  message:
                    "Lorebay couldn’t confirm whether this version was erased.",
                };
          }}
        />
      )}
    </FrameWebBase.Provider>
  );
}

export const EraseVersionRefusedAfterRefresh: Story = {
  name: "Erase version · refused after refresh",
  render: () => <EraseVersionGuardStory mode="refused" />,
  async play({ canvasElement, userEvent }) {
    await expect(
      within(canvasElement).getByText("Nov 18", {
        selector: 'button[aria-current="true"] span',
      }),
    ).toBeVisible();
    const page = within(canvasElement.ownerDocument.body);
    const dialog = await page.findByRole("alertdialog", {
      name: "Erase for good?",
    });
    const input = within(dialog).getByRole("textbox");
    await userEvent.type(input, removeEntry.name);
    await userEvent.click(
      within(dialog).getByRole("button", { name: "Erase for good" }),
    );
    await expect(
      await within(dialog).findByText("This version is already erased."),
    ).toBeVisible();
    await expect(
      within(dialog).getByRole("button", { name: "Erase for good" }),
    ).toHaveAttribute("aria-disabled", "true");
    await userEvent.click(
      within(dialog).getByRole("button", { name: "Keep version" }),
    );
    await waitFor(async () => {
      await expect(
        page.queryByRole("alertdialog", { name: "Erase for good?" }),
      ).not.toBeInTheDocument();
    });
  },
};

export const EraseVersionUnknownTwoVersions: Story = {
  name: "Erase version · unknown outcome with two versions",
  render: () => <EraseVersionGuardStory mode="unknown-two-versions" />,
  async play({ canvasElement, userEvent }) {
    await expect(
      within(canvasElement).getByText("Nov 18", {
        selector: 'button[aria-current="true"] span',
      }),
    ).toBeVisible();
    const page = within(canvasElement.ownerDocument.body);
    const dialog = await page.findByRole("alertdialog", {
      name: "Erase for good?",
    });
    const input = within(dialog).getByRole("textbox");
    await userEvent.type(input, removeEntry.name);
    await userEvent.click(
      within(dialog).getByRole("button", { name: "Erase for good" }),
    );
    await expect(
      await within(dialog).findByText(
        "Lorebay couldn’t confirm whether this version was erased.",
      ),
    ).toBeVisible();
    await expect(input).toHaveValue(removeEntry.name);
    await expect(
      within(dialog).getByRole("button", { name: "Erase for good" }),
    ).not.toHaveAttribute("aria-disabled", "true");
  },
};

const ruleLimitNotice =
  "Version 1 is no longer a Rule because the Rules limit is reached.";

function NewestVersionEraseWorkspace({
  versions,
  onlyVersion,
  mode,
  onErased,
  onEraseOther,
}: {
  versions: EntryVersion[];
  onlyVersion: boolean;
  mode: "success" | "refused" | "refused-scope-change";
  onErased: () => void;
  onEraseOther: () => void;
}) {
  const t = useTranslations();
  const draft = seedDraft(removeEntry, removeRoot.name);
  const [open, setOpen] = useState(true);
  const [receipt, setReceipt] = useState<string>();
  const [previewChanged, setPreviewChanged] = useState(false);
  const targetVersion = versions.find((item) => item.n === 2);
  return (
    <FrameWebBase.Provider value="/preview/team">
      {receipt && (
        <Notice role="status" tone="success">
          {receipt}
        </Notice>
      )}
      <KnowledgeEntryStory
        state="history"
        entryId={removeEntry.id}
        phone={false}
      />
      {mode === "refused-scope-change" && (
        <button type="button" hidden data-erase-older="" onClick={onEraseOther}>
          Erase older version
        </button>
      )}
      {open && (
        <EntryConfirmation
          namespace={world.org.slug}
          spaceId={removeSpace.id}
          spaceSlug={removeSpace.id}
          webBase="/preview/team"
          navigation={sampleNavigation(arrangeFrame, undefined, true)}
          dialog="erase-version"
          erasePreview={
            mode === "success"
              ? {
                  scopeKey: removeEntry.id,
                  generation: previewChanged ? 1 : 0,
                  loading: false,
                  changed: previewChanged,
                  items: [
                    "Version: v2",
                    "Proposals: 0",
                    previewChanged
                      ? "Comments and replies: 3"
                      : "Comments and replies: 2",
                    "Pins: 0",
                    "This version and any change that wrote it lose their text, rationale, revisions, comments, replies and pins. History keeps the erased line and any decision stays. Open proposals based on it are withdrawn. What agents already hold in their own tools can't be recalled.",
                  ],
                }
              : undefined
          }
          canErase
          emailOffered
          onlyVersion={onlyVersion}
          spaceName={removeSpace.name}
          name={removeEntry.name}
          base={draft}
          draft={draft}
          version={targetVersion}
          phone={false}
          contributor={false}
          ruleLimit={{ used: 0, max: 0 }}
          recordId={removeEntry.id}
          revision={2}
          onClose={() => {
            setOpen(false);
          }}
          onConfirm={() => {
            if (mode === "success") {
              if (!previewChanged) {
                setPreviewChanged(true);
                return undefined;
              }
              onErased();
              setReceipt(
                `${t("web.library.client.versionErased")} · ${ruleLimitNotice}`,
              );
              setOpen(false);
              return undefined;
            }
            if (mode === "refused") {
              onErased();
              return {
                kind: "refused",
                message: "This version is already erased.",
              };
            }
            return {
              kind: "refused",
              message: "Try again.",
            };
          }}
        />
      )}
    </FrameWebBase.Provider>
  );
}

function NewestVersionEraseStory({
  mode,
}: {
  mode: "success" | "refused" | "refused-scope-change";
}) {
  const draft = seedDraft(removeEntry, removeRoot.name);
  const [newestErased, setNewestErased] = useState(false);
  const [olderErased, setOlderErased] = useState(false);
  const versions: EntryVersion[] = [
    {
      n: 2,
      kind: newestErased ? "erased" : "written",
      person: world.people[0]?.name ?? "",
      date: "Nov 20",
      draft: newestErased ? undefined : draft,
    },
    {
      n: 1,
      kind: olderErased ? "erased" : "written",
      person: world.people[0]?.name ?? "",
      date: "Nov 18",
      draft: olderErased ? undefined : draft,
    },
  ];
  const remainingContent = versions.filter(
    (item) => item.kind !== "erased" && item.kind !== "removed",
  );
  const onlyVersion =
    remainingContent.length === 1 && remainingContent[0]?.n === 2;
  const held: KnowledgeDraftTarget = {
    mode: "history",
    path: removeEntry.canonicalPath ?? [removeEntry.id],
    entry: removeEntry,
    selected: 2,
  };
  const resolved: KnowledgeDraftTarget = {
    mode: "history",
    path: removeEntry.canonicalPath ?? [removeEntry.id],
    entry: removeEntry,
    selected: newestErased ? 1 : 2,
  };
  const { routeKey } = resolveKeptKnowledge(held, resolved, false);
  return (
    <NewestVersionEraseWorkspace
      key={routeKey}
      versions={versions}
      onlyVersion={onlyVersion}
      mode={mode}
      onErased={() => {
        setNewestErased(true);
      }}
      onEraseOther={() => {
        setOlderErased(true);
      }}
    />
  );
}

export const EraseNewestVersionReceiptStays: Story = {
  name: "Erase newest version · receipt and notice stay after refresh",
  render: () => <NewestVersionEraseStory mode="success" />,
  async play({ canvasElement, userEvent }) {
    const page = within(canvasElement.ownerDocument.body);
    const dialog = await page.findByRole("alertdialog", {
      name: "Erase for good?",
    });
    await waitFor(() =>
      expect(
        within(dialog)
          .getByText(/If this version is in force/u)
          .checkVisibility({
            opacityProperty: true,
            visibilityProperty: true,
          }),
      ).toBe(true),
    );
    const sheet = within(dialog);
    const name = sheet.getByRole("textbox");
    const erase = sheet.getByRole("button", { name: "Erase for good" });
    await userEvent.type(name, removeEntry.name);
    await userEvent.click(erase);
    await expect(
      await sheet.findByText("This changed since you opened it."),
    ).toBeVisible();
    await expect(sheet.getByText(/If this version is in force/u)).toBeVisible();
    await expect(name).toHaveValue(removeEntry.name);
    await userEvent.click(erase);
    const status = (await page.findByText(/Version erased\./u)).closest(
      '[role="status"]',
    );
    await expect(status).toBeVisible();
    await expect(status).toHaveTextContent(ruleLimitNotice);
  },
};

export const EraseNewestVersionRefusedStays: Story = {
  name: "Erase newest version · refusal stays after refresh",
  render: () => <NewestVersionEraseStory mode="refused" />,
  async play({ canvasElement, userEvent }) {
    const page = within(canvasElement.ownerDocument.body);
    const dialog = await page.findByRole("alertdialog", {
      name: "Erase for good?",
    });
    await userEvent.type(within(dialog).getByRole("textbox"), removeEntry.name);
    await userEvent.click(
      within(dialog).getByRole("button", { name: "Erase for good" }),
    );
    await expect(
      await within(dialog).findByText("This version is already erased."),
    ).toBeVisible();
    await expect(
      within(dialog).getByRole("button", { name: "Erase for good" }),
    ).toHaveAttribute("aria-disabled", "true");
    await userEvent.click(
      within(dialog).getByRole("button", { name: "Keep version" }),
    );
    await waitFor(async () => {
      await expect(
        page.queryByRole("alertdialog", { name: "Erase for good?" }),
      ).not.toBeInTheDocument();
    });
  },
};

export const EraseVersionRefusedScopeClears: Story = {
  name: "Erase version · scope change after refusal clears confirmation",
  render: () => <NewestVersionEraseStory mode="refused-scope-change" />,
  async play({ canvasElement, userEvent }) {
    const page = within(canvasElement.ownerDocument.body);
    const dialog = await page.findByRole("alertdialog", {
      name: "Erase for good?",
    });
    await userEvent.type(within(dialog).getByRole("textbox"), removeEntry.name);
    await userEvent.click(
      within(dialog).getByRole("button", { name: "Erase for good" }),
    );
    await expect(await within(dialog).findByText("Try again.")).toBeVisible();
    const trigger = canvasElement.querySelector("[data-erase-older]");
    await expect(trigger).toBeInstanceOf(HTMLButtonElement);
    if (trigger) await fireEvent.click(trigger);
    await waitFor(async () => {
      const nextDialog = page.getByRole("alertdialog", {
        name: "Erase for good?",
      });
      await expect(
        within(nextDialog).getByText(/only remaining version/u),
      ).toBeVisible();
      await expect(within(nextDialog).getByRole("textbox")).toHaveValue("");
    });
  },
};
