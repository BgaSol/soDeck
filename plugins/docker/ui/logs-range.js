import {t,htmlT} from './localization.js';
import {format, isValid, parse} from 'date-fns';

const maximum = 253402300799;
const second = value => Number.isSafeInteger(value) && value >= 0 && value <= maximum;
const invalid = () => new Error(t("ui.choose.a.valid.log.time.range",{},"请选择有效的日志时间范围"));

function range(value) {
  if (value?.kind === 'latest' || value?.kind === 'startup') return {kind:value.kind};
  if (value?.kind === 'recent' && [900,3600,86400].includes(value.seconds)) return {kind:'recent',seconds:value.seconds};
  if (value?.kind === 'at' && second(value.at)) return {kind:'at',at:value.at};
  if (value?.kind === 'custom' && second(value.from) && second(value.to) && value.from < value.to) return {kind:'custom',from:value.from,to:value.to};
  throw invalid();
}

function inputTime(value) {
  const text = format(value * 1000, "yyyy-MM-dd'T'HH:mm:ss");
  if (!/^\d{4}-/.test(text)) throw invalid();
  return text;
}

export function createLogRangeForm(root) {
  const find = id => root.querySelector('#' + id);
  const choice = find('log-range');
  const fields = Object.fromEntries(['from','to','at'].map(key => [key,find('log-' + key)]));
  const edited = new Set();
  let accepted = {kind:'latest'}, originals = {};
  for (const [key, field] of Object.entries(fields)) field.addEventListener('input', () => edited.add(key));

  function readField(key) {
    const field = fields[key], text = field.value;
    if (!field.validity.valid || !text) throw invalid();
    const original = originals[key];
    // Local text cannot distinguish the two occurrences of a repeated DST hour.
    if (!edited.has(key) && original && original.text === text) return original.seconds;
    if (!/^\d{4}-\d\d-\d\dT\d\d:\d\d(?::\d\d)?$/.test(text)) throw invalid();
    const parsed = parse(text, text.length === 16 ? "yyyy-MM-dd'T'HH:mm" : "yyyy-MM-dd'T'HH:mm:ss", new Date(0));
    const seconds = parsed.getTime() / 1000;
    if (!isValid(parsed) || !second(seconds)) throw invalid();
    return seconds;
  }

  function accept(value) {
    accepted = range(value);
    find('log-custom').hidden = accepted.kind !== 'custom';
    find('log-at-range').hidden = accepted.kind !== 'at';
    originals = {};
    for (const key of Object.keys(fields)) {
      if (accepted[key] !== undefined) originals[key] = {seconds:accepted[key],text:fields[key].value};
    }
    edited.clear();
  }

  function restore(value) {
    const next = range(value);
    const texts = Object.fromEntries(Object.keys(fields).map(key => [key,next[key] === undefined ? '' : inputTime(next[key])]));
    choice.value = next.kind === 'recent' ? String(next.seconds) : next.kind;
    for (const [key, field] of Object.entries(fields)) field.value = texts[key];
    find('log-custom').hidden = next.kind !== 'custom';
    find('log-at-range').hidden = next.kind !== 'at';
    accept(next);
  }

  return {
    restore, accept,
    get value() { return {...accepted}; },
    read() {
      const kind = choice.value;
      if (kind === 'custom') return range({kind,from:readField('from'),to:readField('to')});
      if (kind === 'at') return range({kind,at:readField('at')});
      return range(kind === 'latest' || kind === 'startup' ? {kind} : {kind:'recent',seconds:Number(kind)});
    }
  };
}
