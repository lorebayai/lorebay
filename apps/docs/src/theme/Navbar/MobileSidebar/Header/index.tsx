import type { ReactNode } from "react";
import { useNavbarMobileSidebar } from "@docusaurus/theme-common/internal";
import { translate } from "@docusaurus/Translate";
import NavbarColorModeToggle from "@theme/Navbar/ColorModeToggle";
import NavbarLogo from "@theme/Navbar/Logo";
import { Icon } from "@lorebay/ui/icon";
import { Search, X } from "lucide-react";
import { triggerManualSearch } from "../../../../components/SearchShortcut";

export default function NavbarMobileSidebarHeader(): ReactNode {
  const mobileSidebar = useNavbarMobileSidebar();
  const closeLabel = translate({
    id: "theme.docs.sidebar.closeSidebarButtonAriaLabel",
    message: "Close menu",
  });
  const searchLabel = translate({
    id: "theme.SearchBar.label",
    message: "Search the manual",
  });

  const handleSearch = () => {
    mobileSidebar.toggle();
    window.setTimeout(() => {
      triggerManualSearch();
    }, 0);
  };

  return (
    <div className="navbar-sidebar__brand">
      <NavbarLogo />
      <div className="manual-drawer-actions">
        <NavbarColorModeToggle />
        <button
          type="button"
          className="clean-btn manual-nav-icon"
          onClick={handleSearch}
          aria-label={searchLabel}
        >
          <Icon icon={Search} size="md" />
        </button>
        <button
          type="button"
          className="clean-btn manual-nav-icon"
          onClick={() => {
            mobileSidebar.toggle();
            const toggle = document.querySelector<HTMLButtonElement>(
              "[data-mobile-menu-toggle]",
            );
            toggle?.focus();
          }}
          aria-label={closeLabel}
        >
          <Icon icon={X} size="md" />
        </button>
      </div>
    </div>
  );
}
