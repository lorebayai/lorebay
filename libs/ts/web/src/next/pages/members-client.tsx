"use client";

import { useTranslations } from "#translator";
import { useMedia } from "@lorebay/ui/goal-live-road";
import { Notice } from "@lorebay/ui/notice";
import { OutcomeLine } from "@lorebay/ui/outcome-line";
import { useRouter } from "next/navigation";
import {
  useContext,
  useEffect,
  useEffectEvent,
  useLayoutEffect,
  useRef,
  useState,
  type ReactNode,
} from "react";

import {
  releasedRoles,
  type HostRole,
  type MemberDisplayColumn,
  type RoleChange,
} from "../../host";
import { newIdempotencyKey } from "../../shell/action-result";
import { FrameContext, useFrameLeave } from "../../shell/frame-context";
import { basedRouteHref, viewStateKey } from "../../shell/route-navigation";
import { SettingsSection } from "../../shell/settings-section";
import { settingsCompactViewport } from "../../shell/settings-frame";
import { MembersView } from "../../views/people/members/members-view";
import {
  memberRole,
  roleImpact,
  type CoreOrgRole,
  type MemberRecord,
  type MemberRefusal,
  type MembersFilters,
  type MemberTarget,
  type MemberWrite,
  type PeopleNamespace,
  type RemovalImpact,
} from "../../views/people/members/model";
import {
  PersonRecordView,
  type MemberOperation,
  type MemberOutcome,
} from "../../views/people/members/person-record-view";
import {
  changeHostRoleAction,
  changeRoleAction,
  removePersonAction,
  type RoleActionResult,
  type PersonRemovalAnswer,
} from "../actions/people";
import { membersSearch, type MembersQuery } from "./members-query";
import { words } from "./query-values";
import {
  dropResume,
  freshSignInUrl,
  pruneResumes,
  readResume,
  saveResume,
  stripResumeParam,
} from "../../shell/resume";
import {
  clearRoleResumes,
  isRoleResumeEntry,
  previewSignature,
  type RoleResumeEntry,
} from "./role-resume";
import {
  clearRemovalResumes,
  isRemovalResumeEntry,
  type RemovalResumeEntry,
  type RemovalPreviewEvidence,
} from "./removal-resume";
import {
  removalImpactFromPreview,
  removalPreviewEvidence,
  matchesRemovalPreview,
} from "./removal-preview";
import { useAddressQuery } from "./use-address-query";

function resumeRefusalText({ refusal, ...message }: MemberRefusal) {
  return { message: refusal, ...message };
}

function isCoreRole(id: string): id is CoreOrgRole {
  return id === "admin" || id === "member";
}

function isMemberResumeEntry(
  raw: unknown,
  expectedKey: string,
): raw is RoleResumeEntry | RemovalResumeEntry {
  return (
    isRoleResumeEntry(raw, expectedKey) ||
    isRemovalResumeEntry(raw, expectedKey)
  );
}

type RemovalPreview = Extract<PersonRemovalAnswer, { kind: "preview" }>;
type ShownRemoval = {
  scope: string;
  addedAt: string;
  key: string;
  evidence: RemovalPreviewEvidence;
  sent?: boolean;
};

function removalScope(
  viewer: string,
  namespace: string,
  member: Pick<MemberRecord, "id" | "added_at">,
) {
  return viewStateKey(viewer, namespace, member.id, member.added_at);
}

let pendingMemberFocus: MemberTarget | undefined;

function isRedirect(error: unknown): boolean {
  return (
    typeof error === "object" &&
    error !== null &&
    "digest" in error &&
    typeof error.digest === "string" &&
    error.digest.startsWith("NEXT_REDIRECT")
  );
}

function waitForRoleRedirect(error: unknown): Promise<never> {
  if (isRedirect(error)) return new Promise<never>(() => {});
  throw error;
}

