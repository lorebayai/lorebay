import type { Meta, StoryObj } from "@storybook/react-vite";
import { KnowledgeEntryStory } from "../../../../sample/knowledge-entry-story";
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
};
export const EraseVersionPhone: Story = {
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
