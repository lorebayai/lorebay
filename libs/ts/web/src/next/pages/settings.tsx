import { withAreas } from "../messages";
import { renderProfileSettingsPage } from "./settings-profile";

function SettingsPage() {
  return renderProfileSettingsPage("settings");
}

export default withAreas(["account", "agents"], SettingsPage);
