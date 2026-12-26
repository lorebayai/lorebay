import { getLocale } from "next-intl/server";

import { webMessages } from "../../../messages";
import { requestAddress } from "../../server/address";
import { readInitialExport } from "../../server/export-read";
import { readFrameTimeZone } from "../../server/frame";
import { gate } from "../../server/gate";
import { pageNamespace } from "../../server/namespace";
import { withAreas } from "../messages";
import {
  exportPageMetadata,
  renderExportPage,
  type ExportPageState,
} from "./export-page";
import { guardedRead } from "./read-guard";

export const generateMetadata = exportPageMetadata;

async function readNamespaceExport(address: string) {
  return guardedRead<ExportPageState>(address, async () => {
    const access = await gate("org_export");
    if (access.kind === "notice") return { kind: "notice" };
    const [namespace, timeZone] = await Promise.all([
      pageNamespace(),
      readFrameTimeZone(),
    ]);
    if (namespace.kind !== "org" || !namespace.permissions.has("export_org")) {
      return { kind: "denied" };
    }
    const initial = await readInitialExport(namespace.id);
    return {
      kind: "open",
      drawnNamespaceId: namespace.id,
      scope: { kind: "org", namespaceId: namespace.id, name: namespace.name },
      initial,
      timeZone,
      readAt: Date.now(),
    };
  });
}

async function NamespaceExportPage() {
  const address = await requestAddress();
  const title = webMessages(await getLocale()).dataExport.page.title;
  return renderExportPage(address, title, await readNamespaceExport(address));
}

export default withAreas(["account", "dataExport"], NamespaceExportPage);
