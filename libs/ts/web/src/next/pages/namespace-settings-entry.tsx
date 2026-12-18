"use client";

import { useRouter } from "next/navigation";
import { useLayoutEffect } from "react";

import { settingsCompactViewport } from "../../shell/settings-frame";
import { SettingsSection } from "../../shell/settings-section";

export function NamespaceSettingsEntry({
  start,
  title,
}: {
  start: string;
  title: string;
}) {
  const router = useRouter();

  useLayoutEffect(() => {
    if (!matchMedia(settingsCompactViewport).matches) router.replace(start);
  }, [router, start]);

  return (
    <SettingsSection title={title} initialIndex="namespace">
      {null}
    </SettingsSection>
  );
}
