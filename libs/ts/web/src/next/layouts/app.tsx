import { host } from "@host";
import type { ReactNode } from "react";

import { requestAddress } from "../../server/address";
import { readFrame } from "../../server/frame";
import { pageNamespace } from "../../server/namespace";
import { requireViewer } from "../../server/session";
import { saveSingleKeyShortcutsAction, signOutAction } from "../actions/shell";
import { FrameRoute } from "./frame-route";

export default async function AppLayout({ children }: { children: ReactNode }) {
  await requireViewer(await requestAddress());
  const frame = await readFrame();
  const { id, slug, permissions } = await pageNamespace();
  return (
    <FrameRoute
      frame={frame}
      namespace={{ id, slug, permissions }}
      webBase={host.bases.web}
      signOut={signOutAction}
      saveShortcuts={saveSingleKeyShortcutsAction}
    >
      {children}
    </FrameRoute>
  );
}
