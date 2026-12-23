"use client";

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

const pictures = {
  connectors: {
    number: 1,
    label:
      "Claude app, Settings, Connectors. Marker 1 is on Add custom connector.",
    caption: "In Settings › Connectors, choose Add custom connector",
  },
  add: {
    number: 2,
    label:
      "The Add custom connector dialog, with a Name field and a Remote MCP server URL field. Marker 2 is on Add.",
    caption: "Paste the name and the address, then choose Add",
  },
  admin: {
    number: 1,
    label:
      "Claude app, Settings, Connectors, with Lorebay in the list. Marker 1 is on its Connect button.",
    caption: "In Settings › Connectors, choose Connect beside Lorebay",
  },
  skill: {
    number: 1,
    label:
      "Claude app, Settings, Capabilities. Marker 1 is on Upload skill under Skills.",
    caption: "In Settings › Capabilities, choose Upload skill",
  },
} satisfies Record<Picture, { number: number; caption: string; label: string }>;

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
  const guide = pictures[picture];
  const number = step ?? guide.number;
  const label = guide.label.replace(
    `Marker ${String(guide.number)}`,
    `Marker ${String(number)}`,
  );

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
            Claude app
          </span>
        </span>
        <span className={styles.windowBody}>
          <span className={styles.navigation}>
            <b>Settings</b>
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
              {picture === "skill" ? "Capabilities" : <i />}
            </span>
            <span
              className={styles.navigationItem}
              data-selected={picture !== "skill" || undefined}
            >
              {picture === "skill" ? <i /> : "Connectors"}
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
                  <b>Skills</b>
                  <span className={styles.windowButton} data-target="">
                    Upload skill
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
                  <b className={styles.connectorName}>Lorebay</b>
                  <span className={styles.windowButton} data-target="">
                    Connect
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
                      Add custom connector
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
                <b>Add custom connector</b>
                <span className={styles.fieldLabel}>Name</span>
                <IllustratedField
                  key={`name-${name}-${String(typing?.name?.revision ?? 0)}`}
                  value={name}
                  typing={typing?.name}
                />
                <span className={styles.fieldLabel}>Remote MCP server URL</span>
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
                    Add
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
        <span>{guide.caption}</span>
      </p>
    </div>
  );
}
