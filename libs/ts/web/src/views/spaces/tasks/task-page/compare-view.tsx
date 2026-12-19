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
} from "@lorebay/ui/result-reader";
import { ArrowLeftRight, Check, ChevronDown } from "lucide-react";
import { useRef, useState, type ReactNode } from "react";
import type { TaskView } from "./use-task";
import { resultChoices } from "./version-switcher";
import css from "./compare-view.module.css";

function foldWords(blocks: readonly Block[]) {
  const numbers = blocks.flatMap((block) =>
    block.kind === "answer" ? [block.n] : [],
  );
  const first = numbers[0];
  const last = numbers.at(-1);
  if (first === undefined || last === undefined) return "Same as before";
  if (numbers.length === 1) return `Answer ${String(first)}, same as before`;
  return `Answers ${String(first)} to ${String(last)}, same as before`;
}

function VersionPicker({
  label,
  value,
  versions,
  onPick,
}: {
  label: string;
  value: number;
  versions: readonly number[];
  onPick: (version: number) => void;
}) {
  return (
    <Menu presentation="popover">
      <MenuTrigger
        render={
          <Button
            variant="ghost"
            trailingIcon={ChevronDown}
            aria-label={`${label}: Version ${String(value)}`}
          >
            Version {String(value)}
          </Button>
        }
      />
      <MenuContent aria-label={label} variant="view">
        {versions.map((version) => (
          <MenuItem
            key={version}
            onSelect={() => {
              onPick(version);
            }}
          >
            <span className={css.pickerItem}>
              <span>Version {String(version)}</span>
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
          {foldWords(blocks)}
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
  doc,
  onDone,
}: {
  view: TaskView;
  doc: Doc;
  onDone: () => void;
}) {
  const latest = view.latestVersion ?? view.version;
  const [older, setOlder] = useState(Math.max(1, latest - 1));
  const [newer, setNewer] = useState(latest);
  const root = useRef<HTMLDivElement>(null);
  const choices = resultChoices(view);
  const versions = [
    ...new Set(
      choices.length
        ? choices.map(({ version }) => version).filter((v) => v > 0)
        : Array.from({ length: Math.max(1, latest) }, (_, index) => index + 1),
    ),
  ].sort((a, b) => b - a);
  const blocks = doc.pages.flat();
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

  function pickOlder(version: number) {
    if (version === newer) {
      setOlder(newer);
      setNewer(older);
      return;
    }
    setOlder(version);
  }

  function pickNewer(version: number) {
    if (version === older) {
      setNewer(older);
      setOlder(newer);
      return;
    }
    setNewer(version);
  }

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
    <section ref={root} className={css.compare} aria-label="Compare versions">
      <div className={css.toolbar}>
        <div className={css.pair}>
          <VersionPicker
            label="Older version"
            value={older}
            versions={versions}
            onPick={pickOlder}
          />
          <IconButton
            label="Swap versions"
            icon={ArrowLeftRight}
            size={view.phone ? "touch" : "md"}
            onClick={() => {
              setOlder(newer);
              setNewer(older);
            }}
          />
          <VersionPicker
            label="Newer version"
            value={newer}
            versions={versions}
            onPick={pickNewer}
          />
        </div>
        <span className={css.count} aria-live="polite">
          {changes === 1 ? "1 change" : `${String(changes)} changes`}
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
            Previous
          </Button>
          <Button
            variant="ghost"
            size={view.phone ? "touch" : "md"}
            disabled={changes === 0}
            onClick={() => {
              go(1);
            }}
          >
            Next
          </Button>
          <Button
            variant="ghost"
            size={view.phone ? "touch" : "md"}
            onClick={onDone}
          >
            Done
          </Button>
        </div>
      </div>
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
    </section>
  );
}
