"use client";

import { useMedia } from "@lorebay/ui/goal-live-road";
import { useRouter } from "next/navigation";
import {
  useContext,
  useEffect,
  useLayoutEffect,
  useRef,
  type ReactNode,
} from "react";

import type { HostRole } from "../../host";
import { newIdempotencyKey } from "../../shell/action-result";
import { FrameContext } from "../../shell/frame-context";
import { basedRouteHref } from "../../shell/route-navigation";
import { SettingsSection } from "../../shell/settings-section";
import { settingsCompactViewport } from "../../shell/settings-frame";
import { MembersView } from "../../views/people/members/members-view";
import type {
  CoreOrgRole,
  MemberRecord,
  MembersFilters,
  MemberTarget,
  MemberWrite,
  PeopleNamespace,
} from "../../views/people/members/model";
import { PersonRecordView } from "../../views/people/members/person-record-view";
import {
  changeHostRoleAction,
  changeRoleAction,
  removePersonAction,
} from "../actions/people";
import { membersSearch, type MembersQuery } from "./members-query";
import { words } from "./query-values";
import { useAddressQuery } from "./use-address-query";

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
  const frame = useContext(FrameContext);
  const router = useRouter();
  const phone = useMedia(settingsCompactViewport);
  const [shown, changeQuery] = useAddressQuery(query, membersSearch);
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
            targetUrl.search = window.location.search;
          }
          targetUrl.searchParams.delete("person");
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
  const removeKey = useRef<{ personId: string; key: string } | undefined>(
    undefined,
  );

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
    return {
      refusal:
        code === "not_found.generic"
          ? `This person is no longer in ${namespace.name}.`
          : (detail ?? "The role couldn’t be changed."),
    };
  }

  async function changeCoreRole(target: MemberTarget, role: CoreOrgRole) {
    const idempotencyKey =
      roleKey.current?.personId === target.personId &&
      roleKey.current.role === role
        ? roleKey.current.key
        : newIdempotencyKey();
    roleKey.current = { personId: target.personId, role, key: idempotencyKey };
    const result = await changeRoleAction({
      namespace: namespace.slug,
      person: target.personId,
      role,
      idempotencyKey,
    }).catch(waitForRoleRedirect);
    if (!result.ok && result.code === "unavailable") {
      throw new Error("unavailable");
    }
    roleKey.current = undefined;
    if (!result.ok) return roleRefusal(result.code, result.detail);
    router.refresh();
    return { outcome: "done" as const, person: result.value };
  }

  async function changeHostRole(
    target: MemberTarget,
    role: string,
    confirm: boolean,
  ) {
    const result = await changeHostRoleAction({
      namespace: namespace.slug,
      person: target.personId,
      role,
      confirm,
    }).catch(waitForRoleRedirect);
    if (!result.ok) {
      if (result.code === "unavailable") throw new Error("unavailable");
      return roleRefusal(result.code, result.detail);
    }
    if (confirm && result.value.applied) router.refresh();
    return result.value;
  }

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
