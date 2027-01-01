import { personFirstName } from "../../shared/person-initials";

export type CommentComposerMember = {
  id: string;
  name: string;
  role: string;
  username?: string;
  imageUrl?: string;
  /** A public qualifier, such as an office, that distinguishes an identical name and role. */
  detail?: string;
};

export type Mention = {
  id: string | null;
  start: number;
  end: number;
};

export type NativeEdit = {
  inputType: string;
  start: number;
  end: number;
};

export const firstName = (name: string) => personFirstName(name);

const escapePattern = (text: string) =>
  text.replace(/[.*+?^${}()|[\]\\]/gu, "\\$&");

/** Captures `@` and a name, or a name's first word, preferring the longest match. */
export function mentionPattern(names: readonly string[]) {
  const aliases = new Set(
    names.flatMap((name) => {
      const words = name.trim().split(/\s+/u).filter(Boolean);
      return words.length ? [words.join(" "), firstName(name)] : [];
    }),
  );
  if (!aliases.size) return undefined;
  const alternatives = [...aliases]
    .sort((a, b) => b.length - a.length)
    .map((alias) => alias.split(" ").map(escapePattern).join("[\\p{Zs}\\t]+"));
  return new RegExp(
    `(?<![\\p{L}\\p{M}\\p{N}_@])(@(?:${alternatives.join("|")}))(?![\\p{L}\\p{M}\\p{N}_'’-]|\\.[\\p{L}\\p{M}\\p{N}_])`,
    "u",
  );
}

export function moveMentions(
  mentions: readonly Mention[],
  start: number,
  end: number,
  delta: number,
) {
  return mentions.flatMap((mention) => {
    if (mention.end <= start) return [mention];
    if (mention.start >= end) {
      return [
        { ...mention, start: mention.start + delta, end: mention.end + delta },
      ];
    }
    return [];
  });
}

function nativeEditRange(previous: string, next: string, edit: NativeEdit) {
  let { start, end } = edit;
  const delta = next.length - previous.length;
  if (edit.inputType === "deleteContentBackward" && start === end)
    start += delta;
  if (edit.inputType === "deleteContentForward" && start === end) end -= delta;

  if (
    start >= 0 &&
    end >= start &&
    end + delta >= start &&
    previous.slice(0, start) === next.slice(0, start) &&
    previous.slice(end) === next.slice(end + delta)
  ) {
    return { start, end };
  }
}

function inferredEditRange(previous: string, next: string) {
  let prefix = 0;
  let suffix = 0;
  const sharedLength = Math.min(previous.length, next.length);
  while (prefix < sharedLength && previous[prefix] === next[prefix]) prefix++;
  while (
    suffix < sharedLength &&
    previous.at(-suffix - 1) === next.at(-suffix - 1)
  )
    suffix++;
  const suffixStart = previous.length - suffix;
  // Repeated text can admit several edit positions. Keep identities outside all of them.
  return {
    start: Math.min(prefix, suffixStart),
    end: Math.max(prefix, suffixStart),
  };
}

export function preserveMentions(
  mentions: readonly Mention[],
  previous: string,
  next: string,
  edit?: NativeEdit,
) {
  if (!mentions.length || previous === next) return mentions;

  const { start, end } =
    (edit && nativeEditRange(previous, next, edit)) ??
    inferredEditRange(previous, next);
  const delta = next.length - previous.length;

  const preserved = moveMentions(mentions, start, end, delta);
  for (const mention of mentions) {
    if (mention.end <= start || mention.start >= end) continue;
    const marker = Math.min(mention.start, start);
    if (next[marker] === "@") {
      // An edited selection requires choosing again before it can tell a different person.
      preserved.push({
        id: null,
        start: marker,
        end: Math.max(marker + 1, mention.end + delta),
      });
    }
  }
  return preserved;
}

const normalizedLabel = (label: string) =>
  label.normalize("NFKC").trim().replace(/\s+/gu, " ").toLowerCase();

function sameLabelKey({ name, role }: CommentComposerMember) {
  const label = normalizedLabel(name);
  return `${String(label.length)}:${label}${normalizedLabel(role)}`;
}

export function memberChoices(members: readonly CommentComposerMember[]) {
  const groups = new Map<string, Map<string, number>>();
  for (const member of members) {
    const key = sameLabelKey(member);
    const qualifier = normalizedLabel(member.detail ?? "");
    const counts = groups.get(key) ?? new Map<string, number>();
    counts.set(qualifier, (counts.get(qualifier) ?? 0) + 1);
    groups.set(key, counts);
  }

  const choices = new Map<string, CommentComposerMember>();
  for (const member of members) {
    const counts = groups.get(sameLabelKey(member));
    const detail = member.detail?.trim();
    const count = counts?.get(normalizedLabel(detail ?? ""));
    if (member.username || (counts?.size === 1 && count === 1)) {
      choices.set(member.id, { ...member, detail: undefined });
    } else if (detail && count === 1) {
      choices.set(member.id, { ...member, detail });
    }
  }
  return choices;
}

