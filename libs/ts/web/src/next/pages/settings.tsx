import type { Metadata } from "next";

import { withAreas } from "../messages";
import { renderProfileSettingsPage } from "./settings-profile";

export const metadata: Metadata = { title: "Settings" };

function SettingsPage() {
  return renderProfileSettingsPage("settings");
}

export default withAreas(["account", "agents"], SettingsPage);
