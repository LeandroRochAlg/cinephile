import { $, api, badge, button, dialog, downloadIndicator, formatNumber, formatSize, getTheme, icon, locale, node, options, poster, refreshDownloadIndicators, run, select, selectControl, setLocale, setTheme, t, toast, topDialog, updateDialog } from './ui.js';
import { kinds, workDialog } from './work.js';
import { sidecarRow } from './tracks.js';
import { aboutDialog, settingsDialog } from './preferences.js';

let data = { works: [], metadata: {}, sources: [], unmatched: [] };
let settings = { sources: [], players: {}, subtitles: { languages: [], available: false } };
let status = {};
let category = 'library';
let view = localStorage.getItem('cinephile.view') === 'grid' ? 'grid' : 'list';
let polling = false;
let libraryReady = false;
let volumes = [];
let ancillaryBusy = false;

function textKey(value) { return value.toLowerCase().normalize('NFKD').replace(/\p{M}/gu, ''); }
function details(work) { return data.metadata[work.id]; }
function displayKind(work) { return details(work)?.kind ?? work.kind; }
function title(work) { return details(work)?.title ?? work.title; }
function year(work) { return details(work)?.year ?? work.year; }
function files(work) { return work.files.filter((file) => !file.extra); }
function videoTrack(file) { return file.media?.tracks.find((track) => track.kind === 'video'); }
function occupied(files) { return files.reduce((total, file) => total + file.file.bytes + file.companions.reduce((sum, item) => sum + item.file.bytes, 0), 0); }

function scopedFiles(work, source, resolution) {
  if (!source && !resolution) return work.files;
  return files(work).filter((file) => (!source || String(file.source) === source)
    && (!resolution || videoTrack(file)?.resolution === resolution));
}

function localize() {
  document.querySelectorAll('[data-i18n]').forEach((element) => { element.textContent = t(element.dataset.i18n); });
  document.querySelectorAll('[data-i18n-placeholder]').forEach((element) => {
    const label = t(element.dataset.i18nPlaceholder);
    element.placeholder = label;
    element.setAttribute('aria-label', label);
  });
  const brazilian = locale === 'pt';
  const language = brazilian ? 'Português' : 'English';
  $('#locale-flag').src = brazilian ? '/flags/br.png' : '/flags/us.png';
  $('#locale-name').textContent = language;
  $('#locale summary').setAttribute('aria-label', `${t('locale')} · ${language}`);
  $('#locale').querySelectorAll('[data-locale]').forEach((item) => {
    item.setAttribute('aria-current', String(item.dataset.locale === locale));
  });
  $('#navigation').setAttribute('aria-label', t('library'));
  $('#results').setAttribute('aria-label', t('library'));
  $('#filters').setAttribute('aria-label', t('filters'));
}

function renderNavigation() {
  const glyphs = { library: 'library', movie: 'film', series: 'series', documentary: 'documentary', documentary_series: 'docuseries', unmatched: 'unmatched' };
  const counts = Object.fromEntries(kinds.map((kind) => [kind, data.works.filter((work) => displayKind(work) === kind).length]));
  $('#navigation').replaceChildren(...['library', ...kinds, 'unmatched'].map((key) => {
    const count = key === 'library' ? data.works.length : key === 'unmatched' ? data.unmatched.length : counts[key];
    const item = button('', () => {
      category = key;
      render();
      $('#navigation').querySelector(`[data-category="${key}"]`).focus({ preventScroll: true });
    }, 'side-button');
    item.dataset.category = key;
    item.append(node('span', 'side-label', icon(glyphs[key]), node('span', '', t(key))), node('span', 'count', formatNumber(count, 0)));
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
  renderVolumes();
}

function renderVolumes() {
  $('#storage').hidden = !volumes.length;
  $('#volumes').replaceChildren(...volumes.map((volume) => {
    const used = 100 * volume.used / volume.total;
    const bar = node('progress', 'drive-progress');
    bar.max = 100;
    bar.value = used;
    bar.setAttribute('aria-label', `${volume.label} · ${t('storageUsed')}`);
    const row = node('div', 'drive-row', node('div', 'drive-caption', node('strong', '', volume.label), node('small', '', `${formatNumber(used, 1)}%`)),
      bar, node('small', '', `${formatSize(volume.used)} / ${formatSize(volume.total)}`));
    return row;
  }));
}

function renderFilters() {
  $('#filters').hidden = category === 'unmatched' || !data.works.length;
  options($('#source-filter'), [['', t('allSources')], ...data.sources.map((source, index) => [index, source.label])]);
  options($('#quality-filter'), [['', t('anyResolution')], ...['8K', '4K', '1440p', '1080p', '720p', '576p', '480p', 'SD'].map((value) => [value, value])]);
  options($('#sort'), [['title', t('sortTitle')], ['year', t('sortNewest')], ['files', t('sortLargest')], ['size', t('sortSize')]]);
  $('#view-switch').querySelectorAll('button').forEach((element) => element.setAttribute('aria-pressed', String(view === element.dataset.view)));
}

function renderActivity() {
  const lines = [];
  if (status.scanning) lines.push(t('scanning'));
  if (status.scan_error) lines.push(status.scan_error);
  const report = status.lookup_report;
  if (status.filling) lines.push(`${t('searching')}${report?.total ? ` ${report.done}/${report.total}` : ''}`);
  if (!status.filling && report?.total) {
    lines.push(`${t('metadataMatched')} · ${report.matched}/${report.total}`);
    if (report.review.length) lines.push(button(`${t('reviewMatches')} (${report.review.length})`, () => {
      const works = report.review.map((id) => data.works.find((item) => item.id === id)).filter(Boolean);
      dialog(t('reviewMatches'), node('div', 'episode-list', ...works.map((work) => button(title(work), () => openWork(work.id), 'episode-row', 'search'))));
    }, '', 'search'));
  }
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
    }, 'primary', 'download'));
  }
  $('#activity').hidden = !lines.length;
  $('#activity').replaceChildren(...lines.map((line) => typeof line === 'string' ? node('span', '', line) : line));
  $('#scan').disabled = status.scanning || !settings.sources.length;
  $('#scan-label').textContent = t(status.scanning ? 'scanningAction' : 'scan');
}

