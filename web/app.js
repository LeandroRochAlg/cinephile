import { $, api, badge, button, dialog, formatNumber, locale, node, options, poster, run, select, setLocale, t, toast } from './ui.js';
import { kinds, sidecarRow, workDialog } from './work.js';
import { aboutDialog, settingsDialog } from './preferences.js';

let data = { works: [], metadata: {}, sources: [], unmatched: [] };
let settings = { sources: [], players: {} };
let status = {};
let category = 'library';
let view = localStorage.getItem('cinephile.view') === 'list' ? 'list' : 'grid';
let polling = false;
let libraryReady = false;

function textKey(value) { return value.toLowerCase().normalize('NFKD').replace(/\p{M}/gu, ''); }
function details(work) { return data.metadata[work.id]; }
function displayKind(work) { return details(work)?.kind ?? work.kind; }
function title(work) { return details(work)?.title ?? work.title; }
function year(work) { return details(work)?.year ?? work.year; }
function files(work) { return work.files.filter((file) => !file.extra); }
function videoTrack(file) { return file.media?.tracks.find((track) => track.kind === 'video'); }

function localize() {
  document.querySelectorAll('[data-i18n]').forEach((element) => { element.textContent = t(element.dataset.i18n); });
  document.querySelectorAll('[data-i18n-placeholder]').forEach((element) => {
    const label = t(element.dataset.i18nPlaceholder);
    element.placeholder = label;
    element.setAttribute('aria-label', label);
  });
  $('#locale').value = locale;
  $('#locale').setAttribute('aria-label', t('locale'));
  $('#navigation').setAttribute('aria-label', t('library'));
  $('#results').setAttribute('aria-label', t('library'));
  $('#filters').setAttribute('aria-label', t('filters'));
}

function renderNavigation() {
  const counts = Object.fromEntries(kinds.map((kind) => [kind, data.works.filter((work) => displayKind(work) === kind).length]));
  $('#navigation').replaceChildren(...['library', ...kinds, 'unmatched'].map((key) => {
    const count = key === 'library' ? data.works.length : key === 'unmatched' ? data.unmatched.length : counts[key];
    const item = button('', () => { category = key; render(); }, 'side-button');
    item.append(node('span', '', t(key)), node('span', 'count', formatNumber(count, 0)));
    if (category === key) item.setAttribute('aria-current', 'page');
    return item;
  }));
  $('#sources').replaceChildren(...data.sources.map((source) => {
    const row = node('div', 'source-row', node('span', source.available === false ? 'source-dot offline' : 'source-dot'),
      node('strong', '', source.label), node('small', '', [t(source.role), source.available === false ? t('offline')
        : source.available === null ? t('pending') : `${formatNumber(source.videos, 0)} ${t('videos')}`].join(' · ')));
    row.title = source.path;
    return row;
  }));
}

function renderFilters() {
  $('#filters').hidden = category === 'unmatched' || !data.works.length;
  options($('#source-filter'), [['', t('allSources')], ...data.sources.map((source, index) => [index, source.label])]);
  options($('#quality-filter'), [['', t('anyResolution')], ...['8K', '4K', '1440p', '1080p', '720p', '576p', '480p', 'SD'].map((value) => [value, value])]);
  options($('#sort'), [['title', t('sortTitle')], ['year', t('sortNewest')], ['files', t('sortLargest')]]);
  $('#view-switch').querySelectorAll('button').forEach((element) => element.setAttribute('aria-pressed', String(view === element.dataset.view)));
}

