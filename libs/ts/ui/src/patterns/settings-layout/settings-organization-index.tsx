import { ChevronRight, Inbox, type LucideIcon } from "lucide-react";
import { type MouseEvent } from "react";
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
  /** What stays on a computer, such as "role changes", "removal", "the audit log", "Agents". */
  computerOnly: readonly string[];
  onFollow?: (event: MouseEvent, href: string) => void;
};

const computerOnlyFormat = new Intl.ListFormat("en", { type: "conjunction" });

export function SettingsOrganizationIndex({
  label,
  current,
  sections,
  requests,
  computerOnly,
  onFollow,
}: SettingsOrganizationIndexProps) {
  const computerOnlyList = computerOnlyFormat.format(computerOnly);

  return (
    <>
      <Card className={styles.indexCard}>
        <nav aria-label={label}>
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
                  <span>Requests waiting on you</span>
                  <span className={styles.indexCount}>
                    <span> {requests.count}</span>
                    <Icon icon={ChevronRight} className={styles.indexChevron} />
                  </span>
                </Link>
              </li>
            )}
          </ul>
        </nav>
      </Card>
      {computerOnly.length > 0 && (
        <p className={styles.indexCaption}>
          {computerOnlyList.charAt(0).toUpperCase() + computerOnlyList.slice(1)}{" "}
          {computerOnly.length === 1 ? "is" : "are"} on a computer.
        </p>
      )}
    </>
  );
}