function card(work, showing) {
  const mainFiles = showing.filter((file) => !file.extra);
  const best = mainFiles.map(videoTrack).filter(Boolean).sort((a, b) => (b.width ?? 0) - (a.width ?? 0))[0];
  const episodes = new Set(mainFiles.flatMap((file) => file.episode?.numbers.map((number) => `${file.episode.season}:${number}`) ?? []));
  const episodeCount = episodes.size ? `${episodes.size} ${t('episodes')}` : '';
  const categoryLabel = t(`${displayKind(work)}Single`);
  const date = year(work);
  const mode = best?.hdr.includes('HDR10+') ? 'HDR10+' : best?.hdr.some((value) => value.startsWith('Dolby Vision')) ? 'Dolby Vision' : best?.hdr.length ? 'HDR' : '';
  const technical = node('span', 'badges card-quality', best?.resolution ? badge(best.resolution, true) : null,
    mode ? badge(mode) : null, best?.bit_depth > 8 ? badge(`${best.bit_depth}-bit`) : null);
  const element = button('', () => openWork(work.id, showing[0]?.file.path), 'card');
  const space = formatSize(occupied(showing));
  const progress = downloadIndicator(showing, data.downloads);
  if (view === 'list') {
    element.append(node('div', 'row-title', poster(work, details(work)), node('div', 'row-copy',
      node('strong', '', title(work)), node('small', '', [date, episodeCount].filter(Boolean).join(' · ')), progress)),
    node('span', 'row-type', categoryLabel), technical, node('span', 'row-files', String(showing.length)), node('span', 'row-size', space));
  } else {
    element.append(poster(work, details(work)), node('div', 'card-copy', node('strong', '', title(work)),
      node('small', '', [date, categoryLabel, episodeCount, space].filter(Boolean).join(' · ')), technical, progress));
  }
  return element;
}

function empty(add) {
  return node('div', 'empty', node('h2', '', t(add ? 'addFirst' : 'noResults')),
    node('p', '', t(add ? 'addFirstCopy' : 'noResultsCopy')), add ? button(t('addFolder'), openSettings, 'primary', 'folder') : null);
}

