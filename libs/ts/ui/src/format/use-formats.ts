import { useLocale, useTimeZone } from "#translator";
import { formats, type Formats } from "./formats";

/** `formats` for the page's language and the person's time zone. */
export const useFormats = (): Formats =>
  formats(useLocale(), useTimeZone() ?? "UTC");
