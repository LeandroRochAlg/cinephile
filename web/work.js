import { api, basename, button, dialog, displayValues, downloadIndicator, episodeLabel, field, formatSize, icon, input, link, locale, node, poster, run, select, t, toast } from './ui.js';
import { rate, technical } from './tracks.js';
import { findSubtitles } from './subtitles.js';

export const kinds = ['movie', 'series', 'documentary', 'documentary_series'];
export const kindOptions = () => kinds.map((kind) => [kind, t(`${kind}Single`)]);
const separate = (values) => displayValues(values.filter(Boolean)).join(' · ');
function duration(seconds) {
  if (!seconds) return null;
  const minutes = Math.floor(seconds / 60);
  return `${Math.floor(minutes / 60)}:${String(minutes % 60).padStart(2, '0')}:${String(Math.floor(seconds % 60)).padStart(2, '0')}`;
}

function fileFacts(file) {
  const media = file.media;
  const facts = [
    [t('resolution'), media?.tracks.find((track) => track.kind === 'video')?.resolution],
    [t('container'), basename(file.file.path).replace(/\.(?:!qb|part|crdownload)$/i, '').split('.').at(-1)?.toUpperCase()],
    [t('duration'), duration(media?.duration)],
    [t('bitrate'), rate(media?.bitrate)],
    [t('size'), formatSize(file.file.bytes)],
  ];
  return node('dl', 'file-facts', ...facts.filter(([, value]) => value).map(([label, value]) =>
    node('div', '', node('dt', '', label), node('dd', '', value))));
}

export function workDialog(work, data, settings, refresh, selectedPath, show = dialog) {
  const details = data.metadata[work.id];
  const title = details?.title ?? work.title;
  const year = details?.year ?? work.year;
  const kind = details?.kind ?? work.kind;
  const dataLink = details?.reference?.provider === 'wikidata'
    ? link('Wikidata', `https://www.wikidata.org/wiki/${encodeURIComponent(details.reference.id)}`)
    : details?.reference?.provider === 'tmdb'
      ? link('TMDB', `https://www.themoviedb.org/${details.reference.series ? 'tv' : 'movie'}/${encodeURIComponent(details.reference.id)}`)
      : null;
  const hasArtwork = work.local_cover || details?.poster_url;
  const refreshWork = () => refresh(work.id, selectedPath, host);
  const hero = node('div', hasArtwork ? 'hero has-artwork' : 'hero', hasArtwork ? poster(work, details) : null,
    node('div', 'hero-copy',
      node('p', 'work-byline', separate([t(`${kind}Single`), year && String(year)])),
      details?.directors.length ? node('p', '', `${t('directors')} · ${details.directors.join(', ')}`) : null,
      node('div', 'cluster resource-links', details?.letterboxd_url ? link(t('letterboxd'), details.letterboxd_url)
        : link(t('searchLetterboxd'), `https://letterboxd.com/search/${encodeURIComponent(year ? `${title} y:${year}` : title)}/`), dataLink),
      node('div', 'cluster', button(t('findMetadata'), () => findDialog(work, kind, settings, refreshWork), '', 'search'),
        button(t('manualEdit'), () => editDialog(work, details, refreshWork), 'text', 'edit'))));
  const host = work.files.some((file) => file.episode)
    ? seriesDialog(work, data, settings, hero, title, selectedPath, show)
    : show(title, hero, fileInspector(work, work.files, data, settings, selectedPath));
  return host;
}

function videoQuality(file) { return file.media?.tracks.find((track) => track.kind === 'video')?.resolution; }