function matches(work, words) {
  if (category !== 'library' && displayKind(work) !== category) return false;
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
  const source = $('#source-filter').value;
  const resolution = $('#quality-filter').value;
  const selected = data.works.filter((work) => matches(work, words))
    .map((work) => ({ work, showing: scopedFiles(work, source, resolution) })).filter(({ showing }) => showing.length);
  const byTitle = (a, b) => title(a.work).localeCompare(title(b.work), locale);
  const by = $('#sort').value;
  selected.sort((a, b) => by === 'year' ? (year(b.work) || 0) - (year(a.work) || 0) || byTitle(a, b)
    : by === 'files' ? b.showing.length - a.showing.length || byTitle(a, b)
      : by === 'size' ? occupied(b.showing) - occupied(a.showing) || byTitle(a, b) : byTitle(a, b));
  const videos = selected.reduce((total, { showing }) => total + showing.length, 0);
  $('#summary').textContent = `${formatNumber(selected.length, 0)} ${t('titles')} · ${formatNumber(videos, 0)} ${t('videos')}`;
  const add = libraryReady && !settings.sources.length;
  const heading = view === 'list' ? node('div', 'list-head', node('span', '', t('title')), node('span', '', t('type')),
    node('span', '', t('video')), node('span', '', t('files')), node('span', '', t('size'))) : null;
  if (heading) heading.setAttribute('aria-hidden', 'true');
  $('#results').replaceChildren(selected.length ? node('div', view, heading, ...selected.map(({ work, showing }) => card(work, showing)))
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
    const fill = button(t('fillMetadata'), fillDialog, '', 'search');
    fill.disabled = !!status.filling || !!status.scanning;
    actions.append(fill);
  }
}

async function reload() {
  const currentDownloads = data.downloads;
  [data, settings, status] = await Promise.all([api('library'), api('settings'), api('status')]);
  data.downloads = currentDownloads;
  libraryReady = true;
  render();
  refreshAncillary(true);
}

async function refreshAncillary(storage = false) {
  if (ancillaryBusy) return;
  ancillaryBusy = true;
  try {
    const [space, progress] = await Promise.all([storage ? api('storage') : Promise.resolve(null), settings.download_url ? api('downloads') : null]);
    if (space) { volumes = space; renderVolumes(); }
    if (JSON.stringify(progress) !== JSON.stringify(data.downloads)) {
      const completed = progress && !progress.unavailable && Object.keys(data.downloads?.files ?? {}).some((path) => !(path in progress.files));
      data.downloads = progress;
      refreshDownloadIndicators(progress);
      if (completed && !status.scanning) await api('scan', {});
    }
  } catch { /* The indexed library remains available when a volume or download client is offline. */ }
  finally { ancillaryBusy = false; }
}

function openWork(id, selectedPath, host) {
  const work = data.works.find((entry) => entry.id === id);
  if (host && !host.open) return;
  const show = host ? (title, ...children) => updateDialog(host, title, ...children) : dialog;
  if (work) workDialog(work, data, settings, async (workId, path, dialogHost) => {
    await reload();
    openWork(workId, path, dialogHost);
  }, selectedPath, show);
}

function openSettings() { return settingsDialog(settings, reload, poll); }

function fillDialog() {
  const providers = settings.tmdb_configured ? [['tmdb', 'TMDB'], ['wikidata', 'Wikidata']] : [['wikidata', 'Wikidata']];
  const provider = select(providers);
  const start = button(t('fillMetadata'), async () => {
    await api('metadata/fill', { provider: provider.value });
    host.close();
    await poll();
  }, 'primary', 'search');
  const host = dialog(t('fillMetadata'), node('div', 'block', node('p', 'muted', t('fillCopy')), node('div', 'cluster', selectControl(provider), start)));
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
setTheme(getTheme());
$('#locale').addEventListener('click', (event) => {
  const item = event.target.closest('[data-locale]');
  if (!item) return;
  setLocale(item.dataset.locale);
  $('#locale').open = false;
  $('#locale summary').focus();
  render();
});
document.addEventListener('click', (event) => {
  if ($('#locale').open && !$('#locale').contains(event.target)) $('#locale').open = false;
});
$('#search').addEventListener('input', renderResults);
for (const selector of ['#source-filter', '#quality-filter', '#sort']) $(selector).addEventListener('change', renderResults);
$('#view-switch').addEventListener('click', (event) => {
  const control = event.target.closest('[data-view]');
  if (!control) return;
  view = control.dataset.view;
  localStorage.setItem('cinephile.view', view);
  renderFilters();
  renderResults();
});
$('#settings').addEventListener('click', run(openSettings));
$('#about').addEventListener('click', () => aboutDialog(status.version ?? ''));
$('#scan').addEventListener('click', run(async () => { await api('scan', {}); toast(t('scanStarted')); await poll(); }));
document.addEventListener('keydown', (event) => {
  if (topDialog()) return;
  if (event.key === 'Escape' && $('#locale').open) {
    $('#locale').open = false;
    $('#locale summary').focus();
  }
  if ((event.ctrlKey && event.key.toLowerCase() === 'f')
    || (event.key === '/' && !/^(INPUT|TEXTAREA|SELECT)$/.test(event.target.tagName))) {
    event.preventDefault();
    $('#search').focus();
  }
});
render();
await poll();
setInterval(poll, 1800);
setInterval(refreshAncillary, 15_000);
