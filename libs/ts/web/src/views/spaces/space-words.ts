export function keepTogether(text: string) {
  return text
    .replaceAll(" · ", " · ")
    .replaceAll(" → ", " → ")
    .replace(
      /\b(Jan|Feb|Mar|Apr|May|Jun|Jul|Aug|Sep|Oct|Nov|Dec) (\d{1,2})\b/gu,
      "$1 $2",
    )
    .replace(/\b(\d{1,2}\.?) (\p{L}{2,5}\.)/gu, "$1 $2")
    .replace(/(\d) (?=(?:d|h|ms|s|checks?)\b)/gu, "$1 ");
}
