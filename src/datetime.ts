import {locale} from './localization.ts';
import { format, isValid, parseISO } from "date-fns";

export function date(value: number | string) {
  const time = typeof value === "string" ? parseISO(value) : value;
  return isValid(time) ? new Intl.DateTimeFormat(locale().language,{year:'numeric',month:'numeric',day:'numeric',hour:'2-digit',minute:'2-digit',second:'2-digit',hourCycle:'h23'}).format(time) : "Invalid Date";
}

export const localTime = (value?: number) =>
  value === undefined ? "" : format(value, "yyyy-MM-dd'T'HH:mm");

export function parseLocalTime(value: string) {
  const time = parseISO(value);
  return isValid(time) ? time.getTime() : undefined;
}
