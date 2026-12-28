import type { Meta, StoryObj } from "@storybook/react-vite";
import { DirectoryStory } from "../../../../sample/directory-story";

const meta = {
  title: "Spaces/Spaces/Org spaces",
  component: DirectoryStory,
  parameters: { layout: "fullscreen" },
  args: { state: "default" },
} satisfies Meta<typeof DirectoryStory>;
export default meta;
type Story = StoryObj<typeof meta>;

export const Default: Story = {
  name: "The org's spaces",
  args: { state: "default" },
};

export const DefaultPhone: Story = {
  name: "The org's spaces on a phone",
  args: { state: "default", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Owner: Story = { name: "Org Admin", args: { state: "owner" } };

export const OwnerPhone: Story = {
  name: "Org Admin on a phone",
  args: { state: "owner", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const ReachNote: Story = {
  name: "A server says why a Private space shows",
  args: { state: "owner", privateSpaceReach: "Private · Org owners see it" },
};

export const ReachNotePhone: Story = {
  name: "A server says why a Private space shows, on a phone",
  args: { ...ReachNote.args, phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const OwnerJoin: Story = {
  name: "Join as Space owner",
  args: { state: "owner-join" },
};

export const OwnerJoinPhone: Story = {
  name: "Join as Space owner on a phone",
  args: { state: "owner-join", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const ManyJoinable: Story = {
  name: "Many spaces to join",
  args: { state: "many-joinable" },
};

export const ManyJoinablePhone: Story = {
  name: "Many spaces to join on a phone",
  args: { state: "many-joinable", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const JoinPending: Story = {
  name: "Joining a space",
  args: { state: "join-pending" },
};

export const JoinPendingPhone: Story = {
  name: "Joining a space on a phone",
  args: { state: "join-pending", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const JoinRefused: Story = {
  name: "Join refused",
  args: { state: "join-refused" },
};

export const JoinRefusedPhone: Story = {
  name: "Join refused on a phone",
  args: { state: "join-refused", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const OpenSpaceJoinRefused: Story = {
  name: "Join refused in an open space",
  args: { state: "open-space-refused" },
};

export const OwnerJoinRefused: Story = {
  name: "Join as Space owner refused",
  args: { state: "owner-join-refused" },
};

export const OwnerJoinRefusedPhone: Story = {
  name: "Join as Space owner refused on a phone",
  args: { state: "owner-join-refused", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const CannotCreate: Story = {
  name: "Member who can’t create",
  args: { state: "cannot-create" },
};

export const CannotCreatePhone: Story = {
  name: "Member who can’t create on a phone",
  args: { state: "cannot-create", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const NoGoals: Story = { name: "No goals", args: { state: "no-goals" } };

export const NoGoalsPhone: Story = {
  name: "No goals on a phone",
  args: { state: "no-goals", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const OffTrackBlocked: Story = {
  name: "Off track and blocked",
  args: { state: "off-track-blocked" },
};

export const OffTrackBlockedPhone: Story = {
  name: "Off track and blocked on a phone",
  args: { state: "off-track-blocked", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const ChangesWaiting: Story = {
  name: "Changes and waiting",
  args: { state: "changes-waiting" },
};

export const ChangesWaitingPhone: Story = {
  name: "Changes and waiting on a phone",
  args: { state: "changes-waiting", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Search: Story = {
  name: "Search results",
  args: { state: "search" },
};

export const SearchPhone: Story = {
  name: "Search results on a phone",
  args: { state: "search", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const NoMatch: Story = { name: "No match", args: { state: "no-match" } };

export const NoMatchPhone: Story = {
  name: "No match on a phone",
  args: { state: "no-match", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Open: Story = { name: "Open filter", args: { state: "open" } };

export const OpenPhone: Story = {
  name: "Open filter on a phone",
  args: { state: "open", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Private: Story = {
  name: "Private filter",
  args: { state: "private" },
};

export const PrivatePhone: Story = {
  name: "Private filter on a phone",
  args: { state: "private", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Archived: Story = {
  name: "Archived filter",
  args: { state: "archived" },
};

export const ArchivedPhone: Story = {
  name: "Archived filter on a phone",
  args: { state: "archived", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const ArchiveDetail: Story = {
  name: "Opened archived space",
  args: { state: "archive-detail" },
};

export const ArchiveDetailPhone: Story = {
  name: "Opened archived space on a phone",
  args: { state: "archive-detail", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Empty: Story = {
  name: "Empty · can create",
  args: { state: "empty" },
};

export const EmptyPhone: Story = {
  name: "Empty · can create on a phone",
  args: { state: "empty", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const EmptyMember: Story = {
  name: "Empty · can’t create",
  args: { state: "empty-member" },
};

export const EmptyMemberPhone: Story = {
  name: "Empty · can’t create on a phone",
  args: { state: "empty-member", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Loading: Story = { name: "Loading", args: { state: "loading" } };

export const LoadingPhone: Story = {
  name: "Loading on a phone",
  args: { state: "loading", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Offline: Story = { name: "Offline", args: { state: "offline" } };

export const OfflinePhone: Story = {
  name: "Offline on a phone",
  args: { state: "offline", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const WorstCase: Story = {
  name: "Worst case",
  args: { state: "worst-case" },
};

export const WorstCasePhone: Story = {
  name: "Worst case on a phone",
  args: { state: "worst-case", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Text200: Story = {
  name: "Text size · 200%",
  args: { state: "text-200" },
};

export const Text200Phone: Story = {
  name: "Text size · 200% on a phone",
  args: { state: "text-200", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const OpenSpace: Story = {
  name: "Opened joinable space",
  args: { state: "open-space" },
};

export const OpenSpacePhone: Story = {
  name: "Opened joinable space on a phone",
  args: { state: "open-space", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Joined: Story = { name: "After Join", args: { state: "joined" } };

export const JoinedPhone: Story = {
  name: "After Join on a phone",
  args: { state: "joined", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const JoinedSwitcher: Story = {
  name: "After Join · switcher",
  args: { state: "joined-switcher" },
};

export const JoinedSwitcherPhone: Story = {
  name: "After Join · switcher on a phone",
  args: { state: "joined-switcher", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const NotFound: Story = {
  name: "Unknown address",
  args: { state: "not-found" },
};

export const NotFoundPhone: Story = {
  name: "Unknown address on a phone",
  args: { state: "not-found", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const NoAccess: Story = {
  name: "Address without access",
  args: { state: "no-access" },
};

export const NoAccessPhone: Story = {
  name: "Address without access on a phone",
  args: { state: "no-access", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Three: Story = { name: "Three spaces", args: { state: "three" } };

export const ThreePhone: Story = {
  name: "Three spaces on a phone",
  args: { state: "three", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Viewer: Story = { name: "Viewer", args: { state: "viewer" } };

export const ViewerPhone: Story = {
  name: "Viewer on a phone",
  args: { state: "viewer", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Filtered: Story = {
  name: "Filtered",
  args: { state: "filtered" },
};

export const FilteredPhone: Story = {
  name: "Filtered on a phone",
  args: { state: "filtered", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Join: Story = {
  name: "Join an Open space",
  args: { state: "join" },
};

export const JoinPhone: Story = {
  name: "Join an Open space on a phone",
  args: { state: "join", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const PhoneViewPhone: Story = {
  name: "Phone",
  args: { state: "phone", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const LeftCrew: Story = {
  name: "Left Crew launch",
  args: { state: "left-crew" },
};

export const LeftCrewPhone: Story = {
  name: "Left Crew launch on a phone",
  args: { state: "left-crew", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const ReadOnly: Story = {
  name: "Read-only space",
  args: { state: "read-only" },
};

export const ReadOnlyPhone: Story = {
  name: "Read-only space on a phone",
  args: { state: "read-only", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Served: Story = {
  name: "The org's spaces, as served",
  args: { state: "served" },
};

export const ServedPhone: Story = {
  name: "The org's spaces, as served on a phone",
  args: { state: "served", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};
