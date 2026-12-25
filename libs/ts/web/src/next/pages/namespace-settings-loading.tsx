"use client";

import { useMedia } from "@lorebay/ui/goal-live-road";
import { useContext, useSyncExternalStore } from "react";
import { useTranslations } from "#translator";

import { coreRoleList } from "../../core-roles";
import { matchRoute, pageRoute, routes } from "../../routes";
import { FrameWebBase } from "../../shell/app-frame";
import { FrameContext } from "../../shell/frame-context";
import { settingsCompactViewport } from "../../shell/settings-frame";
import { SettingsSection } from "../../shell/settings-section";
import {
  MembersView,
  RosterLoading,
} from "../../views/people/members/members-view";
import { AuditLogClient } from "./audit-log-client";

const noopSubscribe = () => () => undefined;
const noop = () => {};

function useUtcToday() {
  return useSyncExternalStore(
    noopSubscribe,
    () => new Date().toISOString().slice(0, 10),
    () => "2026-01-01",
  );
}

export default function NamespaceSettingsLoading() {
  const t = useTranslations();
  const context = useContext(FrameContext);
  const webBase = useContext(FrameWebBase);
  const phone = useMedia(settingsCompactViewport);
  const today = useUtcToday();
  const pages = context?.frame.pageRoutes ?? routes;
  const match = context ? matchRoute(context.path, pages) : undefined;
  const route = match ? pageRoute(match.id, pages) : undefined;

  const membersList = match?.id === "members";
  const memberRecord = match?.id === "member";
  const auditLog = match?.id === "audit_log";
  const slug = match?.params.namespace ?? "";
  const name = context?.frame.namespace.name ?? "";
  const released = context?.frame.released ?? new Set<string>();
  const restrictedTo = context?.frame.restrictedTo ?? null;
  const spaces = context?.frame.spaces ?? [];

  if (auditLog) {
    return (
      <AuditLogClient
        namespace={{ id: slug, slug, name }}
        released={[...released]}
        permissions={[]}
        restrictedTo={restrictedTo ? [...restrictedTo] : null}
        spaces={spaces}
        webBase={webBase}
        events={[]}
        query={{ page: 1 }}
        hasNext={false}
        who={[]}
        today={today}
        availability="loading"
      />
    );
  }

  return (
    <SettingsSection
      title={
        membersList || memberRecord
          ? t("web.spaces.namespace.membersTitle")
          : (route?.searchName ?? t("web.spaces.namespace.settingsTitle"))
      }
    >
      {membersList ? (
        <MembersView
          namespace={{ id: slug, slug, name }}
          released={released}
          restrictedTo={restrictedTo}
          webBase={webBase}
          viewerId=""
          roles={coreRoleList(t)}
          members={[]}
          phone={phone}
          filters={{}}
          onFiltersChange={noop}
          page={{ number: 1, size: 20, total: 0 }}
          onPageChange={noop}
          availability="loading"
        />
      ) : memberRecord ? (
        <RosterLoading phone={phone} />
      ) : null}
    </SettingsSection>
  );
}
