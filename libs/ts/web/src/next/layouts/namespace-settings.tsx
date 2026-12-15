import type { ReactNode } from "react";
import { readSettingsLayout } from "../../server/settings";
import { SettingsLayoutProvider } from "../../shell/settings-section";

export default async function SettingsLayout({
  children,
}: {
  children: ReactNode;
}) {
  const data = await readSettingsLayout("namespace");
  return data ? (
    <SettingsLayoutProvider data={data}>{children}</SettingsLayoutProvider>
  ) : (
    children
  );
}
