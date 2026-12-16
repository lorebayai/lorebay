import type { ReactNode } from "react";
import { ScopedSettingsLayout } from "./settings";

export default function SettingsLayout({ children }: { children: ReactNode }) {
  return (
    <ScopedSettingsLayout scope="namespace">{children}</ScopedSettingsLayout>
  );
}
