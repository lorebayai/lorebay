"use client";

import { useSyncExternalStore, type ReactNode } from "react";
import styles from "./token-pages.module.css";

function subscribeToTokens(update: () => void) {
  const observer = new MutationObserver(update);
  observer.observe(document.documentElement, { attributes: true });
  const preferences = [
    matchMedia("(prefers-color-scheme: dark)"),
    matchMedia("(prefers-reduced-motion: reduce)"),
  ];
  for (const preference of preferences)
    preference.addEventListener("change", update);
  return () => {
    observer.disconnect();
    for (const preference of preferences)
      preference.removeEventListener("change", update);
  };
}

export function TokenValue({ property }: { property: string }) {
  const value = useSyncExternalStore(
    subscribeToTokens,
    () =>
      getComputedStyle(document.documentElement)
        .getPropertyValue(property)
        .trim(),
    () => "",
  );
  return <output className={styles.value}>{value}</output>;
}

export function TokenPage({
  title,
  children,
}: {
  title: string;
  children: ReactNode;
}) {
  return (
    <main className={styles.page}>
      <h1 className={styles.title}>{title}</h1>
      {children}
    </main>
  );
}
