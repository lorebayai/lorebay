"use client";

import { useMedia } from "@lorebay/ui/goal-live-road";
import { useContext } from "react";
import { useTranslations } from "#translator";

import { matchRoute, pageRoute, routes } from "../../routes";
import { FrameWebBase } from "../../shell/app-frame";
import { FrameContext } from "../../shell/frame-context";
import { FrameOfflineNotice } from "../../shell/frame-offline-notice";
import { settingsCompactViewport } from "../../shell/settings-frame";
import { SettingsSection } from "../../shell/settings-section";
import { RosterLoading } from "../../views/people/members/members-view";
import { AuditLogClient } from "./audit-log-client";

export default function NamespaceSettingsLoading() {
  const t = useTranslations();
  const context = useContext(FrameContext);
  const webBase = useContext(FrameWebBase);
  const phone = useMedia(settingsCompactViewport);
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
        namespace={{
          id: context?.frame.namespace.id ?? slug,
          slug,
          name,
        }}
        released={[...released]}
        permissions={[]}
        restrictedTo={restrictedTo ? [...restrictedTo] : null}
        spaces={spaces}
        webBase={webBase}
        events={[]}
        query={{}}
        nextCursor={null}
        who={[]}
        availability="loading"
      />
    );
  }

  return (
    <SettingsSection
      width={membersList || memberRecord ? "list" : undefined}
      title={
        membersList || memberRecord
          ? t("web.spaces.namespace.membersTitle")
          : (route?.searchName ?? t("web.spaces.namespace.settingsTitle"))
      }
    >
      {membersList && <FrameOfflineNotice />}
      {(membersList || memberRecord) && <RosterLoading phone={phone} />}
    </SettingsSection>
  );
}
