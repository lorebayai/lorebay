import type { ReactNode } from "react";
import { useThemeConfig } from "@docusaurus/theme-common";
import { useNavbarSecondaryMenu } from "@docusaurus/theme-common/internal";
import { translate } from "@docusaurus/Translate";
import { Icon } from "@lorebay/ui/icon";
import { ChevronLeft } from "lucide-react";

export default function NavbarMobileSidebarSecondaryMenu(): ReactNode {
  const isPrimaryMenuEmpty = useThemeConfig().navbar.items.length === 0;
  const secondaryMenu = useNavbarSecondaryMenu();

  return (
    <>
      {!isPrimaryMenuEmpty && (
        <button
          type="button"
          className="clean-btn manual-drawer-back"
          onClick={() => {
            secondaryMenu.hide();
          }}
        >
          <Icon icon={ChevronLeft} size="sm" />
          <span>
            {translate({
              id: "theme.navbar.mobileSidebarSecondaryMenu.backButtonLabel",
              message: "All parts",
            })}
          </span>
        </button>
      )}
      {secondaryMenu.content}
    </>
  );
}