function renderActivity() {
  const lines = [];
  if (status.scanning) lines.push(t('scanning'));
  if (status.scan_error) lines.push(status.scan_error);
  if (status.filling) lines.push(t('searching'));
  if (status.lookup_error) lines.push(status.lookup_error);
  if (!status.scanning && data.works.some((work) => work.files.some((file) => file.error?.includes('Could not start ffprobe')))) lines.push(t('ffprobeMissing'));
  const errors = data.sources.flatMap((source) => source.errors || []);
  if (errors.length) lines.push(button(`${t('readErrors')} (${errors.length})`, () => dialog(t('readErrors'),
    node('div', 'block', ...errors.map((error) => node('p', 'filepath', error))))));
  const update = status.update;
  const settingsStatus = $('#settings-update-status');
  if (update && settingsStatus) settingsStatus.textContent = [t(update.status), update.version, update.message].filter(Boolean).join(' · ');
  if (update && ['available', 'installing', 'restarting', 'failed'].includes(update.status)) {
    lines.push([t(update.status), update.version, update.message].filter(Boolean).join(' · '));
    if (update.status === 'available') lines.push(button(t('installUpdate'), async () => {
      await api('updates/install', {});
      await poll();
    }, 'primary'));
  }
  $('#activity').hidden = !lines.length;
  $('#activity').replaceChildren(...lines.map((line) => typeof line === 'string' ? node('span', '', line) : line));
  $('#scan').disabled = status.scanning || !settings.sources.length;
  $('#scan').textContent = t(status.scanning ? 'pending' : 'scan');
}

function card(work) {
  const mainFiles = files(work);
  const best = mainFiles.map(videoTrack).filter(Boolean).sort((a, b) => (b.width ?? 0) - (a.width ?? 0))[0];
  const episodes = new Set(mainFiles.flatMap((file) => file.episode?.numbers.map((number) => `${file.episode.season}:${number}`) ?? []));
  const meta = [year(work), episodes.size ? `${episodes.size} ${t('episodes')}` : mainFiles.length > 1 ? `${mainFiles.length} ${t('versions')}` : null].filter(Boolean).join(' · ');
  const element = button('', () => openWork(work.id), 'card');
  element.append(poster(work, details(work)), node('div', 'card-copy', node('strong', '', title(work)),
    node('small', '', [t(`${displayKind(work)}Single`), meta].filter(Boolean).join(' · ')),
    best ? node('div', 'badges', best.resolution ? badge(best.resolution, true) : null,
      best.hdr.length ? badge(best.hdr.includes('HDR10+') ? 'HDR10+' : best.hdr.some((mode) => mode.startsWith('Dolby Vision')) ? 'Dolby Vision' : 'HDR') : null,
      best.bit_depth > 8 ? badge(`${best.bit_depth}-bit`) : null) : null));
  return element;
}

function empty(add) {
  return node('div', 'empty', node('h2', '', t(add ? 'addFirst' : 'noResults')),
    node('p', '', t(add ? 'addFirstCopy' : 'noResultsCopy')), add ? button(t('addFolder'), openSettings, 'primary') : null);
}

function matches(work, words, source, resolution) {
  if (category !== 'library' && displayKind(work) !== category) return false;
  if ((source || resolution) && !files(work).some((file) => (!source || String(file.source) === source) && (!resolution || videoTrack(file)?.resolution === resolution))) return false;
  if (!words.length) return true;
  const search = textKey([title(work), work.title, year(work), ...(details(work)?.directors ?? []), ...work.files.map((file) => file.file.path)].filter(Boolean).join(' '));
  return words.every((word) => search.includes(word));
}

function renderResults() {
  const words = textKey($('#search').value).trim().split(/\s+/).filter(Boolean);
  $('#page-title').textContent = t(category);
  if (category === 'unmatched') {
    const sidecars = data.unmatched.filter((sidecar) => words.every((word) => textKey(sidecar.file.path).includes(word)));
    $('#summary').textContent = t('unmatchedCopy');
    $('#results').replaceChildren(sidecars.length ? node('div', 'technical', ...sidecars.map((entry) => sidecarRow(entry, data.sources))) : empty(false));
    return;
  }
  const selected = data.works.filter((work) => matches(work, words, $('#source-filter').value, $('#quality-filter').value));
  const byTitle = (a, b) => title(a).localeCompare(title(b), locale);
  const by = $('#sort').value;
  selected.sort((a, b) => by === 'year' ? (year(b) || 0) - (year(a) || 0) || byTitle(a, b)
    : by === 'files' ? files(b).length - files(a).length || byTitle(a, b) : byTitle(a, b));
  const videos = selected.reduce((total, work) => total + work.files.length, 0);
  $('#summary').textContent = `${formatNumber(selected.length, 0)} ${t('titles')} · ${formatNumber(videos, 0)} ${t('videos')}`;
  const add = libraryReady && !settings.sources.length;
  $('#results').replaceChildren(selected.length ? node('div', view, ...selected.map(card))
    : status.scanning ? node('div', 'empty', node('p', '', t('scanning'))) : empty(add));
}

