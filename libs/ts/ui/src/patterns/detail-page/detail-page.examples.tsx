"use client";

import {
  ChevronLeft,
  Copy,
  Eraser,
  FilePenLine,
  FolderInput,
  History,
  Link,
  Pencil,
  Pin,
} from "lucide-react";
import { useEffect, useRef, useState, type ReactNode } from "react";
import { Icon } from "../../icon";
import { Button } from "../../primitives/button";
import { MenuItem, MenuSeparator } from "../../primitives/menu";
import { StateChip } from "../../primitives/state-chip";
import { Tag } from "../../primitives/tag";
import { VisuallyHidden } from "../../primitives/visually-hidden";
import { Banner } from "../banner";
import { Breadcrumb } from "../breadcrumb";
import { CopyField } from "../copy-field";
import {
  DetailPage,
  DetailPageActions,
  DetailPageFacts,
  type DetailPageProps,
} from "./detail-page";
import styles from "./detail-page-stories.module.css";

const actions = [
  { label: "Edit", icon: Pencil },
  { label: "History", icon: History },
];
const copyConfirmationMs = 1600;
const shortLink = "lorebay.example.com/k/7rq2mw4c";
const ancestors = [
  { label: "Customer research", href: "#research" },
  { label: "Knowledge", href: "#knowledge" },
];

type DetailExampleRecord = {
  title: string;
  ancestors: readonly { label: string; href: string }[];
  policiesHref: string;
  shortLink: string;
  summary: string;
  readingNote: string;
  author: string;
  sponsor: string;
  approver: string;
  revised: string;
  taskKey: string;
  taskAge: string;
  neighbors: readonly { title: string; href: string }[];
};

function RecipeFacts({
  worst,
  record,
}: {
  worst: boolean;
  record?: DetailExampleRecord;
}) {
  return (
    <DetailPageFacts
      facts={[
        {
          label: "Linked from",
          value: worst ? "Not linked from anywhere yet" : "5",
        },
        { label: "Links to", value: "3 · 1 broken" },
        {
          label: "In Policies",
          value: record ? (
            record.neighbors.map(({ title, href }) => (
              <a key={href} className={styles.factLink} href={href}>
                {title}
              </a>
            ))
          ) : (
            <>
              <a className={styles.factLink} href="#escalations">
                ‹ Escalations
              </a>{" "}
              ·{" "}
              <a className={styles.factLink} href="#returns-window">
                Returns window ›
              </a>
            </>
          ),
        },
        {
          label: "Short link",
          value: (
            <CopyField
              variant="fact"
              value={record?.shortLink ?? shortLink}
              copyLabel="Copy short link"
              className={styles.shortLink}
              mono
            />
          ),
        },
      ]}
    />
  );
}

