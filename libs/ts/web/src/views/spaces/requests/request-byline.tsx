import { HarnessLogo } from "@lorebay/ui/harness-logo";
import type { Request } from "./request";
import css from "./request-byline.module.css";

/** The asker's name and tool, then `after`, with a dot between the two. */
export function AskerLine({
  name,
  harness,
  after,
}: {
  name: string;
  harness?: string;
  after?: string;
}) {
  return (
    <>
      {name && <bdi className={harness ? css.name : undefined}>{name}</bdi>}
      {name && harness && (
        <>
          {" "}
          <HarnessLogo harness={harness} presentation="nested" />
        </>
      )}
      {name && after && " · "}
      {after}
    </>
  );
}

export function RequestByline({
  request,
  note,
}: {
  request: Pick<Request, "asker" | "askerHarness" | "who" | "target">;
  note?: string;
}) {
  const { asker, askerHarness, who, target } = request;
  const after = [target.title, note].filter(Boolean).join(" · ");
  if (target.spaceOnly) return after;
  return (
    <AskerLine
      name={who ?? asker}
      harness={who ? undefined : askerHarness}
      after={after}
    />
  );
}
