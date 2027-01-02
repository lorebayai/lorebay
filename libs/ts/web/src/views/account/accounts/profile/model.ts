import { personInitials } from "@lorebay/ui/person-initials";
import type { NamedDepartureWork } from "../../../../api/accounts";
import type { SettingsFrameData } from "../../../../shell/settings-frame";
import type { DeletedAccountViewProps } from "../sign-in/deleted-account-view";
import type {
  AccountBusy,
  AccountNotice,
  AccountProvider,
} from "../sign-up/account-parts";

export type ProfileField = "name" | "username" | "email" | "zone";
export type ProfilePanel = ProfileField | "photo" | "delete";
export type ProfileAccount = {
  id: string;
  name: string;
  username: string;
  email: string;
  zone: string;
  photo?: string;
};

export type EmailChange = {
  address: string;
  state: "pending" | "expired";
  currentConfirmed?: boolean;
  newConfirmed?: boolean;
  linksSent?: readonly string[];
};

export function toEmailChange(
  record: {
    new_address: string;
    confirmed: string[];
    links_sent?: string[];
  } | null,
  currentEmail: string | null,
): EmailChange | undefined {
  if (!record) return undefined;
  const normalizedCurrent = currentEmail?.toLowerCase();
  const normalizedNext = record.new_address.toLowerCase();
  const confirmed = record.confirmed.map((address) => address.toLowerCase());
  return {
    address: record.new_address,
    state: "pending",
    currentConfirmed: normalizedCurrent
      ? confirmed.includes(normalizedCurrent)
      : undefined,
    newConfirmed: confirmed.includes(normalizedNext),
    ...(record.links_sent?.length ? { linksSent: record.links_sent } : {}),
  };
}

/** Keeps the prior delivery list only while the same pending address stays open. */
export function mergeEmailChange(
  current: EmailChange | undefined,
  next: EmailChange | undefined,
): EmailChange | undefined {
  if (!next) return undefined;
  if (next.linksSent?.length) return next;
  if (
    current?.linksSent?.length &&
    current.address.toLowerCase() === next.address.toLowerCase()
  ) {
    return { ...next, linksSent: current.linksSent };
  }
  return next;
}

export type ProfileSave =
  | {
      field: ProfileField | "photo";
      state: "saving";
      progress?: number;
      indeterminate?: boolean;
    }
  | {
      field: ProfileField | "photo";
      state: "error";
      message: string;
      code?: string;
      retryable?: boolean;
      suggestion?: string;
    }
  | { field: ProfileField | "photo"; state: "saved"; message: string };

export type DeletionRefusalOrg = {
  id: string;
  slug: string;
  name: string;
  only_member?: boolean;
};

export type DeletionPreviewRead = {
  deletion?: DeleteAccount;
  deletionRefusal?: string;
  deletionRefusalOrgs?: readonly DeletionRefusalOrg[];
  deletionReadFailed?: boolean;
};

export type DeletionRequestGroup = {
  spaceId: string | null;
  spaceSlug?: string | null;
  spaceName: string | null;
  count: number;
  requests?: readonly NamedDepartureWork[];
  recipient?: { id: string; username: string; name: string } | null;
};

export type DeletionPassingGoal = {
  spaceId: string;
  spaceSlug?: string | null;
  spaceName: string;
  goalId: string;
  key: string;
  title: string;
  recipient: { id: string; username: string; name: string };
};

export type DeletionSpaceOwner = {
  spaceId: string;
  spaceSlug?: string | null;
  spaceName: string;
  private: boolean;
  gainsAccess: boolean;
  gainingOwnerIds: readonly string[];
  owners: readonly { id: string; username: string; name: string }[];
};

