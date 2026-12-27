import { useFormats } from "@lorebay/ui/format";
import { HarnessLogo } from "@lorebay/ui/harness-logo";
import type { Request } from "./request";
import css from "./request-byline.module.css";

/** The asker's name and tool, then `after`, with a dot between the two. */
export function AskerLine({
  name,
  bareName,
  harness,
  after,
  wrap,
}: {
  name: string;
  bareName?: string;
  harness?: string;
  after?: string;
  wrap?: boolean;
}) {
  return (
    <span className={css.line} data-wrap={wrap || undefined}>
      {name && <bdi className={css.text}>{name}</bdi>}
      {name && harness && (
        <span className={css.fixed}>
          {" "}
          <HarnessLogo
            harness={harness}
            namedBy={bareName ?? name}
            presentation="nested"
          />
        </span>
      )}
      {name && after && <span className={css.fixed}> · </span>}
      {after && <bdi className={css.text}>{after}</bdi>}
    </span>
  );
}

export function RequestByline({
  request,
  note,
  wrap,
}: {
  request: Pick<
    Request,
    "asker" | "askerLabel" | "askerHarness" | "who" | "target"
  >;
  note?: string;
  wrap?: boolean;
}) {
  const format = useFormats();
  const { asker, askerLabel, askerHarness, who, target } = request;
  const after = format.list(
    [target.title, note].filter((part): part is string => Boolean(part)),
    "dot",
  );
  if (target.spaceOnly) return after;
  return (
    <AskerLine
      name={who ?? askerLabel ?? asker}
      bareName={asker}
      harness={who ? undefined : askerHarness}
      after={after}
      wrap={wrap}
    />
  );
}
