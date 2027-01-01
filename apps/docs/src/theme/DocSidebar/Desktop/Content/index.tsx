import { useMemo, type ReactNode } from "react";
import { isActiveSidebarItem } from "@docusaurus/plugin-content-docs/client";
import type { PropSidebarItem } from "@docusaurus/plugin-content-docs";
import OriginalDocSidebarDesktopContent from "@theme-original/DocSidebar/Desktop/Content";
import type { Props } from "@theme/DocSidebar/Desktop/Content";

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
  const { items, activeCategoryKey } = useMemo(
    () => normalizeSidebar(sidebar, path),
    [sidebar, path],
  );

  return (
    <OriginalDocSidebarDesktopContent
      key={activeCategoryKey}
      path={path}
      sidebar={items}
      className={[className, "manual-sidebar-content"]
        .filter(Boolean)
        .join(" ")}
    />
  );
}
