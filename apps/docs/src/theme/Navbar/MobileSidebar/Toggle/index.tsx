import type { ReactNode } from "react";
import { useNavbarMobileSidebar } from "@docusaurus/theme-common/internal";
import { translate } from "@docusaurus/Translate";
import { Icon } from "@lorebay/ui/icon";
import { Menu, X } from "lucide-react";

export default function MobileSidebarToggle(): ReactNode {
  const { toggle, shown } = useNavbarMobileSidebar();
  const ariaLabel = shown
    ? translate({
        id: "theme.docs.sidebar.closeSidebarButtonAriaLabel",
        message: "Close menu",
        description: "The ARIA label for close button of mobile sidebar",
      })
    : translate({
        id: "theme.docs.sidebar.toggleSidebarButtonAriaLabel",
        message: "Open menu",
        description:
          "The ARIA label for hamburger menu button of mobile navigation",
      });

  return (
    <button
      type="button"
      onClick={toggle}
      aria-label={ariaLabel}
      aria-expanded={shown}
      className="navbar__toggle clean-btn manual-nav-icon"
      data-mobile-menu-toggle=""
    >
      <Icon icon={shown ? X : Menu} size="md" />
    </button>
  );
}
