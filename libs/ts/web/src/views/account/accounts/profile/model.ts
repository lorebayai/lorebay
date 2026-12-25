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
};

export type ProfileSave =
  | { field: ProfileField | "photo"; state: "saving" }
  | {
      field: ProfileField | "photo";
      state: "error";
      message: string;
      suggestion?: string;
    }
  | { field: ProfileField | "photo"; state: "saved"; message: string };

export type DeleteAccount = {
  accountId: string;
  email: string;
  freshSignInRequired: boolean;
  personal?: {
    spaces: number;
    goals: number;
    files: number;
    agents: number;
    tokens: number;
    webhooks?: number;
  };
  organizations: readonly {
    id: string;
    name: string;
    signIns: number;
    tokens: number;
    agents: readonly {
      id: string;
      name: string;
      harness: string;
      tone?: "tint-1" | "tint-2" | "tint-3";
      working: readonly string[];
      goals: readonly { id: string; label: string }[];
      planned: readonly { id: string; label: string }[];
      requests: number;
    }[];
  }[];
};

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
        "accountId" | "email" | "freshSignInRequired"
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
      exportHref?: string;
      /** Why the export download the reader arrived from was refused. */
      downloadRefusal?: DownloadRefusal;
      deletionRefusal?: string;
      deletion?: DeleteAccount;
      deleteError?: string;
      deleting?: boolean;
      onDelete?: (action: DeleteAccount) => void;
      onRetry?: () => void;
    };

export type ProfileViewProps = ProfileState & {
  frame: SettingsFrameData;
  webBase: string;
  compact: boolean;
};

export type DownloadRefusal = "expired" | "refused" | "voided";

export const profileFields = {
  name: "Name",
  username: "Username",
  email: "Email",
  zone: "Time zone",
} satisfies Record<ProfileField, string>;

const letters = new Intl.Segmenter();

export function profileInitial(name: string) {
  const parts = name.trim().split(/\s+/u).filter(Boolean).slice(0, 2);
  const glyphs = parts
    .map((part) => letters.segment(part).containing(0)?.segment ?? "")
    .join("")
    .toLocaleUpperCase();
  return glyphs || "?";
}
