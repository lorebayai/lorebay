import { host } from "@host";
import type { ReactNode } from "react";
import { requestAddress } from "../../server/address";
import { readSettingsLayout } from "../../server/settings";
import {
  SettingsLayoutProvider,
  SettingsReadFailure,
} from "../../shell/settings-section";
import { guardedRead } from "../pages/read-guard";
import { withAreas } from "../messages";

function SettingsLayout({ children }: { children: ReactNode }) {
  return <ScopedSettingsLayout scope="person">{children}</ScopedSettingsLayout>;
}

export async function ScopedSettingsLayout({
  scope,
  children,
}: {
  scope: "person" | "namespace";
  children: ReactNode;
}) {
  const address = await requestAddress();
  const result = await guardedRead(address, () => readSettingsLayout(scope));
  if (result.kind === "failed")
    return (
      <SettingsReadFailure
        detail={result.detail}
        retryHref={new URL(address, host.bases.web).href}
      />
    );
  const data = result.value;
  return data ? (
    <SettingsLayoutProvider data={data}>{children}</SettingsLayoutProvider>
  ) : (
    children
  );
}

export default withAreas(["account", "agents", "catchUp"], SettingsLayout);
