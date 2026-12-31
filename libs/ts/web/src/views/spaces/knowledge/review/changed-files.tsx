"use client";

import { Link } from "@lorebay/ui/link";
import { type ReactNode, useContext } from "react";
import { useTranslations } from "#translator";
import { FrameWebBase } from "../../../../shell/app-frame";
import {
  allowedRouteHref,
  followRouteLink,
  type RouteNavigation,
} from "../../../../shell/route-navigation";
import css from "../../requests/waiting-on-you/review-evidence.module.css";

export type ReviewNavigation = {
  navigation: RouteNavigation;
  spaceId?: string;
};

export type ChangedFile = {
  id: string;
  key: string;
  short_link: string | null;
  name: string;
};

export function ReviewLink({
  url,
  navigation,
  spaceId,
  children,
}: ReviewNavigation & { url?: string | null; children: ReactNode }) {
  const base = useContext(FrameWebBase);
  const href = allowedRouteHref(base, navigation, url ?? undefined, undefined, {
    spaceId: spaceId || undefined,
  });
  return href ? (
    <Link
      href={href}
      onClick={(event) => {
        followRouteLink(event, href, navigation.onNavigate);
      }}
    >
      {children}
    </Link>
  ) : (
    children
  );
}

export function FileLink({
  file,
  ...context
}: ReviewNavigation & { file: ChangedFile }) {
  return (
    <ReviewLink {...context} url={file.short_link}>
      <bdi>{file.name}</bdi>
    </ReviewLink>
  );
}

export function FileChange({
  change,
  ...props
}: ReviewNavigation & { change: "attaches" | "removes"; file: ChangedFile }) {
  const t = useTranslations();
  return (
    <li dir="auto">
      {t.rich(
        change === "attaches"
          ? "web.knowledge.attachesFile"
          : "web.knowledge.removesFile",
        { file: () => <FileLink {...props} /> },
      )}
    </li>
  );
}

/** The files a waiting change attaches and removes, each with its link. */
export function ChangedFiles({
  attached = [],
  removed = [],
  ...context
}: ReviewNavigation & {
  attached?: readonly ChangedFile[];
  removed?: readonly ChangedFile[];
}) {
  if (!attached.length && !removed.length) return null;
  return (
    <ul className={css.lines} role="list">
      {attached.map((file) => (
        <FileChange key={file.id} {...context} change="attaches" file={file} />
      ))}
      {removed.map((file) => (
        <FileChange key={file.id} {...context} change="removes" file={file} />
      ))}
    </ul>
  );
}
