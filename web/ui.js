import { messages } from './i18n.js';

export const $ = (selector) => document.querySelector(selector);
export let locale = localStorage.getItem('cinephile.locale') || (navigator.language.startsWith('pt') ? 'pt' : 'en');
const systemTheme = matchMedia('(prefers-color-scheme: dark)');
let toastTimer;
let fieldLabelId = 0;
let dialogId = 0;

export function setLocale(value) {
  locale = value in messages ? value : 'en';
  document.documentElement.lang = locale === 'pt' ? 'pt-BR' : 'en';
  localStorage.setItem('cinephile.locale', locale);
}

export function t(key) { return messages[locale]?.[key] ?? messages.en[key] ?? key; }

export function getTheme() {
  const saved = localStorage.getItem('cinephile.theme');
  return saved === 'dark' || saved === 'light' ? saved : 'system';
}

function applyTheme(mode) {
  document.documentElement.dataset.theme = mode === 'system' ? (systemTheme.matches ? 'dark' : 'light') : mode;
  window.ipc?.postMessage(`theme:${mode}`);
}

export function setTheme(mode) {
  localStorage.setItem('cinephile.theme', mode);
  applyTheme(mode);
}

systemTheme.addEventListener('change', () => applyTheme(getTheme()));

export function displayValues(values) {
  return values.filter((value) => value != null && value !== false &&
    !(typeof value === 'string' && /^(null|undefined)$/i.test(value.trim())));
}

export function node(tag, classname, ...children) {
  const element = document.createElement(tag);
  if (classname) element.className = classname;
  element.append(...displayValues(children));
  return element;
}

export function toast(message) {
  const element = $('#toast');
  element.textContent = message;
  element.hidden = false;
  clearTimeout(toastTimer);
  toastTimer = setTimeout(() => { element.hidden = true; }, 5500);
}

export function run(action) {
  return async (...args) => {
    try { await action(...args); }
    catch (error) { toast(error.message); }
  };
}

export function icon(name, classname = '') {
  const namespace = 'http://www.w3.org/2000/svg';
  const element = document.createElementNS(namespace, 'svg');
  element.setAttribute('class', `icon ${classname}`.trim());
  element.setAttribute('aria-hidden', 'true');
  const reference = document.createElementNS(namespace, 'use');
  reference.setAttribute('href', `/icons.svg#${name}`);
  element.append(reference);
  return element;
}

export function button(text, action, classname, glyph) {
  const element = node('button', classname, text);
  element.type = 'button';
  element.addEventListener('click', run(action));
  if (glyph) {
    element.classList.add('with-icon');
    element.prepend(icon(glyph));
  }
  return element;
}

export function options(element, values, selected = element.value) {
  element.replaceChildren(...values.map(([value, text]) => new Option(displayValues([text])[0] ?? '', value)));
  if (values.some(([value]) => String(value) === selected)) element.value = selected;
  return element;
}

export function select(values, selected) { return options(node('select'), values, selected); }

export function selectControl(input) { return node('span', 'select-shell', input, icon('chevron-down', 'select-chevron')); }

export function field(label, input) {
  const caption = node('span', '', label);
  caption.id = `field-label-${++fieldLabelId}`;
  input.setAttribute('aria-labelledby', caption.id);
  return node('label', 'field', caption, input.tagName === 'SELECT' ? selectControl(input) : input);
}

export function input(value = '', type = 'text') {
  const element = node('input');
  element.type = type;
  element.value = value ?? '';
  return element;
}

export function link(label, href) {
  let url;
  try { url = new URL(href); } catch { return null; }
  if (url.protocol !== 'https:') return null;
  const anchor = node('a', 'with-icon', label, icon('external', 'link-icon'));
  anchor.href = url.href;
  anchor.target = '_blank';
  anchor.rel = 'noopener noreferrer';
  return anchor;
}

export function topDialog() {
  return [...document.querySelectorAll('.app-dialog[open]')].at(-1);
}

export function updateDialog(host, title, ...children) {
  const heading = node('h2', '', title);
  heading.id = host.getAttribute('aria-labelledby');
  const close = button('', () => host.close(), 'text', 'close');
  close.setAttribute('aria-label', t('close'));
  host.replaceChildren(node('div', 'dialog-body', node('div', 'dialog-head', heading, close), ...children));
  return host;
}

