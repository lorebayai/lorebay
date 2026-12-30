"use client";

import { Avatar, AvatarFallback } from "@lorebay/ui/avatar";
import type { KindActor } from "@lorebay/ui/kind-mark";
import { isolateValues } from "@lorebay/ui/ltr-value";
import { personInitials } from "@lorebay/ui/person-initials";
import { Tile } from "@lorebay/ui/tile";
import { ToolBadge } from "@lorebay/ui/vendor-mark";
import { VisuallyHidden } from "@lorebay/ui/visually-hidden";
import type { ReactNode } from "react";
import { createPortal } from "react-dom";
import css from "./request-detail.module.css";

const tones = { 1: "tint-1", 2: "tint-2", 3: "tint-3" } as const;

export function RequestCardHead({
  actor,
  shortAsker,
  asksLine,
  askerSubline,
  question,
  wrapValues,
  pageHeading,
  showPhoneMenu,
  effectiveManagement,
  phoneMoreTarget,
}: {
  actor: KindActor;
  shortAsker: string;
  asksLine: string;
  askerSubline?: string;
  question: string;
  wrapValues: boolean;
  pageHeading?: boolean;
  showPhoneMenu: boolean;
  effectiveManagement?: ReactNode;
  phoneMoreTarget?: HTMLElement | null;
}) {
  const Heading = pageHeading ? "h1" : "h2";
  return (
    <>
      <div className={css.askerHead}>
        <span className={css.askerMark} aria-hidden="true">
          {actor.type === "person" ? (
            <Avatar size="lg" className={css.askerTile}>
              <AvatarFallback>{personInitials(actor.name)}</AvatarFallback>
            </Avatar>
          ) : (
            <Tile
              size="lg"
              tone={tones[actor.tint ?? 1]}
              letter={actor.initial ?? Array.from(shortAsker.trim())[0] ?? ""}
              className={css.askerTile}
            />
          )}
          {actor.type !== "person" && actor.harness && (
            <ToolBadge
              vendor={actor.harness}
              className={css.askerToolBadge}
              glyphClassName={css.askerToolGlyph}
            />
          )}
        </span>
        <div className={css.askerCopy}>
          <strong className={css.askerName} dir="auto">
            {asksLine}
            {actor.type !== "person" && actor.harness && (
              <VisuallyHidden> ({actor.harness})</VisuallyHidden>
            )}
          </strong>
          {askerSubline && (
            <span className={css.askerSpace}>
              <bdi>{askerSubline}</bdi>
            </span>
          )}
        </div>
        {showPhoneMenu && effectiveManagement && !phoneMoreTarget && (
          <span className={css.phoneCardMenu}>{effectiveManagement}</span>
        )}
        {showPhoneMenu &&
          effectiveManagement &&
          phoneMoreTarget &&
          createPortal(effectiveManagement, phoneMoreTarget)}
      </div>
      <Heading
        data-pane-heading
        tabIndex={-1}
        className={question.length > 80 ? css.longWords : css.question}
        dir="auto"
      >
        <bdi>{isolateValues(question, "", wrapValues)}</bdi>
      </Heading>
    </>
  );
}
