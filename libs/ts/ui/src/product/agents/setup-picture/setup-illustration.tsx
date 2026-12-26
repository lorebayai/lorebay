"use client";

import { useLocale, useTranslations } from "#translator";
import { useEffect, useState } from "react";
import { VendorMark } from "../../../brand/vendor-mark";
import styles from "./setup-picture.module.css";

export type ConnectorField = "name" | "address";

type Picture = "connectors" | "add" | "admin" | "skill";

type Typing = {
  revision: number;
  delay: number;
};

export type ConnectorTyping = Partial<Record<ConnectorField, Typing>>;

// The illustration uses the tool's English interface labels when it has no matching locale.
const english = {
  app: "Claude",
  settings: "Settings",
  connectors: "Connectors",
  capabilities: "Capabilities",
  skills: "Skills",
  upload: "Upload skill",
  addConnector: "Add custom connector",
  name: "Name",
  address: "Remote MCP server URL",
  connect: "Connect",
  add: "Add",
} as const;

const wordsByLocale: Readonly<
  Record<string, Record<keyof typeof english, string>>
> = {
  en: english,
};

export function illustrationWords(locale: string) {
  return (
    wordsByLocale[locale] ??
    wordsByLocale[new Intl.Locale(locale).language] ??
    english
  );
}

const pictures = {
  connectors: {
    number: 1,
    label: "ui.agents.setupIllustration.connectorsAlt",
    caption: "ui.agents.setupIllustration.connectorsCaption",
  },
  add: {
    number: 2,
    label: "ui.agents.setupIllustration.addAlt",
    caption: "ui.agents.setupIllustration.addCaption",
  },
  admin: {
    number: 1,
    label: "ui.agents.setupIllustration.adminAlt",
    caption: "ui.agents.setupIllustration.adminCaption",
  },
  skill: {
    number: 1,
    label: "ui.agents.setupIllustration.skillAlt",
    caption: "ui.agents.setupIllustration.skillCaption",
  },
} as const;

function Marker({ number }: { number: number }) {
  return <span className={styles.marker}>{number}</span>;
}

function Lines({ first, second }: { first: number; second: number }) {
  return (
    <span className={styles.lines}>
      <i style={{ width: `${String(first)}%` }} />
      <i style={{ width: `${String(second)}%` }} />
    </span>
  );
}

function PlaceholderRow({ width }: { width: number }) {
  return (
    <span className={styles.windowRow}>
      <i className={styles.square} />
      <Lines first={width} second={width - 20} />
    </span>
  );
}

export function prefersReducedMotion() {
  return (
    document.documentElement.dataset.motion === "reduce" ||
    window.matchMedia("(prefers-reduced-motion: reduce)").matches
  );
}

function IllustratedField({
  value,
  typing,
}: {
  value: string;
  typing?: Typing;
}) {
  const [visibleLength, setVisibleLength] = useState(0);
  const [active, setActive] = useState(false);

  useEffect(() => {
    if (!typing) return;
    if (prefersReducedMotion()) {
      const timeout = window.setTimeout(() => {
        setVisibleLength(value.length);
      }, 0);
      return () => {
        window.clearTimeout(timeout);
      };
    }

    let interval: number | undefined;
    let length = 0;
    const start = window.setTimeout(() => {
      setActive(true);
      interval = window.setInterval(() => {
        length += 1;
        setVisibleLength(length);
        if (length >= value.length) {
          window.clearInterval(interval);
          setActive(false);
        }
      }, 28);
    }, typing.delay);

    return () => {
      window.clearTimeout(start);
      window.clearInterval(interval);
    };
  }, [typing, value]);

  return (
    <span className={styles.illustratedField} data-typing={active || undefined}>
      <span className={styles.fieldValue}>{value.slice(0, visibleLength)}</span>
      <i className={styles.caret} />
    </span>
  );
}