function render() {
  localize();
  renderNavigation();
  renderFilters();
  renderActivity();
  renderResults();
  const actions = $('#library-actions');
  actions.replaceChildren();
  if (data.works.length && category !== 'unmatched') {
    const fill = button(t('fillMetadata'), fillDialog);
    fill.disabled = !!status.filling || !!status.scanning;
    actions.append(fill);
  }
}

async function reload() {
  [data, settings, status] = await Promise.all([api('library'), api('settings'), api('status')]);
  libraryReady = true;
  render();
}

function openWork(id, selectedPath) {
  const work = data.works.find((entry) => entry.id === id);
  if (work) workDialog(work, data, settings, async (workId, path) => {
    await reload();
    openWork(workId, path);
  }, selectedPath);
}

function openSettings() { return settingsDialog(settings, reload, poll); }

function fillDialog() {
  const providers = settings.tmdb_configured ? [['tmdb', 'TMDB'], ['wikidata', 'Wikidata']] : [['wikidata', 'Wikidata']];
  const provider = select(providers);
  const start = button(t('fillMetadata'), async () => {
    await api('metadata/fill', { provider: provider.value });
    $('#dialog').close();
    await poll();
  }, 'primary');
  dialog(t('fillMetadata'), node('div', 'block', node('p', 'muted', t('fillCopy')), node('div', 'cluster', provider, start)));
}

async function poll() {
  if (polling) return;
  polling = true;
  try {
    const previous = status;
    status = await api('status');
    if (previous.version && previous.version !== status.version) { location.reload(); return; }
    if (!libraryReady || (previous.scanning && !status.scanning) || (previous.filling && !status.filling)) await reload();
    else if (previous.scanning !== status.scanning || previous.filling !== status.filling) render();
    else if (JSON.stringify(previous) !== JSON.stringify(status)) renderActivity();
  } catch (error) {
    if (!libraryReady) {
      $('#activity').textContent = error.message;
      $('#activity').hidden = false;
    }
  } finally { polling = false; }
}

setLocale(locale);
document.documentElement.dataset.theme = localStorage.getItem('cinephile.theme') === 'light' ? 'light' : 'dark';
$('#locale').addEventListener('change', (event) => { setLocale(event.target.value); render(); });
$('#search').addEventListener('input', renderResults);
for (const selector of ['#source-filter', '#quality-filter', '#sort']) $(selector).addEventListener('change', renderResults);
$('#view-switch').addEventListener('click', (event) => {
  if (!event.target.dataset.view) return;
  view = event.target.dataset.view;
  localStorage.setItem('cinephile.view', view);
  renderFilters();
  renderResults();
});
$('#settings').addEventListener('click', run(openSettings));
$('#about').addEventListener('click', () => aboutDialog(status.version ?? ''));
$('#scan').addEventListener('click', run(async () => { await api('scan', {}); toast(t('scanStarted')); await poll(); }));
document.addEventListener('keydown', (event) => {
  if (event.key === '/' && !$('#dialog').open && !/^(INPUT|TEXTAREA|SELECT)$/.test(event.target.tagName)) {
    event.preventDefault();
    $('#search').focus();
  }
});
render();
await poll();
setInterval(poll, 1800);