export function DetailPageExample({
  variant = "side-facts",
  state = "demo",
  status = <StateChip tone="info">To review</StateChip>,
  harness,
  phone = false,
  record,
}: {
  variant?: DetailPageProps["variant"];
  state?: "demo" | "worst" | "loading";
  status?: ReactNode;
  harness?: ReactNode;
  phone?: boolean;
  record?: DetailExampleRecord;
}) {
  const [notice, setNotice] = useState("");
  const [copyStatus, setCopyStatus] = useState<"copied" | "failed">();
  const reset = useRef<ReturnType<typeof setTimeout>>(undefined);

  useEffect(
    () => () => {
      clearTimeout(reset.current);
    },
    [],
  );

  async function copy(text: string, inline = false) {
    let result: "copied" | "failed";
    try {
      await navigator.clipboard.writeText(text);
      result = "copied";
    } catch {
      result = "failed";
    }
    const message = result === "copied" ? "Link copied" : "Could not copy link";
    setNotice(message);
    if (inline) {
      clearTimeout(reset.current);
      setCopyStatus(result);
      reset.current = setTimeout(() => {
        setCopyStatus(undefined);
        setNotice((current) => (current === message ? "" : current));
      }, copyConfirmationMs);
    }
  }

  const copyLink = () =>
    void copy(record?.shortLink ?? window.location.href, true);
  const copyLabel =
    copyStatus === "copied"
      ? "Copied"
      : copyStatus === "failed"
        ? "Couldn't copy"
        : "Copy link";
  const announceAction = (label: string) => {
    setNotice(label + ": done in the demo");
  };
  const worst = state === "worst";
  const title =
    record?.title ??
    (worst
      ? "Refunds for partner orders paid by invoice across two payment periods"
      : "Refund policy");

  return (
    <main
      className={styles.example}
      data-variant={variant}
      data-phone={phone || undefined}
    >
      <div className={styles.frame}>
        <DetailPage
          variant={variant}
          loading={state === "loading"}
          className={phone ? styles.phonePage : undefined}
          breadcrumb={
            phone ? (
              <nav aria-label="Breadcrumb">
                <a
                  className={styles.back}
                  href={record?.policiesHref ?? "#policies"}
                >
                  <Icon icon={ChevronLeft} />
                  Policies
                </a>
              </nav>
            ) : (
              <Breadcrumb
                ancestors={record?.ancestors ?? ancestors}
                current="Policies"
                className={styles.trail}
              />
            )
          }
          title={title}
          tag={<Tag>Rule</Tag>}
          status={status}
          summary={
            record?.summary ?? "When we refund in full, in part, or not at all."
          }
          readingNote={
            record?.readingNote ??
            "Agents read this in full at the start of every session in Ops."
          }
          byline={
            <>
              Written by {record?.author ?? "Harbor"} {harness} for{" "}
              {record?.sponsor ?? "Miles"} · approved by{" "}
              {record?.approver ?? "Elena"}, {record?.revised ?? "Nov 20"}
            </>
          }
          banner={
            <Banner
              tone="neutral"
              title="1 change waiting"
              titleElement="span"
              icon={FilePenLine}
              detail="A change is waiting for review. Agents read this version."
              actions={
                <Button
                  size="sm"
                  onClick={() => {
                    setNotice("Opens the waiting change");
                  }}
                >
                  Review
                </Button>
              }
            >
              · from {record?.taskKey ?? "T-41"} · {record?.author ?? "Harbor"}{" "}
              for {record?.sponsor ?? "Miles"} · {record?.taskAge ?? "2 h"}
            </Banner>
          }
          actions={
            <DetailPageActions
              inline={
                <>
                  {actions.map(({ icon, label }) => (
                    <Button
                      key={label}
                      leadingIcon={icon}
                      variant="ghost"
                      onClick={() => {
                        announceAction(label);
                      }}
                    >
                      {label}
                    </Button>
                  ))}
                  <Button leadingIcon={Link} variant="ghost" onClick={copyLink}>
                    {copyLabel}
                  </Button>
                </>
              }
              compactItems={
                <>
                  {actions.map(({ icon, label }) => (
                    <MenuItem
                      key={label}
                      value={label}
                      onSelect={() => {
                        announceAction(label);
                      }}
                    >
                      <Icon icon={icon} />
                      {label}
                    </MenuItem>
                  ))}
                  <MenuItem value="copy-link" onSelect={copyLink}>
                    <Icon icon={Link} />
                    Copy link
                  </MenuItem>
                </>
              }
              overflowItems={
                <>
                  <MenuItem
                    value="pin"
                    onSelect={() => {
                      announceAction("Pin to Home");
                    }}
                  >
                    <Icon icon={Pin} />
                    Pin to Home
                  </MenuItem>
                  <MenuItem
                    value="copy-short-link"
                    onSelect={() => void copy(shortLink)}
                  >
                    <Icon icon={Copy} />
                    Copy short link
                  </MenuItem>
                  <MenuItem
                    value="move"
                    onSelect={() => {
                      announceAction("Move to");
                    }}
                  >
                    <Icon icon={FolderInput} />
                    Move to…
                  </MenuItem>
                  <MenuSeparator />
                  <MenuItem
                    value="erase"
                    variant="danger"
                    onSelect={() => {
                      announceAction("Erase entry");
                    }}
                  >
                    <Icon icon={Eraser} />
                    Erase entry…
                  </MenuItem>
                </>
              }
            />
          }
          facts={
            variant === "side-facts" ? (
              <RecipeFacts worst={worst} record={record} />
            ) : (
              <>
                <Tag>
                  {worst ? "Not linked from anywhere yet" : "Linked from 5"}
                </Tag>
                <Tag>Links to 3 · 1 broken</Tag>
              </>
            )
          }
        >
          <p className={styles.intro}>
            Every refund is full, partial or none, decided by what went wrong
            with the order.
          </p>
          <h2>What each answer means</h2>
          <ul>
            <li>
              <b>Full:</b> the item never arrived or arrived broken.
            </li>
            <li>
              <b>Partial:</b> the order worked but fell short, such as arriving
              late or incomplete. Partial refunds are capped at $500.
            </li>
            <li>
              <b>None:</b> the order was as described and the request is past
              the returns window.
            </li>
          </ul>
          <h2>Above the cap</h2>
          <p>
            Anything over $500 waits for a person to approve it. Agents ask in
            Requests and never approve their own work.
          </p>
        </DetailPage>
      </div>
      <VisuallyHidden role="status">{notice}</VisuallyHidden>
    </main>
  );
}
