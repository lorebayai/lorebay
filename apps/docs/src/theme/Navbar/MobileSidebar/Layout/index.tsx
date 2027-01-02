import { useEffect, type ReactNode } from "react";
import {
  useNavbarMobileSidebar,
  useNavbarSecondaryMenu,
} from "@docusaurus/theme-common/internal";
import { ThemeClassNames } from "@docusaurus/theme-common";

function NavbarMobileSidebarPanel({
  children,
  inert,
}: {
  children: ReactNode;
  inert: boolean;
}): ReactNode {
  return (
    <div
      className={`${ThemeClassNames.layout.navbar.mobileSidebar.panel} navbar-sidebar__item menu manual-drawer-panel`}
      inert={inert || undefined}
    >
      {children}
    </div>
  );
}

export interface Props {
  header: ReactNode;
  primaryMenu: ReactNode;
  secondaryMenu: ReactNode;
}

export default function NavbarMobileSidebarLayout({
  header,
  primaryMenu,
  secondaryMenu,
}: Props): ReactNode {
  const mobileSidebar = useNavbarMobileSidebar();
  const { shown: secondaryMenuShown } = useNavbarSecondaryMenu();

  useEffect(() => {
    if (!mobileSidebar.shown) return;
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Escape") {
        mobileSidebar.toggle();
        const toggle = document.querySelector<HTMLButtonElement>(
          "[data-mobile-menu-toggle]",
        );
        toggle?.focus();
      }
    };
    document.addEventListener("keydown", onKeyDown);
    return () => {
      document.removeEventListener("keydown", onKeyDown);
    };
  }, [mobileSidebar]);

  return (
    <div
      className={`${ThemeClassNames.layout.navbar.mobileSidebar.container} navbar-sidebar manual-drawer`}
    >
      {header}
      <div
        className={
          secondaryMenuShown
            ? "navbar-sidebar__items navbar-sidebar__items--show-secondary"
            : "navbar-sidebar__items"
        }
      >
        <NavbarMobileSidebarPanel inert={secondaryMenuShown}>
          {primaryMenu}
        </NavbarMobileSidebarPanel>
        <NavbarMobileSidebarPanel inert={!secondaryMenuShown}>
          {secondaryMenu}
        </NavbarMobileSidebarPanel>
      </div>
    </div>
  );
}
