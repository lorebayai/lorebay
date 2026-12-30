import type { ReactNode } from "react";

import type { Discovery } from "../api/discovery";
import { releasedSurfaces } from "../capabilities";
import type { HostContext } from "../host";

/** An entry a host adds to a navigation; `href` is a web address. */
export interface NavEntry {
  readonly id: string;
  readonly label: string;
  readonly href: string;
}

/** A row of an org's Members page. */
export interface SlotPerson {
  readonly id: string;
  readonly username: string;
  readonly name: string;
}

/** An opt-in desktop column for the supplied people. Authorized values are keyed by person ID and also appear in record details. */
export interface MemberDisplayColumn {
  readonly id: string;
  readonly label: string;
  readonly values: Readonly<Record<string, string>>;
}

/** An agent on My agents, on its view or in the agents registry. */
export interface SlotAgent {
  readonly id: string;
  readonly name: string;
}

/** A saved Home widget of a host's own kind. */
export interface SlotWidget {
  readonly id: string;
  readonly kind: string;
}

/** A product's own request, in the Inbox's pane or on the step-up page. */
export interface SlotRequest {
  readonly id: string;
  readonly key: string;
}

/** One limit Entitlements reports: what is used, what it includes, where it stops a write, and who set it. */
export interface SlotLimit {
  readonly kind: string;
  readonly used: number;
  readonly included: number;
  readonly stop: number;
  readonly set_by: string;
}

/** Add people's state for an outside lookup or a pending Host pick. `space` is the space's ID. */
export interface AddPeopleForm {
  readonly text: string;
  readonly space: string;
  readonly spaceRole: string;
  readonly availableRoles: readonly string[];
  readonly phone: boolean;
  /** Selects by ID, and optional role capped to what the picker allows, once listed and shows one sentence beside Add. Editing clears them.
   * This callback applies only to the revision of trimmed `text` that supplied it. */
  readonly pick: (personId: string, note?: string, role?: string) => void;
  readonly close: () => void;
}

/** The kind choices of the Inbox's All tab, as `list_inbox` takes them. */
export type InboxKindChoice =
  "requests" | "results_and_tasks" | "goals" | "people_and_spaces" | "security";

/** A host's label for the one kind choice its own updates file under. */
export interface NotificationGroup {
  readonly choice: InboxKindChoice;
  readonly label: string;
}

/** A host's fills, by the place on a shared page each sits; an absent fill draws nothing. */
export interface Slots {
  /** The space is null. The namespace is null in personal Settings and on standalone start. */
  readonly pageBanner?: (ctx: HostContext) => ReactNode;
  readonly spaceBanner?: (ctx: HostContext) => ReactNode;
  readonly membersHeader?: (ctx: HostContext) => ReactNode;
  readonly membersAction?: (ctx: HostContext) => ReactNode;
  readonly membersWaiting?: (ctx: HostContext) => ReactNode;
  readonly memberColumns?: (
    ctx: HostContext,
    people: readonly SlotPerson[],
  ) => readonly MemberDisplayColumn[] | Promise<readonly MemberDisplayColumn[]>;
  readonly memberRowEnd?: (ctx: HostContext, person: SlotPerson) => ReactNode;
  /** Below the member list. While an element in it has `data-hides-member-list`, the list isn't shown. */
  readonly membersFooter?: (ctx: HostContext) => ReactNode;
  /** After a space's members. */
  readonly spaceMembersEnd?: (ctx: HostContext) => ReactNode;
  /** Above the Inbox and on Home, over the Connect your AI card, whose main button turns secondary; resolve to null for none. */
  readonly inboxBanner?: (ctx: HostContext) => ReactNode;
  /** Below the Connect your AI card, on an empty Inbox and on Home. */
  readonly inboxEmpty?: (ctx: HostContext) => ReactNode;
  readonly navItems?: (ctx: HostContext) => readonly NavEntry[];
  /** Called with `ctx.namespace` null for the person's own Settings. */
  readonly settingsNavItems?: (ctx: HostContext) => readonly NavEntry[];
  readonly namespaceMenuEnd?: (ctx: HostContext) => ReactNode;
  /** Mounted in the app frame outside its menus, for dialogs opened from a frame menu. Call `useNamespaceMenuButton` for `finalFocus`. */
  readonly frameDialogs?: (ctx: HostContext) => ReactNode;
  readonly limitLineEnd?: (ctx: HostContext, limit: SlotLimit) => ReactNode;
  readonly spacesTabEmpty?: (ctx: HostContext) => ReactNode;
  /** Below Home in a personal namespace with no space, while it shows no Connect your AI card. */
  readonly homeEmpty?: (ctx: HostContext) => ReactNode;
  readonly homeUpkeep?: (ctx: HostContext) => ReactNode;
  /** `null` draws the widget's one-line "can't show" form. */
  readonly hostWidget?: (ctx: HostContext, widget: SlotWidget) => ReactNode;
  /** The foot of a product's own request's decision block, in the Inbox's pane and on the step-up page. */
  readonly inboxPaneDetails?: (
    ctx: HostContext,
    request: SlotRequest,
  ) => ReactNode;
  readonly notificationGroups?: (ctx: HostContext) => NotificationGroup | null;
  readonly storageFooter?: (ctx: HostContext) => ReactNode;
  readonly spaceAdvancedSettings?: (ctx: HostContext) => ReactNode;
  readonly visibilityConfirmNotice?: (ctx: HostContext) => ReactNode;
  /** Takes the place of "Private" on a space the person isn't in and sees only by their reach. */
  readonly privateSpaceReach?: (ctx: HostContext) => ReactNode;
  /** Takes the place of Add people's not-in-org line; it reads the dialog with `useAddPeopleForm`. */
  readonly addPeopleOutside?: (ctx: HostContext) => ReactNode;
  readonly personalSpaceLineEnd?: (ctx: HostContext) => ReactNode;
  readonly setupCardLine?: (ctx: HostContext) => ReactNode;
  readonly myAgentsBand?: (ctx: HostContext) => ReactNode;
  readonly myAgentsSetupLine?: (ctx: HostContext) => ReactNode;
  readonly agentRefusalEnd?: (ctx: HostContext, agent: SlotAgent) => ReactNode;
  readonly agentViewLines?: (ctx: HostContext, agent: SlotAgent) => ReactNode;
  readonly agentRegistryTop?: (ctx: HostContext) => ReactNode;
  readonly agentRegistryRowEnd?: (
    ctx: HostContext,
    agent: SlotAgent,
  ) => ReactNode;
  readonly signUpNotice?: (ctx: HostContext) => ReactNode;
  /** Above sign-up controls, hosted sign-up confirmation and sign-in providers. */
  readonly newAccountNotice?: (ctx: HostContext) => ReactNode;
}

/** The context every fill takes, for the page's namespace and, on a space's pages, its space. */
export function slotContext(
  discovery: Pick<Discovery, "surfaces" | "capabilities">,
  namespace: HostContext["namespace"],
  space: HostContext["space"],
  locale: string,
): HostContext {
  return {
    surfaces: releasedSurfaces(discovery),
    capabilities: discovery.capabilities,
    namespace,
    space,
    locale,
  };
}

/** Whether a fill drew something; layouts that wrap a fill check this before drawing their frame. */
export function filled(node: ReactNode): boolean {
  return node !== undefined && node !== null && node !== false && node !== "";
}