function fileInspector(work, files, data, settings, selectedPath) {
  const details = data.metadata[work.id];
  const edition = (file) => separate([file.extra && t('extras'), data.sources[file.source]?.label,
    file.extra ? basename(file.file.path) : videoQuality(file), file.partial && t('downloadIncomplete')]);
  const optionsList = files.map((file) => [file.file.path, edition(file)]);
  const fileSelect = select(optionsList.map(([path, label]) => [path, optionsList.filter(([, other]) => other === label).length > 1 ? separate([label, basename(path)]) : label]), selectedPath);
  const fileBody = node('div', 'block');
  let activeTrack = 'video';
  const showFile = () => {
    const file = files.find((entry) => entry.file.path === fileSelect.value);
    const source = data.sources[file.source];
    const availablePlayers = [['vlc', 'VLC'], ['mpc', settings.players.mpc_name || 'MPC']].filter(([player]) => settings.players[player]);
    const players = availablePlayers.map(([player, name]) => {
      const control = button(name, async () => {
        await api('play', { id: work.id, path: file.file.path, player });
        toast(t('opened'));
      }, 'player-button with-icon');
      const logo = node('img', 'player-logo');
      logo.src = `/api/player-icon/${player}`;
      logo.alt = '';
      logo.addEventListener('error', () => logo.replaceWith(icon('play')), { once: true });
      control.prepend(logo);
      control.setAttribute('aria-label', `${t('openWith')} ${name}`);
      if (source?.available === false) control.title = t('offline');
      return control;
    });
    let playable;
    const sidecarControls = new Set();
    const playback = ({ file: subtitle }) => {
      if (!availablePlayers.length) return null;
      const actions = availablePlayers.map(([player, label]) => {
        const control = button(label, async () => {
          await api('play', { id: work.id, path: file.file.path, player, subtitle: subtitle.path });
          toast(t('opened'));
        }, '', 'play');
        control.disabled = !playable;
        sidecarControls.add(control);
        return control;
      });
      return node('details', 'track-advanced', node('summary', '', t('subtitlePlay')), node('div', 'cluster', ...actions));
    };
    const searchButtons = [];
    const searchAction = () => {
      const control = button(t('findSubtitles'), () => {
        let updated = false;
        function refreshFile() {
          if (!updated || !fileBody.isConnected || fileSelect.value !== file.file.path) return;
          const hadFocus = fileBody.contains(document.activeElement);
          updated = false;
          activeTrack = 'subtitle';
          showFile();
          if (hadFocus) fileBody.querySelector('#track-tab-subtitle')?.focus({ preventScroll: true });
        }
        const host = findSubtitles({
          work, details, file, settings,
          onSaved: () => {
            api('library').then((library) => {
              const updatedFile = library.works.find((entry) => entry.id === work.id)?.files
                .find((entry) => entry.file.path === file.file.path);
              if (updatedFile) {
                file.companions = updatedFile.companions;
                updated = true;
                if (!host.open) refreshFile();
              }
            }).catch(() => {});
          },
        });
        host.addEventListener('close', refreshFile, { once: true });
      }, 'subtitle-find', 'subtitle');
      searchButtons.push(control);
      return control;
    };
    const search = searchAction();
    const trackSearch = searchAction();
    trackSearch.disabled = file.partial || source?.available === false;
    const progress = downloadIndicator([file], data.downloads, (downloading) => {
      playable = source?.available !== false && !downloading;
      [...players, ...searchButtons, ...sidecarControls].forEach((control) => { control.disabled = !playable; });
    });
    fileBody.replaceChildren(progress, node('div', 'player-actions',
      players.length ? node('span', 'muted', t('openWith')) : node('small', '', t('noPlayers')), ...players, search), fileFacts(file),
      node('div', 'file-location', node('span', 'filepath', file.file.path), button(t('copyPath'), async () => {
        await navigator.clipboard.writeText(file.file.path);
        toast(t('pathCopied'));
      }, 'text', 'copy')),
      technical(file, data.sources, details?.original_language, activeTrack, (kind) => {
        activeTrack = kind;
        sidecarControls.clear();
      }, { findSubtitles: trackSearch, playback }));
  };
  fileSelect.addEventListener('change', showFile);
  showFile();
  return node('section', 'block', files.length > 1 ? field(t('chooseVersion'), fileSelect) : null, fileBody);
}

