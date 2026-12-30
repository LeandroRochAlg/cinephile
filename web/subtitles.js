import { $, api, badge, basename, button, dialog, episodeLabel, field, formatNumber, input, languageName, link, locale, node, run, select, t, toast } from './ui.js';

const commonLanguages = ['ar', 'cs', 'da', 'de', 'el', 'en', 'es', 'fa', 'fi', 'fr', 'he', 'hi', 'hu', 'id',
  'it', 'ja', 'ko', 'nl', 'no', 'pl', 'pt-br', 'pt-pt', 'ro', 'ru', 'sv', 'th', 'tr', 'uk', 'vi', 'zh-cn', 'zh-tw'];

const displayLanguage = (code) => languageName({ code });

function active(element) { return element.isConnected && $('#dialog').open; }

export function subtitleSettings(settings, back) {
  const account = node('section', 'block');
  const preferences = node('section', 'block', node('h3', '', t('subtitleLanguages')));
  const order = [...(settings.subtitles.languages.length ? settings.subtitles.languages : locale === 'pt' ? ['pt-br', 'en'] : ['en'])];
  const orderList = node('ol', 'subtitle-order');
  const choices = [...new Set([...commonLanguages, ...order])].map((code) => [code, displayLanguage(code)])
    .sort((a, b) => a[1].localeCompare(b[1], locale));
  const choice = select(choices);
  const preferSdh = input('', 'checkbox');
  preferSdh.checked = settings.subtitles.prefer_sdh;

  function drawOrder(focusIndex) {
    orderList.replaceChildren(...order.map((code, index) => {
      const name = displayLanguage(code);
      const move = (direction) => {
        const other = index + direction;
        [order[index], order[other]] = [order[other], order[index]];
        drawOrder(other);
      };
      const up = button(t('subtitleMoveUp'), () => move(-1), 'text');
      up.disabled = index === 0;
      up.setAttribute('aria-label', `${t('subtitleMoveUp')} · ${name}`);
      const down = button(t('subtitleMoveDown'), () => move(1), 'text');
      down.disabled = index === order.length - 1;
      down.setAttribute('aria-label', `${t('subtitleMoveDown')} · ${name}`);
      const remove = button(t('remove'), () => {
        order.splice(index, 1);
        drawOrder(Math.min(index, order.length - 1));
      }, 'text', 'remove');
      remove.disabled = order.length === 1;
      remove.setAttribute('aria-label', `${t('remove')} · ${name}`);
      return node('li', '', node('span', '', name), node('div', 'cluster', up, down, remove));
    }));
    if (focusIndex != null) orderList.children[focusIndex]?.querySelector('button:not(:disabled)')?.focus();
  }

  function showAccount() {
    const username = input(settings.subtitles.username ?? '');
    const password = input('', 'password');
    username.required = password.required = true;
    username.autocomplete = 'username';
    password.autocomplete = 'current-password';
    username.spellcheck = false;
    const submit = node('button', 'primary', t('subtitleConnect'));
    const form = node('form', 'block', node('div', 'form-grid',
      field(t('subtitleUsername'), username), field(t('subtitlePassword'), password)), node('div', 'cluster', submit));
    form.addEventListener('submit', run(async (event) => {
      event.preventDefault();
      submit.disabled = true;
      try {
        settings.subtitles = await api('subtitles/connect', { username: username.value, password: password.value });
        password.value = '';
        toast(t('subtitleConnected'));
        showAccount();
        account.querySelector('button')?.focus();
      } finally { submit.disabled = false; }
    }));
    const disconnect = button(t('subtitleDisconnect'), async () => {
      disconnect.disabled = true;
      try {
        settings.subtitles = await api('subtitles/disconnect', {});
        showAccount();
        account.querySelector('input')?.focus();
      } finally { disconnect.disabled = false; }
    }, 'text');
    account.replaceChildren(
      node('h3', '', 'OpenSubtitles'),
      settings.subtitles.available
        ? node('p', 'muted', settings.subtitles.username
          ? `${t('subtitleConnected')} · ${settings.subtitles.username}`
          : t('subtitleConnectRequired'))
        : node('p', 'notice', t('subtitleUnavailable')),
      settings.subtitles.available
        ? settings.subtitles.username
          ? node('div', 'cluster', disconnect)
          : form
        : null,
      settings.subtitles.available && !settings.subtitles.username
        ? link(t('subtitleCreateAccount'), 'https://www.opensubtitles.com/') : null,
    );
  }

  const add = button(t('subtitleAddLanguage'), () => {
    if (order.includes(choice.value)) return;
    if (order.length >= 10) { toast(t('subtitleLanguageLimit')); return; }
    order.push(choice.value);
    drawOrder(order.length - 1);
  }, '', 'add');
  const save = button(t('subtitleSavePreferences'), async () => {
    save.disabled = true;
    try {
      settings.subtitles = await api('subtitles/preferences', { languages: order, prefer_sdh: preferSdh.checked });
      toast(t('saved'));
    } finally { save.disabled = false; }
  });
  preferences.append(orderList, node('div', 'cluster', field(t('language'), choice), add),
    node('label', 'subtitle-checkbox', preferSdh, t('subtitlePreferSdh')), save);
  showAccount();
  drawOrder();
  dialog(t('subtitle'), button(t('back'), back, 'text', 'back'), account, preferences);
}

