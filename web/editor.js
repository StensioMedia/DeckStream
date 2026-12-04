'use strict';
const $ = id => document.getElementById(id);
async function api(action, payload = {}) {
    const response = await fetch('/api/' + action, {
        method: 'POST', credentials: 'same-origin',
        headers: { 'Content-Type': 'application/json', 'X-DeckStream': '1' },
        body: JSON.stringify(payload)
    });
    const raw = await response.text();
    let result;
    try { result = raw ? JSON.parse(raw) : {}; } catch { result = { error: raw }; }
    if (!response.ok) throw new Error(result.error || result.message || 'Anropet misslyckades (' + response.status + ').');
    return result;
}
const ui = {
    live: null, layout: null, config: null, revision: null, page: '', key: 0, tab: 'layout',
    dirty: false, saving: false, previewSeq: 0, stateSeq: 0, previewTimer: null, drag: null, down: null,
    mcpJsonDrafts: new Map()
};
const clone = value => structuredClone(value);
function el(tag, text, cls) {
    const node = document.createElement(tag);
    if (text !== undefined) node.textContent = text;
    if (cls) node.className = cls;
    return node;
}
function option(value, title) {
    const node = el('option', title);
    node.value = value;
    return node;
}
function listen(node, event, fn) {
    node.addEventListener(event, (...args) => {
        try { Promise.resolve(fn(...args)).catch(error => tell(error.message, true)); }
        catch (error) { tell(error.message, true); }
    });
}
function control(text, fn) {
    const b = el('button', text);
    b.type = 'button';
    listen(b, 'click', fn);
    return b;
}
function tell(message = '', error = false) {
    delete $('notice').dataset.preview;
    $('notice').textContent = message;
    $('notice').classList.toggle('error', error);
}
function currentPage(id = ui.page) { return ui.layout.pages.find(p => p.id === id); }
function updateFlags() {
    $('save').disabled = $('save-config').disabled = !ui.dirty || ui.saving;
    $('undo').disabled = ui.saving;
    $('export').disabled = !ui.layout;
    $('save').textContent = ui.dirty ? 'Spara ändringar' : 'Spara';
    const test = $('test-press');
    if (test) test.disabled = ui.dirty || ui.saving || !currentPage()?.keys?.[ui.key] || ui.layout === null;
}
function changed() {
    ui.dirty = true;
    updateFlags();
    if (ui.tab === 'layout') draftKeys();
    schedulePreview();
}
function chooseTab(tab) {
    ui.tab = tab;
    for (const button of document.querySelectorAll('nav [data-tab]')) {
        if (button.dataset.tab === tab) button.setAttribute('aria-current', 'page');
        else button.removeAttribute('aria-current');
    }
    for (const name of ['layout', 'config', 'status']) $(name + '-view').hidden = name !== tab;
    if (!ui.live) return;
    if (tab === 'layout') schedulePreview();
    if (tab === 'config') { renderSettings(); loadSecrets().catch(e => tell(e.message, true)); }
    if (tab === 'status') {
        renderStatus();
        refreshState().catch(e => tell(e.message, true));
    }
}
function adopt(live) {
    ui.layout = clone(live.layout);
    ui.config = clone(live.config);
    ui.revision = live.revision;
    ui.dirty = false;
    ui.mcpJsonDrafts.clear();
    if (!currentPage()) ui.page = currentPage(live.page) ? live.page : ui.layout.home;
    draftKeys();
    renderPages();
    selectKey(ui.key);
    if (ui.tab === 'config') renderSettings();
    updateFlags();
}
async function refreshState(force = false) {
    const seq = ++ui.stateSeq;
    const live = await api('state');
    if (seq !== ui.stateSeq) return;
    ui.live = live;
    $('connection').textContent = live.virtual ? 'Virtuell deck' : live.connected ? 'Stream Deck XL ansluten' : 'Decken frånkopplad';
    if (force || !ui.layout || (!ui.dirty && ui.revision !== live.revision)) adopt(live);
    else if (ui.dirty && ui.revision !== live.revision) tell('Filerna har ändrats. Exportera ditt utkast eller läs om innan du sparar.', true);
    if (ui.tab === 'status') renderStatus();
}
async function save() {
    if (!ui.dirty || ui.saving) return;
    const invalid = document.querySelector('[data-mcp-json]:invalid');
    if (invalid) {
        chooseTab('config');
        const field = document.querySelector('[data-mcp-json]:invalid');
        field.closest('details').open = true;
        field.reportValidity();
        throw Error('Rätta JSON-fältet i MCP-inställningarna före sparning.');
    }
    await exclusive(async () => {
        const saved = await api('save', { layout: ui.layout, config: ui.config, revision: ui.revision });
        if (moveToPort(saved)) return;
        await refreshState(true);
        tell('Layout och inställningar sparades.');
    });
}
function moveToPort(reply) {
    if (!reply.new_port) return false;
    ui.dirty = false;
    location.port = String(reply.new_port);
    return true;
}
async function exclusive(fn) {
    if (ui.saving) return;
    ui.saving = true;
    document.querySelector('main').inert = true;
    updateFlags();
    try { await fn(); }
    finally { ui.saving = false; document.querySelector('main').inert = false; updateFlags(); }
}
function renderPages() {
    const select = $('page');
    select.replaceChildren(...ui.layout.pages.map(p => option(p.id, p.name)));
    select.value = ui.page;
    const tabs = $('drop-pages');
    tabs.replaceChildren(...ui.layout.pages.map(page => {
        const b = control(page.name, () => choosePage(page.id));
        b.setAttribute('aria-pressed', String(ui.page === page.id));
        listen(b, 'dragover', e => {
            if (!ui.drag) return;
            e.preventDefault();
            if (ui.page !== page.id) choosePage(page.id, true);
        });
        return b;
    }));
}
function choosePage(id, duringDrag = false) {
    if (!currentPage(id)) return;
    ui.page = id;
    draftKeys();
    $('page').value = id;
    if (!duringDrag) renderPages();
    else for (const [i, b] of [...$('drop-pages').children].entries()) b.setAttribute('aria-pressed', String(ui.layout.pages[i].id === id));
    selectKey(ui.key);
}
function selectKey(key) {
    ui.key = key;
    for (const [i, b] of [...$('deck').children].entries()) b.setAttribute('aria-pressed', String(i === key));
    renderButton();
    schedulePreview();
}
function swap(source, target) {
    const from = currentPage(source.page), to = currentPage(target.page);
    if (!from || !to || (from === to && source.key === target.key)) return;
    from.keys ??= {};
    to.keys ??= {};
    const a = from.keys[source.key], b = to.keys[target.key];
    if (b) from.keys[source.key] = b; else delete from.keys[source.key];
    if (a) to.keys[target.key] = a; else delete to.keys[target.key];
    changed();
    choosePage(target.page);
    selectKey(target.key);
}
function buildDeck() {
    for (let i = 0; i < 32; i++) {
        const button = control('', () => selectKey(i));
        button.className = 'deck-key';
        button.draggable = true;
        button.setAttribute('aria-label', 'Knapp ' + (i + 1));
        listen(button, 'dragstart', e => {
            ui.drag = { page: ui.page, key: i };
            e.dataTransfer.setData('text/plain', 'DeckStream');
            e.dataTransfer.effectAllowed = 'move';
        });
        listen(button, 'dragover', e => { if (ui.drag) { e.preventDefault(); button.classList.add('over'); } });
        listen(button, 'dragleave', () => button.classList.remove('over'));
        listen(button, 'drop', e => {
            e.preventDefault(); button.classList.remove('over');
            if (ui.drag) swap(ui.drag, { page: ui.page, key: i });
            ui.drag = null;
        });
        listen(button, 'dragend', () => { ui.drag = null; });
        $('deck').append(button);
    }
}
function schedulePreview() {
    const seq = ++ui.previewSeq;
    clearTimeout(ui.previewTimer);
    ui.previewTimer = setTimeout(() => preview(seq).catch(e => {
        if (seq !== ui.previewSeq || ui.tab !== 'layout') return;
        draftKeys();
        tell(e.message, true);
        $('notice').dataset.preview = 'error';
    }), 100);
}
function draftKeys() {
    const page = currentPage();
    for (const [i, b] of [...$('deck').children].entries()) {
        const label = page?.keys?.[i]?.label || '';
        b.title = label || 'Tom knapp';
        b.setAttribute('aria-label', 'Knapp ' + (i + 1) + ' · ' + b.title);
        b.textContent = label;
    }
}
async function preview(seq) {
    if (ui.tab !== 'layout' || !ui.layout) return;
    const page = ui.page;
    const payload = ui.dirty ? { page, layout: ui.layout, config: ui.config } : { page };
    const result = await api('preview', payload);
    if (seq !== ui.previewSeq || page !== ui.page) return;
    if ($('notice').dataset.preview) tell();
    for (const [i, b] of [...$('deck').children].entries()) {
        const title = currentPage()?.keys?.[i]?.label || 'Tom knapp';
        b.setAttribute('aria-label', 'Knapp ' + (i + 1) + ' · ' + title);
        b.title = title;
        const data = result.keys[i];
        if (!data) { b.textContent = currentPage()?.keys?.[i]?.label || ''; continue; }
        const src = 'data:image/png;base64,' + data;
        if (b.firstElementChild?.getAttribute('src') !== src) {
            const img = el('img'); img.alt = ''; img.draggable = false; img.src = src; b.replaceChildren(img);
        }
    }
}
function asks(text, initial = '') {
    const dialog = $('prompt');
    $('prompt-label').textContent = text;
    $('prompt-value').value = initial;
    dialog.returnValue = 'cancel'; dialog.showModal(); $('prompt-value').select();
    return new Promise(resolve => dialog.addEventListener('close',
        () => resolve(dialog.returnValue === 'ok' ? $('prompt-value').value.trim() : ''), { once: true }));
}
function targetsPage(action, id) {
    return action?.type === 'page' && action.id === id ||
        action?.type === 'multi' && action.steps.some(step => targetsPage(step, id));
}
async function pageOperation(action) {
    const page = currentPage();
    if (action === 'new') {
        const name = await asks('Namn på den nya sidan');
        if (!name) return;
        const id = crypto.randomUUID();
        ui.layout.pages.push({ id, name, keys: {} }); ui.page = id;
    } else if (action === 'rename') {
        const name = await asks('Sidans namn', page.name);
        if (!name) return;
        page.name = name;
    } else {
        if (page.id === ui.layout.home) throw Error('Startsidan måste finnas kvar.');
        const owner = ui.layout.pages.find(p => p.id !== page.id && Object.values(p.keys || {}).some(
            b => targetsPage(b.action, page.id) || targetsPage(b.hold_action, page.id)));
        if (owner) throw Error('Sidan används från ' + owner.name + '. Flytta länken först.');
        if (!confirm('Ta bort sidan ”' + page.name + '” från utkastet?')) return;
        ui.layout.pages = ui.layout.pages.filter(p => p !== page);
        ui.page = ui.layout.home;
    }
    changed(); choosePage(ui.page);
}
function exportLayout() {
    const link = el('a');
    link.download = 'layout.json';
    link.href = URL.createObjectURL(new Blob([JSON.stringify(ui.layout, null, 2)], { type: 'application/json' }));
    link.click(); setTimeout(() => URL.revokeObjectURL(link.href), 1000);
}
async function importLayout(file) {
    if (!file) return;
    const layout = JSON.parse(await file.text());
    if (!Array.isArray(layout.pages) || typeof layout.home !== 'string') throw Error('Filen måste innehålla home och pages.');
    await api('preview', { page: layout.home, layout, config: ui.config });
    if (ui.dirty && !confirm('Ersätt layoututkastet med den importerade filen?')) return;
    ui.layout = layout; ui.page = layout.home; changed(); choosePage(ui.page); tell('Layout importerad till utkastet.');
}
async function init() {
    buildDeck();
    for (const b of document.querySelectorAll('nav [data-tab]')) listen(b, 'click', () => chooseTab(b.dataset.tab));
    listen($('save'), 'click', save); listen($('save-config'), 'click', save);
    listen($('undo'), 'click', async () => {
        if (confirm('Återställ senaste säkerhetskopian och ersätt öppna ändringar?'))
            await exclusive(async () => {
                if (moveToPort(await api('undo'))) return;
                await refreshState(true);
                tell('Senaste sparningen ångrades.');
            });
    });
    listen($('reload'), 'click', () => { if (!ui.dirty || confirm('Kasta utkastet och läs om?')) return refreshState(true); });
    listen($('page'), 'change', e => choosePage(e.target.value));
    listen($('show-page'), 'click', async () => {
        if (!ui.live.layout.pages.some(p => p.id === ui.page)) throw Error('Spara den nya sidan först.');
        await api('page', { id: ui.page }); tell('Decken visar ' + currentPage().name + '.');
    });
    for (const name of ['add', 'rename', 'delete']) listen($(name + '-page'), 'click', () => pageOperation(name === 'add' ? 'new' : name));
    listen($('export'), 'click', exportLayout); listen($('import'), 'click', () => $('import-file').click());
    listen($('import-file'), 'change', e => { const file = e.target.files[0]; e.target.value = ''; return importLayout(file); });
    listen($('refresh'), 'click', () => {
        window.getSelection()?.removeAllRanges();
        return refreshState();
    });
    initSettings();
    listen($('cancel-prompt'), 'click', () => $('prompt').close('cancel'));
    await refreshState(true);
    if (location.hash === '#status') chooseTab('status');
    setInterval(async () => {
        if (document.hidden || ui.saving) return;
        try { await refreshState(); if (ui.tab === 'layout' && !ui.dirty) schedulePreview(); }
        catch (e) { $('connection').textContent = 'Anslutningen bröts'; }
    }, 2500);
}
window.addEventListener('beforeunload', e => { if (ui.dirty) { e.preventDefault(); e.returnValue = ''; } });
window.addEventListener('DOMContentLoaded', () => init().catch(e => tell(e.message, true)));
