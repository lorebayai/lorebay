import { Button } from "@lorebay/ui/button";
import { CheckPipsTrack } from "@lorebay/ui/check-pips";
import { FileThumbnail } from "@lorebay/ui/file-thumbnail";
import { Icon } from "@lorebay/ui/icon";
import { FileText } from "lucide-react";
import type { ReactNode } from "react";
import { followRouteLink } from "../../../../shell/route-navigation";
import type { ResultEvidence } from "../request";
import css from "./decision-view.module.css";

export function ResultCard({
  name,
  checks,
  preview,
  fact,
  href,
  onNavigate,
  after,
  excerpt,
  presentation,
}: ResultEvidence & {
  name: string;
  href?: string;
  onNavigate?: (href: string) => void;
  after?: ReactNode;
  excerpt?: string;
  presentation?: "pips";
}) {
  const summary = checks
    ? `Tested · ${String(checks.passed)} of ${String(checks.total)} checked`
    : fact;
  if (excerpt !== undefined) {
    return (
      <>
        <div className={css.excerptTitle}>
          <Icon icon={FileText} />
          <div>
            <h2>{name}</h2>
            <p dir="auto">{summary}</p>
          </div>
        </div>
        <blockquote className={css.excerpt}>{excerpt}</blockquote>
      </>
    );
  }
  const states = Array.from({ length: checks?.total ?? 0 }, (_, index) => {
    const passed = checks?.passed ?? 0;
    if (index < passed) return "passed" as const;
    return index < passed + (checks?.claimed ?? 0)
      ? ("says" as const)
      : ("unchecked" as const);
  });
  return (
    <div className={css.objectCard} data-preview={preview ? "" : undefined}>
      {preview && (
        <span className={css.objectThumb} aria-hidden="true">
          <FileThumbnail preview={preview} />
        </span>
      )}
      <span className={css.objectWords}>
        <strong>{name}</strong>
        {states.length > 0 &&
          (presentation === "pips" ? (
            <CheckPipsTrack
              variant="pips"
              name="Tested"
              items={states.map((state, index) => ({
                key: String(index + 1),
                label: `Check ${String(index + 1)}: ${state === "says" ? "reported passing" : state}`,
                state,
              }))}
            />
          ) : (
            <CheckPipsTrack states={states} />
          ))}
        {(summary || after) && (
          <span>
            {summary && <span>{summary}</span>}
            {summary && after && " · "}
            {after}
          </span>
        )}
      </span>
      {href && (
        <Button
          className={css.resultLink}
          render={<a href={href} />}
          size="sm"
          onClick={(event) => {
            followRouteLink(event, href, onNavigate);
          }}
        >
          See the result
        </Button>
      )}
    </div>
  );
}
