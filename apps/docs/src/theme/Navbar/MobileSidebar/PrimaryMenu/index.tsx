import type { ReactNode } from "react";
import Link from "@docusaurus/Link";
import { useThemeConfig } from "@docusaurus/theme-common";
import { useNavbarMobileSidebar } from "@docusaurus/theme-common/internal";
import type { NavbarItem as NavbarItemConfig } from "@docusaurus/theme-common";

interface DocSidebarNavItem {
  sidebarId: string;
  label?: string;
}

function readDocSidebarItems(
  items: readonly NavbarItemConfig[],
): DocSidebarNavItem[] {
  const out: DocSidebarNavItem[] = [];
  for (const item of items) {
    if (
      item.type === "docSidebar" &&
      "sidebarId" in item &&
      typeof item.sidebarId === "string"
    ) {
      out.push({
        sidebarId: item.sidebarId,
        label: typeof item.label === "string" ? item.label : undefined,
      });
    }
  }
  return out;
}

const PART_PATHS: Record<string, string> = {
  start: "/start",
  use: "/use",
  connect: "/connect",
  server: "/server",
  reference: "/reference",
};

export default function NavbarMobilePrimaryMenu(): ReactNode {
  const mobileSidebar = useNavbarMobileSidebar();
  const items = readDocSidebarItems(useThemeConfig().navbar.items);

  return (
    <nav className="manual-parts-menu" aria-label="Manual parts">
      <h2 className="manual-parts-heading">Manual</h2>
      <ul className="manual-parts-list">
        {items.map((item) => {
          const href = PART_PATHS[item.sidebarId] ?? `/${item.sidebarId}`;
          return (
            <li key={item.sidebarId} className="manual-parts-item">
              <Link
                to={href}
                className="manual-parts-link"
                onClick={() => {
                  mobileSidebar.toggle();
                }}
              >
                {item.label ?? item.sidebarId}
              </Link>
            </li>
          );
        })}
      </ul>
    </nav>
  );
}