export function MembersClient({
  namespace,
  accountId,
  viewerId,
  roles,
  hostRoleChanges,
  released,
  restrictedTo,
  webBase,
  members,
  query,
  page,
  selectedMember,
  canManage,
  canReadRegistry,
  agentDetailsUnavailable,
  membersHeader,
  membersAction,
  membersWaiting,
  memberColumns,
  hostOrdered,
  activePeopleCount,
  activeAgentsCount,
  memberRowEnd,
  membersFooter,
}: {
  namespace: PeopleNamespace;
  accountId: string;
  viewerId: string;
  roles: readonly HostRole[];
  hostRoleChanges: boolean;
  released: readonly string[];
  restrictedTo?: readonly string[] | null;
  webBase: string;
  members: readonly MemberRecord[];
  query: MembersQuery;
  page:
    | { number: number; size: number; total: number }
    | { number: number; size: number; hasNext: boolean };
  selectedMember?: MemberRecord;
  canManage: boolean;
  canReadRegistry: boolean;
  agentDetailsUnavailable: boolean;
  membersHeader?: ReactNode;
  membersAction?: ReactNode;
  membersWaiting?: ReactNode;
  memberColumns?: readonly MemberDisplayColumn[];
  hostOrdered: boolean;
  activePeopleCount: number;
  activeAgentsCount?: number;
  memberRowEnd?: Readonly<Record<string, ReactNode>>;
  membersFooter?: ReactNode;
}) {
  const t = useTranslations();
  const frame = useContext(FrameContext);
  const leaveFrame = useFrameLeave();
  const router = useRouter();
  const phone = useMedia(settingsCompactViewport);
  const [shown, changeQuery] = useAddressQuery(query, (next) =>
    membersSearch(next, selectedMember?.id),
  );
  const membersHref = basedRouteHref(webBase, "members", {
    namespace: namespace.slug,
  });

  useEffect(() => {
    if (!selectedMember) return;
    // On a document load Next patches replaceState in an effect that runs after this one.
    const timer = window.setTimeout(() => {
      const current = new URL(window.location.href);
      if (current.searchParams.get("person") === selectedMember.id) return;
      current.searchParams.set("person", selectedMember.id);
      // Pass null, not history.state, or Next's router never learns the URL.
      window.history.replaceState(null, "", current);
    }, 0);
    return () => {
      window.clearTimeout(timer);
    };
  }, [selectedMember]);

  useLayoutEffect(() => {
    const target = pendingMemberFocus;
    if (!target) return;
    pendingMemberFocus = undefined;
    if (target.namespaceId !== namespace.id) return;
    const row = document.querySelector<HTMLElement>(
      `[data-member-id="${CSS.escape(target.personId)}"]`,
    );
    if (row?.checkVisibility()) {
      row.focus();
      return;
    }
    const heading = document.querySelector<HTMLElement>("[data-pane-heading]");
    if (heading?.checkVisibility()) {
      heading.focus();
      return;
    }
    document.querySelector<HTMLElement>("[data-member-search] input")?.focus();
  }, [namespace.id, selectedMember?.id]);

  const onNavigate = (href: string) => {
    if (membersHref) {
      const membersUrl = new URL(membersHref, window.location.origin);
      const targetUrl = new URL(href, window.location.href);
      if (targetUrl.origin === membersUrl.origin) {
        const isList = targetUrl.pathname === membersUrl.pathname;
        const isRecord = targetUrl.pathname.startsWith(
          `${membersUrl.pathname}/`,
        );
        if (isList || isRecord) {
          const personId = isRecord
            ? targetUrl.searchParams.get("person")
            : selectedMember?.id;
          pendingMemberFocus = personId
            ? { namespaceId: namespace.id, personId }
            : undefined;
          const carried = new URLSearchParams(window.location.search);
          carried.delete("resume");
          carried.delete("person");
          for (const key of new Set(targetUrl.searchParams.keys())) {
            carried.delete(key);
            for (const value of targetUrl.searchParams.getAll(key)) {
              carried.append(key, value);
            }
          }
          targetUrl.search = carried.toString();
          router.push(targetUrl.href, { scroll: false });
          return;
        }
      }
    }
    void frame?.navigate?.(href);
  };
  const roleKey = useRef<
    { personId: string; role: CoreOrgRole; key: string } | undefined
  >(undefined);
  const hostRoleKey = useRef<
    { personId: string; role: string; key: string } | undefined
  >(undefined);
  const hostPreview = useRef<
    | {
        personId: string;
        role: string;
        signature: string;
        confirmation?: string;
      }
    | undefined
  >(undefined);
  const removalPreview = useRef<ShownRemoval | undefined>(undefined);
  const removalOpening = useRef<string | undefined>(undefined);
  const selectedRemovalScope = selectedMember
    ? removalScope(accountId, namespace.id, selectedMember)
    : undefined;
  const currentRemovalScope = useRef(selectedRemovalScope);
  useLayoutEffect(() => {
    currentRemovalScope.current = selectedRemovalScope;
    return () => {
      currentRemovalScope.current = undefined;
    };
  }, [selectedRemovalScope]);
  const resumeAttempt = useRef(0);
  const [resumed, setResumed] = useState<{
    id: string;
    personId: string;
    removalScope?: string;
    operation: MemberOperation;
  }>();
  const [resumeNotice, setResumeNotice] = useState<Parameters<typeof t>[0]>();

  const releasedSet = new Set(released);
  const filters: MembersFilters = {
    q: shown.q,
    role: shown.role,
    former: shown.former,
    sort: shown.sort,
  };

  function handleFiltersChange(next: MembersFilters) {
    changeQuery({
      q: words(next.q),
      role: next.role,
      former: next.former,
      sort: next.sort,
      page: 1,
    });
  }

  function noLongerInOrg(): MemberRefusal {
    return {
      refusal: "",
      messageKey: "web.people.membersClient.noLongerInOrg",
      values: { organization: namespace.name },
    };
  }

  function roleRefusal(
    result: Extract<RoleActionResult<unknown>, { ok: false }>,
  ): MemberRefusal {
    if (result.code === "viewer.changed") {
      return {
        refusal: "",
        messageKey: "web.people.roleChange.resumeAccountChanged",
      };
    }
    if (result.code === "session.fresh_sign_in_required") {
      return {
        refusal: "",
        messageKey: "web.people.roleChange.resumeFreshSignInFailed",
      };
    }
    if (result.code === "not_found.generic") return noLongerInOrg();
    return {
      refusal: result.detail ?? "",
      messageKey:
        result.messageKey ??
        (result.detail === undefined
          ? "web.people.membersClient.roleFailed"
          : undefined),
    };
  }

  function holdForFreshSignIn(
    result: Extract<RoleActionResult<unknown>, { ok: false }>,
    entry: Omit<RoleResumeEntry, "action" | "key" | "viewerId" | "made">,
  ): Promise<never> | undefined {
    if (result.code !== "session.fresh_sign_in_required" || !result.held) {
      return undefined;
    }
    const held: RoleResumeEntry = {
      ...entry,
      action: "changeRole",
      key: result.held.key,
      viewerId: result.held.person,
      made: Date.now(),
    };
    const saved = saveResume(held);
    window.location.assign(
      freshSignInUrl(
        webBase,
        saved ? { resumeKey: result.held.key } : undefined,
      ),
    );
    return new Promise<never>(() => {});
  }

  async function changeCoreRole(target: MemberTarget, role: CoreOrgRole) {
    clearRoleResumes();
    setResumeNotice(undefined);
    const idempotencyKey =
      roleKey.current?.personId === target.personId &&
      roleKey.current.role === role
        ? roleKey.current.key
        : newIdempotencyKey();
    roleKey.current = { personId: target.personId, role, key: idempotencyKey };
    const result = await changeRoleAction({
      namespace: namespace.id,
      viewerId: accountId,
      person: target.personId,
      role,
      idempotencyKey,
    }).catch(waitForRoleRedirect);
    if (!result.ok) {
      const waiting = holdForFreshSignIn(result, {
        kind: "core",
        namespaceId: namespace.id,
        personId: target.personId,
        role,
        from: selectedMember ? memberRole(selectedMember, roles) : "",
        confirm: true,
      });
      if (waiting) return waiting;
      if (result.code === "unavailable") throw new Error("unavailable");
      roleKey.current = undefined;
      return roleRefusal(result);
    }
    roleKey.current = undefined;
    router.refresh();
    return { outcome: "done" as const, person: result.value };
  }

  async function changeHostRole(
    target: MemberTarget,
    role: string,
    confirm: boolean,
  ): Promise<RoleChange | { refusal: string }> {
    clearRoleResumes();
    setResumeNotice(undefined);
    const idempotencyKey = confirm
      ? hostRoleKey.current?.personId === target.personId &&
        hostRoleKey.current.role === role
        ? hostRoleKey.current.key
        : newIdempotencyKey()
      : newIdempotencyKey();
    const shown =
      confirm &&
      hostPreview.current?.personId === target.personId &&
      hostPreview.current.role === role
        ? hostPreview.current
        : undefined;
    if (confirm) {
      hostRoleKey.current = {
        personId: target.personId,
        role,
        key: idempotencyKey,
      };
    }
    const result = await changeHostRoleAction({
      namespace: namespace.id,
      viewerId: accountId,
      person: target.personId,
      role,
      confirm,
      confirmation: shown?.confirmation,
      idempotencyKey,
    }).catch(waitForRoleRedirect);
    if (!result.ok) {
      const waiting = holdForFreshSignIn(result, {
        kind: "host",
        namespaceId: namespace.id,
        personId: target.personId,
        role,
        from: selectedMember ? memberRole(selectedMember, roles) : "",
        confirm,
        preview: shown?.signature,
        confirmation: shown?.confirmation,
      });
      if (waiting) return waiting;
      if (result.code === "unavailable") throw new Error("unavailable");
      if (confirm) hostRoleKey.current = undefined;
      return roleRefusal(result);
    }
    if (!confirm) {
      if (!result.value.applied) {
        hostPreview.current = {
          personId: target.personId,
          role,
          signature: previewSignature(result.value),
          confirmation: result.value.confirmation,
        };
        hostRoleKey.current = undefined;
      }
      return result.value;
    }
    hostRoleKey.current = undefined;
    if (result.value.applied) {
      hostPreview.current = undefined;
      router.refresh();
    } else {
      hostPreview.current = {
        personId: target.personId,
        role,
        signature: previewSignature(result.value),
        confirmation: result.value.confirmation,
      };
    }
    return result.value;
  }

  async function confirmHostRole(target: MemberTarget, role: string) {
    const receipt = await changeHostRole(target, role, true);
    if ("refusal" in receipt) return receipt;
    return receipt.applied ? { role } : { preview: receipt };
  }

  function showResumeOutcome(
    id: string,
    personId: string,
    intent: { kind: "role"; from: string; to: string },
    option: HostRole,
    outcome: MemberOutcome,
    sent?: boolean,
    retry?: () => void,
  ) {
    setResumed({
      id,
      personId,
      operation: { kind: "outcome", intent, option, outcome, sent, retry },
    });
  }

  function showResumeReview(
    key: string,
    intent: { kind: "role"; from: string; to: string },
    option: HostRole,
    member: MemberRecord,
    target: MemberTarget,
    change: RoleChange,
    previewChanged: boolean,
  ) {
    hostPreview.current = {
      personId: target.personId,
      role: intent.to,
      signature: previewSignature(change),
      confirmation: change.confirmation,
    };
    hostRoleKey.current = undefined;
    setResumed({
      id: `review:${key}`,
      personId: target.personId,
      operation: {
        kind: "role",
        intent,
        option,
        change,
        impact: roleImpact(member, change),
        previewChanged,
        confirm: () => confirmHostRole(target, intent.to),
      },
    });
  }

  async function applyResumedWrite<T>(
    entry: RoleResumeEntry,
    intent: { kind: "role"; from: string; to: string },
    option: HostRole,
    send: () => Promise<RoleActionResult<T>>,
    clearKey: () => void,
  ): Promise<T | undefined> {
    let result: RoleActionResult<T>;
    try {
      result = await send().catch(waitForRoleRedirect);
    } catch {
      showResumeOutcome(
        `unknown:${entry.key}`,
        entry.personId,
        intent,
        option,
        { kind: "unknown", messageKey: "web.people.roleChange.resumeNoAnswer" },
        true,
      );
      return undefined;
    }
    if (!result.ok && result.code === "unavailable") {
      showResumeOutcome(
        `unknown:${entry.key}`,
        entry.personId,
        intent,
        option,
        { kind: "unknown", messageKey: "web.people.roleChange.resumeNoAnswer" },
        true,
      );
      return undefined;
    }
    dropResume(entry.key);
    stripResumeParam();
    clearKey();
    if (!result.ok) {
      showResumeOutcome(
        `refused:${entry.key}`,
        entry.personId,
        intent,
        option,
        {
          kind: "refused",
          ...resumeRefusalText(roleRefusal(result)),
        },
        true,
      );
      return undefined;
    }
    return result.value;
  }

  async function resumeCoreRole(
    entry: RoleResumeEntry,
    target: MemberTarget,
    intent: { kind: "role"; from: string; to: string },
    option: HostRole,
  ) {
    if (!isCoreRole(entry.role)) return;
    const role = entry.role;
    roleKey.current = { personId: entry.personId, role, key: entry.key };
    setResumed({
      id: `saving:${entry.key}`,
      personId: target.personId,
      operation: { kind: "saving", intent, option },
    });
    const sentEntry: RoleResumeEntry = { ...entry, sent: true };
    saveResume(sentEntry);
    const value = await applyResumedWrite(
      entry,
      intent,
      option,
      () =>
        changeRoleAction({
          namespace: namespace.id,
          viewerId: accountId,
          person: target.personId,
          role,
          idempotencyKey: entry.key,
        }),
      () => {
        roleKey.current = undefined;
      },
    );
    if (!value) return;
    if (value.id !== target.personId) {
      showResumeOutcome(
        `refused:${entry.key}`,
        target.personId,
        intent,
        option,
        {
          kind: "refused",
          messageKey: "web.people.roleChange.resumeUnavailable",
        },
        true,
      );
      return;
    }
    router.refresh();
    setResumed({
      id: `done:${entry.key}`,
      personId: target.personId,
      operation: { kind: "done", intent, option },
    });
  }

  async function resumeHostRole(
    entry: RoleResumeEntry,
    target: MemberTarget,
    intent: { kind: "role"; from: string; to: string },
    option: HostRole,
    member: MemberRecord,
  ) {
    resumeAttempt.current += 1;
    const attempt = String(resumeAttempt.current);
    setResumed({
      id: `loading:${entry.key}:${attempt}`,
      personId: target.personId,
      operation: { kind: "loading", intent, option },
    });
    const previewKey = entry.confirm ? newIdempotencyKey() : entry.key;
    let previewResult: RoleActionResult<RoleChange>;
    const retryPreview = () => {
      void resumeHostRole(entry, target, intent, option, member);
    };
    try {
      previewResult = await changeHostRoleAction({
        namespace: namespace.id,
        viewerId: accountId,
        person: target.personId,
        role: entry.role,
        confirm: false,
        idempotencyKey: previewKey,
      }).catch(waitForRoleRedirect);
    } catch {
      showResumeOutcome(
        `preview-failed:${entry.key}:${attempt}`,
        target.personId,
        intent,
        option,
        {
          kind: "failed",
          messageKey: "web.people.roleChange.resumePreviewFailed",
        },
        false,
        retryPreview,
      );
      return;
    }
    if (!previewResult.ok && previewResult.code === "unavailable") {
      showResumeOutcome(
        `preview-failed:${entry.key}:${attempt}`,
        target.personId,
        intent,
        option,
        {
          kind: "failed",
          messageKey: "web.people.roleChange.resumePreviewFailed",
        },
        false,
        retryPreview,
      );
      return;
    }
    if (!previewResult.ok || previewResult.value.applied) {
      dropResume(entry.key);
      stripResumeParam();
      showResumeOutcome(
        `preview-refused:${entry.key}`,
        target.personId,
        intent,
        option,
        {
          kind: "refused",
          ...(!previewResult.ok
            ? resumeRefusalText(roleRefusal(previewResult))
            : { messageKey: "web.people.roleChange.resumeUnavailable" }),
        },
      );
      return;
    }
    const freshPreview = previewResult.value;
    if (!entry.confirm || previewSignature(freshPreview) !== entry.preview) {
      dropResume(entry.key);
      stripResumeParam();
      showResumeReview(
        entry.key,
        intent,
        option,
        member,
        target,
        freshPreview,
        entry.confirm,
      );
      return;
    }
    hostRoleKey.current = {
      personId: entry.personId,
      role: entry.role,
      key: entry.key,
    };
    setResumed({
      id: `saving:${entry.key}:${attempt}`,
      personId: target.personId,
      operation: { kind: "saving", intent, option },
    });
    const sentEntry: RoleResumeEntry = { ...entry, sent: true };
    saveResume(sentEntry);
    const applied = await applyResumedWrite(
      entry,
      intent,
      option,
      () =>
        changeHostRoleAction({
          namespace: namespace.id,
          viewerId: accountId,
          person: target.personId,
          role: entry.role,
          confirm: true,
          confirmation: entry.confirmation,
          idempotencyKey: entry.key,
        }),
      () => {
        hostRoleKey.current = undefined;
      },
    );
    if (!applied) return;
    if (!applied.applied) {
      showResumeReview(
        entry.key,
        intent,
        option,
        member,
        target,
        applied,
        true,
      );
      return;
    }
    hostPreview.current = undefined;
    router.refresh();
    setResumed({
      id: `done:${entry.key}`,
      personId: target.personId,
      operation: { kind: "done", intent, option },
    });
  }

  function removalRefusal(
    result: Extract<RoleActionResult<unknown>, { ok: false }>,
    sent?: boolean,
  ): MemberRefusal {
    if (result.code === "viewer.changed") {
      return {
        refusal: "",
        messageKey: sent
          ? "web.people.removal.resumeCheckMember"
          : "web.people.removal.resumeAccountChanged",
      };
    }
    if (result.code === "session.fresh_sign_in_required") {
      return {
        refusal: "",
        messageKey: "web.people.removal.resumeFreshSignInFailed",
      };
    }
    if (result.code === "not_found.generic") return noLongerInOrg();
    if (result.code === "person.membership_changed") {
      return {
        refusal: result.detail ?? "",
        messageKey:
          result.detail === undefined
            ? "web.people.removal.resumeUnavailable"
            : undefined,
      };
    }
    return {
      refusal: result.detail ?? "",
      messageKey:
        result.messageKey ??
        (result.detail === undefined
          ? "web.people.membersClient.removalFailed"
          : undefined),
    };
  }

  async function adaptRemovalConfirm(target: MemberTarget) {
    const receipt = await confirmRemoval(target);
    return "refusal" in receipt || "impact" in receipt ? receipt : {};
  }

  async function runRemovalResume(entry: RemovalResumeEntry) {
    const finishWithNotice = (text: Parameters<typeof t>[0]) => {
      dropResume(entry.key);
      stripResumeParam();
      setResumeNotice(text);
    };
    const intent = { kind: "removal" as const };
    const scope = removalScope(entry.viewerId, entry.namespaceId, {
      id: entry.personId,
      added_at: entry.addedAt,
    });
    const resumeRemoval = (id: string, operation: MemberOperation) => {
      if (scope === currentRemovalScope.current) {
        setResumed({
          id,
          personId: entry.personId,
          removalScope: scope,
          operation,
        });
      }
    };
    if (entry.viewerId !== accountId) {
      finishWithNotice(
        entry.sent
          ? "web.people.removal.resumeCheckMember"
          : "web.people.removal.resumeAccountChanged",
      );
      return;
    }
    if (entry.namespaceId !== namespace.id) {
      finishWithNotice(
        entry.sent
          ? "web.people.removal.resumeCheckMember"
          : "web.people.removal.resumeUnavailable",
      );
      return;
    }
    if (
      !selectedMember ||
      selectedMember.id !== entry.personId ||
      selectedMember.added_at !== entry.addedAt
    ) {
      finishWithNotice(
        entry.sent
          ? "web.people.removal.resumeCheckMember"
          : "web.people.removal.resumeUnavailable",
      );
      return;
    }
    if (selectedMember.removed_at) {
      if (entry.sent) {
        dropResume(entry.key);
        stripResumeParam();
        resumeRemoval(`done:${entry.key}`, { kind: "done", intent });
      } else {
        finishWithNotice("web.people.removal.resumeUnavailable");
      }
      return;
    }
    if (!canManage && selectedMember.id !== viewerId) {
      finishWithNotice(
        entry.sent
          ? "web.people.removal.resumeCheckMember"
          : "web.people.removal.resumeUnavailable",
      );
      return;
    }
    const target: MemberTarget = {
      namespaceId: namespace.id,
      personId: selectedMember.id,
    };
    resumeAttempt.current += 1;
    const attempt = String(resumeAttempt.current);
    resumeRemoval(`loading:${entry.key}:${attempt}`, {
      kind: "loading",
      intent,
      resumed: true,
    });
    const expireRemovalResume = () => {
      finishWithNotice(
        entry.sent
          ? "web.people.removal.resumeCheckMember"
          : "web.people.removal.resumeUnavailable",
      );
    };
    const retryPreview = () => {
      const latest = readResume(entry.key, isRemovalResumeEntry);
      if (!latest) {
        expireRemovalResume();
        return;
      }
      const url = new URL(window.location.href);
      url.searchParams.set("resume", latest.key);
      url.searchParams.set("person", latest.personId);
      window.location.assign(url.href);
    };
    const dismissPreview = () => {
      dropResume(entry.key);
      stripResumeParam();
      removalPreview.current = undefined;
      setResumed(undefined);
    };
    const confirm = () => adaptRemovalConfirm(target);
    const showReplacement = (preview: RemovalPreview) => {
      if (scope !== currentRemovalScope.current) return;
      removalPreview.current = {
        scope,
        addedAt: entry.addedAt,
        key: entry.key,
        evidence: removalPreviewEvidence(preview),
      };
      dropResume(entry.key);
      stripResumeParam();
      const impact = removalImpactFromPreview(preview, selectedMember);
      resumeRemoval(`review:${entry.key}`, {
        kind: "removal",
        intent,
        impact,
        previewChanged: true,
        outcome: impact.refusal
          ? { kind: "refused", message: impact.refusal }
          : undefined,
        confirm,
      });
    };

    let impact: RemovalImpact = {};
    if (entry.confirmation === undefined && !entry.sent) {
      let previewResult: Awaited<ReturnType<typeof removePersonAction>>;
      try {
        previewResult = await removePersonAction({
          namespace: namespace.id,
          viewerId: accountId,
          person: target.personId,
          idempotencyKey: newIdempotencyKey(),
        }).catch(waitForRoleRedirect);
      } catch {
        previewResult = undefined;
      }
      if (
        !previewResult ||
        (!previewResult.ok && previewResult.code === "unavailable")
      ) {
        resumeRemoval(`preview-failed:${entry.key}:${attempt}`, {
          kind: "outcome",
          intent,
          outcome: {
            kind: "failed",
            messageKey:
              "web.people.personRecordView.couldntCheckWhatThisRemoval",
          },
          retry: retryPreview,
          dismiss: dismissPreview,
        });
        return;
      }
      if (!previewResult.ok || previewResult.value.kind !== "preview") {
        dropResume(entry.key);
        stripResumeParam();
        if (!previewResult.ok && previewResult.code === "person.users_file") {
          resumeRemoval(`users-file:${entry.key}`, {
            kind: "removal",
            intent,
            impact: {
              refusalCode: previewResult.code,
              refusal: previewResult.detail,
            },
            confirm: () => Promise.resolve({ refusal: "" }),
          });
          return;
        }
        resumeRemoval(`preview-refused:${entry.key}`, {
          kind: "outcome",
          intent,
          outcome: {
            kind: "refused",
            ...(!previewResult.ok
              ? resumeRefusalText(removalRefusal(previewResult, entry.sent))
              : { messageKey: "web.people.removal.resumeUnavailable" }),
          },
        });
        return;
      }
      if (!matchesRemovalPreview(entry, previewResult.value)) {
        showReplacement(previewResult.value);
        return;
      }
      impact = removalImpactFromPreview(previewResult.value, selectedMember);
    }
    const latest = readResume(entry.key, isRemovalResumeEntry);
    if (scope !== currentRemovalScope.current) return;
    if (
      !latest ||
      latest.viewerId !== entry.viewerId ||
      latest.namespaceId !== entry.namespaceId ||
      latest.personId !== entry.personId ||
      latest.addedAt !== entry.addedAt ||
      latest.confirmation !== entry.confirmation ||
      latest.signature !== entry.signature
    ) {
      expireRemovalResume();
      return;
    }
    const sentEntry: RemovalResumeEntry = { ...latest, sent: true };
    saveResume(sentEntry);
    const self = target.personId === viewerId;
    const restore = self ? leaveFrame() : undefined;
    let result: Awaited<ReturnType<typeof removePersonAction>>;
    try {
      result = await removePersonAction({
        namespace: namespace.id,
        viewerId: accountId,
        person: target.personId,
        confirm: true,
        addedAt: latest.addedAt,
        confirmation: latest.confirmation,
        idempotencyKey: latest.key,
      }).catch(waitForRoleRedirect);
    } catch {
      result = undefined;
    }
    if (!result || (!result.ok && result.code === "unavailable")) {
      restore?.();
      resumeRemoval(`unknown:${latest.key}:${attempt}`, {
        kind: "removal",
        intent,
        impact,
        outcome: {
          kind: "unknown",
          messageKey: "web.people.removal.resumeNoAnswer",
        },
        confirm,
      });
      return;
    }
    if (result.ok && result.value.kind === "preview") {
      restore?.();
      showReplacement(result.value);
      return;
    }
    dropResume(entry.key);
    stripResumeParam();
    if (!result.ok) {
      restore?.();
      removalPreview.current = undefined;
      if (result.code === "person.membership_changed") {
        router.refresh();
        resumeRemoval(`membership-changed:${entry.key}`, {
          kind: "outcome",
          intent,
          outcome: {
            kind: "refused",
            ...resumeRefusalText(removalRefusal(result, true)),
          },
        });
        return;
      }
      if (result.code === "person.users_file") {
        resumeRemoval(`users-file:${entry.key}`, {
          kind: "removal",
          intent,
          impact: { refusalCode: result.code, refusal: result.detail },
          confirm,
        });
        return;
      }
      resumeRemoval(`refused:${entry.key}`, {
        kind: "removal",
        intent,
        impact,
        outcome: {
          kind: "refused",
          ...resumeRefusalText(removalRefusal(result, true)),
        },
        confirm,
      });
      return;
    }
    removalPreview.current = undefined;
    if (result.value.kind === "left") {
      window.location.replace(result.value.href);
      return;
    }
    router.refresh();
    resumeRemoval(`done:${entry.key}`, { kind: "done", intent });
  }

  const runResume = useEffectEvent(() => {
    pruneResumes();
    const key = new URL(window.location.href).searchParams.get("resume");
    if (key === null) return;
    const entry = readResume(key, isMemberResumeEntry);
    if (!entry) {
      stripResumeParam();
      return;
    }
    if (entry.action === "removePerson") {
      void runRemovalResume(entry);
      return;
    }
    const finishWithNotice = (text: Parameters<typeof t>[0]) => {
      dropResume(key);
      stripResumeParam();
      setResumeNotice(text);
    };
    if (entry.viewerId !== accountId) {
      finishWithNotice(
        entry.sent
          ? "web.people.roleChange.resumeCheckMember"
          : "web.people.roleChange.resumeAccountChanged",
      );
      return;
    }
    if (entry.namespaceId !== namespace.id) {
      finishWithNotice(
        entry.sent
          ? "web.people.roleChange.resumeCheckMember"
          : "web.people.roleChange.resumeNamespaceChanged",
      );
      return;
    }
    if (!selectedMember || selectedMember.id !== entry.personId) {
      finishWithNotice(
        entry.sent
          ? "web.people.roleChange.resumeCheckMember"
          : "web.people.roleChange.resumeUnavailable",
      );
      return;
    }
    const option = releasedRoles(roles, releasedSet).find(
      ({ id }) => id === entry.role,
    );
    const currentRole = memberRole(selectedMember, roles);
    const intent = {
      kind: "role" as const,
      from: entry.from,
      to: entry.role,
    };
    if (entry.sent && currentRole === entry.role) {
      dropResume(key);
      stripResumeParam();
      setResumed({
        id: `done:${entry.key}`,
        personId: selectedMember.id,
        operation: { kind: "done", intent, ...(option && { option }) },
      });
      return;
    }
    if (selectedMember.removed_at || !canManage || !option) {
      finishWithNotice(
        entry.sent
          ? "web.people.roleChange.resumeCheckMember"
          : "web.people.roleChange.resumeUnavailable",
      );
      return;
    }
    if (!entry.sent && currentRole === entry.role) {
      finishWithNotice("web.people.roleChange.resumeAlreadySet");
      return;
    }
    if (entry.from !== currentRole) {
      finishWithNotice(
        entry.sent
          ? "web.people.roleChange.resumeCheckMember"
          : "web.people.roleChange.resumeRoleChanged",
      );
      return;
    }
    const target: MemberTarget = {
      namespaceId: namespace.id,
      personId: selectedMember.id,
    };
    if (entry.kind === "core") {
      if (!isCoreRole(currentRole) || !isCoreRole(entry.role)) {
        finishWithNotice(
          entry.sent
            ? "web.people.roleChange.resumeCheckMember"
            : "web.people.roleChange.resumeRoleChanged",
        );
        return;
      }
      void resumeCoreRole(entry, target, intent, option);
      return;
    }
    if (!hostRoleChanges) {
      finishWithNotice(
        entry.sent
          ? "web.people.roleChange.resumeCheckMember"
          : "web.people.roleChange.resumeUnavailable",
      );
      return;
    }
    void resumeHostRole(entry, target, intent, option, selectedMember);
  });

  useEffect(() => {
    const timer = setTimeout(() => {
      runResume();
    });
    return () => {
      clearTimeout(timer);
    };
  }, []);

  async function previewRemoval(target: MemberTarget): Promise<RemovalImpact> {
    if (
      !selectedMember ||
      selectedMember.id !== target.personId ||
      selectedMember.removed_at ||
      (!canManage && target.personId !== viewerId)
    ) {
      return {
        refusal: t("web.people.personRecordView.couldntCheckWhatThisRemoval"),
      };
    }
    const scope = removalScope(accountId, target.namespaceId, selectedMember);
    const opening = newIdempotencyKey();
    removalOpening.current = opening;
    removalPreview.current = undefined;
    clearRemovalResumes(accountId, namespace.id);
    setResumeNotice(undefined);
    const result = await removePersonAction({
      namespace: target.namespaceId,
      viewerId: accountId,
      person: target.personId,
      idempotencyKey: opening,
    }).catch(waitForRoleRedirect);
    if (!result || !result.ok) {
      if (!result || result.code === "unavailable") {
        throw new Error(result?.code ?? "unavailable");
      }
      if (result.code === "not_found.generic") {
        return {
          refusal: t("web.people.membersClient.noLongerInOrg", {
            organization: `\u2068${namespace.name}\u2069`,
          }),
        };
      }
      return {
        refusalCode: result.code,
        refusal: result.messageKey
          ? t(result.messageKey, { brand: t("brand") })
          : (result.detail ??
            t("web.people.personRecordView.couldntCheckWhatThisRemoval")),
      };
    }
    if (result.value.kind !== "preview") {
      throw new Error("server.invalid_answer");
    }
    if (
      scope === currentRemovalScope.current &&
      removalOpening.current === opening
    ) {
      removalPreview.current = {
        scope,
        addedAt: selectedMember.added_at,
        key: newIdempotencyKey(),
        evidence: removalPreviewEvidence(result.value),
      };
    }
    return removalImpactFromPreview(result.value, selectedMember);
  }

  async function confirmRemoval(
    target: MemberTarget,
  ): Promise<MemberWrite | { impact: RemovalImpact }> {
    const shown = removalPreview.current;
    if (
      !shown ||
      !selectedMember ||
      selectedMember.id !== target.personId ||
      shown.scope !==
        removalScope(accountId, target.namespaceId, selectedMember) ||
      shown.scope !== currentRemovalScope.current
    ) {
      return {
        refusal: "",
        messageKey: "web.people.removal.resumeUnavailable",
      };
    }
    const replacePreview = (preview: RemovalPreview) => {
      if (removalPreview.current === shown) {
        removalPreview.current = {
          ...shown,
          sent: undefined,
          evidence: removalPreviewEvidence(preview),
        };
      }
      return { impact: removalImpactFromPreview(preview, selectedMember) };
    };
    if (shown.evidence.confirmation === undefined && !shown.sent) {
      let previewResult: Awaited<ReturnType<typeof removePersonAction>>;
      try {
        previewResult = await removePersonAction({
          namespace: target.namespaceId,
          viewerId: accountId,
          person: target.personId,
          idempotencyKey: newIdempotencyKey(),
        });
      } catch (error) {
        if (isRedirect(error)) {
          return new Promise<MemberWrite>(() => {});
        }
        return {
          refusal: "",
          messageKey: "web.people.personRecordView.couldntCheckWhatThisRemoval",
        };
      }
      if (!previewResult || !previewResult.ok) {
        if (previewResult?.code === "not_found.generic") return noLongerInOrg();
        if (previewResult?.code === "person.users_file") {
          return {
            impact: {
              refusalCode: previewResult.code,
              refusal: previewResult.detail,
            },
          };
        }
        if (!previewResult || previewResult.code === "unavailable") {
          return {
            refusal: "",
            messageKey:
              "web.people.personRecordView.couldntCheckWhatThisRemoval",
          };
        }
        return {
          refusal: previewResult.detail ?? "",
          messageKey:
            previewResult.messageKey ??
            (previewResult.detail === undefined
              ? "web.people.personRecordView.couldntCheckWhatThisRemoval"
              : undefined),
        };
      }
      if (previewResult.value.kind !== "preview") {
        return {
          refusal: "",
          messageKey: "web.people.personRecordView.couldntCheckWhatThisRemoval",
        };
      }
      if (!matchesRemovalPreview(shown.evidence, previewResult.value)) {
        return replacePreview(previewResult.value);
      }
    }

    if (
      removalPreview.current !== shown ||
      shown.scope !== currentRemovalScope.current
    ) {
      return {
        refusal: "",
        messageKey: "web.people.removal.resumeUnavailable",
      };
    }
    const { addedAt, key: idempotencyKey } = shown;
    const { confirmation } = shown.evidence;
    const self = target.personId === viewerId;
    const restore = self ? leaveFrame() : undefined;
    try {
      const result = await removePersonAction({
        namespace: target.namespaceId,
        viewerId: accountId,
        person: target.personId,
        confirm: true,
        addedAt,
        confirmation,
        idempotencyKey,
      });
      if (result?.ok && result.value.kind === "preview") {
        restore?.();
        return replacePreview(result.value);
      }
      if (!result) throw new Error("unavailable");
      if (!result.ok) {
        restore?.();
        if (result.code === "person.users_file") {
          return {
            impact: { refusalCode: result.code, refusal: result.detail },
          };
        }
        if (result.code === "session.fresh_sign_in_required" && result.held) {
          clearRemovalResumes(accountId, namespace.id);
          let saved = false;
          if (addedAt) {
            const resumeEntry: RemovalResumeEntry = {
              action: "removePerson",
              key: result.held.key,
              viewerId: result.held.person,
              namespaceId: namespace.id,
              personId: target.personId,
              addedAt,
              ...shown.evidence,
              made: Date.now(),
            };
            saved = saveResume(resumeEntry);
          }
          window.location.assign(
            freshSignInUrl(webBase, {
              resumeKey: saved ? result.held.key : undefined,
              purpose: self ? "leave-organization" : undefined,
            }),
          );
          return await new Promise<MemberWrite>(() => {});
        }
        if (result.code === "unavailable") throw new Error("unavailable");
        if (removalPreview.current === shown) {
          removalPreview.current = { ...shown, key: newIdempotencyKey() };
        }
        if (result.code === "person.membership_changed") {
          removalPreview.current = undefined;
          const refusal = removalRefusal(result);
          router.refresh();
          setResumed({
            id: `membership-changed:${idempotencyKey}`,
            personId: target.personId,
            removalScope: shown.scope,
            operation: {
              kind: "outcome",
              intent: { kind: "removal" },
              outcome: {
                kind: "refused",
                ...resumeRefusalText(refusal),
              },
            },
          });
          return refusal;
        }
        return removalRefusal(result);
      }
      if (removalPreview.current === shown) removalPreview.current = undefined;
      if (result.value.kind === "left") {
        window.location.replace(result.value.href);
        return await new Promise<MemberWrite>(() => {});
      }
      router.refresh();
      return { outcome: "done" };
    } catch (error) {
      if (isRedirect(error)) return new Promise<MemberWrite>(() => {});
      restore?.();
      if (removalPreview.current === shown) {
        removalPreview.current = { ...shown, sent: true };
      }
      throw error;
    }
  }

  function renderFrame(body: ReactNode, headerAction: ReactNode) {
    return (
      <SettingsSection
        width="list"
        headerAction={headerAction}
        title={t("web.people.membersClient.members")}
        hideHeading={phone && Boolean(selectedMember)}
      >
        {resumeNotice && (
          <Notice role="status" tone="warning">
            {t(resumeNotice)}
          </Notice>
        )}
        {agentDetailsUnavailable && (
          <OutcomeLine
            outcome={{
              kind: "failed",
              message: t("web.people.membersClient.agentDetailsUnavailable"),
            }}
            onRetry={() => {
              router.refresh();
            }}
          />
        )}
        {body}
      </SettingsSection>
    );
  }

  return (
    <MembersView
      namespace={namespace}
      viewerId={viewerId}
      roles={roles}
      released={releasedSet}
      restrictedTo={restrictedTo}
      webBase={webBase}
      onNavigate={onNavigate}
      members={members}
      phone={phone}
      filters={filters}
      onFiltersChange={handleFiltersChange}
      page={{ ...page, number: shown.page }}
      onPageChange={(nextPage) => {
        changeQuery({ page: nextPage });
      }}
      selectedMemberId={selectedMember?.id}
      membersHeader={membersHeader}
      membersAction={membersAction}
      membersWaiting={membersWaiting}
      memberColumns={memberColumns}
      renderFrame={renderFrame}
      hostOrdered={hostOrdered}
      activePeopleCount={activePeopleCount}
      activeAgentsCount={activeAgentsCount}
      canReadRegistry={canReadRegistry}
      memberRowEnd={memberRowEnd}
      membersFooter={membersFooter}
    >
      {selectedMember && (
        <PersonRecordView
          namespace={namespace}
          viewerId={viewerId}
          roles={roles}
          released={releasedSet}
          restrictedTo={restrictedTo}
          webBase={webBase}
          onNavigate={onNavigate}
          member={selectedMember}
          factsFromHost={memberColumns}
          phone={phone}
          canManage={canManage}
          canReadRegistry={canReadRegistry}
          resumed={
            resumed?.personId === selectedMember.id &&
            (resumed.removalScope === undefined ||
              resumed.removalScope === selectedRemovalScope)
              ? resumed
              : undefined
          }
          roleChange={{
            core: changeCoreRole,
            ...(hostRoleChanges && { host: changeHostRole }),
          }}
          removal={{
            preview: previewRemoval,
            confirm: confirmRemoval,
          }}
        />
      )}
    </MembersView>
  );
}
