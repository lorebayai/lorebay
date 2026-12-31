import { withAreas } from "../messages";
import { pageTitleMetadata } from "../page-metadata";
import { renderProfileSettingsPage } from "./settings-profile";

export const generateMetadata = pageTitleMetadata("settings");

function SettingsPage() {
  return renderProfileSettingsPage("settings");
}

export default withAreas(["account", "web.changeSummary"], SettingsPage);
