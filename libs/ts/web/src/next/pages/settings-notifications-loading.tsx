import { getLocale } from "next-intl/server";

import { webMessages } from "../../../messages";
import { withAreas } from "../messages";
import { NotificationSettingsLoadingView } from "./settings-notifications-loading-view";

async function SettingsNotificationsLoadingPage() {
  const title = webMessages(await getLocale()).shell.pageNames
    .settings_notifications;
  return <NotificationSettingsLoadingView title={title} />;
}

export default withAreas(["web.catchUp"], SettingsNotificationsLoadingPage);
