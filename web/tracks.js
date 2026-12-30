import { badge, basename, button, displayValues, formatNumber, icon, languageName, node, t, toast } from './ui.js';

const separate = (values) => displayValues(values.filter(Boolean)).join(' · ');
const codecs = { h264: 'H.264', hevc: 'HEVC', av1: 'AV1', vp9: 'VP9', aac: 'AAC', ac3: 'Dolby Digital',
  eac3: 'Dolby Digital Plus', truehd: 'Dolby TrueHD', dts: 'DTS', opus: 'Opus', flac: 'FLAC', subrip: 'SRT',
  hdmv_pgs_subtitle: 'PGS', dvd_subtitle: 'VobSub', mov_text: 'Timed Text' };
const regionFlags = { 'pt-BR': 'br', 'pt-PT': 'pt', 'en-US': 'us', 'en-GB': 'gb', 'es-ES': 'es', 'fr-FR': 'fr' };

export function rate(value) {
  if (!value) return '';
  const scale = value < 1_000 ? 1 : value < 1_000_000 ? 1_000 : 1_000_000;
  return `${formatNumber(value / scale)} ${scale === 1 ? 'bps' : scale === 1_000 ? 'kbps' : 'Mbps'}`;
}

function languageHeading(track) {
  const lang = track.language;
  const flag = regionFlags[lang?.code];
  const img = flag ? node('img', 'track-flag') : null;
  if (img) { img.src = `/flags/${flag}.png`; img.alt = ''; }
  const name = node('strong', 'track-name', img, languageName(lang));
  if (lang?.source) name.title = `${t('language')} · ${lang.code} · ${t(lang.source)}`;
  return name;
}

function semanticBadges(track, original) {
  const alternate = track.kind === 'audio' && !track.dub && !track.original && !track.commentary && !track.visual_impaired
    && original && track.language && original.split('-')[0] !== track.language.code.split('-')[0];
  return [track.dub && t('dub'), track.original && t('original'), alternate && t('alternate'),
    track.commentary && t('commentary'), track.visual_impaired && t('visual'), track.forced && t('forced'),
    track.hearing_impaired && 'SDH', track.default && t('default')].filter(Boolean);
}

function videoSummary(track) {
  const title = codecs[track.codec] || track.codec?.toUpperCase();
  const advanced = separate([track.profile, track.pixel_format, track.color_primaries, track.color_transfer]);
  const details = advanced ? node('details', 'track-advanced', node('summary', '', t('technicalDetails')), node('small', '', advanced)) : null;
  return node('div', 'track track-record', node('div', 'track-line', node('strong', '', title || t('video')),
    node('div', 'badges', ...[track.resolution, ...track.hdr, track.bit_depth && `${track.bit_depth}-bit`].filter(Boolean).map((value) => badge(value)))),
  node('small', '', separate([track.width && track.height && `${track.width} × ${track.height}`, track.frame_rate && `${formatNumber(track.frame_rate)} fps`, rate(track.bitrate)])), details);
}

function trackRow(track, original, copies = 1) {
  if (track.kind === 'video') return videoSummary(track);
  const name = codecs[track.codec] || track.codec?.toUpperCase();
  const profile = track.profile?.toLowerCase() === name?.toLowerCase() ? null : track.profile;
  const audio = track.kind === 'audio';
  const layout = track.channel_layout === 'mono' ? t('mono') : track.channel_layout === 'stereo' ? t('stereo') : track.channel_layout;
  const label = track.title?.trim();
  const usefulLabel = label && !['sdh', 'forced', 'default', 'english', 'portuguese', 'ingles', 'português'].includes(label.toLowerCase());
  const summary = audio ? separate([layout || (track.channels && `${track.channels} ${t('channels')}`),
    track.sample_rate && `${formatNumber(track.sample_rate / 1000)} kHz`, track.bit_depth && `${track.bit_depth}-bit`, rate(track.bitrate)]) : '';
  const codecName = profile && (profile.includes('Dolby Atmos') || track.codec === 'dts') ? profile : name;
  return node('div', 'track track-record', node('div', 'track-line', languageHeading(track),
    node('div', 'badges', ...[codecName, ...semanticBadges(track, original), copies > 1 && `${copies} ×`].filter(Boolean).map((value) => badge(value)))),
  usefulLabel ? node('small', 'track-description', label) : null,
  summary ? node('small', 'track-metrics', summary) : null);
}