function seriesDialog(work, data, settings, hero, title, selectedPath, show) {
  const seasons = new Map();
  const extras = [];
  for (const file of work.files) {
    if (!file.episode || file.extra) { extras.push(file); continue; }
    const { season, numbers } = file.episode;
    if (!seasons.has(season)) seasons.set(season, new Map());
    const entries = seasons.get(season);
    for (const number of numbers) {
      if (!entries.has(number)) entries.set(number, []);
      entries.get(number).push(file);
    }
  }
  const numberList = [...seasons.keys()].sort((a, b) => a - b);
  const selectedFile = work.files.find((file) => file.file.path === selectedPath);
  const picker = select([...numberList.map((number) => [number, number === 0 ? t('specials') : `${t('season')} ${number}`]),
    ...(extras.length ? [['extras', t('extras')]] : [])], String(selectedFile?.episode?.season ?? numberList[0]));
  const results = node('div', 'episode-list');
  const state = new Map();
  const episodeName = (number, files, remote) => remote?.title || files.find((file) => file.episode?.numbers.length === 1 && file.episode_title)?.episode_title || `${t('episode')} ${number}`;

  function showSeason() {
    const key = picker.value;
    if (key === 'extras') {
      results.replaceChildren(...extras.map((file) => button(basename(file.file.path), () => {
        const host = dialog(basename(file.file.path), button(t('backToSeries'), () => host.close(), 'text', 'back'),
          fileInspector(work, [file], data, settings));
      }, 'episode-row')));
      return;
    }
    const season = Number(key);
    const episodes = [...seasons.get(season)].sort(([a], [b]) => a - b);
    const remote = state.get(season);
    const focused = document.activeElement?.dataset.episode;
    results.replaceChildren(...episodes.map(([number, files]) => {
      const info = remote?.find((entry) => entry.number === number);
      const name = episodeName(number, files, info);
      const code = episodeLabel({ season, numbers: [number] });
      const row = button('', () => {
        const host = dialog(name, button(t('backToSeries'), () => host.close(), 'text', 'back'),
          node('p', 'work-byline', separate([title, code, info?.air_date])), info?.overview ? node('p', 'episode-overview', info.overview) : null,
          fileInspector(work, files, data, settings, selectedPath));
      }, 'episode-row');
      row.dataset.episode = code;
      row.append(node('span', 'episode-code', code), node('span', 'episode-name', name),
        node('span', 'episode-editions', separate([...new Set(files.map(videoQuality).filter(Boolean)), `${files.length} ${t(files.length === 1 ? 'file' : 'files')}`])));
      return row;
    }));
    if (focused) [...results.children].find((row) => row.dataset.episode === focused)?.focus();
    if (settings.tmdb_configured && !state.has(season)) {
      state.set(season, []);
      api('metadata/season', { id: work.id, season, locale }).then((found) => {
        state.set(season, found);
        if (picker.value === key && results.isConnected) showSeason();
      }).catch(() => {});
    }
  }

  picker.addEventListener('change', showSeason);
  const host = show(title, hero, field(t('season'), picker), results);
  showSeason();
  return host;
}

function findDialog(work, kind, settings, refresh) {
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
            host.close();
            await refresh();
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
  const host = dialog(t('findMetadata'), form, results, button(t('cancel'), () => host.close(), 'text'));
}

function editDialog(work, details, refresh) {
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
  form.append(node('div', 'cluster', submit, button(t('cancel'), () => host.close(), 'text')));
  form.addEventListener('submit', run(async (event) => {
    event.preventDefault();
    submit.disabled = true;
    try {
      await api('metadata/edit', { id: work.id, details: { title: title.value, year: year.value ? Number(year.value) : null,
        kind: kind.value, directors: directors.value.split('\n').map((name) => name.trim()).filter(Boolean),
        poster_url: cover.value || null, letterboxd_url: letterboxd.value || null, original_language: details?.original_language ?? null } });
      host.close();
      await refresh();
      toast(t('saved'));
    } finally { submit.disabled = false; }
  }));
  const host = dialog(t('manualEdit'), form);
}
