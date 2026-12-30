import { host } from "@host";

import { routePath } from "../routes";
import { webAddress } from "../server/address";
import { readReleasedSurfaces } from "../server/discovery";
import { routeIsVisible } from "../shell/route-navigation";
import { SettingsUnavailable } from "../shell/settings-section";
import { UnknownAddress } from "./unknown-address";

export default async function ShellNotFoundPage() {
  const released = await readReleasedSurfaces();
  const home = routeIsVisible({ released }, "home")
    ? webAddress(host.bases, routePath("home")).href
    : undefined;
  return (
    <SettingsUnavailable>
      <UnknownAddress
        start={home ?? webAddress(host.bases, routePath("start")).href}
        isHome={Boolean(home)}
      />
    </SettingsUnavailable>
  );
}
