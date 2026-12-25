"use client";

import { useTranslations } from "#translator";
import { useMedia } from "@lorebay/ui/goal-live-road";
import { Notice } from "@lorebay/ui/notice";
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

import { releasedRoles, type HostRole, type RoleChange } from "../../host";
import { newIdempotencyKey } from "../../shell/action-result";
import { FrameContext } from "../../shell/frame-context";
import { basedRouteHref } from "../../shell/route-navigation";
import { SettingsSection } from "../../shell/settings-section";
import { settingsCompactViewport } from "../../shell/settings-frame";
import { MembersView } from "../../views/people/members/members-view";
import {
  memberRole,
  roleImpact,
  type CoreOrgRole,
  type MemberRecord,
  type MembersFilters,
  type MemberTarget,
  type MemberWrite,
  type PeopleNamespace,
} from "../../views/people/members/model";
import {
  PersonRecordView,
  type MemberOperation,
} from "../../views/people/members/person-record-view";
import {
  changeHostRoleAction,
  changeRoleAction,
  removePersonAction,
  type RoleActionResult,
} from "../actions/people";
import { membersSearch, type MembersQuery } from "./members-query";
import { words } from "./query-values";
import {
  clearRoleResumes,
  dropRoleResume,
  freshRoleSignInUrl,
  previewSignature,
  pruneRoleResumes,
  readRoleResume,
  saveRoleResume,
  stripRoleResumeParam,
  type RoleResumeEntry,
} from "./role-resume";
import { useAddressQuery } from "./use-address-query";

function isCoreRole(id: string): id is CoreOrgRole {
  return id === "admin" || id === "member";
}

