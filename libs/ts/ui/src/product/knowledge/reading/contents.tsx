"use client";

import { useTranslations } from "#translator";
import { ChevronDown } from "lucide-react";
import {
  useLayoutEffect,
  useState,
  type ReactNode,
  type RefObject,
} from "react";
import { Icon } from "../../../icon";
import { Button } from "../../../primitives/button";
import { useFormats } from "../../../format";
import { observeBlockScrollEdges } from "../../../styles/scroll-edges";
import styles from "./reading.module.css";

export function ReadingFold({
  title,
  children,
  open,
  alwaysOpen,
}: {
  title: string;
  children: ReactNode;
  open?: boolean;
  alwaysOpen?: boolean;
}) {
  if (alwaysOpen) {
    return (
      <section className={styles.readingFold} data-always-open="">
        <h3>{title}</h3>
        {children}
      </section>
    );
  }

  return (
    <details open={open} className={styles.readingFold}>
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
  body,
  markdown,
  entryId,
  phone,
  wide,
}: {
  body: RefObject<HTMLDivElement | null>;
  markdown: string;
  entryId: string;
  phone?: boolean;
  wide: boolean;
}) {
  const t = useTranslations();
  const { number } = useFormats();
  const beginningLabel = t("ui.knowledge.reading.beginning");
  const continueLabel = t("ui.knowledge.reading.continueReading");
  const endLabel = t("ui.knowledge.reading.end");
  const [sections, setSections] = useState<readonly Section[]>([]);
  const [current, setCurrent] = useState<HTMLElement>();
  const [list, setList] = useState<HTMLUListElement | null>(null);

  useLayoutEffect(() => {
    if (wide || !list) return;
    const unobserve = observeBlockScrollEdges(list);
    return () => {
      unobserve();
      list.removeAttribute("data-fade-before");
      list.removeAttribute("data-fade-after");
    };
  }, [list, wide]);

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
  }, [body, entryId, markdown, beginningLabel, continueLabel, endLabel]);

  return (
    sections.length > 0 && (
      <div className={styles.contentsSection} data-wide={wide || undefined}>
        <ReadingFold
          key={entryId}
          alwaysOpen={wide}
          title={
            wide
              ? t("ui.knowledge.reading.contents")
              : t("ui.knowledge.reading.contentsCount", {
                  count: number(sections.length),
                })
          }
        >
          <ul ref={setList} className={styles.contents}>
            {sections.map(({ target, label }, index) => (
              <li key={index}>
                <Button
                  variant="ghost"
                  size={phone ? "touch" : "md"}
                  aria-current={
                    (current ?? sections[0]?.target) === target
                      ? "location"
                      : undefined
                  }
                  onClick={() => {
                    setCurrent(target);
                    target.tabIndex = -1;
                    target.focus({ preventScroll: true });
                    target.scrollIntoView({ block: "start" });
                  }}
                >
                  {label}
                </Button>
              </li>
            ))}
          </ul>
        </ReadingFold>
      </div>
    )
  );
}
