import { useTranslations } from "#translator";
import type { ReactNode } from "react";
import {
  Disclosure,
  DisclosurePanel,
  DisclosureTrigger,
} from "../../../primitives/disclosure";
import { cx } from "../../../styles/cx";
import styles from "./gone-page.module.css";

export interface GonePageProps {
  title: ReactNode;
  line: ReactNode;
  action: ReactNode;
  note?: ReactNode;
  details?: ReactNode;
  detailsLabel?: ReactNode;
  defaultDetailsOpen?: boolean;
  headingLevel?: 1 | 2;
  className?: string;
}

export function GonePage({
  title,
  line,
  action,
  note,
  details,
  detailsLabel,
  defaultDetailsOpen,
  headingLevel = 1,
  className,
}: GonePageProps) {
  const t = useTranslations();
  const Heading = headingLevel === 1 ? "h1" : "h2";
  return (
    <div className={cx(styles.page, className)}>
      <div className={styles.content}>
        <Heading className={styles.title} dir="auto">
          {title}
        </Heading>
        <div className={styles.line}>{line}</div>
        <div className={styles.action}>{action}</div>
        {note != null && <div className={styles.note}>{note}</div>}
        {details != null && (
          <Disclosure defaultOpen={defaultDetailsOpen}>
            <DisclosureTrigger
              className={styles.detailsTrigger}
              variant="detail"
            >
              {detailsLabel ?? t("ui.shared.gonePage.seeDetails")}
            </DisclosureTrigger>
            <DisclosurePanel>{details}</DisclosurePanel>
          </Disclosure>
        )}
      </div>
    </div>
  );
}
