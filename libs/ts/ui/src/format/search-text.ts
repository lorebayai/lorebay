/** Maximum byte length of a space or account address. */
export const maxSlugLength = 63;

// Accents and Hebrew and Arabic vowel marks are often left out when typing.
const optionalMark =
  /(?=\p{M})[\u0300-\u036F\u0591-\u05C7\u0610-\u061A\u064B-\u065F\u0670\u06D6-\u06ED]/gu;

// A tatweel, a soft hyphen, joiners, variation selectors and direction marks
// change how text looks, not what it says.
const invisible =
  /[\u0640\u00AD\u061C\u200B-\u200F\u202A-\u202E\u2060\u2066-\u2069\uFE00-\uFE0F\uFEFF]/gu;

// Keyboards type these letters, digits and quotation marks in more than one form.
const typedForms: Readonly<Record<string, string>> = {
  ı: "i",
  ی: "ي",
  ک: "ك",
  "٠": "0",
  "۰": "0",
  "١": "1",
  "۱": "1",
  "٢": "2",
  "۲": "2",
  "٣": "3",
  "۳": "3",
  "٤": "4",
  "۴": "4",
  "٥": "5",
  "۵": "5",
  "٦": "6",
  "۶": "6",
  "٧": "7",
  "۷": "7",
  "٨": "8",
  "۸": "8",
  "٩": "9",
  "۹": "9",
  "\u2018": "'",
  "\u2019": "'",
  "\u201A": "'",
  "\u201B": "'",
  "\u05F3": "'",
  "\u201C": '"',
  "\u201D": '"',
  "\u201E": '"',
  "\u201F": '"',
  "\u05F4": '"',
};

const typedFormPattern = /[ıیک٠-٩۰-۹\u2018-\u201F\u05F3\u05F4]/gu;

// ß and ς cover full Unicode case folding that toLowerCase leaves unchanged.
const plainLetters: Readonly<Record<string, string>> = {
  ß: "ss",
  ς: "σ",
  æ: "ae",
  ð: "d",
  đ: "d",
  ħ: "h",
  ł: "l",
  ŋ: "n",
  ø: "o",
  œ: "oe",
  ŧ: "t",
  þ: "th",
};

const plainLetterPattern = /[ßςæðđħłŋøœŧþ]/gu;

const separatorPattern =
  /[\s\x21-\x2F\x3A-\x40\x5B-\x60\x7B-\x7E\u05F3\u05F4\u2010-\u2027\u2030-\u205E\u3008-\u3011\u3014-\u3017。、・،؛؟־]+/gu;

const unspacedScriptPattern =
  /[\p{Script=Han}\p{Script=Hiragana}\p{Script=Katakana}\p{Script=Thai}\p{Script=Lao}\p{Script=Khmer}\p{Script=Myanmar}]/u;

/**
 * Text as filters and lists compare it: case, accents, typed variants and
 * invisible characters don't count. Other combining marks, such as the one in
 * `が`, stay; punctuation and spaces stay. Matches `search_text::fold_letters`.
 */
export function foldLetters(text: string): string {
  const composed = text
    .normalize("NFKD")
    .replace(optionalMark, "")
    .replace(invisible, "")
    .replace(
      typedFormPattern,
      (character) => typedForms[character] ?? character,
    )
    .normalize("NFKC");
  return composed
    .toLowerCase()
    .replace(
      plainLetterPattern,
      (character) => plainLetters[character] ?? character,
    );
}

/** `foldLetters`, with words joined by single spaces. Matches `search_text::fold`. */
export function fold(text: string): string {
  return foldLetters(text).split(separatorPattern).filter(Boolean).join(" ");
}

/** The words of a filter's text, folded; empty when nothing of it is left. */
export function foldedWords(text: string): string[] {
  return foldLetters(text).split(/\s+/u).filter(Boolean);
}

/**
 * An address made from a name, or `undefined` when it holds no Latin letter or
 * digit. Matches `search_text::slug_from_name`.
 */
export function slugFromName(name: string): string | undefined {
  let slug = "";
  for (const character of foldLetters(name)) {
    if (
      (character >= "a" && character <= "z") ||
      (character >= "0" && character <= "9")
    ) {
      slug += character;
    } else if (slug && !slug.endsWith("-")) {
      slug += "-";
    }
  }
  const trimmed = slug.slice(0, maxSlugLength).replace(/-+$/u, "");
  return trimmed || undefined;
}

/** Whether `text` uses a script written without spaces between words. */
export function hasUnspacedScript(text: string): boolean {
  return unspacedScriptPattern.test(text);
}

/**
 * Whether a folded query term matches a candidate: anywhere in the text for
 * unspaced scripts, otherwise at the start of one of its words.
 */
export function matchesFoldedTerm(
  words: readonly string[],
  foldedText: string,
  term: string,
): boolean {
  return unspacedScriptPattern.test(term)
    ? foldedText.includes(term)
    : words.some((word) => word.startsWith(term));
}

/** Whether `text` contains the folded, trimmed `query`; empty after folding matches nothing. */
export function matchesFoldedText(text: string, query: string): boolean {
  if (!query.trim()) return true;
  const needle = foldLetters(query).trim();
  if (!needle) return false;
  return foldLetters(text).includes(needle);
}
