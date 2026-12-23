import type { ReactNode } from "react";
import { withAreas } from "../messages";
import { ScopedSettingsLayout } from "./settings";

function SettingsLayout({ children }: { children: ReactNode }) {
  return (
    <ScopedSettingsLayout scope="namespace">{children}</ScopedSettingsLayout>
  );
}

export default withAreas(
  ["agents", "audit", "people", "spaces"],
  SettingsLayout,
);