export function dialog(title, ...children) {
  const parent = topDialog();
  const opener = document.activeElement;
  const host = node('dialog', 'app-dialog');
  host.setAttribute('aria-labelledby', `dialog-title-${++dialogId}`);
  const depth = document.querySelectorAll('.app-dialog[open]').length;
  if (depth) host.classList.add('nested-dialog');
  host.style.setProperty('--dialog-inset', `${Math.min(depth, 4) * 12}px`);
  host.style.setProperty('--dialog-width', `${Math.max(520, 856 - depth * 72)}px`);
  updateDialog(host, title, ...children);

  function outside(event) {
    const bounds = host.getBoundingClientRect();
    return event.target === host && (event.clientX < bounds.left || event.clientX >= bounds.right
      || event.clientY < bounds.top || event.clientY >= bounds.bottom);
  }
  let startedOutside = false;
  host.addEventListener('pointerdown', (event) => { startedOutside = event.button === 0 && outside(event); });
  host.addEventListener('click', (event) => {
    if (startedOutside && outside(event) && topDialog() === host) host.close();
    startedOutside = false;
  });
  host.addEventListener('close', () => {
    host.remove();
    if (topDialog() === parent && opener?.isConnected) opener.focus({ preventScroll: true });
  }, { once: true });
  document.body.append(host);
  host.showModal();
  return host;
}

export async function api(route, body) {
  let response;
  try {
    response = await fetch(`/api/${route}`, body === undefined ? {} : {
      method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(body),
    });
  } catch { throw new Error(t('connectivity')); }
  if (!response.ok) {
    const data = await response.json().catch(() => ({}));
    throw new Error(data.error ? t(data.error) : `${response.status} ${response.statusText}`, { cause: data.error });
  }
  return response.headers.get('Content-Type')?.startsWith('application/json') ? response.json() : null;
}

export function badge(text, accent = false) { return node('span', accent ? 'badge accent' : 'badge', text); }

export function poster(work, details) {
  const element = node('div', 'poster', icon('film', 'film-glyph'));
  element.setAttribute('aria-hidden', 'true');
  const cover = details?.poster_url;
  const local = work.local_cover ? `/api/cover/${encodeURIComponent(work.id)}` : null;
  if (local || cover) {
    const image = node('img');
    image.alt = '';
    image.loading = 'lazy';
    image.addEventListener('error', () => {
      if (image.getAttribute('src') === local && cover) image.src = cover;
      else image.remove();
    });
    image.src = local || cover;
    element.append(image);
  }
  return element;
}

export function episodeLabel(episode) {
  if (!episode) return '';
  const pad = (number) => String(number).padStart(2, '0');
  return `S${pad(episode.season)}${episode.numbers.map((number) => `E${pad(number)}`).join('')}`;
}

export function basename(path) { return path.split(/[\\/]/).at(-1); }

export function formatNumber(value, maximumFractionDigits = 2) {
  return new Intl.NumberFormat(locale, { maximumFractionDigits }).format(value);
}

export function formatSize(bytes) {
  const units = ['B', 'KiB', 'MiB', 'GiB', 'TiB'];
  const power = bytes > 0 ? Math.min(Math.floor(Math.log(bytes) / Math.log(1024)), units.length - 1) : 0;
  return `${formatNumber(bytes / 1024 ** power, power ? 1 : 0)} ${units[power]}`;
}

export function downloadFor(file, downloads) {
  const path = file.file.path.replaceAll('\\', '/').replace(/\.(?:!qb|part|crdownload)$/i, '');
  return downloads?.files?.[path] ?? downloads?.files?.[path.toLowerCase()] ?? (file.partial ? { percent: null } : null);
}

const downloadRows = new WeakMap();

function paintDownloadIndicator(element, { files, onChange }, downloads) {
  const active = files.map((file) => downloadFor(file, downloads)).filter(Boolean);
  onChange?.(active.length > 0);
  element.hidden = !active.length;
  if (!active.length) return;
  const complete = active.every((file) => Number.isFinite(file.percent) && file.total > 0);
  const percent = complete ? active.reduce((sum, file) => sum + file.percent * file.total, 0) / active.reduce((sum, file) => sum + file.total, 0) : null;
  const [label, progress] = element.children;
  label.textContent = percent === null ? t('downloadIncomplete') : `${t('downloadProgress')} · ${formatNumber(percent, 1)}%`;
  if (percent !== null) progress.value = percent;
  else progress.removeAttribute('value');
}

export function downloadIndicator(files, downloads, onChange) {
  const progress = node('progress', 'download-progress');
  progress.max = 100;
  progress.setAttribute('aria-label', t('downloadProgress'));
  const row = node('span', 'download-status', node('span'), progress);
  const indicator = { files, onChange };
  downloadRows.set(row, indicator);
  paintDownloadIndicator(row, indicator, downloads);
  return row;
}

export function refreshDownloadIndicators(downloads) {
  document.querySelectorAll('.download-status').forEach((row) => paintDownloadIndicator(row, downloadRows.get(row), downloads));
}

export function languageName(language) {
  if (!language?.code) return t('unknown');
  try { return new Intl.DisplayNames([locale], { type: 'language' }).of(language.code) || language.code; }
  catch { return language.code; }
}
