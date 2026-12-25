import { useTranslations } from "#translator";
import type { Translate } from "../../../../messages";
import { Avatar, AvatarFallback } from "@lorebay/ui/avatar";
import { HarnessLogo } from "@lorebay/ui/harness-logo";
import { Tile } from "@lorebay/ui/tile";
import { Tooltip, TooltipContent, TooltipTrigger } from "@lorebay/ui/tooltip";
import {
  Coins,
  Layers,
  Tag,
  Target,
  Wrench,
  type LucideIcon,
} from "lucide-react";

import {
  widgetTint,
  type HomeChange,
  type HomeContributor,
  type HomeSpace,
  type OpenRecord,
} from "../widget-content";
import css from "../widget-content/records.module.css";

export type HomeGoalChange = HomeChange & {
  goal: { key: string; name: string; href: string };
};

export function homeChangeKinds(t: Translate) {
  return [
    t("ui.widgets.changeKinds.goalUpdates"),
    t("ui.widgets.changeKinds.results"),
    t("ui.widgets.changeKinds.answers"),
    t("ui.widgets.changeKinds.knowledgeChanges"),
    t("ui.widgets.changeKinds.peopleAndLiveViews"),
  ] as const;
}

const formatter = new Intl.NumberFormat("en");
const spaceMarks: Record<string, LucideIcon> = {
  coins: Coins,
  tag: Tag,
  wrench: Wrench,
};

function ChangeSubject({
  record,
  goal,
}: {
  record: HomeSpace;
  goal?: HomeGoalChange["goal"];
}) {
  return (
    <span className={css.changedSpace}>
      <Tile
        size="sm"
        className={css.spaceTile}
        tone={widgetTint[record.tint ?? 1]}
        icon={goal ? Target : (spaceMarks[record.icon ?? ""] ?? Layers)}
      />
      <strong dir="auto">{goal?.name ?? record.name}</strong>
    </span>
  );
}

function Contributors({ people }: { people: readonly HomeContributor[] }) {
  const names = people.map(({ name }) => name);
  if (!names.length) return null;
  return (
    <span className={css.contributors} role="img" aria-label={names.join(", ")}>
      {people.map((record) => {
        const { name } = record;
        return record.harness ? (
          <span key={name} className={css.contributor} aria-hidden="true">
            <Tile
              size="md"
              className={css.contributorTile}
              tone={widgetTint[record.tint ?? 1]}
              letter={Array.from(record.name)[0] ?? ""}
            />
            <span className={css.contributorHarness}>
              <HarnessLogo
                harness={record.harness}
                namedBy={record.name}
                presentation="nested"
              />
            </span>
          </span>
        ) : (
          <Avatar key={name} className={css.contributor} aria-hidden="true">
            <AvatarFallback>
              {record.initial ?? Array.from(name)[0]}
            </AvatarFallback>
          </Avatar>
        );
      })}
    </span>
  );
}

const changeCounts = [
  "ui.widgets.changeCounts.goalUpdates",
  "ui.widgets.changeCounts.results",
  "ui.widgets.changeCounts.answers",
  "ui.widgets.changeCounts.knowledgeChanges",
  "ui.widgets.changeCounts.peopleAndLiveViews",
] as const;

const totalFor = (parts: readonly number[]) =>
  parts.reduce((sum, value) => sum + value, 0);

export type HomeSinceYouLookedProps = {
  changes: readonly (HomeChange | HomeGoalChange)[];
  spaces: readonly HomeSpace[];
  activityHref: (space: string) => string | undefined;
  phone: boolean;
  onOpen?: OpenRecord;
  showKinds?: boolean;
  limit?: number;
};

export function HomeSinceYouLooked({
  changes,
  spaces,
  activityHref,
  phone,
  onOpen,
  showKinds = false,
  limit = 3,
}: HomeSinceYouLookedProps) {
  const t = useTranslations();
  if (!changes.length)
    return <p className={css.empty}>Nothing new since you looked</p>;
  const max = Math.max(1, ...changes.map(({ parts }) => totalFor(parts)));
  return (
    <ul className={css.changeList} data-phone={phone || undefined}>
      {changes.slice(0, limit).map((change) => {
        const { space: id, parts, people } = change;
        const goal = "goal" in change ? change.goal : undefined;
        const record = spaces.find((space) => space.id === id);
        if (!record) return null;
        const total = totalFor(parts);
        const kindWords = parts
          .map((part, index) => {
            const key = changeCounts[index];
            return part && key ? t(key, { count: part }) : "";
          })
          .filter(Boolean)
          .join(" · ");
        const count = formatter.format(total);
        const changesLabel = `${count} new`;
        const body = (
          <>
            <span className={css.changeHeading}>
              <ChangeSubject record={record} goal={goal} />
              <Contributors people={people ?? []} />
            </span>
            <span
              className={css.changeScale}
              role="img"
              aria-label={changesLabel}
              data-count-reserve={`${formatter.format(max)} new`}
            >
              <span
                className={css.changeFill}
                data-empty={total === 0 || undefined}
                style={{ inlineSize: `${String((total / max) * 100)}%` }}
              >
                <strong className={css.changeCount}>
                  <bdi>{changesLabel}</bdi>
                </strong>
              </span>
            </span>
            {showKinds && kindWords && (
              <span className={css.changeKinds}>{kindWords}</span>
            )}
          </>
        );
        const href = goal?.href ?? activityHref(id);
        const click = () =>
          onOpen?.(
            goal?.name ?? record.name,
            [changesLabel, kindWords].filter(Boolean).join(" · "),
            href,
          );
        return (
          <li key={goal?.key ?? id}>
            {onOpen && href ? (
              <Tooltip>
                <TooltipTrigger
                  className={css.changeRow}
                  onClick={click}
                  type="button"
                >
                  {body}
                </TooltipTrigger>
                {!showKinds && kindWords && (
                  <TooltipContent>{kindWords}</TooltipContent>
                )}
              </Tooltip>
            ) : (
              <div className={css.changeRow}>{body}</div>
            )}
          </li>
        );
      })}
    </ul>
  );
}
