import { useMemo, useState, type ReactNode } from "react";
import { ThemeClassNames } from "@docusaurus/theme-common";
import {
  useAnnouncementBar,
  useScrollPosition,
} from "@docusaurus/theme-common/internal";
import { isActiveSidebarItem } from "@docusaurus/plugin-content-docs/client";
import type { PropSidebarItem } from "@docusaurus/plugin-content-docs";
import { translate } from "@docusaurus/Translate";
import DocSidebarItems from "@theme/DocSidebarItems";
import type { Props } from "@theme/DocSidebar/Desktop/Content";
import styles from "./styles.module.css";

function useShowAnnouncementBar(): boolean {
  const { isActive } = useAnnouncementBar();
  const [showAnnouncementBar, setShowAnnouncementBar] = useState(isActive);
  useScrollPosition(
    ({ scrollY }) => {
      if (isActive) {
        setShowAnnouncementBar(scrollY === 0);
      }
    },
    [isActive],
  );
  return isActive && showAnnouncementBar;
}

function normalizeSidebar(
  items: readonly PropSidebarItem[],
  activePath: string,
): { items: PropSidebarItem[]; activeCategoryKey: string } {
  const activeCategory = items.find(
    (item) => item.type === "category" && isActiveSidebarItem(item, activePath),
  );
  if (!activeCategory || activeCategory.type !== "category") {
    return { items: [...items], activeCategoryKey: "_default" };
  }
  const activeId =
    typeof activeCategory.customProps?.id === "string"
      ? activeCategory.customProps.id
      : activeCategory.label;
  return {
    items: items.map((item) => {
      if (item.type !== "category") return item;
      return item === activeCategory ? item : { ...item, collapsed: true };
    }),
    activeCategoryKey: activeId,
  };
}

export default function DocSidebarDesktopContent({
  path,
  sidebar,
  className,
}: Props): ReactNode {
  const showAnnouncementBar = useShowAnnouncementBar();
  const { items, activeCategoryKey } = useMemo(
    () => normalizeSidebar(sidebar, path),
    [sidebar, path],
  );

  return (
    <nav
      aria-label={translate({
        id: "theme.docs.sidebar.navAriaLabel",
        message: "Docs sidebar",
        description: "The ARIA label for the sidebar navigation",
      })}
      className={[
        "menu thin-scrollbar",
        styles.menu,
        showAnnouncementBar ? styles.menuWithAnnouncementBar : undefined,
        className,
      ]
        .filter(Boolean)
        .join(" ")}
    >
      <ul className={`${ThemeClassNames.docs.docSidebarMenu} menu__list`}>
        <DocSidebarItems
          key={activeCategoryKey}
          items={items}
          activePath={path}
          level={1}
        />
      </ul>
    </nav>
  );
}
