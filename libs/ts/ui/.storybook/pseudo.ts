import {
  isLiteralElement,
  isPluralElement,
  isSelectElement,
  isTagElement,
  parse,
  type MessageFormatElement,
} from "@formatjs/icu-messageformat-parser";

// `Intl` reads it as English.
export const pseudoLocale = "en-XA";

const plain = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz";
const accented = "ÅƁÇÐÉƑĜĤÎĴĶĻḾÑÖÞǪŔŠŢÛṼŴẊÝŽåƀçðéƒĝĥîĵķļḿñöþǫŕšţûṽŵẋýž";

/** Collects where literal text sits, and counts the longest reading's characters. */
function measure(
  elements: MessageFormatElement[],
  spans: [number, number][],
): number {
  let length = 0;
  for (const element of elements) {
    if (isLiteralElement(element) && element.location) {
      length += element.value.length;
      spans.push([element.location.start.offset, element.location.end.offset]);
    } else if (isTagElement(element)) {
      length += measure(element.children, spans);
    } else if (isPluralElement(element) || isSelectElement(element)) {
      length += Math.max(
        0,
        ...Object.values(element.options).map(({ value }) =>
          measure(value, spans),
        ),
      );
    }
  }
  return length;
}

const kept = new Map<string, string>();

function pseudo(message: string) {
  let made = kept.get(message);
  if (made === undefined) {
    const spans: [number, number][] = [];
    const length = measure(parse(message, { captureLocation: true }), spans);
    let text = "";
    let done = 0;
    for (const [start, end] of spans.sort(([a], [b]) => a - b)) {
      text +=
        message.slice(done, start) +
        message
          .slice(start, end)
          .replace(/[A-Za-z]/g, (letter) =>
            accented.charAt(plain.indexOf(letter)),
          );
      done = end;
    }
    const padding = "~".repeat(Math.round(length * 0.4)).match(/.{1,4}/g) ?? [];
    made = `[${[text + message.slice(done), ...padding].join(" ")}]`;
    kept.set(message, made);
  }
  return made;
}

/** Every message lengthened, accented and bracketed; the brand's name stays. */
export function pseudoMessages<T>(messages: T, top = true): T {
  if (typeof messages === "string") return pseudo(messages) as T;
  return Object.fromEntries(
    Object.entries(messages as object).map(([key, value]) => [
      key,
      top && key === "brand"
        ? (value as unknown)
        : pseudoMessages(value as unknown, false),
    ]),
  ) as T;
}