export function SetupIllustration({
  picture,
  name = "",
  address = "",
  typing,
  inactive,
  step,
}: {
  picture: Picture;
  name?: string;
  address?: string;
  typing?: ConnectorTyping;
  inactive?: boolean;
  step?: number;
}) {
  const t = useTranslations();
  const toolWords = illustrationWords(useLocale());
  const guide = pictures[picture];
  const number = step ?? guide.number;
  const words = { ...toolWords, number, brand: t("brand") };
  const label = t(guide.label, words);

  return (
    <div
      className={styles.picture}
      inert={inactive}
      aria-hidden={inactive || undefined}
    >
      <div className={styles.window} role="img" aria-label={label}>
        <span className={styles.windowTitle}>
          <span className={styles.windowDots}>
            <i />
            <i />
            <i />
          </span>
          <span className={styles.windowName}>
            <VendorMark vendor="claude-app" kind="tool" tone="brand" />
            {toolWords.app}
          </span>
        </span>
        <span className={styles.windowBody}>
          <span className={styles.navigation}>
            <b>{toolWords.settings}</b>
            <span className={styles.navigationItem}>
              <i />
            </span>
            <span className={styles.navigationItem}>
              <i />
            </span>
            <span className={styles.navigationItem}>
              <i />
            </span>
            <span
              className={styles.navigationItem}
              data-selected={picture === "skill" || undefined}
            >
              {picture === "skill" ? toolWords.capabilities : <i />}
            </span>
            <span
              className={styles.navigationItem}
              data-selected={picture !== "skill" || undefined}
            >
              {picture === "skill" ? <i /> : toolWords.connectors}
            </span>
          </span>
          <span className={styles.windowMain}>
            <i className={styles.windowHeading} />
            {picture === "skill" ? (
              <>
                <div className={styles.paragraph}>
                  <Lines first={84} second={62} />
                </div>
                <span className={styles.skills}>
                  <b>{toolWords.skills}</b>
                  <span className={styles.windowButton} data-target="">
                    {toolWords.upload}
                    <Marker number={number} />
                  </span>
                </span>
                <PlaceholderRow width={50} />
              </>
            ) : picture === "admin" ? (
              <>
                <PlaceholderRow width={58} />
                <span className={styles.windowRow} data-named="">
                  <i className={styles.square} />
                  <b className={styles.connectorName}>
                    {t("ui.agents.setupIllustration.lorebay", {
                      brand: t("brand"),
                    })}
                  </b>
                  <span className={styles.windowButton} data-target="">
                    {toolWords.connect}
                    <Marker number={number} />
                  </span>
                </span>
                <PlaceholderRow width={46} />
              </>
            ) : (
              <>
                <PlaceholderRow width={66} />
                <PlaceholderRow width={52} />
                <span
                  className={styles.windowButton}
                  data-target={picture === "connectors" ? "" : undefined}
                >
                  {picture === "connectors" ? (
                    <>
                      {toolWords.addConnector}
                      <Marker number={number} />
                    </>
                  ) : (
                    <i />
                  )}
                </span>
              </>
            )}
          </span>
          {picture === "add" && (
            <>
              <span className={styles.windowScrim} />
              <span className={styles.illustratedDialog}>
                <b>{toolWords.addConnector}</b>
                <span className={styles.fieldLabel}>{toolWords.name}</span>
                <IllustratedField
                  key={`name-${name}-${String(typing?.name?.revision ?? 0)}`}
                  value={name}
                  typing={typing?.name}
                />
                <span className={styles.fieldLabel}>{toolWords.address}</span>
                <IllustratedField
                  key={`address-${address}-${String(typing?.address?.revision ?? 0)}`}
                  value={address}
                  typing={typing?.address}
                />
                <span className={styles.dialogActions}>
                  <span className={styles.dialogGhost}>
                    <i />
                  </span>
                  <span className={styles.dialogAdd} data-target="">
                    {toolWords.add}
                    <Marker number={number} />
                  </span>
                </span>
              </span>
            </>
          )}
        </span>
      </div>
      <p className={styles.caption}>
        <span className={styles.captionNumber} aria-hidden="true">
          {number}
        </span>
        <span>{t(guide.caption, words)}</span>
      </p>
    </div>
  );
}