export function findSubtitles({ work, details, file, settings, back, onSaved }) {
  const started = { id: work.id, path: file.file.path };
  const title = details?.title ?? work.title;
  const year = details?.year ?? work.year;
  const videoFps = file.media?.tracks.find((track) => track.kind === 'video')?.frame_rate;
  const name = [title, year, file.episode && episodeLabel(file.episode)].filter(Boolean).join(' · ');
  const results = node('fieldset', 'subtitle-results');
  const status = node('p', 'muted');
  status.setAttribute('role', 'status');
  const quota = node('p', 'muted');
  const saved = node('div', 'block');
  const query = input('');
  query.placeholder = title;
  query.maxLength = 180;
  const submit = node('button', '', t('subtitleSearchAction'));
  const searchForm = node('form', 'subtitle-query', field(t('subtitleSearchByTitle'), query), submit);
  const buttons = node('div', 'cluster');
  const candidates = new Map();
  const savedFiles = new Map();
  let selected;
  let nextPage;
  let visible = 8;
  let searchedQuery;
  let busy = false;

  const players = [['vlc', 'VLC'], ['mpc', settings.players.mpc_name || 'MPC']]
    .filter(([player]) => settings.players[player]);
  const more = button(t('subtitleMore'), async () => {
    if (visible < candidates.size) {
      visible += 8;
      draw();
    } else if (nextPage) {
      await search(nextPage);
    }
  }, 'text');

  function draw() {
    results.replaceChildren(node('legend', 'muted', t('subtitleResults')));
    for (const candidate of [...candidates.values()].slice(0, visible)) {
      const radio = input(String(candidate.file_id), 'radio');
      radio.name = 'subtitle-result';
      radio.checked = selected === candidate.file_id;
      radio.addEventListener('change', () => { selected = candidate.file_id; updateActions(); });
      const flags = [
        badge(t({ file: 'subtitleFileMatch', release: 'subtitleReleaseMatch', unverified: 'subtitleUnverified' }[candidate.evidence]), candidate.evidence === 'file'),
        candidate.hearing_impaired && badge('SDH'),
        candidate.forced && badge(t('forced')),
        candidate.translated && badge(t('subtitleTranslated')),
        candidate.fps && badge(`${formatNumber(candidate.fps, 3)} FPS`),
        candidate.fps && videoFps && Math.abs(candidate.fps - videoFps) >= 0.05 && badge(t('subtitleFpsDiff')),
      ];
      const row = node('label', 'track subtitle-result', radio, node('span', 'block',
        node('strong', '', displayLanguage(candidate.language)), node('span', 'filepath', candidate.release || candidate.name),
        node('span', 'badges', ...flags)));
      row.title = candidate.name;
      results.append(row);
    }
    results.hidden = !candidates.size;
    more.hidden = visible >= candidates.size && !nextPage;
    updateActions();
  }

  function updateActions() {
    const loaded = savedFiles.get(selected);
    buttons.replaceChildren();
    saved.replaceChildren();
    if (!selected) return;
    if (loaded) {
      saved.append(node('p', 'notice', t(loaded.managed ? 'subtitleSavedManaged' : 'subtitleSaved'),
        node('small', 'filepath', loaded.path)),
      node('p', 'muted', t('subtitleManualLoad')));
      buttons.append(button(t('copyPath'), async () => {
        await navigator.clipboard.writeText(loaded.path);
        toast(t('pathCopied'));
      }, '', 'copy'));
    } else {
      buttons.append(button(t('subtitleSave'), () => save(), 'primary', 'download'));
    }
    for (const [player, playerName] of players) {
      const action = loaded ? 'subtitleOpenWith' : 'subtitleSaveAndOpen';
      buttons.append(button(`${t(action)} ${playerName}`, () => save(player), '', 'play'));
    }
    buttons.querySelectorAll('button').forEach((control) => { control.disabled = busy; });
  }

  async function save(player) {
    if (busy || !selected) return;
    const fileId = selected;
    busy = true;
    status.textContent = savedFiles.has(fileId) ? '' : t('subtitleDownloading');
    updateActions();
    try {
      let result = savedFiles.get(fileId);
      if (!result) {
        result = await api('subtitles/download', { ...started, file_id: fileId });
        savedFiles.set(fileId, result);
        onSaved();
        if (result.quota?.remaining != null) {
          const reset = Date.parse(result.quota.reset_time_utc);
          quota.textContent = `${t('subtitleDownloadsRemaining')} ${result.quota.remaining}${Number.isNaN(reset) ? '' : ` · ${t('subtitleQuotaResets')} ${new Date(reset).toLocaleString()}`}`;
        }
      }
      if (player && active(buttons)) {
        await api('play', { ...started, player, subtitle: result.path });
        toast(t('opened'));
      }
      status.textContent = '';
    } catch (error) { status.textContent = error.message; }
    finally {
      busy = false;
      updateActions();
    }
  }

  async function search(page = 1) {
    if (busy) return;
    if (!settings.subtitles.available) { status.textContent = t('subtitleUnavailable'); return; }
    if (!settings.subtitles.username) { status.textContent = t('subtitleConnectRequired'); return; }
    busy = true;
    submit.disabled = more.disabled = true;
    status.textContent = t('subtitleSearching');
    if (page === 1) {
      searchedQuery = query.value.trim();
      candidates.clear();
      selected = nextPage = null;
      visible = 8;
    }
    draw();
    try {
      const response = await api('subtitles/search', { ...started, locale, query: searchedQuery || null, page });
      if (!active(results)) return;
      response.candidates.forEach((item) => candidates.set(item.file_id, item));
      selected ??= candidates.keys().next().value;
      nextPage = response.next_page;
      if (page > 1) visible += 8;
      status.textContent = candidates.size ? '' : t('subtitleNoMatches');
    } catch (error) {
      status.textContent = error.message;
    } finally {
      busy = false;
      submit.disabled = more.disabled = false;
      draw();
    }
  }

  function show() {
    const available = settings.subtitles.available && Boolean(settings.subtitles.username);
    const languages = settings.subtitles.languages.length ? settings.subtitles.languages : locale === 'pt' ? ['pt-br', 'en'] : ['en'];
    searchForm.hidden = !available;
    dialog(t('findSubtitles'), node('div', 'cluster',
      button(t('back'), back, 'text', 'back'), connect),
    node('div', 'subtitle-context', node('strong', '', name), node('span', 'filepath', basename(file.file.path)),
      node('small', 'muted', [...languages.map(displayLanguage), videoFps && `${formatNumber(videoFps, 3)} FPS`].filter(Boolean).join(' · '))),
    searchForm, status, results, more, saved, quota, buttons);
    draw();
    void search();
  }

  const connect = button(t('subtitleSettings'), () => subtitleSettings(settings, show), 'text', 'settings');
  searchForm.addEventListener('submit', (event) => { event.preventDefault(); void search(); });
  show();
}
