"use client";
import { SettingsSection } from "@lorebay/web/shell";
import type { ReactNode } from "react";

export function FixtureSettings({ children }: { children: ReactNode }) {
  return (
    <SettingsSection title="Unlisted section">
      {({ compact }) => (
        <>
          {children}
          <p>{compact ? "Compact section" : "Desktop section"}</p>
        </>
      )}
    </SettingsSection>
  );
}
