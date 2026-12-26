import { host } from "@host";
import type { Metadata } from "next";
import { notFound } from "next/navigation";
import { getLocale } from "next-intl/server";

import { webMessages } from "../../../messages";
import { requestAddress } from "../../server/address";
import { readInitialExport } from "../../server/export-read";
import { readFrameTimeZone } from "../../server/frame";
import { gate } from "../../server/gate";
import { pageNamespace, readNamespaces } from "../../server/namespace";
import { requireViewer } from "../../server/session";
import { SettingsReadFailure } from "../../shell/settings-section";
import { DrawnNamespace } from "../layouts/current-namespace";
import { withAreas } from "../messages";
import { ExportClient } from "./export-client";
import LinkNoticePage from "./link-notice";
import { guardedRead } from "./read-guard";

export async function generateMetadata(): Promise<Metadata> {
  const locale = await getLocale();
  return { title: webMessages(locale).dataExport.page.title };
}

async function readSettingsExport(address: string) {
  return guardedRead(address, async () => {
    const access = await gate("settings_export");
    if (access.kind === "notice") return { kind: "notice" as const };
    await requireViewer(address);
    const [namespaces, drawnNamespace, timeZone] = await Promise.all([
      readNamespaces(),
      pageNamespace(),
      readFrameTimeZone(),
    ]);
    const personal = namespaces.find(({ kind }) => kind === "personal");
    if (!personal) return { kind: "missing" as const };
    const initial = await readInitialExport(personal.id);
    return {
      kind: "open" as const,
      drawnNamespaceId: drawnNamespace.id,
      personalId: personal.id,
      initial,
      timeZone,
      readAt: Date.now(),
    };
  });
}

async function SettingsExportPage() {
  const address = await requestAddress();
  const title = webMessages(await getLocale()).dataExport.page.title;
  const result = await readSettingsExport(address);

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
  if (result.value.kind === "missing") notFound();

  const { drawnNamespaceId, personalId, initial, timeZone, readAt } =
    result.value;
  return (
    <>
      <DrawnNamespace id={drawnNamespaceId} address={address} />
      <ExportClient
        key={personalId}
        scope={{ kind: "personal", namespaceId: personalId }}
        initial={initial}
        webBase={host.bases.web}
        timeZone={timeZone}
        readAt={readAt}
        title={title}
      />
    </>
  );
}

export default withAreas(["account", "dataExport"], SettingsExportPage);
