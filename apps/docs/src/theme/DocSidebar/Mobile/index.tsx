import React, { type ReactNode } from "react";
import Link from "@docusaurus/Link";
import { NavbarSecondaryMenuFiller } from "@docusaurus/theme-common";
import {
  isSamePath,
  useNavbarMobileSidebar,
} from "@docusaurus/theme-common/internal";
import { isActiveSidebarItem } from "@docusaurus/plugin-content-docs/client";
import type {
  PropSidebarItem,
  PropSidebarItemLink,
} from "@docusaurus/plugin-content-docs";
import {
  Accordion,
  AccordionHeader,
  AccordionItem,
  AccordionPanel,
  AccordionTrigger,
} from "@lorebay/ui/accordion";
import styles from "./styles.module.css";

interface DrawerGroup {
  key: string;
  label: string;
  links: PropSidebarItemLink[];
  hasActive: boolean;
}

function collectLinks(
  items: readonly PropSidebarItem[],
): PropSidebarItemLink[] {
  const out: PropSidebarItemLink[] = [];
  for (const item of items) {
    if (item.type === "link" && item.href) {
      out.push(item);
    } else if (item.type === "category") {
      out.push(...collectLinks(item.items));
    }
  }
  return out;
}

function DocSidebarMobileSecondaryMenu({
  sidebar,
  path,
}: {
  sidebar: readonly PropSidebarItem[];
  path: string;
}): ReactNode {
  const mobileSidebar = useNavbarMobileSidebar();
  const firstItem = sidebar[0];
  const partLink =
    firstItem && firstItem.type === "link" ? firstItem : undefined;
  const rest = partLink ? sidebar.slice(1) : sidebar;

  const groups: DrawerGroup[] = [];
  for (const item of rest) {
    if (item.type === "category") {
      const links = collectLinks(item.items);
      if (links.length === 0) continue;
      const id =
        typeof item.customProps?.id === "string"
          ? item.customProps.id
          : undefined;
      groups.push({
        key: id ?? item.label,
        label: item.label,
        links,
        hasActive: isActiveSidebarItem(item, path),
      });
    }
  }

  const activeGroup = groups.find((group) => group.hasActive);
  const defaultOpen = activeGroup?.key ?? groups[0]?.key;

  return (
    <div className={styles.drawerSidebar}>
      {partLink && (
        <Link
          to={partLink.href}
          className={
            isSamePath(partLink.href, path)
              ? `${styles.partTitle ?? ""} ${styles.partTitleActive ?? ""}`
              : styles.partTitle
          }
          aria-current={isSamePath(partLink.href, path) ? "page" : undefined}
          onClick={() => {
            mobileSidebar.toggle();
          }}
        >
          {partLink.label}
        </Link>
      )}

      {groups.length > 0 && (
        <Accordion
          key={defaultOpen ?? "none"}
          defaultValue={defaultOpen ? [defaultOpen] : []}
          className={styles.accordion}
        >
          {groups.map((group) => (
            <AccordionItem
              key={group.key}
              value={group.key}
              className={styles.groupItem}
            >
              <AccordionHeader render={<h3 />} className={styles.groupHeader}>
                <AccordionTrigger className={styles.groupTrigger}>
                  <span className={styles.groupLabel}>{group.label}</span>
                </AccordionTrigger>
              </AccordionHeader>
              <AccordionPanel className={styles.groupPanel}>
                <ul className={styles.linkList}>
                  {group.links.map((link) => {
                    const isActive = isActiveSidebarItem(link, path);
                    return (
                      <li
                        key={link.docId ?? link.href}
                        className={styles.linkItem}
                      >
                        <Link
                          to={link.href}
                          className={
                            isActive
                              ? `${styles.link ?? ""} ${styles.linkActive ?? ""}`
                              : styles.link
                          }
                          aria-current={isActive ? "page" : undefined}
                          onClick={() => {
                            mobileSidebar.toggle();
                          }}
                        >
                          {link.label}
                        </Link>
                      </li>
                    );
                  })}
                </ul>
              </AccordionPanel>
            </AccordionItem>
          ))}
        </Accordion>
      )}
    </div>
  );
}

export interface Props {
  sidebar: readonly PropSidebarItem[];
  path: string;
}

function DocSidebarMobile(props: Props): ReactNode {
  return (
    <NavbarSecondaryMenuFiller
      component={DocSidebarMobileSecondaryMenu}
      props={props}
    />
  );
}

export default React.memo(DocSidebarMobile);
