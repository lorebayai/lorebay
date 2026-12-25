import { maxSlugLength } from "@lorebay/ui/format";

export const spaceSlugMaxLength = maxSlugLength;

const validSpaceSlugPattern = /^[a-z0-9](?:[a-z0-9-]*[a-z0-9])?$/u;

export function isValidSpaceSlug(slug: string): boolean {
  return slug.length <= spaceSlugMaxLength && validSpaceSlugPattern.test(slug);
}

export function slugFromSpaceHref(href: string): string | undefined {
  const path = href.split(/[?#]/u)[0] ?? "";
  const last = path.split("/").filter(Boolean).at(-1);
  if (!last) return undefined;
  try {
    return decodeURIComponent(last);
  } catch {
    return last;
  }
}

export function suggestSpaceSlug(
  slug: string,
  taken: ReadonlySet<string>,
): string {
  for (let number = 2; number < 10_000; number += 1) {
    const suffix = `-${String(number)}`;
    const stem = slug
      .slice(0, Math.min(slug.length, spaceSlugMaxLength - suffix.length))
      .replace(/-+$/u, "");
    const candidate = `${stem}${suffix}`;
    if (candidate !== "settings" && !taken.has(candidate)) return candidate;
  }
  return `${slug}-2`;
}

export function validateSpaceSlug(
  slug: string,
  taken: ReadonlySet<string>,
  labels: {
    reserved: string;
    invalid: string;
    taken: (suggestion: string) => string;
  },
  currentSlug?: string,
): string | undefined {
  if (currentSlug !== undefined && slug === currentSlug) return undefined;
  if (slug === "settings") return labels.reserved;
  if (!isValidSpaceSlug(slug)) return labels.invalid;
  if (taken.has(slug)) {
    return labels.taken(suggestSpaceSlug(slug, taken));
  }
  return undefined;
}
