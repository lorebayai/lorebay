"use client";

import { useEffect, useRef, type ReactNode } from "react";
import { QuestionSheet, type QuestionSheetProps } from "./question-sheet";
import styles from "./question-sheet.module.css";

export interface QuestionWithFileProps {
  file: ReactNode;
  question: Omit<QuestionSheetProps, "face" | "slim">;
}

export function QuestionWithFile({ file, question }: QuestionWithFileProps) {
  const sheetRef = useRef<HTMLElement>(null);

  useEffect(() => {
    const sheet = sheetRef.current;
    if (!sheet) return;

    const viewport = window.visualViewport;
    const measure = () => {
      const height = viewport?.height ?? window.innerHeight;
      const sheetHeight = sheet.offsetHeight;
      sheet.toggleAttribute("data-tall-stacked", sheetHeight > height * 0.6);
      sheet.toggleAttribute("data-tall-beside", sheetHeight > height - 64);
    };
    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(sheet);
    window.addEventListener("resize", measure);
    viewport?.addEventListener("resize", measure);
    return () => {
      observer.disconnect();
      window.removeEventListener("resize", measure);
      viewport?.removeEventListener("resize", measure);
    };
  }, []);

  return (
    <div className={styles.fileLayout}>
      <div className={styles.fileColumns}>
        <div className={styles.file}>{file}</div>
        <QuestionSheet {...question} ref={sheetRef} />
      </div>
    </div>
  );
}