let pendingMemberFocus: string | undefined;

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
  membersHeader,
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
  membersHeader?: ReactNode;
  memberRowEnd?: Readonly<Record<string, ReactNode>>;
  membersFooter?: ReactNode;
}) {
  const t = useTranslations();
  const frame = useContext(FrameContext);
  const router = useRouter();
  const phone = useMedia(settingsCompactViewport);
  const [shown, changeQuery] = useAddressQuery(query, membersSearch);
  const membersHref = basedRouteHref(webBase, "members", {
    namespace: namespace.slug,
  });

  useLayoutEffect(() => {
    const username = pendingMemberFocus;
    if (!username) return;
    pendingMemberFocus = undefined;
    const row = document.querySelector<HTMLElement>(
      `[data-member="${CSS.escape(username)}"]`,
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
    document
      .querySelector<HTMLElement>('[aria-label="Find a member by name"]')
      ?.focus();
  }, [selectedMember?.username]);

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
          pendingMemberFocus = isRecord
            ? decodeURIComponent(
                targetUrl.pathname.slice(membersUrl.pathname.length + 1),
              )
            : selectedMember?.username;
          if (!targetUrl.search && window.location.search) {
            const carried = new URLSearchParams(window.location.search);
            carried.delete("resume");
            targetUrl.search = carried.toString();
          }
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
    { personId: string; role: string; signature: string } | undefined
  >(undefined);
  const removeKey = useRef<{ personId: string; key: string } | undefined>(
    undefined,
  );
  const [resumed, setResumed] = useState<{
    id: string;
    operation: MemberOperation;
  }>();
  const [resumeNotice, setResumeNotice] = useState<string>();

  const releasedSet = new Set(released);
  const filters: MembersFilters = {
    q: shown.q,
    role: shown.role,
    former: shown.former,
  };

  function handleFiltersChange(next: MembersFilters) {
    changeQuery({
      q: words(next.q),
      role: next.role,
      former: next.former ? true : undefined,
      page: 1,
    });
  }

  function roleRefusal(code: string, detail?: string) {
    if (code === "viewer.changed") {
      return { refusal: t("web.people.roleChange.resumeAccountChanged") };
    }
    if (code === "session.fresh_sign_in_required") {
      return {
        refusal: t("web.people.roleChange.resumeFreshSignInFailed"),
      };
    }
    return {
      refusal:
        code === "not_found.generic"
          ? `This person is no longer in ${namespace.name}.`
          : (detail ?? "The role couldn’t be changed."),
    };
  }

  function holdForFreshSignIn(
    result: Extract<RoleActionResult<unknown>, { ok: false }>,
    entry: Omit<RoleResumeEntry, "action" | "key" | "viewerId" | "made">,
  ): Promise<never> | undefined {
    if (result.code !== "session.fresh_sign_in_required" || !result.held) {
      return undefined;
    }
    const saved = saveRoleResume({
      ...entry,
      action: "changeRole",
      key: result.held.key,
      viewerId: result.held.person,
      made: Date.now(),
    });
    window.location.assign(
      freshRoleSignInUrl(webBase, saved ? result.held.key : undefined),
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
      return roleRefusal(result.code, result.detail);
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
      idempotencyKey,
    }).catch(waitForRoleRedirect);
    if (!result.ok) {
      const preview =
        confirm &&
        hostPreview.current?.personId === target.personId &&
        hostPreview.current.role === role
          ? hostPreview.current.signature
          : undefined;
      const waiting = holdForFreshSignIn(result, {
        kind: "host",
        namespaceId: namespace.id,
        personId: target.personId,
        role,
        from: selectedMember ? memberRole(selectedMember, roles) : "",
        confirm,
        preview,
      });
      if (waiting) return waiting;
      if (result.code === "unavailable") throw new Error("unavailable");
      if (confirm) hostRoleKey.current = undefined;
      return roleRefusal(result.code, result.detail);
    }
    if (!confirm) {
      if (!result.value.applied) {
        hostPreview.current = {
          personId: target.personId,
          role,
          signature: previewSignature(result.value),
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
    intent: { kind: "role"; from: string; to: string },
    option: HostRole,
    outcome:
      | { kind: "unknown"; message: string }
      | { kind: "failed"; message: string }
      | { kind: "refused"; message: string },
    sent?: boolean,
  ) {
    setResumed({
      id,
      operation: { kind: "outcome", intent, option, outcome, sent },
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
    };
    hostRoleKey.current = undefined;
    setResumed({
      id: `review:${key}`,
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
        intent,
        option,
        { kind: "unknown", message: t("web.people.roleChange.resumeNoAnswer") },
        true,
      );
      return undefined;
    }
    if (!result.ok && result.code === "unavailable") {
      showResumeOutcome(
        `unknown:${entry.key}`,
        intent,
        option,
        { kind: "unknown", message: t("web.people.roleChange.resumeNoAnswer") },
        true,
      );
      return undefined;
    }
    dropRoleResume(entry.key);
    stripRoleResumeParam();
    clearKey();
    if (!result.ok) {
      showResumeOutcome(
        `refused:${entry.key}`,
        intent,
        option,
        {
          kind: "refused",
          message: roleRefusal(result.code, result.detail).refusal,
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
      operation: { kind: "saving", intent, option },
    });
    saveRoleResume({ ...entry, sent: true });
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
        intent,
        option,
        {
          kind: "refused",
          message: t("web.people.roleChange.resumeUnavailable"),
        },
        true,
      );
      return;
    }
    router.refresh();
    setResumed({
      id: `done:${entry.key}`,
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
    if (!entry.sent) {
      setResumed({
        id: `loading:${entry.key}`,
        operation: { kind: "loading", intent, option },
      });
      const previewKey = entry.confirm ? newIdempotencyKey() : entry.key;
      let previewResult: RoleActionResult<RoleChange>;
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
        showResumeOutcome(`preview-failed:${entry.key}`, intent, option, {
          kind: "failed",
          message: t("web.people.roleChange.resumeNoAnswer"),
        });
        return;
      }
      if (!previewResult.ok && previewResult.code === "unavailable") {
        showResumeOutcome(`preview-failed:${entry.key}`, intent, option, {
          kind: "failed",
          message: t("web.people.roleChange.resumeNoAnswer"),
        });
        return;
      }
      if (!previewResult.ok || previewResult.value.applied) {
        dropRoleResume(entry.key);
        stripRoleResumeParam();
        showResumeOutcome(`preview-refused:${entry.key}`, intent, option, {
          kind: "refused",
          message: !previewResult.ok
            ? roleRefusal(previewResult.code, previewResult.detail).refusal
            : t("web.people.roleChange.resumeUnavailable"),
        });
        return;
      }
      const freshPreview = previewResult.value;
      if (!entry.confirm || previewSignature(freshPreview) !== entry.preview) {
        dropRoleResume(entry.key);
        stripRoleResumeParam();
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
    }
    hostRoleKey.current = {
      personId: entry.personId,
      role: entry.role,
      key: entry.key,
    };
    setResumed({
      id: `saving:${entry.key}`,
      operation: { kind: "saving", intent, option },
    });
    saveRoleResume({ ...entry, sent: true });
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
      operation: { kind: "done", intent, option },
    });
  }

  const runResume = useEffectEvent(() => {
    pruneRoleResumes();
    const key = new URL(window.location.href).searchParams.get("resume");
    if (key === null) return;
    const entry = readRoleResume(key);
    if (!entry) {
      stripRoleResumeParam();
      return;
    }
    const finishWithNotice = (text: string) => {
      dropRoleResume(key);
      stripRoleResumeParam();
      setResumeNotice(text);
    };
    if (entry.viewerId !== accountId) {
      finishWithNotice(
        entry.sent
          ? t("web.people.roleChange.resumeCheckMember")
          : t("web.people.roleChange.resumeAccountChanged"),
      );
      return;
    }
    if (entry.namespaceId !== namespace.id) {
      finishWithNotice(
        entry.sent
          ? t("web.people.roleChange.resumeCheckMember")
          : t("web.people.roleChange.resumeNamespaceChanged"),
      );
      return;
    }
    if (!selectedMember) {
      finishWithNotice(
        entry.sent
          ? t("web.people.roleChange.resumeCheckMember")
          : t("web.people.roleChange.resumeUnavailable"),
      );
      return;
    }
    if (selectedMember.id !== entry.personId) {
      if (entry.sent) {
        stripRoleResumeParam();
      } else {
        finishWithNotice(t("web.people.roleChange.resumeUnavailable"));
      }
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
      dropRoleResume(key);
      stripRoleResumeParam();
      setResumed({
        id: `done:${entry.key}`,
        operation: { kind: "done", intent, ...(option && { option }) },
      });
      return;
    }
    if (selectedMember.removed_at || !canManage || !option) {
      finishWithNotice(
        entry.sent
          ? t("web.people.roleChange.resumeCheckMember")
          : t("web.people.roleChange.resumeUnavailable"),
      );
      return;
    }
    if (!entry.sent && currentRole === entry.role) {
      finishWithNotice(t("web.people.roleChange.resumeAlreadySet"));
      return;
    }
    if (!entry.sent && entry.from !== currentRole) {
      finishWithNotice(t("web.people.roleChange.resumeRoleChanged"));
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
            ? t("web.people.roleChange.resumeCheckMember")
            : t("web.people.roleChange.resumeRoleChanged"),
        );
        return;
      }
      void resumeCoreRole(entry, target, intent, option);
      return;
    }
    if (!hostRoleChanges) {
      finishWithNotice(
        entry.sent
          ? t("web.people.roleChange.resumeCheckMember")
          : t("web.people.roleChange.resumeUnavailable"),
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

  async function confirmRemoval(target: MemberTarget): Promise<MemberWrite> {
    const idempotencyKey =
      removeKey.current?.personId === target.personId
        ? removeKey.current.key
        : newIdempotencyKey();
    removeKey.current = { personId: target.personId, key: idempotencyKey };
    const self = target.personId === viewerId;
    const restore = self ? frame?.leave?.() : undefined;
    try {
      const result = await removePersonAction({
        namespace: namespace.slug,
        person: target.personId,
        idempotencyKey,
      });
      if (result && !result.ok) {
        restore?.();
        if (result.code === "unavailable") throw new Error("unavailable");
        removeKey.current = undefined;
        return {
          refusal:
            result.code === "not_found.generic"
              ? `This person is no longer in ${namespace.name}.`
              : (result.detail ?? "The person couldn’t be removed."),
        };
      }
      removeKey.current = undefined;
      router.refresh();
      return { outcome: "done" };
    } catch (error) {
      if (isRedirect(error)) return new Promise<MemberWrite>(() => {});
      restore?.();
      throw error;
    }
  }

  return (
    <SettingsSection
      title="Members"
      hideHeading={phone && Boolean(selectedMember)}
    >
      {resumeNotice && (
        <Notice role="status" tone="warning">
          {resumeNotice}
        </Notice>
      )}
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
        selectedUsername={selectedMember?.username}
        membersHeader={membersHeader}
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
            phone={phone}
            canManage={canManage}
            canReadRegistry={canReadRegistry}
            resumed={resumed}
            roleChange={{
              core: changeCoreRole,
              ...(hostRoleChanges && { host: changeHostRole }),
            }}
            removal={{
              preview: () => Promise.resolve({}),
              confirm: confirmRemoval,
            }}
          />
        )}
      </MembersView>
    </SettingsSection>
  );
}
