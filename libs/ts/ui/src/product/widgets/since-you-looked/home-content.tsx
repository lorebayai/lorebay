import { useTranslations } from "#translator";
import type { Translate } from "../../../../messages";
import { useFormats } from "../../../format";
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
    t("ui.homeWidgets.changeKinds.goalUpdates"),
    t("ui.homeWidgets.changeKinds.results"),
    t("ui.homeWidgets.changeKinds.answers"),
    t("ui.homeWidgets.changeKinds.knowledgeChanges"),
    t("ui.homeWidgets.changeKinds.peopleAndLiveViews"),
  ] as const;
}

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
  const format = useFormats();
  const names = people.map(({ name }) => `\u2068${name}\u2069`);
  if (!names.length) return null;
  return (
    <span
      className={css.contributors}
      role="img"
      aria-label={format.list(names, "comma")}
    >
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
  "ui.homeWidgets.changeCounts.goalUpdates",
  "ui.homeWidgets.changeCounts.results",
  "ui.homeWidgets.changeCounts.answers",
  "ui.homeWidgets.changeCounts.knowledgeChanges",
  "ui.homeWidgets.changeCounts.peopleAndLiveViews",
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
    return (
      <p className={css.empty}>
        {t("ui.homeWidgets.sinceYouLooked.nothingNew")}
      </p>
    );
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
        const changesLabel = t("ui.homeWidgets.sinceYouLooked.newCount", {
          count: total,
        });
        const maxLabel = t("ui.homeWidgets.sinceYouLooked.newCount", {
          count: max,
        });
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
              data-count-reserve={maxLabel}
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
            kindWords
              ? t("ui.homeWidgets.sinceYouLooked.detail", {
                  changes: changesLabel,
                  kinds: kindWords,
                })
              : changesLabel,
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
