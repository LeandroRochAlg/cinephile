import { $, api, badge, basename, button, dialog, episodeLabel, field, formatNumber, icon, input, languageName, link, node, poster, run, select, t, toast } from './ui.js';

export const kinds = ['movie', 'series', 'documentary', 'documentary_series'];
export const kindOptions = () => kinds.map((kind) => [kind, t(`${kind}Single`)]);
const separate = (values) => values.filter(Boolean).join(' · ');
const extensions = { subrip: 'SRT', hdmv_pgs_subtitle: 'PGS', dvd_subtitle: 'VobSub', mov_text: 'Timed Text' };
const codecs = { h264: 'H.264', hevc: 'HEVC', av1: 'AV1', vp9: 'VP9', aac: 'AAC', ac3: 'Dolby Digital', eac3: 'Dolby Digital Plus', truehd: 'Dolby TrueHD', dts: 'DTS', opus: 'Opus', flac: 'FLAC', ...extensions };
const codec = (name) => codecs[name] || name?.toUpperCase();

function rate(value) {
  if (!value) return null;
  const scale = value < 1_000 ? 1 : value < 1_000_000 ? 1_000 : 1_000_000;
  return `${formatNumber(value / scale)} ${scale === 1 ? 'bps' : scale === 1_000 ? 'kbps' : 'Mbps'}`;
}

function size(bytes) {
  const scale = bytes < 1024 ** 2 ? 1024 : bytes < 1024 ** 3 ? 1024 ** 2 : 1024 ** 3;
  return `${formatNumber(bytes / scale)} ${scale === 1024 ? 'KiB' : scale === 1024 ** 2 ? 'MiB' : 'GiB'}`;
}

function duration(seconds) {
  if (!seconds) return null;
  const minutes = Math.floor(seconds / 60);
  return `${Math.floor(minutes / 60)}:${String(minutes % 60).padStart(2, '0')}:${String(Math.floor(seconds % 60)).padStart(2, '0')}`;
}

function labelLanguage(track) {
  const language = track.language;
  return separate([languageName(language), language ? `${language.code} · ${t(language.source)}` : track.language_tag]);
}

function trackRow(track, originalLanguage) {
  const audio = track.kind === 'audio';
  const video = track.kind === 'video';
  const alternate = audio && !track.dub && !track.original && !track.commentary && !track.visual_impaired
    && originalLanguage && track.language && originalLanguage.split('-')[0] !== track.language.code.split('-')[0];
  const codecName = codec(track.codec);
  const profile = track.profile?.toLowerCase() === codecName?.toLowerCase() ? null : track.profile;
  const flags = [track.default && t('default'), track.forced && t('forced'), track.hearing_impaired && 'SDH',
    track.dub && t('dub'), track.original && t('original'), alternate && t('alternate'),
    track.commentary && t('commentary'), track.visual_impaired && t('visual')].filter(Boolean);
  return node('div', 'track',
    node('strong', '', separate([`#${track.index}`, codecName, profile, !video && labelLanguage(track)])),
    node('small', '', separate([track.title,
      track.width && track.height && `${track.width} × ${track.height}`, track.frame_rate && `${formatNumber(track.frame_rate)} fps`,
      track.bit_depth && `${track.bit_depth}-bit`, ...track.hdr, track.color_transfer, track.color_primaries, track.pixel_format,
      track.channels && `${track.channels} ${t('channels')}`, track.channel_layout, track.sample_rate && `${formatNumber(track.sample_rate / 1000)} kHz`, rate(track.bitrate)])),
    flags.length ? node('div', 'badges', ...flags.map((flag) => badge(flag))) : null);
}

export function sidecarRow(entry, sources, originalLanguage) {
  const ext = basename(entry.file.path).split('.').at(-1)?.toUpperCase();
  return node('div', 'track',
    node('strong', '', separate([t('external'), ext, entry.media?.tracks?.length ? null : labelLanguage(entry)])),
    node('small', '', separate([sources[entry.source]?.source?.label ?? sources[entry.source]?.label,
      entry.association && `${t('association')} · ${t(entry.association)}`,
      entry.forced && t('forced'), entry.hearing_impaired && 'SDH'])),
    node('div', 'filepath', entry.file.path), entry.error ? node('small', '', entry.error) : null,
    ...((entry.media?.tracks || []).map((track) => trackRow({ ...track, language: track.language ?? entry.language }, originalLanguage))));
}