export type DeleteAccount = {
  accountId: string;
  username?: string;
  confirmation: string;
  by: "email" | "username";
  freshSignInRequired: boolean;
  personal?: {
    spaces: number;
    spaceNames?: readonly { id: string; slug: string; name: string }[];
    goals: number;
    files: number;
    agents: number;
    tokens: number;
    webhooks?: number;
  };
  organizations: readonly {
    id: string;
    name: string;
    slug?: string;
    signIns: number;
    cliSignIns?: number;
    tokens: number;
    staysAsFormerMember?: boolean;
    passingRequests?: readonly DeletionRequestGroup[];
    withdrawnRequests?: readonly DeletionRequestGroup[];
    passingGoals?: readonly DeletionPassingGoal[];
    spaceOwners?: readonly DeletionSpaceOwner[];
    agents: readonly {
      id: string;
      name: string;
      harness: string;
      tone?: "tint-1" | "tint-2" | "tint-3";
      tasksCanceled: number;
      plannedTasksReturned: number;
      goalsReleased: number;
      requests: number;
      canceledTasks?: readonly NamedDepartureWork[];
      returnedTasks?: readonly NamedDepartureWork[];
      releasedGoals?: readonly NamedDepartureWork[];
      withdrawnRequests?: readonly NamedDepartureWork[];
    }[];
    privateWork?: {
      tasksCanceled: number;
      plannedTasksReturned: number;
      requestsWithdrawn: number;
      goalsReleased: number;
      spaces: number;
    };
  }[];
  lines?: readonly string[];
};

const maxAddressBytes = 254;
const utf8 = new TextEncoder();
const unicodeTrim = /^\p{White_Space}+|\p{White_Space}+$/gu;

/** Matches the server's address normalization (NFC, Unicode White_Space trim, lowercase, NFC, no White_Space/Cc, single @, interior dot). */
export function normalizeConfirmationValue(
  value: string,
  by: "email" | "username",
): string | null {
  if (by === "username") return value.replace(unicodeTrim, "");
  const normalized = value
    .normalize("NFC")
    .replace(unicodeTrim, "")
    .toLowerCase()
    .normalize("NFC");
  if (
    normalized.length === 0 ||
    utf8.encode(normalized).length > maxAddressBytes ||
    /[\p{White_Space}\p{Cc}]/u.test(normalized)
  ) {
    return null;
  }
  const at = normalized.indexOf("@");
  if (at <= 0 || at !== normalized.lastIndexOf("@")) return null;
  const domain = normalized.slice(at + 1);
  if (!domain.includes(".") || domain.startsWith(".") || domain.endsWith(".")) {
    return null;
  }
  return normalized;
}

type ProfileState =
  | { state: "loading" }
  | { state: "unknown" | "no-access"; onBack: () => void }
  | { state: "offline"; onRetry: () => void }
  | Extract<DeletedAccountViewProps, { state: "deleted" }>
  | {
      state: "fresh-sign-in";
      account: ProfileAccount;
      deletion: Pick<
        DeleteAccount,
        "accountId" | "confirmation" | "by" | "freshSignInRequired"
      >;
      deletionRefusal?: string;
      providers: readonly AccountProvider[];
      error?: string;
      codeRequired?: boolean;
      codeError?: string;
      codeRule?: string;
      notice?: AccountNotice;
      busy?: AccountBusy;
      offline?: boolean;
      onCancel: () => void;
      onSubmit: (password: string, code?: string) => void;
      onProvider: (provider: string) => void;
    }
  | {
      state: "ready" | "offline-cached";
      account: ProfileAccount;
      emailChange?: EmailChange;
      editableFields?: readonly ProfileField[];
      confirmBoth?: boolean;
      save?: ProfileSave;
      panel: ProfilePanel | null;
      onPanelChange: (panel: ProfilePanel | null) => void;
      initialDraft?: string;
      timeZones: readonly string[];
      deviceZone?: string;
      deviceZoneOffer?: string;
      onDismissZoneOffer: (zone: string) => void;
      onSaveField: (field: ProfileField, value: string) => void;
      onSavePhoto?: (file: File | null) => void;
      onRetryPhoto?: () => void;
      /** The photo server's maximum file size in bytes. Defaults to 5,000,000 bytes. */
      photoMaxSize?: number;
      exportHref?: string;
      /** Why the export download the reader arrived from was refused. */
      downloadRefusal?: DownloadRefusal;
      deletionRefusal?: string;
      deletionRefusalOrgs?: readonly DeletionRefusalOrg[];
      deletion?: DeleteAccount;
      deleteError?: string;
      deleting?: boolean;
      onDelete?: (action: DeleteAccount, typed: string) => void;
      onRetry?: () => void;
    };

export type ProfileViewProps = ProfileState & {
  frame: SettingsFrameData;
  webBase: string;
  compact: boolean;
};

export type DownloadRefusal =
  "expired" | "refused" | "voided" | "voided_space_deleted";

export function profileInitial(name: string) {
  return personInitials(name, 2) || "?";
}
