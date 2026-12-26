import { useTranslations } from "#translator";
import type { Translate } from "@lorebay/ui/messages";
import { Button } from "@lorebay/ui/button";
import { Icon } from "@lorebay/ui/icon";
import { IconButton } from "@lorebay/ui/icon-button";
import { Menu, MenuContent, MenuItem, MenuTrigger } from "@lorebay/ui/menu";
import {
  BlockView,
  Fold,
  blockChanged,
  ink,
  type Block,
  type Doc,
  type Text,
} from "@lorebay/ui/result-reader";
import { ArrowLeftRight, Check, ChevronDown } from "lucide-react";
import { useRef, useState, type ReactNode } from "react";
import type { TaskView } from "./use-task";
import { resultChoices } from "./version-switcher";
import css from "./compare-view.module.css";

type Pair = readonly [number, number];

interface AvailableDoc {
  doc: Doc;
  pair: Pair;
}

interface PickerVersion {
  version: number;
  reason?: string;
}

function foldWords(t: Translate, blocks: readonly Block[]) {
  const numbers = blocks.flatMap((block) =>
    block.kind === "answer" ? [block.n] : [],
  );
  const first = numbers[0];
  const last = numbers.at(-1);
  if (first === undefined || last === undefined)
    return t("web.tasks.taskPage.sameAsBefore");
  if (numbers.length === 1)
    return t("web.tasks.taskPage.answerSame", { first });
  return t("web.tasks.taskPage.answersSame", { first, last });
}

function normalPair(pair: Pair): Pair {
  return pair[0] <= pair[1] ? pair : [pair[1], pair[0]];
}

function reverseDoc(doc: Doc): Doc {
  const flip = (text: Text): Text =>
    typeof text === "string"
      ? text
      : text.map((run) =>
          typeof run === "string" ? run : { was: run.now, now: run.was },
        );
  const reverseBlock = (block: Block): Block => {
    switch (block.kind) {
      case "table":
        return { ...block, rows: block.rows.map((row) => row.map(flip)) };
      case "list":
        return { ...block, items: block.items.map(flip) };
      case "title":
      case "heading":
      case "button":
        return block;
      default:
        return { ...block, text: flip(block.text) };
    }
  };
  return { ...doc, pages: doc.pages.map((page) => page.map(reverseBlock)) };
}

function initialPair(available: readonly AvailableDoc[], latest: number): Pair {
  const wanted: Pair = [Math.max(1, latest - 1), latest];
  const exact = available.find(
    ({ pair }) => pair[0] === wanted[0] && pair[1] === wanted[1],
  );
  if (exact) return exact.pair;
  const newest = [...available].sort(
    (a, b) => b.pair[1] - a.pair[1] || b.pair[0] - a.pair[0],
  )[0];
  return newest?.pair ?? wanted;
}

function VersionPicker({
  label,
  value,
  versions,
  onPick,
}: {
  label: string;
  value: number;
  versions: readonly PickerVersion[];
  onPick: (version: number) => void;
}) {
  const t = useTranslations();
  const versionText = t("web.tasks.taskPage.versionLabel", { version: value });
  return (
    <Menu presentation="popover">
      <MenuTrigger
        render={
          <Button
            variant="ghost"
            trailingIcon={ChevronDown}
            aria-label={t("web.tasks.taskPage.versionPickerAria", {
              label,
              version: value,
            })}
          >
            {versionText}
          </Button>
        }
      />
      <MenuContent aria-label={label} variant="view">
        {versions.map(({ version, reason }) => (
          <MenuItem
            key={version}
            disabled={Boolean(reason)}
            onSelect={() => {
              onPick(version);
            }}
          >
            <span className={css.pickerItem}>
              <span className={css.pickerWords}>
                <span>{t("web.tasks.taskPage.versionLabel", { version })}</span>
                {reason && <span className={css.pickerReason}>{reason}</span>}
              </span>
              {version === value && <Icon icon={Check} />}
            </span>
          </MenuItem>
        ))}
      </MenuContent>
    </Menu>
  );
}

