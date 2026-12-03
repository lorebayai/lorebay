import {
  Combobox,
  ComboboxContent,
  ComboboxEmpty,
  ComboboxInput,
  ComboboxItem,
  ComboboxList,
  ComboboxTrigger,
} from "@ui-sdk/react/combobox";
import { useState, type ReactElement } from "react";
import styles from "./markdown-editor.module.css";

export interface MarkdownEditorEntry {
  /** Unique Knowledge slug used in the Markdown destination. */
  slug: string;
  name: string;
  path: string;
  /** Site-relative path resolved by MarkdownView. */
  href: string;
}

export function EntryPicker({
  entries,
  disabled,
  trigger,
  onOpen,
  onChoose,
}: {
  entries: readonly MarkdownEditorEntry[];
  disabled: boolean;
  trigger: ReactElement<Record<string, unknown>>;
  onOpen: () => void;
  onChoose: (entry: MarkdownEditorEntry) => void;
}) {
  const [button, setButton] = useState<HTMLButtonElement | null>(null);
  const [query, setQuery] = useState("");
  const needle = query.trim().toLowerCase();
  const results = entries
    .filter(
      ({ name, path }) =>
        name.toLowerCase().includes(needle) ||
        path.toLowerCase().includes(needle),
    )
    .slice(0, 6);

  return (
    <Combobox
      autoHighlight="always"
      presentation="popover"
      disabled={disabled}
      filter={false}
      value={null}
      query={query}
      onQueryChange={setQuery}
      onOpenChange={(open, { reason }) => {
        if (open) {
          setQuery("");
          onOpen();
        } else if (reason === "escape-key") {
          button?.focus();
        }
      }}
      onValueChange={(slug: string | null) => {
        const entry = results.find((result) => result.slug === slug);
        if (entry) onChoose(entry);
      }}
    >
      <ComboboxTrigger ref={setButton} render={trigger} />
      <ComboboxContent
        anchor={button}
        align="end"
        sideOffset={6}
        className={styles.picker}
      >
        <ComboboxInput
          autoFocus
          aria-label="Find an entry"
          placeholder="Find an entry"
          className={styles.query}
        />
        <ComboboxEmpty className={styles.noResults}>
          {query.trim()
            ? `No entry named “${query.trim()}”`
            : "No entries to link."}
        </ComboboxEmpty>
        <ComboboxList aria-label="Entries" className={styles.results}>
          {results.map(({ slug, name, path }) => (
            <ComboboxItem
              key={slug}
              value={slug}
              label={name}
              className={styles.result}
            >
              <strong>{name}</strong>
              <span>{path}</span>
            </ComboboxItem>
          ))}
        </ComboboxList>
      </ComboboxContent>
    </Combobox>
  );
}