export function selectedMentions(
  members: readonly CommentComposerMember[],
  text: string,
  mentions: readonly Mention[],
  choices = memberChoices(members),
  preservedIds?: ReadonlySet<string>,
) {
  const aliases = new Map<string, { spelling: string; id: string } | null>();
  const usernames = new Map<string, string>();
  const serverUsernames = new Map<string, { exact: string; id: string }[]>();
  for (const member of members) {
    const spelling = firstName(member.name);
    const label = normalizedLabel(spelling);
    aliases.set(label, aliases.has(label) ? null : { spelling, id: member.id });
    if (member.username) {
      const raw = member.username.replace(/^@/u, "");
      usernames.set(normalizedLabel(raw), member.id);
      const key = raw.toLowerCase();
      const group = serverUsernames.get(key) ?? [];
      group.push({ exact: raw, id: member.id });
      serverUsernames.set(key, group);
    }
  }

  const endsInWord = /[\p{L}\p{M}\p{N}_@]$/u;
  const extendsAlias = /^(?:[\p{L}\p{M}\p{N}_'’-]|\.[\p{L}\p{M}\p{N}_])/u;
  const serverWordTail = /^(?:[\p{L}\p{M}\p{N}_-]|\.[\p{L}\p{M}\p{N}_])/u;
  const resolved = mentions.flatMap(({ id, start, end }) => {
    const preserved = Boolean(id && preservedIds?.has(id));
    return id &&
      (choices.has(id) || preserved) &&
      text[start] === "@" &&
      end > start &&
      end <= text.length &&
      !endsInWord.test(text.slice(0, start)) &&
      (preserved || !extendsAlias.test(text.slice(end)))
      ? [{ id, start, end }]
      : [];
  });
  const unresolved = mentions.filter(
    (mention) =>
      !resolved.some(
        (item) => item.start === mention.start && item.end === mention.end,
      ),
  );

  for (const match of text.matchAll(
    /(?<![\p{L}\p{M}\p{N}_@])@[\p{L}\p{M}\p{N}_][\p{L}\p{M}\p{N}_'’-]*/gu,
  )) {
    const start = match.index;
    const end = start + match[0].length;
    if (
      mentions.some(
        (mention) => start >= mention.start && start < mention.end,
      ) ||
      extendsAlias.test(text.slice(end))
    )
      continue;
    const spelling = match[0].slice(1);
    const label = normalizedLabel(spelling);
    const alias = aliases.get(label);
    const id =
      usernames.get(label) ??
      (alias?.spelling === spelling ? alias.id : undefined);
    if (id && choices.has(id)) resolved.push({ id, start, end });
  }

  // Any unresolved mention still tells a member when its text now matches a username the server resolves.
  if (unresolved.length) {
    for (const match of text.matchAll(
      /(?<![\p{L}\p{M}\p{N}_@])@([A-Za-z0-9](?:[A-Za-z0-9-]{0,61}[A-Za-z0-9])?)/gu,
    )) {
      const start = match.index;
      const end = start + match[0].length;
      if (
        !unresolved.some(
          (mention) => start >= mention.start && start < mention.end,
        ) ||
        resolved.some(
          (mention) => start >= mention.start && start < mention.end,
        ) ||
        serverWordTail.test(text.slice(end))
      )
        continue;
      const spelling = match[1] ?? "";
      const group = serverUsernames.get(spelling.toLowerCase());
      const id =
        group?.length === 1
          ? group[0]?.id
          : group?.find(({ exact }) => exact === spelling)?.id;
      if (id && choices.has(id)) resolved.push({ id, start, end });
    }
  }
  return resolved;
}

export type RecipientPart = {
  id: string;
  label: string;
  role?: string;
  detail?: string;
};

export function recipientNames(
  members: readonly CommentComposerMember[],
  ids: readonly string[],
  choices: ReadonlyMap<string, CommentComposerMember>,
): RecipientPart[] {
  return members
    .filter(({ id }) => ids.includes(id))
    .map(({ id, name, role }) => {
      const detail = choices.get(id)?.detail;
      if (detail) return { id, label: name, role, detail };
      if (
        members.filter(
          (member) => normalizedLabel(member.name) === normalizedLabel(name),
        ).length > 1
      )
        return { id, label: name, role };
      const first = firstName(name);
      return {
        id,
        label:
          members.filter(
            (member) =>
              normalizedLabel(firstName(member.name)) ===
              normalizedLabel(first),
          ).length > 1
            ? name
            : first,
      };
    });
}
