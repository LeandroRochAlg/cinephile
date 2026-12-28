import { messages } from './i18n.js';

export const $ = (selector) => document.querySelector(selector);
export let locale = localStorage.getItem('cinephile.locale') || (navigator.language.startsWith('pt') ? 'pt' : 'en');
const systemTheme = matchMedia('(prefers-color-scheme: dark)');
let toastTimer;
let fieldLabelId = 0;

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

export function node(tag, classname, ...children) {
  const element = document.createElement(tag);
  if (classname) element.className = classname;
  element.append(...children.filter((child) => child !== null && child !== undefined));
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
  element.replaceChildren(...values.map(([value, text]) => new Option(text, value)));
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

export function dialog(title, ...children) {
  const host = $('#dialog');
  const heading = node('h2', '', title);
  heading.id = 'dialog-title';
  const close = button('', () => host.close(), 'text', 'close');
  close.setAttribute('aria-label', t('close'));
  $('#dialog-body').replaceChildren(node('div', 'dialog-head', heading, close), ...children);
  if (!host.open) host.showModal();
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
    throw new Error(data.error || `${response.status} ${response.statusText}`);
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

export function languageName(language) {
  if (!language?.code) return t('unknown');
  try { return new Intl.DisplayNames([locale], { type: 'language' }).of(language.code) || language.code; }
  catch { return language.code; }
}
