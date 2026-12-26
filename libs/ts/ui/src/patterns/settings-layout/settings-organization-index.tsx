import { ChevronRight, Inbox, type LucideIcon } from "lucide-react";
import { type MouseEvent } from "react";
import { useTranslations } from "#translator";
import { useFormats } from "../../format";
import { Icon } from "../../icon";
import { Card } from "../../primitives/card";
import { Link } from "../../primitives/link";
import styles from "./settings-layout.module.css";

export type SettingsIndexSection = {
  id: string;
  label: string;
  icon: LucideIcon;
  href: string;
};

export type SettingsOrganizationIndexProps = {
  label: string;
  current?: string;
  /** Readable sections in the computer's order, server entries included. */
  sections: readonly SettingsIndexSection[];
  /** "Requests waiting on you", where the Inbox is released. */
  requests?: { href: string; count: number };
  onFollow?: (event: MouseEvent, href: string) => void;
};

export function SettingsOrganizationIndex({
  label,
  current,
  sections,
  requests,
  onFollow,
}: SettingsOrganizationIndexProps) {
  const t = useTranslations();
  const { number } = useFormats();
  return (
    <>
      <Card className={styles.indexCard}>
        <nav aria-label={label} data-settings-org-index="">
          <ul className={styles.indexRows}>
            {sections.map(({ id, label, icon, href }) => (
              <li key={id}>
                <Link
                  className={styles.indexRow}
                  href={href}
                  aria-current={id === current ? "page" : undefined}
                  onClick={(event) => onFollow?.(event, href)}
                >
                  <Icon icon={icon} />
                  <span>{label}</span>
                  <Icon icon={ChevronRight} className={styles.indexChevron} />
                </Link>
              </li>
            ))}
            {requests && (
              <li>
                <Link
                  className={styles.indexRow}
                  href={requests.href}
                  onClick={(event) => onFollow?.(event, requests.href)}
                >
                  <Icon icon={Inbox} />
                  <span>
                    {t("ui.patterns.settingsOrganizationIndex.requestsWaiting")}
                  </span>
                  <span className={styles.indexCount}>
                    <span>
                      {" "}
                      {number(requests.count, { useGrouping: false })}
                    </span>
                    <Icon icon={ChevronRight} className={styles.indexChevron} />
                  </span>
                </Link>
              </li>
            )}
          </ul>
        </nav>
      </Card>
    </>
  );
}
