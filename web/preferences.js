import { $, api, button, dialog, field, getTheme, input, link, node, run, select, setTheme, t, toast } from './ui.js';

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
  const theme = select([['system', t('system')], ['light', t('light')], ['dark', t('dark')]], getTheme());
  const ffprobe = input(settings.ffprobe);
  const vlc = input(settings.vlc);
  const mpc = input(settings.mpc);
  const token = input('', 'password');
  token.autocomplete = 'off';
  token.placeholder = t(settings.tmdb_configured ? 'configured' : 'optional');
  const clearToken = input('', 'checkbox');
  const releaseMode = select([['notify', t('notify')], ['automatic', t('automatic')], ['off', t('off')]], settings.updates);
  const check = button(t('checkUpdate'), async () => {
    await api('updates/check', {});
    await onStatus();
  }, '', 'refresh');
  const updateText = node('small', 'muted');
  updateText.id = 'settings-update-status';
  const form = node('form', 'block',
    node('section', 'block', node('h3', '', t('sources')), sourceRows, node('div', 'cluster', button(t('addFolder'), () => add(), '', 'add'))),
    node('section', 'block', field(t('theme'), theme)),
    node('section', 'block', node('h3', '', t('tools')), node('p', 'muted', t('toolsCopy')),
      node('div', 'form-grid', field(`ffprobe · ${t('executable')}`, ffprobe), field(`VLC · ${t('executable')}`, vlc), field(`MPC · ${t('executable')}`, mpc))),
    node('section', 'block', node('h3', '', t('metadata')), node('p', 'muted', t('tmdbCopy')),
      link(t('getTmdbToken'), 'https://developer.themoviedb.org/docs/authentication-application'),
      field(t('tmdbToken'), token), settings.tmdb_configured ? node('label', 'cluster', clearToken, t('removeToken')) : null),
    node('section', 'block', node('h3', '', t('updates')), field(t('updates'), releaseMode), node('div', 'cluster', check, updateText)));
  const save = node('button', 'primary', t('save'));
  form.append(node('div', 'cluster', save, button(t('cancel'), () => $('#dialog').close(), 'text')));
  form.addEventListener('submit', run(async (event) => {
    event.preventDefault();
    save.disabled = true;
    try {
      await api('settings', { sources: rows.map((row) => row.read()), ffprobe: ffprobe.value.trim() || null,
        vlc: vlc.value.trim() || null, mpc: mpc.value.trim() || null, tmdb_token: clearToken.checked ? '' : token.value.trim() || null,
        updates: releaseMode.value });
      setTheme(theme.value);
      $('#dialog').close();
      await onSaved();
      toast(t('saved'));
    } finally { save.disabled = false; }
  }));
  dialog(t('settings'), form);
  if (!rows.length) add();
  const status = await api('status');
  check.disabled = status.update.status === 'disabled';
  updateText.textContent = t(status.update.status);
}

export function aboutDialog(version) {
  dialog(`${t('about')} Cinephile`, node('div', 'block', node('p', '', t('localAbout')),
    node('small', '', `v${version}`), node('div', 'cluster', link('GitHub', 'https://github.com/LeandroRochAlg/cinephile'),
      link('Wikidata', 'https://www.wikidata.org/'), link('Letterboxd', 'https://letterboxd.com/')),
    node('p', 'muted', t('tmdbCredit')), link('TMDB', 'https://www.themoviedb.org/'),
    node('div', 'cluster', button(t('quit'), () => api('quit', {}), '', 'quit'),
      button(t('iconsLicense'), async () => {
        const response = await fetch('/icons-LICENSE.txt');
        if (!response.ok) throw new Error(t('connectivity'));
        dialog(t('iconsLicense'), node('pre', 'license-copy', await response.text()));
      }, 'text', 'info'))));
}
