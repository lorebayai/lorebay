"use client";

import { useTranslations } from "#translator";
import { ChevronDown } from "lucide-react";
import { useLayoutEffect, useRef, useState, type ReactNode } from "react";
import { Icon } from "../../../icon";
import { Button } from "../../../primitives/button";
import styles from "./reading.module.css";

export function ReadingFold({
  title,
  children,
}: {
  title: string;
  children: ReactNode;
}) {
  return (
    <details className={styles.readingFold}>
      <summary>
        {title} <Icon icon={ChevronDown} size="sm" />
      </summary>
      {children}
    </details>
  );
}

interface Section {
  label: string;
  target: HTMLElement;
}

export function Contents({
  children,
  entryId,
  phone,
}: {
  children: ReactNode;
  entryId: string;
  phone?: boolean;
}) {
  const t = useTranslations();
  const beginningLabel = t("ui.knowledge.reading.beginning");
  const continueLabel = t("ui.knowledge.reading.continueReading");
  const endLabel = t("ui.knowledge.reading.end");
  const body = useRef<HTMLDivElement>(null);
  const [sections, setSections] = useState<readonly Section[]>([]);

  useLayoutEffect(() => {
    const element = body.current;
    if (!element) return;
    function measure() {
      if (!element) return;
      const headings = Array.from(
        element.querySelectorAll<HTMLElement>("h2, h3, h4, h5, h6"),
      ).map((target) => ({ label: target.textContent.trim(), target }));
      const long = element.offsetHeight >= window.innerHeight * 3;
      const blocks = Array.from(element.querySelectorAll<HTMLElement>("p"));
      const contents =
        headings.length > 2 || (long && headings.length)
          ? headings
          : long
            ? [
                { label: beginningLabel, target: blocks[0] ?? element },
                {
                  label: continueLabel,
                  target: blocks[Math.floor(blocks.length / 2)] ?? element,
                },
                { label: endLabel, target: blocks.at(-1) ?? element },
              ].filter(
                (section, index, all) =>
                  all.findIndex(({ target }) => target === section.target) ===
                  index,
              )
            : [];
      setSections((previous) =>
        previous.length === contents.length &&
        previous.every(
          (section, index) =>
            section.target === contents[index]?.target &&
            section.label === contents[index].label,
        )
          ? previous
          : contents,
      );
    }

    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(element);
    window.addEventListener("resize", measure);
    return () => {
      observer.disconnect();
      window.removeEventListener("resize", measure);
    };
  }, [entryId, children, beginningLabel, continueLabel, endLabel]);

  return (
    <div className={styles.article}>
      {!!sections.length && (
        <ReadingFold key={entryId} title={t("ui.knowledge.reading.contents")}>
          <ol className={styles.contents}>
            {sections.map(({ target, label }, index) => (
              <li key={index}>
                <Button
                  variant="ghost"
                  size={phone ? "touch" : "md"}
                  onClick={() => {
                    target.tabIndex = -1;
                    target.focus({ preventScroll: true });
                    target.scrollIntoView({ block: "start" });
                  }}
                >
                  {label}
                </Button>
              </li>
            ))}
          </ol>
        </ReadingFold>
      )}
      <div ref={body} className={styles.body}>
        {children}
      </div>
    </div>
  );
}