function subtitleRows(tracks, original) {
  const groups = new Map();
  for (const track of tracks) {
    const key = JSON.stringify([track.codec, track.language, track.title, semanticBadges(track, original)]);
    const current = groups.get(key);
    if (current) current.copies++;
    else groups.set(key, { track, copies: 1 });
  }
  return [...groups.values()].map(({ track, copies }) => trackRow(track, original, copies));
}

export function sidecarRow(entry, sources, original, playback) {
  const fileName = basename(entry.file.path);
  const extension = fileName.split('.').at(-1)?.toUpperCase();
  const description = node('small', 'track-description', fileName);
  description.title = entry.file.path;
  const flags = [extension, entry.forced && t('forced'), entry.hearing_impaired && 'SDH'].filter(Boolean);
  const source = separate([sources[entry.source]?.label, entry.association && t(entry.association)]);
  return node('div', 'track track-record', node('div', 'track-line', languageHeading(entry),
    node('div', 'badges', ...flags.map((value) => badge(value)))), description,
  node('div', 'track-line', node('small', '', source), button(t('copyPath'), async () => {
    await navigator.clipboard.writeText(entry.file.path);
    toast(t('pathCopied'));
  }, 'text', 'copy')),
  playback?.(entry),
  entry.error ? node('small', '', entry.error) : null,
  ...((entry.media?.tracks || []).map((track) => trackRow({ ...track, language: track.language ?? entry.language }, original))));
}

export function technical(file, sources, original, selected, onChange, { findSubtitles, playback } = {}) {
  const media = file.media;
  const area = node('div', 'track-inspector');
  const tablist = node('div', 'track-tabs');
  tablist.setAttribute('role', 'tablist');
  tablist.setAttribute('aria-label', t('trackTabs'));
  const panel = node('section', 'track-panel');
  panel.id = 'media-track-panel';
  panel.setAttribute('role', 'tabpanel');
  const entries = ['video', 'audio', 'subtitle'].map((kind) => {
    const tracks = media?.tracks.filter((track) => track.kind === kind) || [];
    const external = file.companions.filter((entry) => kind === 'subtitle' ? entry.subtitle : kind === 'audio' && !entry.subtitle);
    const control = button('', () => show(kind));
    control.id = `track-tab-${kind}`;
    control.setAttribute('role', 'tab');
    control.setAttribute('aria-controls', panel.id);
    control.append(icon(kind), node('span', '', t(kind)), node('small', '', String(tracks.length + external.length)));
    return { kind, control, tracks, external };
  });
  function show(kind) {
    const active = entries.find((entry) => entry.kind === kind);
    onChange(kind);
    for (const entry of entries) {
      entry.control.setAttribute('aria-selected', String(entry === active));
      entry.control.tabIndex = entry === active ? 0 : -1;
    }
    panel.setAttribute('aria-labelledby', active.control.id);
    const embedded = kind === 'subtitle' ? subtitleRows(active.tracks, original) : active.tracks.map((track) => trackRow(track, original));
    panel.replaceChildren(...displayValues([
      kind === 'subtitle' && findSubtitles ? node('div', 'cluster', findSubtitles) : null,
      embedded.length && kind !== 'video' ? node('h3', 'track-origin', t('embeddedTracks')) : null,
      ...embedded,
      active.external.length ? node('h3', 'track-origin', t('externalTracks')) : null,
      ...active.external.map((entry) => sidecarRow(entry, sources, original, kind === 'subtitle' ? playback : null)),
      !active.tracks.length && !active.external.length ? node('p', 'muted', t(media ? 'noTracks' : 'unknown')) : null,
    ]));
  }
  tablist.append(...entries.map((entry) => entry.control));
  tablist.addEventListener('keydown', (event) => {
    const index = entries.findIndex((entry) => entry.control === event.target);
    const shift = event.key === 'ArrowRight' ? 1 : event.key === 'ArrowLeft' ? -1 : 0;
    if (index < 0 || shift === 0) return;
    event.preventDefault();
    const next = entries[(index + shift + entries.length) % entries.length];
    show(next.kind);
    next.control.focus();
  });
  show(selected);
  area.append(tablist, panel);
  if (!media && !file.partial) area.prepend(node('div', 'notice', t('noProbe'), node('small', '', file.error || '')));
  return area;
}
