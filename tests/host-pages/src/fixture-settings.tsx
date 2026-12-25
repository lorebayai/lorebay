"use client";
import { SettingsSection } from "@lorebay/web/shell";
import {
  SettingsSectionExample,
  type ExampleSection,
} from "../../../libs/ts/web/src/sample/settings-sections";
import { PageHeader } from "@lorebay/ui/page-header";
import { useTranslations } from "next-intl";
import type { ReactNode } from "react";

export function FixtureSettings({
  section,
  children,
}: {
  section: ExampleSection;
  children: ReactNode;
}) {
  return (
    <SettingsSection
      title={section === "directory" ? "Directory" : "Language and region"}
      frameOverrides={{
        phoneNotificationsSummary:
          "Waiting on you · daily summary email at 8:00 AM",
        viewer: {
          name: "Elena Ortiz",
          initial: "EO",
          email: "elena@rowanfield.example",
          username: "elena",
        },
      }}
    >
      <SettingsSectionExample section={section} />
      {children}
    </SettingsSection>
  );
}

export function FixtureDirectory() {
  const t = useTranslations();
  return (
    <>
      <PageHeader title={t("fixture.directory.title")} />
      <SettingsSectionExample section="directory" />
    </>
  );
}
