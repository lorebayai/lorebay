import type { ReactNode } from "react";
import Link from "@docusaurus/Link";
import Translate from "@docusaurus/Translate";
import { useDocsSidebar } from "@docusaurus/plugin-content-docs/client";
import type {
  PropSidebarItem,
  PropSidebarItemCategory,
} from "@docusaurus/plugin-content-docs";
import {
  Accordion,
  AccordionHeader,
  AccordionItem,
  AccordionPanel,
  AccordionTrigger,
} from "@lorebay/ui/accordion";
import { PART_CONFIG, type PartId } from "../manual-data";
import styles from "./ManualPartIndex.module.css";

interface ResolvedLink {
  key: string;
  label: string;
  href: string;
  docId?: string;
}

interface ResolvedGroup {
  key: string;
  label: string;
  id?: string;
  links: ResolvedLink[];
}

function collectLinks(items: readonly PropSidebarItem[]): ResolvedLink[] {
  const out: ResolvedLink[] = [];
  for (const item of items) {
    if (item.type === "link" && item.href) {
      out.push({
        key: item.docId ?? item.href,
        label: item.label,
        href: item.href,
        docId: item.docId,
      });
    } else if (item.type === "category") {
      out.push(...collectLinks(item.items));
    }
  }
  return out;
}

function getCategoryId(cat: PropSidebarItemCategory): string | undefined {
  const id = cat.customProps?.id;
  return typeof id === "string" ? id : undefined;
}

function readPartSidebar(
  items: readonly PropSidebarItem[],
  indexDocId: string,
): {
  title: string | undefined;
  groups: ResolvedGroup[];
  loose: ResolvedLink[];
} {
  let title: string | undefined;
  const groups: ResolvedGroup[] = [];
  const loose: ResolvedLink[] = [];

  for (const item of items) {
    if (item.type === "link") {
      if (item.docId === indexDocId) {
        title = item.label;
        continue;
      }
      if (item.href) {
        loose.push({
          key: item.docId ?? item.href,
          label: item.label,
          href: item.href,
          docId: item.docId,
        });
      }
    } else if (item.type === "category") {
      const links = collectLinks(item.items);
      if (links.length === 0) continue;
      const id = getCategoryId(item);
      groups.push({
        key: id ?? item.label,
        label: item.label,
        id,
        links,
      });
    }
  }

  return { title, groups, loose };
}

export interface ManualPartIndexProps {
  partId: PartId;
  docId: string;
  fallbackTitle: string;
}

