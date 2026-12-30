import { api, badge, basename, button, dialog, displayValues, episodeLabel, field, formatNumber, input, languageName, link, locale, node, options, run, select, t, toast, topDialog } from './ui.js';

const commonLanguages = ['ar', 'cs', 'da', 'de', 'el', 'en', 'es', 'fa', 'fi', 'fr', 'he', 'hi', 'hu', 'id',
  'it', 'ja', 'ko', 'nl', 'no', 'pl', 'pt-br', 'pt-pt', 'ro', 'ru', 'sv', 'th', 'tr', 'uk', 'vi', 'zh-cn', 'zh-tw'];

const displayLanguage = (code) => languageName({ code });

function active(element) { return element.isConnected && element.closest('dialog')?.open; }

export function subtitleSettings(settings) {
  const account = node('section', 'block');
  const heading = node('h3', '', t('subtitleLanguages'));
  heading.id = 'subtitle-languages-title';
  const orderHint = node('p', 'muted', t('subtitleOrderHint'));
  orderHint.id = 'subtitle-order-hint';
  const preferences = node('section', 'block subtitle-preferences', heading, orderHint);
  const order = [...(settings.subtitles.languages.length ? settings.subtitles.languages : locale === 'pt' ? ['pt-br', 'en'] : ['en'])];
  const orderList = node('ol', 'subtitle-order');
  orderList.setAttribute('aria-labelledby', heading.id);
  const orderStatus = node('p', 'visually-hidden');
  orderStatus.setAttribute('role', 'status');
  const choices = [...new Set([...commonLanguages, ...order])].map((code) => [code, displayLanguage(code)])
    .sort((a, b) => a[1].localeCompare(b[1], locale));
  const choice = select([]);
  const preferSdh = input('', 'checkbox');
  preferSdh.checked = settings.subtitles.prefer_sdh;
  let drag = null;

  function clearDropMarker() {
    orderList.querySelector('.drop-before, .drop-after')?.classList.remove('drop-before', 'drop-after');
  }

  function endDrag() {
    if (!drag) return;
    const { row, handle, pointerId } = drag;
    drag = null;
    row.classList.remove('is-dragging');
    row.style.removeProperty('--drag-offset');
    if (handle.hasPointerCapture(pointerId)) handle.releasePointerCapture(pointerId);
    clearDropMarker();
  }

  function insertionIndex(x, y) {
    const bounds = orderList.getBoundingClientRect();
    if (x < bounds.left || x > bounds.right || y < bounds.top - 8 || y > bounds.bottom + 8) return null;
    const index = [...orderList.children].findIndex((row, position) => {
      if (position === drag.from) return false;
      const { top, height } = row.getBoundingClientRect();
      return y < top + height / 2;
    });
    return index === -1 ? order.length : index;
  }

  function moveLanguage(from, to) {
    if (from === to || to < 0 || to >= order.length) return;
    const [language] = order.splice(from, 1);
    order.splice(to, 0, language);
    drawOrder();
    orderList.children[to].querySelector('.subtitle-grip').focus();
    orderStatus.textContent = t('subtitleOrderMoved')
      .replace('{language}', displayLanguage(language)).replace('{position}', to + 1).replace('{total}', order.length);
  }

  orderList.addEventListener('pointermove', (event) => {
    if (drag?.pointerId !== event.pointerId) return;
    const offset = event.clientY - drag.startY;
    if (!drag.started && Math.abs(offset) < 5) return;
    drag.started = true;
    drag.row.classList.add('is-dragging');
    drag.row.style.setProperty('--drag-offset', `${offset}px`);
    const index = insertionIndex(event.clientX, event.clientY);
    clearDropMarker();
    if (index === null || index === drag.from || index === drag.from + 1) return;
    if (index === order.length) orderList.lastElementChild.classList.add('drop-after');
    else orderList.children[index].classList.add('drop-before');
  });
  orderList.addEventListener('pointerup', (event) => {
    if (drag?.pointerId !== event.pointerId) return;
    const { from, started } = drag;
    const index = started ? insertionIndex(event.clientX, event.clientY) : null;
    endDrag();
    if (index !== null) moveLanguage(from, index > from ? index - 1 : index);
  });
  for (const eventName of ['pointercancel', 'lostpointercapture']) {
    orderList.addEventListener(eventName, (event) => {
      if (drag?.pointerId === event.pointerId) endDrag();
    });
  }

  function drawOrder() {
    orderList.replaceChildren(...order.map((code, index) => {
      const name = displayLanguage(code);
      const grip = button('', () => { orderStatus.textContent = t('subtitleOrderHint'); }, 'text subtitle-grip');
      grip.disabled = order.length < 2;
      grip.setAttribute('aria-label', `${t('subtitleReorder')} · ${name}`);
      grip.setAttribute('aria-describedby', orderHint.id);
      grip.setAttribute('aria-keyshortcuts', 'ArrowUp ArrowDown');
      grip.addEventListener('keydown', (event) => {
        if (event.key === 'Escape' && drag) {
          event.preventDefault();
          endDrag();
          return;
        }
        const offset = event.key === 'ArrowUp' ? -1 : event.key === 'ArrowDown' ? 1 : 0;
        if (!offset) return;
        event.preventDefault();
        moveLanguage(index, index + offset);
      });
      const remove = button('', () => {
        order.splice(index, 1);
        drawOrder();
        updateChoices();
        const next = orderList.children[Math.min(index, order.length - 1)].querySelector('.subtitle-remove:not(:disabled)');
        (next ?? choice).focus();
      }, 'text subtitle-remove', 'remove');
      remove.disabled = order.length === 1;
      remove.title = `${t('remove')} · ${name}`;
      remove.setAttribute('aria-label', remove.title);
      const row = node('li', '', grip, node('span', '', name), remove);
      grip.addEventListener('pointerdown', (event) => {
        if (event.button !== 0 || drag) return;
        drag = { from: index, row, handle: grip, pointerId: event.pointerId, startY: event.clientY, started: false };
        grip.setPointerCapture(event.pointerId);
      });
      return row;
    }));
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
    account.replaceChildren(...displayValues([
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
    ]));
  }

  const add = button(t('subtitleAddLanguage'), () => {
    order.push(choice.value);
    drawOrder();
    updateChoices();
    if (choice.disabled) orderList.lastElementChild.querySelector('.subtitle-grip').focus();
    else choice.focus();
  }, '', 'add');
  const languageLimit = node('p', 'muted', t('subtitleLanguageLimit'));
  function updateChoices() {
    options(choice, [['', t('subtitleChooseLanguage')], ...choices.filter(([code]) => !order.includes(code))]);
    choice.options[0].disabled = true;
    choice.disabled = order.length >= 10;
    add.disabled = choice.disabled || !choice.value;
    languageLimit.hidden = !choice.disabled;
  }
  choice.addEventListener('change', () => { add.disabled = !choice.value; });
  const save = button(t('subtitleSavePreferences'), async () => {
    save.disabled = true;
    try {
      settings.subtitles = await api('subtitles/preferences', { languages: order, prefer_sdh: preferSdh.checked });
      toast(t('saved'));
    } finally { save.disabled = false; }
  }, 'primary');
  preferences.append(orderList, orderStatus, node('div', 'subtitle-add-language', field(t('language'), choice), add),
    languageLimit, node('label', 'subtitle-checkbox', preferSdh, t('subtitlePreferSdh')), node('div', 'cluster', save));
  showAccount();
  drawOrder();
  const host = dialog(t('subtitle'), button(t('back'), () => host.close(), 'text', 'back'), account, preferences);
  updateChoices();
  return host;
}