function BlockCells({
  block,
  older,
  newer,
  changes,
  children,
}: {
  block: Block;
  older: number;
  newer: number;
  changes?: boolean;
  children?: ReactNode;
}) {
  return (
    <div className={css.row} data-compare-row={changes ? "" : undefined}>
      <div className={css.older}>
        <BlockView
          block={block}
          changes={changes}
          version={older}
          side="older"
          answerLevel={3}
        />
      </div>
      <div className={css.newer}>
        <BlockView
          block={block}
          changes={changes}
          version={newer}
          side="newer"
          answerLevel={3}
        />
      </div>
      <div className={css.inline}>
        <BlockView
          block={block}
          changes={changes}
          version={newer}
          answerLevel={3}
        />
      </div>
      {children}
    </div>
  );
}

function UnchangedRun({
  blocks,
  older,
  newer,
}: {
  blocks: readonly Block[];
  older: number;
  newer: number;
}) {
  const t = useTranslations();
  const [open, setOpen] = useState(false);
  if (!blocks.some(({ kind }) => kind !== "title" && kind !== "lead"))
    return (
      <>
        {blocks.map((block) => (
          <div key={block.id} className={css.context}>
            <BlockView
              block={block}
              version={newer}
              side="newer"
              answerLevel={3}
            />
          </div>
        ))}
      </>
    );
  return (
    <>
      <div className={css.foldRow}>
        <Fold
          open={open}
          onOpen={() => {
            setOpen(!open);
          }}
        >
          {foldWords(t, blocks)}
        </Fold>
      </div>
      {open &&
        blocks.map((block) => (
          <BlockCells
            key={block.id}
            block={block}
            older={older}
            newer={newer}
          />
        ))}
    </>
  );
}

