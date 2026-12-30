import { api, button, dialog, field, getTheme, icon, input, link, node, run, select, setTheme, t, toast, topDialog } from './ui.js';
import { subtitleSettings } from './subtitles.js';

function sourceFields(source, remove) {
  const label = input(source.label);
  const folder = input(source.path);
  const role = select([['active', t('active')], ['backup', t('backup')]], source.role);
  label.required = true;
  folder.required = true;
  folder.spellcheck = false;
  const row = node('div', 'source-fields', field(t('label'), label), field(t('folder'), folder), field(t('role'), role),
    button(t('remove'), () => remove(row), 'text', 'remove'));
  return { row, read: () => ({ label: label.value, path: folder.value.trim(), role: role.value }) };
}

export async function settingsDialog(settings, onSaved, onStatus) {
  const sourceRows = node('div', 'block');
  let rows = [];
  function add(source = { label: '', path: '', role: 'active' }) {
    const entry = sourceFields(source, (row) => {
      rows = rows.filter((entry) => entry.row !== row);
      row.remove();
    });
    rows.push(entry);
    sourceRows.append(entry.row);
  }
  settings.sources.forEach(add);
  const theme = node('fieldset', 'theme-picker', node('legend', '', t('theme')));
  for (const [mode, glyph] of [['system', 'series'], ['light', 'sun'], ['dark', 'moon']]) {
    const choice = input(mode, 'radio');
    choice.name = 'appearance';
    choice.checked = mode === getTheme();
    theme.append(node('label', 'theme-choice', choice, icon(glyph), node('span', '', t(mode))));
  }
  const ffprobe = input(settings.ffprobe);
  const vlc = input(settings.vlc);
  const mpc = input(settings.mpc);
  const token = input('', 'password');
  token.autocomplete = 'off';
  token.placeholder = t(settings.tmdb_configured ? 'configured' : 'optional');
  const tokenActions = node('div', 'block token-actions');
  if (settings.tmdb_saved) {
    const reveal = button(t('revealToken'), () => window.ipc?.postMessage('token:reveal'), '', 'eye');
    reveal.disabled = !window.ipc;
    reveal.title = t(window.ipc ? 'windowsApproval' : 'desktopRevealOnly');
    const confirmation = node('div', 'block');
    confirmation.hidden = true;
    const remove = button(t('removeToken'), () => { confirmation.hidden = false; }, 'text destructive', 'remove');
    confirmation.append(node('p', 'muted', t('confirmTokenRemoval')), node('div', 'cluster',
      button(t('removeToken'), async () => {
        await api('settings/tmdb/remove', {});
        tokenActions.replaceChildren();
        token.placeholder = t('optional');
        await onSaved();
        toast(t('tokenRemoved'));
      }, 'destructive', 'remove'), button(t('cancel'), () => { confirmation.hidden = true; }, 'text')));
    tokenActions.append(node('div', 'cluster', reveal, remove), confirmation);
  }
  const downloadUrl = input(settings.download_url, 'url');
  downloadUrl.placeholder = 'http://127.0.0.1:8080';
  const downloadUser = input(settings.download_username);
  const downloadPassword = input('', 'password');
  downloadPassword.autocomplete = 'off';
  downloadPassword.placeholder = t(settings.download_password_saved ? 'configured' : 'optional');
  const downloadGuide = node('details', 'settings-guide',
    node('summary', '', icon('info'), node('span', '', t('downloadGuide')), icon('chevron-down', 'guide-chevron')),
    node('ol', '', ...['downloadGuideEnable', 'downloadGuideAddress', 'downloadGuideLogin', 'downloadGuideConnect']
      .map((step) => node('li', '', t(step)))));
  const releaseMode = select([['notify', t('notify')], ['automatic', t('automatic')], ['off', t('off')]], settings.updates);
  const check = button(t('checkUpdate'), async () => {
    await api('updates/check', {});
    await onStatus();
  }, '', 'refresh');
  const updateText = node('small', 'muted');
  updateText.id = 'settings-update-status';
  const form = node('form', 'block',
    node('section', 'block', node('h3', '', t('sources')), sourceRows, node('div', 'cluster', button(t('addFolder'), () => add(), '', 'add'))),
    node('section', 'block', theme),
    node('section', 'block', node('h3', '', t('tools')), node('p', 'muted', t('toolsCopy')),
      node('div', 'form-grid', field(`ffprobe · ${t('executable')}`, ffprobe), field(`VLC · ${t('executable')}`, vlc), field(`MPC · ${t('executable')}`, mpc))),
    node('section', 'block', node('h3', '', t('metadata')), node('p', 'muted', t('tmdbCopy')),
      link(t('getTmdbToken'), 'https://developer.themoviedb.org/docs/authentication-application'),
      field(t('tmdbToken'), token), tokenActions),
    node('section', 'block', node('h3', '', t('subtitle')), node('div', 'cluster',
      button(t('subtitleSettings'), () => subtitleSettings(settings), '', 'subtitle'))),
    node('section', 'block', node('h3', '', t('downloads')), node('p', 'muted', t('downloadsCopy')), downloadGuide,
      field(t('downloadUrl'), downloadUrl), node('div', 'form-grid', field(t('downloadUser'), downloadUser), field(t('downloadPassword'), downloadPassword))),
    node('section', 'block', node('h3', '', t('updates')), field(t('updates'), releaseMode), node('div', 'cluster', check, updateText),
      node('p', 'muted', t('githubUpdatesCopy'))));
  const save = node('button', 'primary', t('save'));
  form.append(node('div', 'cluster', save, button(t('cancel'), () => host.close(), 'text')));
  form.addEventListener('submit', run(async (event) => {
    event.preventDefault();
    save.disabled = true;
    try {
      await api('settings', { sources: rows.map((row) => row.read()), ffprobe: ffprobe.value.trim() || null,
        vlc: vlc.value.trim() || null, mpc: mpc.value.trim() || null, tmdb_token: token.value.trim() || null,
        download_url: downloadUrl.value.trim(), download_username: downloadUser.value.trim() || null, download_password: downloadPassword.value || null,
        updates: releaseMode.value });
      setTheme(theme.querySelector('input:checked').value);
      host.close();
      await onSaved();
      toast(t('saved'));
    } finally { save.disabled = false; }
  }));
  const host = dialog(t('settings'), form);
  if (!rows.length) add();
  const status = await api('status');
  check.disabled = status.update.status === 'disabled';
  updateText.textContent = t(status.update.status);
}

export function aboutDialog(version) {
  const host = dialog(`${t('about')} Cinephile`, node('div', 'block', node('p', '', t('localAbout')),
    node('small', '', `v${version}`), node('div', 'cluster', link('GitHub', 'https://github.com/LeandroRochAlg/cinephile'),
      link('Wikidata', 'https://www.wikidata.org/'), link('Letterboxd', 'https://letterboxd.com/')),
    node('p', 'muted', t('tmdbCredit')), link('TMDB', 'https://www.themoviedb.org/'),
    node('div', 'cluster', button(t('quit'), () => api('quit', {}), '', 'quit'),
      button(t('iconsLicense'), async () => {
        const response = await fetch('/icons-LICENSE.txt');
        if (!response.ok) throw new Error(t('connectivity'));
        const license = await response.text();
        if (topDialog() === host) dialog(t('iconsLicense'), node('pre', 'license-copy', license));
      }, 'text', 'info'))));
}
