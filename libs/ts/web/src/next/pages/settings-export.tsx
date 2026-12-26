import { getLocale } from "next-intl/server";

import { webMessages } from "../../../messages";
import { requestAddress } from "../../server/address";
import { readInitialExport } from "../../server/export-read";
import { readFrameTimeZone } from "../../server/frame";
import { gate } from "../../server/gate";
import { pageNamespace, readNamespaces } from "../../server/namespace";
import { requireViewer } from "../../server/session";
import { withAreas } from "../messages";
import {
  exportPageMetadata,
  renderExportPage,
  type ExportPageState,
} from "./export-page";
import { guardedRead } from "./read-guard";

export const generateMetadata = exportPageMetadata;

async function readSettingsExport(address: string) {
  return guardedRead<ExportPageState>(address, async () => {
    const access = await gate("settings_export");
    if (access.kind === "notice") return { kind: "notice" };
    await requireViewer(address);
    const [namespaces, drawnNamespace, timeZone] = await Promise.all([
      readNamespaces(),
      pageNamespace(),
      readFrameTimeZone(),
    ]);
    const personal = namespaces.find(({ kind }) => kind === "personal");
    if (!personal) return { kind: "denied" };
    const initial = await readInitialExport(personal.id);
    return {
      kind: "open",
      drawnNamespaceId: drawnNamespace.id,
      scope: { kind: "personal", namespaceId: personal.id },
      initial,
      timeZone,
      readAt: Date.now(),
    };
  });
}

async function SettingsExportPage() {
  const address = await requestAddress();
  const title = webMessages(await getLocale()).dataExport.page.title;
  return renderExportPage(address, title, await readSettingsExport(address));
}

export default withAreas(["account", "dataExport"], SettingsExportPage);
