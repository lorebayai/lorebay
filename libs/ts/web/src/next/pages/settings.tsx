import type { Metadata } from "next";
import { getTranslations } from "next-intl/server";

import { withAreas } from "../messages";
import { renderProfileSettingsPage } from "./settings-profile";

export async function generateMetadata(): Promise<Metadata> {
  const t = await getTranslations();
  return { title: t("web.shell.pageNames.settings") };
}

function SettingsPage() {
  return renderProfileSettingsPage("settings");
}

export default withAreas(["account", "agents"], SettingsPage);