function fileFacts(file) {
  const media = file.media;
  const facts = [
    [t('resolution'), media?.tracks.find((track) => track.kind === 'video')?.resolution],
    [t('container'), basename(file.file.path).split('.').at(-1)?.toUpperCase()],
    [t('duration'), duration(media?.duration)],
    [t('bitrate'), rate(media?.bitrate)],
    [t('size'), size(file.file.bytes)],
  ];
  return node('dl', 'file-facts', ...facts.filter(([, value]) => value).map(([label, value]) =>
    node('div', '', node('dt', '', label), node('dd', '', value))));
}

function technical(file, sources, originalLanguage, selected, onChange) {
  const media = file.media;
  const area = node('div', 'track-inspector');
  const tablist = node('div', 'track-tabs');
  tablist.setAttribute('role', 'tablist');
  tablist.setAttribute('aria-label', t('trackTabs'));
  const panel = node('section', 'track-panel');
  panel.id = 'media-track-panel';
  panel.setAttribute('role', 'tabpanel');
  const kinds = ['video', 'audio', 'subtitle'];
  const entries = kinds.map((kind) => {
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
      const matches = entry === active;
      entry.control.setAttribute('aria-selected', String(matches));
      entry.control.tabIndex = matches ? 0 : -1;
    }
    panel.setAttribute('aria-labelledby', active.control.id);
    panel.replaceChildren(active.tracks.length && kind !== 'video' ? node('p', 'track-origin', t('embedded')) : node('span', 'visually-hidden', t(kind)),
      ...active.tracks.map((track) => trackRow(track, originalLanguage)),
      ...active.external.map((entry) => sidecarRow(entry, sources, originalLanguage)));
    if (!active.tracks.length && !active.external.length) panel.append(node('p', 'muted', t(media ? 'noTracks' : 'unknown')));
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
  if (!media) area.prepend(node('div', 'notice', t('noProbe'), node('small', '', file.error || '')));
  return area;
}

export function workDialog(work, data, settings, refresh, selectedPath) {
  const details = data.metadata[work.id];
  const title = details?.title ?? work.title;
  const year = details?.year ?? work.year;
  const kind = details?.kind ?? work.kind;
  const fileSelect = select(work.files.map((file) => {
    const resolution = file.media?.tracks.find((track) => track.kind === 'video')?.resolution;
    const source = data.sources[file.source];
    return [file.file.path, separate([file.extra && t('extras'), episodeLabel(file.episode), source.label, t(source.role), resolution, basename(file.file.path)])];
  }), selectedPath);
  const dataLink = details?.reference?.provider === 'wikidata'
    ? link('Wikidata', `https://www.wikidata.org/wiki/${encodeURIComponent(details.reference.id)}`)
    : details?.reference?.provider === 'tmdb'
      ? link('TMDB', `https://www.themoviedb.org/${details.reference.series ? 'tv' : 'movie'}/${encodeURIComponent(details.reference.id)}`)
      : null;
  const hasArtwork = work.local_cover || details?.poster_url;
  const hero = node('div', hasArtwork ? 'hero has-artwork' : 'hero', hasArtwork ? poster(work, details) : null,
    node('div', 'hero-copy',
      node('p', 'work-byline', separate([t(`${kind}Single`), year && String(year)])),
      details?.directors.length ? node('p', '', `${t('directors')} · ${details.directors.join(', ')}`) : null,
      node('div', 'cluster resource-links', details?.letterboxd_url ? link(t('letterboxd'), details.letterboxd_url)
        : link(t('searchLetterboxd'), `https://letterboxd.com/search/${encodeURIComponent(year ? `${title} y:${year}` : title)}/`), dataLink),
      node('div', 'cluster', button(t('findMetadata'), () => findDialog(work, kind, settings, refresh, fileSelect.value), '', 'search'),
        button(t('manualEdit'), () => editDialog(work, details, refresh, fileSelect.value), 'text', 'edit'))));
  const fileBody = node('div', 'block');
  let activeTrack = 'video';
  const showFile = () => {
    const file = work.files.find((entry) => entry.file.path === fileSelect.value);
    const source = data.sources[file.source];
    const players = [['vlc', 'openVlc'], ['mpc', 'openMpc'], ['default', 'openDefault']].map(([player, key]) => {
      const control = button(t(key), async () => {
        await api('play', { id: work.id, path: file.file.path, player });
        toast(t('opened'));
      }, player === 'vlc' ? 'primary' : '', 'play');
      control.disabled = source.available === false || (player !== 'default' && !settings.players[player]);
      if (source.available === false) control.title = t('offline');
      else if (control.disabled) control.title = t('playerUnavailable');
      return control;
    });
    fileBody.replaceChildren(node('div', 'cluster', ...players), fileFacts(file),
      node('div', 'file-location', node('span', 'filepath', file.file.path), button(t('copyPath'), async () => {
        await navigator.clipboard.writeText(file.file.path);
        toast(t('pathCopied'));
      }, 'text', 'copy')),
      technical(file, data.sources, details?.original_language, activeTrack, (kind) => { activeTrack = kind; }));
  };
  fileSelect.addEventListener('change', showFile);
  showFile();
  dialog(title, hero, field(t('chooseFile'), fileSelect), fileBody);
}

function findDialog(work, kind, settings, refresh, selectedPath) {
  const providers = settings.tmdb_configured ? [['tmdb', 'TMDB'], ['wikidata', 'Wikidata']] : [['wikidata', 'Wikidata']];
  const provider = select(providers);
  const title = input(work.title);
  const type = select(kindOptions(), kind);
  const results = node('div', 'block');
  const form = node('form', 'block', node('div', 'form-grid', field(t('title'), title), field(t('type'), type), field(t('searchProvider'), provider)));
  const submit = node('button', 'primary', t('findMetadata'));
  form.append(node('div', 'cluster', submit));
  form.addEventListener('submit', run(async (event) => {
    event.preventDefault();
    submit.disabled = true;
    results.replaceChildren(node('p', 'muted', t('searching')));
    try {
      const matches = await api('metadata/search', { title: title.value, series: type.value === 'series' || type.value === 'documentary_series', provider: provider.value });
      results.replaceChildren(...matches.map((match) => {
        const item = match.details;
        const selectMatch = button(t('acceptMatch'), async () => {
          selectMatch.disabled = true;
          try {
            await api('metadata/choose', { id: work.id, reference: item.reference });
            await refresh(work.id, selectedPath);
          } finally { selectMatch.disabled = false; }
        });
        return node('div', 'track', node('strong', '', separate([item.title, item.year && String(item.year), t(`${item.kind}Single`)])),
          match.description ? node('small', '', match.description) : null, node('div', 'cluster', selectMatch));
      }));
      if (!matches.length) results.append(node('p', 'muted', t('noMatches')));
    } catch (error) {
      results.replaceChildren(node('p', 'notice', error.message));
    } finally { submit.disabled = false; }
  }));
  dialog(t('findMetadata'), form, results, button(t('cancel'), () => refresh(work.id, selectedPath), 'text'));
}

function editDialog(work, details, refresh, selectedPath) {
  const title = input(details?.title ?? work.title);
  title.required = true;
  const year = input(details?.year ?? work.year, 'number');
  year.min = '1880';
  year.max = '2099';
  const kind = select(kindOptions(), details?.kind ?? work.kind);
  const directors = node('textarea');
  directors.value = details?.directors?.join('\n') ?? '';
  directors.placeholder = t('directorHint');
  const cover = input(details?.poster_url, 'url');
  const letterboxd = input(details?.letterboxd_url, 'url');
  const form = node('form', 'block', node('div', 'form-grid', field(t('title'), title), field(t('year'), year), field(t('type'), kind),
    field(t('directors'), directors), field(t('cover'), cover), field(t('letterboxdUrl'), letterboxd)));
  const submit = node('button', 'primary', t('save'));
  form.append(node('div', 'cluster', submit, button(t('cancel'), () => refresh(work.id, selectedPath), 'text')));
  form.addEventListener('submit', run(async (event) => {
    event.preventDefault();
    submit.disabled = true;
    try {
      await api('metadata/edit', { id: work.id, details: { title: title.value, year: year.value ? Number(year.value) : null,
        kind: kind.value, directors: directors.value.split('\n').map((name) => name.trim()).filter(Boolean),
        poster_url: cover.value || null, letterboxd_url: letterboxd.value || null, original_language: details?.original_language ?? null } });
      await refresh(work.id, selectedPath);
      toast(t('saved'));
    } finally { submit.disabled = false; }
  }));
  dialog(t('manualEdit'), form);
}