/** Two result versions side by side on a wide area, and as one inline difference on a narrow one. */
export function CompareView({
  view,
  docs,
  onDone,
}: {
  view: TaskView;
  docs: readonly Doc[];
  onDone: () => void;
}) {
  const t = useTranslations();
  const latest = view.latestVersion ?? view.version;
  const available = docs.flatMap((doc) =>
    doc.pair ? [{ doc, pair: normalPair(doc.pair) }] : [],
  );
  const [pair, setPair] = useState<Pair>(() => initialPair(available, latest));
  const [older, newer] = pair;
  const root = useRef<HTMLDivElement>(null);
  const choices = resultChoices(view, t);
  const versions = [
    ...new Set([
      ...(choices.length
        ? choices.map(({ version }) => version).filter((version) => version > 0)
        : Array.from({ length: Math.max(1, latest) }, (_, index) => index + 1)),
      ...available.flatMap(({ pair: [from, to] }) => [from, to]),
    ]),
  ].sort((a, b) => b - a);
  const pairVersions = new Set(
    available.flatMap(({ pair: [from, to] }) => [from, to]),
  );
  const pickerVersions = versions.map((version) => ({
    version,
    reason: pairVersions.has(version)
      ? undefined
      : t("web.tasks.taskPage.noTextToCompare"),
  }));

  function findMatch(olderVersion: number, newerVersion: number) {
    for (const entry of available) {
      const [from, to] = entry.pair;
      if (from === olderVersion && to === newerVersion)
        return { ...entry, reversed: false };
      if (from === newerVersion && to === olderVersion)
        return { ...entry, reversed: true };
    }
    return undefined;
  }

  function otherInPair(version: number, near: number) {
    return available
      .filter(({ pair: [from, to] }) => from === version || to === version)
      .map(({ pair: [from, to] }) => (from === version ? to : from))
      .sort((a, b) => Math.abs(a - near) - Math.abs(b - near))[0];
  }

  function pickVersion(side: "older" | "newer", version: number) {
    const counterpart = side === "older" ? newer : older;
    if (version === counterpart) {
      setPair([newer, older]);
      return;
    }
    const direct =
      side === "older" ? findMatch(version, newer) : findMatch(older, version);
    if (direct) {
      setPair(side === "older" ? [version, newer] : [older, version]);
      return;
    }
    const other = otherInPair(version, counterpart);
    if (other === undefined) return;
    setPair(side === "older" ? [version, other] : [other, version]);
  }

  const active = findMatch(older, newer);
  const activeDoc = active
    ? active.reversed
      ? reverseDoc(active.doc)
      : active.doc
    : undefined;
  const blocks = activeDoc?.pages.flat() ?? [];
  const changes = blocks.filter(blockChanged).length;
  const rows: (
    { kind: "changed"; block: Block } | { kind: "same"; blocks: Block[] }
  )[] = [];
  let same: Block[] = [];
  const flush = () => {
    if (same.length) rows.push({ kind: "same", blocks: same });
    same = [];
  };
  for (const block of blocks) {
    if (blockChanged(block)) {
      flush();
      rows.push({ kind: "changed", block });
    } else same.push(block);
  }
  flush();

  function go(direction: -1 | 1) {
    const rows = Array.from(
      root.current?.querySelectorAll<HTMLElement>("[data-compare-row]") ?? [],
    );
    if (!rows.length) return;
    const reduced =
      document.documentElement.dataset.motion === "reduce" ||
      window.matchMedia("(prefers-reduced-motion: reduce)").matches;
    const target =
      direction === 1
        ? (rows.find((row) => row.getBoundingClientRect().top > 80) ?? rows[0])
        : ([...rows]
            .reverse()
            .find((row) => row.getBoundingClientRect().top < 60) ??
          rows[rows.length - 1]);
    target?.scrollIntoView({
      block: "start",
      behavior: reduced ? "instant" : "smooth",
    });
  }

  return (
    <section
      ref={root}
      className={css.compare}
      aria-label={t("web.tasks.taskPage.compareVersionsLabel")}
    >
      <div className={css.toolbar}>
        <div className={css.pair}>
          <VersionPicker
            label={t("web.tasks.taskPage.olderVersionLabel")}
            value={older}
            versions={pickerVersions}
            onPick={(version) => {
              pickVersion("older", version);
            }}
          />
          <IconButton
            label={t("web.tasks.taskPage.swapVersions")}
            icon={ArrowLeftRight}
            size={view.phone ? "touch" : "md"}
            onClick={() => {
              setPair([newer, older]);
            }}
          />
          <VersionPicker
            label={t("web.tasks.taskPage.newerVersionLabel")}
            value={newer}
            versions={pickerVersions}
            onPick={(version) => {
              pickVersion("newer", version);
            }}
          />
        </div>
        <span className={css.count} aria-live="polite">
          {t("web.tasks.taskPage.changesCount", { count: changes })}
        </span>
        <div className={css.actions}>
          <Button
            variant="ghost"
            size={view.phone ? "touch" : "md"}
            disabled={changes === 0}
            onClick={() => {
              go(-1);
            }}
          >
            {t("web.tasks.taskPage.previousAction")}
          </Button>
          <Button
            variant="ghost"
            size={view.phone ? "touch" : "md"}
            disabled={changes === 0}
            onClick={() => {
              go(1);
            }}
          >
            {t("web.tasks.taskPage.nextAction")}
          </Button>
          <Button
            variant="ghost"
            size={view.phone ? "touch" : "md"}
            onClick={onDone}
          >
            {t("web.tasks.taskPage.doneAction")}
          </Button>
        </div>
      </div>
      {activeDoc ? (
        <div className={[ink, css.rows].filter(Boolean).join(" ")}>
          {rows.map((row, index) =>
            row.kind === "changed" ? (
              <BlockCells
                key={row.block.id}
                block={row.block}
                older={older}
                newer={newer}
                changes
              />
            ) : (
              <UnchangedRun
                key={`${row.blocks[0]?.id ?? "same"}-${String(index)}`}
                blocks={row.blocks}
                older={older}
                newer={newer}
              />
            ),
          )}
        </div>
      ) : (
        <p className={css.empty}>
          {t("web.tasks.taskPage.noComparisonForPair")}
        </p>
      )}
    </section>
  );
}