export function findSubtitles({ work, details, file, settings, onSaved }) {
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
    connect.disabled = true;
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
      if (player && topDialog() === host) {
        await api('play', { ...started, player, subtitle: result.path });
        toast(t('opened'));
      }
      status.textContent = '';
    } catch (error) { status.textContent = error.message; }
    finally {
      busy = false;
      connect.disabled = false;
      updateActions();
    }
  }

  async function search(page = 1) {
    if (busy) return;
    if (!settings.subtitles.available) { status.textContent = t('subtitleUnavailable'); return; }
    if (!settings.subtitles.username) { status.textContent = t('subtitleConnectRequired'); return; }
    busy = true;
    submit.disabled = more.disabled = connect.disabled = true;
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
      submit.disabled = more.disabled = connect.disabled = false;
      draw();
    }
  }

  const searchContext = node('small', 'muted');
  function refreshSearch() {
    searchForm.hidden = !settings.subtitles.available || !settings.subtitles.username;
    const languages = settings.subtitles.languages.length ? settings.subtitles.languages : locale === 'pt' ? ['pt-br', 'en'] : ['en'];
    searchContext.textContent = [...languages.map(displayLanguage), videoFps && `${formatNumber(videoFps, 3)} FPS`].filter(Boolean).join(' · ');
    candidates.clear();
    selected = nextPage = null;
    draw();
    void search();
  }

  const connect = button(t('subtitleSettings'), () => {
    const previous = settings.subtitles;
    subtitleSettings(settings).addEventListener('close', () => {
      if (host.open && previous !== settings.subtitles) refreshSearch();
    }, { once: true });
  }, 'text', 'settings');
  searchForm.addEventListener('submit', (event) => { event.preventDefault(); void search(); });
  const host = dialog(t('findSubtitles'), node('div', 'cluster',
    button(t('back'), () => host.close(), 'text', 'back'), connect),
  node('div', 'subtitle-context', node('strong', '', name), node('span', 'filepath', basename(file.file.path)), searchContext),
  searchForm, status, results, more, saved, quota, buttons);
  refreshSearch();
  return host;
}
