import { host } from "@host";
import type { Metadata } from "next";
import { notFound } from "next/navigation";
import { getLocale } from "next-intl/server";

import { webMessages } from "../../../messages";
import { requestAddress } from "../../server/address";
import { readInitialExport } from "../../server/export-read";
import { readFrameTimeZone } from "../../server/frame";
import { gate } from "../../server/gate";
import { pageNamespace } from "../../server/namespace";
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

async function readNamespaceExport(address: string) {
  return guardedRead(address, async () => {
    const access = await gate("org_export");
    if (access.kind === "notice") return { kind: "notice" as const };
    const [namespace, timeZone] = await Promise.all([
      pageNamespace(),
      readFrameTimeZone(),
    ]);
    if (namespace.kind !== "org" || !namespace.permissions.has("export_org")) {
      return { kind: "denied" as const };
    }
    const initial = await readInitialExport(namespace.id);
    return {
      kind: "open" as const,
      namespace,
      initial,
      timeZone,
      readAt: Date.now(),
    };
  });
}

async function NamespaceExportPage() {
  const address = await requestAddress();
  const title = webMessages(await getLocale()).dataExport.page.title;
  const result = await readNamespaceExport(address);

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

  const { namespace, initial, timeZone, readAt } = result.value;
  return (
    <>
      <DrawnNamespace id={namespace.id} address={address} />
      <ExportClient
        key={namespace.id}
        scope={{ kind: "org", namespaceId: namespace.id, name: namespace.name }}
        initial={initial}
        webBase={host.bases.web}
        timeZone={timeZone}
        readAt={readAt}
        title={title}
      />
    </>
  );
}

export default withAreas(["account", "dataExport"], NamespaceExportPage);
