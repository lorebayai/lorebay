import { host } from "@host";
import type { Metadata } from "next";
import { notFound } from "next/navigation";
import { getLocale } from "next-intl/server";

import { webMessages } from "../../../messages";
import type { ExportRecord } from "../../api/exports";
import { SettingsReadFailure } from "../../shell/settings-section";
import type { ExportScope } from "../../views/export/export-row";
import { DrawnNamespace } from "../layouts/current-namespace";
import { ExportClient } from "./export-client";
import LinkNoticePage from "./link-notice";

export async function exportPageMetadata(): Promise<Metadata> {
  return { title: webMessages(await getLocale()).dataExport.page.title };
}

export type ExportPageState =
  | { readonly kind: "notice" }
  | { readonly kind: "denied" }
  | {
      readonly kind: "open";
      readonly drawnNamespaceId: string;
      readonly scope: ExportScope;
      readonly initial: ExportRecord | null;
      readonly timeZone: string;
      readonly readAt: number;
    };

export function renderExportPage(
  address: string,
  title: string,
  result:
    | { readonly kind: "ready"; readonly value: ExportPageState }
    | { readonly kind: "failed"; readonly detail?: string },
) {
  if (result.kind === "failed") {
    return (
      <SettingsReadFailure
        detail={result.detail}
        retryHref={new URL(address, host.bases.web).href}
        sectionTitle={title}
      />
    );
  }
  if (result.value.kind === "notice") return <LinkNoticePage />;
  if (result.value.kind === "denied") notFound();

  const { drawnNamespaceId, scope, initial, timeZone, readAt } = result.value;
  return (
    <>
      <DrawnNamespace id={drawnNamespaceId} address={address} />
      <ExportClient
        key={scope.namespaceId}
        scope={scope}
        shownNamespaceId={drawnNamespaceId}
        initial={initial}
        webBase={host.bases.web}
        timeZone={timeZone}
        readAt={readAt}
        title={title}
      />
    </>
  );
}