export default function ManualPartIndex({
  partId,
  docId,
  fallbackTitle,
}: ManualPartIndexProps): ReactNode {
  const sidebar = useDocsSidebar();
  const config = PART_CONFIG[partId];
  const { title, groups, loose } = readPartSidebar(sidebar?.items ?? [], docId);
  const heading = title ?? fallbackTitle;

  if (config.kind === "steps") {
    const nonStepSet = new Set(config.nonStepIds);
    const steps: ResolvedLink[] = [];
    const goodToKnow: ResolvedLink[] = [...loose];

    for (const group of groups) {
      const isStepGroup = group.id === config.stepsCategoryId;
      for (const link of group.links) {
        const isNonStep =
          link.docId !== undefined && nonStepSet.has(link.docId);
        if (isStepGroup && !isNonStep) {
          steps.push(link);
        } else {
          goodToKnow.push(link);
        }
      }
    }

    const showNumbers = steps.length >= 2;
    const firstStep = steps[0];
    const laterSteps = steps.slice(1);

    return (
      <div className={styles.page} data-part-page="">
        <h1 className={styles.title}>{heading}</h1>

        {firstStep && (
          <ol className={styles.stepsList}>
            <li
              className={
                showNumbers ? styles.stepRowNumbered : styles.stepRowSingle
              }
            >
              {showNumbers && (
                <span className={styles.stepNumFirst} aria-hidden="true">
                  1
                </span>
              )}
              <div className={styles.stepBody}>
                <p className={styles.stepTitle}>{firstStep.label}</p>
                <Link to={firstStep.href} className={styles.startButton}>
                  <Translate id="manual.part.startHere">Start here</Translate>
                </Link>
              </div>
            </li>

            {laterSteps.map((step, idx) => (
              <li key={step.key} className={styles.stepRowNumbered}>
                <span className={styles.stepNumLater} aria-hidden="true">
                  {idx + 2}
                </span>
                <div className={styles.stepBody}>
                  <Link to={step.href} className={styles.stepLink}>
                    {step.label}
                  </Link>
                </div>
              </li>
            ))}
          </ol>
        )}

        {goodToKnow.length > 0 && (
          <section
            className={styles.goodToKnowSection}
            aria-labelledby="good-to-know"
          >
            <h2 id="good-to-know" className={styles.goodToKnowHeading}>
              <Translate id="manual.part.goodToKnow">Good to know</Translate>
            </h2>
            <ul className={styles.goodToKnowList}>
              {goodToKnow.map((link) => (
                <li key={link.key} className={styles.goodToKnowItem}>
                  <Link to={link.href} className={styles.plainLink}>
                    {link.label}
                  </Link>
                </li>
              ))}
            </ul>
          </section>
        )}
      </div>
    );
  }

  const allGroups =
    loose.length > 0
      ? [{ key: "_root", label: heading, links: loose }, ...groups]
      : groups;
  const firstKey = allGroups[0]?.key;

  return (
    <div className={styles.page} data-part-page="">
      <h1 className={styles.title}>{heading}</h1>

      <div className={styles.desktopGroups}>
        {allGroups.map((group, groupIdx) => (
          <section key={group.key} className={styles.groupRow}>
            <h2 className={styles.groupLabel}>{group.label}</h2>
            <ul className={styles.groupLinks}>
              {group.links.map((link) => {
                const isStartHere =
                  config.startHereId !== undefined &&
                  link.docId === config.startHereId;
                return (
                  <li key={link.key} className={styles.groupLinkItem}>
                    <Link
                      to={link.href}
                      className={
                        groupIdx === 0
                          ? `${styles.plainLink ?? ""} ${styles.plainLinkFirst ?? ""}`
                          : styles.plainLink
                      }
                    >
                      {link.label}
                    </Link>
                    {isStartHere && (
                      <span className={styles.startHereNote}>
                        <Translate id="manual.part.startHere">
                          Start here
                        </Translate>
                      </span>
                    )}
                  </li>
                );
              })}
            </ul>
          </section>
        ))}
      </div>

      {firstKey !== undefined && (
        <div className={styles.mobileGroups}>
          <Accordion defaultValue={[firstKey]}>
            {allGroups.map((group, groupIdx) => (
              <AccordionItem key={group.key} value={group.key}>
                <AccordionHeader
                  render={<h2 />}
                  className={styles.accordionHeader}
                >
                  <AccordionTrigger className={styles.accordionTrigger}>
                    <span className={styles.accordionLabel}>{group.label}</span>
                  </AccordionTrigger>
                </AccordionHeader>
                <AccordionPanel className={styles.accordionPanel}>
                  <ul className={styles.mobileLinkList}>
                    {group.links.map((link) => {
                      const isStartHere =
                        config.startHereId !== undefined &&
                        link.docId === config.startHereId;
                      return (
                        <li key={link.key} className={styles.mobileLinkItem}>
                          <Link
                            to={link.href}
                            className={
                              groupIdx === 0
                                ? `${styles.plainLink ?? ""} ${styles.plainLinkFirst ?? ""}`
                                : styles.plainLink
                            }
                          >
                            {link.label}
                          </Link>
                          {isStartHere && (
                            <span className={styles.startHereNote}>
                              <Translate id="manual.part.startHere">
                                Start here
                              </Translate>
                            </span>
                          )}
                        </li>
                      );
                    })}
                  </ul>
                </AccordionPanel>
              </AccordionItem>
            ))}
          </Accordion>
        </div>
      )}
    </div>
  );
}
