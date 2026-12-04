'use strict';
const styles = ['ok', 'work', 'wait', 'ask', 'err', 'idle', 'claude', 'codex', 'brain', 'srv', 'git', 'skript', 'sys', 'nav', 'v2'];
function itemsFor(source) {
    if (source === 'pages') return ui.layout.pages.map(p => [p.id, p.name]);
    if (source === 'commands') return Object.entries(ui.config.commands || {}).map(([id, c]) => [id, c.label || id]);
    if (source === 'servers') return Object.keys(ui.config.servers || {}).map(id => [id, id]);
    if (source === 'mcp_bindings') return Object.keys(ui.config.mcp?.bindings || {}).map(id => [id, id]);
    return source.map(item => Array.isArray(item) ? item : [item, item]);
}
function field(parent, label, kind, value, apply, options) {
    const wrapper = el('label', label);
    const input = el(kind === 'select' ? 'select' : ['area', 'list'].includes(kind) ? 'textarea' : 'input');
    input.setAttribute('aria-label', label);
    if (kind === 'select') {
        const entries = itemsFor(options);
        if (value != null && !entries.some(([v]) => v === String(value))) entries.unshift([String(value), String(value)]);
        input.append(...entries.map(([v, name]) => option(v, name)));
    } else if (input.tagName === 'INPUT') {
        input.type = kind === 'number' ? 'number' : kind === 'check' ? 'checkbox' : kind === 'password' ? 'password' : 'text';
    }
    if (kind === 'check') input.checked = Boolean(value);
    else input.value = kind === 'list' ? (value || []).join('\n') : value ?? '';
    if (kind === 'list') input.setAttribute('aria-description', 'Ett argument per rad.');
    const event = ['check', 'select', 'commit'].includes(kind) ? 'change' : 'input';
    listen(input, event, () => {
        let next = input.value;
        if (kind === 'number') next = Number.isFinite(input.valueAsNumber) ? input.valueAsNumber : null;
        if (kind === 'check') next = input.checked;
        if (kind === 'list') next = input.value === '' ? [] : input.value.split(/\r?\n/);
        apply(next);
    });
    wrapper.append(input); parent.append(wrapper);
    return input;
}
function group(parent, title) {
    const box = el('fieldset'); box.append(el('legend', title)); parent.append(box);
    return box;
}
const actionNames = {
    mcp: 'Anropa MCP-verktyg',
    page: 'Byt sida', back: 'Tillbaka', home: 'Hem', command: 'Kör kommando', hotkey: 'Kortkommando',
    text: 'Skriv text', pane: 'Skicka till agentpanel', ssh: 'SSH', http: 'HTTP-anrop', open: 'Öppna',
    permission: 'Behörighetsbeslut', select_slot: 'Välj session', mute: 'Tysta larm',
    brightness: 'Ändra ljusstyrka', multi: 'Sekvens', delay: 'Vänta'
};
const tileNames = { agent: 'Agentsession', queue: 'Behörighetskö', http: 'HTTP-status', ssh_metrics: 'Serverstatus', alarm: 'Larm', clock: 'Klocka', cmd: 'Kommandostatus' };
const metricNames = ['summary', 'cpu', 'mem', 'disk', 'failed', 'apt', 'uptime', 'service', 'timer'];
const fieldsByType = {
    mcp: [['id', 'MCP-koppling', 'select', 'mcp_bindings']],
    page: [['id', 'Målsida', 'select', 'pages']], command: [['id', 'Kommando', 'select', 'commands']],
    hotkey: [['keys', 'Tangenter · en per rad', 'list']], text: [['text', 'Text', 'area']],
    ssh: [['server', 'Server', 'select', 'servers'], ['command', 'deck-run-kommando', 'text']],
    httpAction: [['url', 'URL', 'text'], ['method', 'Metod', 'select', ['GET', 'HEAD', 'POST', 'PUT', 'PATCH', 'DELETE', 'OPTIONS']],
    ['body', 'Förfrågan (valfri)', 'area'], ['secret', 'Namn på hemlighet (valfri)', 'text']],
    open: [['target', 'Adress eller DeckStream-mål', 'text']],
    permission: [['decision', 'Beslut', 'select', [['allow', 'Godkänn'], ['deny', 'Neka'], ['always', 'Alltid tillåt']]]],
    select_slot: [['slot', 'Sessionsplats', 'number']], mute: [['minutes', 'Minuter', 'number']],
    brightness: [['delta', 'Ändring i procentenheter', 'number']], delay: [['ms', 'Millisekunder', 'number']],
    agent: [['slot', 'Sessionsplats', 'number']], cmd: [['id', 'Kommando', 'select', 'commands']],
    httpTile: [['server', 'Server', 'select', 'servers'], ['expect', 'Förväntad statuskod', 'number'], ['warn_ms', 'Varning efter (ms)', 'number']],
    ssh_metrics: [['server', 'Server', 'select', 'servers'], ['show', 'Mätvärde', 'select', metricNames]]
};
function specs(type, tile) { return fieldsByType[type === 'http' ? tile ? 'httpTile' : 'httpAction' : type] || []; }
function newObject(type, tile) {
    const result = { type };
    const defaults = { slot: 1, minutes: 30, delta: 10, ms: 1000, expect: 200, warn_ms: 1500 };
    for (const [key, , kind, options] of specs(type, tile)) {
        if (['body', 'secret'].includes(key)) continue;
        result[key] = kind === 'select' ? (itemsFor(options)[0]?.[0] || '') :
            kind === 'number' ? defaults[key] : kind === 'list' ? [] : '';
    }
    if (type === 'multi') result.steps = [];
    if (type === 'pane') result.text = '';
    return result;
}
function conditionalFields(box, obj) {
    if (obj.type === 'pane') {
        const mode = obj.key != null ? 'key' : 'text';
        field(box, 'Panelinmatning', 'select', mode, kind => {
            delete obj.text; delete obj.key; delete obj.enter;
            obj[kind] = kind === 'key' ? 'Enter' : '';
            changed(); renderButton();
        }, [['text', 'Text'], ['key', 'Tangent']]);
        field(box, mode === 'key' ? 'Tangent' : 'Text', mode === 'key' ? 'text' : 'area',
            obj[mode], v => { obj[mode] = v; changed(); });
        if (mode === 'text') field(box, 'Skicka Enter efter texten', 'check', obj.enter, v => { obj.enter = v; changed(); });
    }
    if (obj.type === 'ssh_metrics' && ['service', 'timer', 'disk'].includes(obj.show)) {
        field(box, 'Namn eller monteringspunkt', 'text', obj.name, v => { if (v) obj.name = v; else delete obj.name; changed(); });
    }
    if (obj.type === 'multi') {
        obj.steps.forEach((step, i) => {
            editObject(box, 'Steg ' + (i + 1), step, false, value => {
                if (value) obj.steps[i] = value; else obj.steps.splice(i, 1);
                changed(); renderButton();
            });
        });
        box.append(control('Lägg till steg', () => {
            obj.steps.push(newObject('delay', false)); changed(); renderButton();
        }));
    }
}
function editObject(parent, title, obj, tile, replace) {
    const box = group(parent, title);
    const types = Object.entries(tile ? tileNames : actionNames);
    field(box, 'Typ', 'select', obj?.type || '', type => replace(type ? newObject(type, tile) : null),
        [['', 'Ingen'], ...types]);
    if (!obj) return;
    for (const [key, label, kind, options] of specs(obj.type, tile)) {
        field(box, label, kind, obj[key], v => {
            if (v === '' && ['body', 'secret'].includes(key)) delete obj[key]; else obj[key] = v;
            if (key === 'show' && !['service', 'timer', 'disk'].includes(v)) delete obj.name;
            changed(); if (key === 'show') renderButton();
        }, options);
    }
    conditionalFields(box, obj);
}
function testControl(parent) {
    const button = el('button', 'Testtryck · håll för långtryck');
    button.id = 'test-press'; button.type = 'button';
    button.disabled = ui.dirty || !currentPage().keys?.[ui.key];
    function down() {
        if (ui.down || button.disabled) return;
        const page = ui.page, key = ui.key;
        const start = api('press', { page, key, edge: 'down' });
        ui.down = { page, key, start };
        return start.catch(e => { ui.down = null; throw e; });
    }
    listen(button, 'pointerdown', e => {
        if (e.button !== 0) return;
        button.setPointerCapture(e.pointerId); return down();
    });
    listen(button, 'lostpointercapture', releaseTestPress); listen(button, 'pointerup', releaseTestPress); listen(button, 'pointercancel', releaseTestPress);
    listen(button, 'keydown', e => { if (['Space', 'Enter'].includes(e.code)) { e.preventDefault(); if (!e.repeat) return down(); } });
    listen(button, 'keyup', e => { if (['Space', 'Enter'].includes(e.code)) { e.preventDefault(); return releaseTestPress(); } });
    listen(button, 'blur', releaseTestPress);
    parent.append(button);
}
async function releaseTestPress() {
    if (!ui.down) return;
    const held = ui.down; ui.down = null;
    await held.start;
    await api('press', { page: held.page, key: held.key, edge: 'up' });
    schedulePreview();
}
listen(window, 'blur', releaseTestPress);
listen(document, 'visibilitychange', () => { if (document.hidden) return releaseTestPress(); });
function renderButton() {
    const parent = $('fields'); parent.replaceChildren();
    const page = currentPage(); if (!page) return;
    page.keys ??= {};
    const key = ui.key;
    const btn = page.keys[key] || {};
    const attach = () => { page.keys[key] = btn; changed(); };
    $('selected-label').textContent = 'Knapp ' + (key + 1) + ' · rad ' + (1 + Math.floor(key / 8)) + ', kolumn ' + (1 + key % 8);
    const grid = el('div', undefined, 'form-grid'); parent.append(grid);
    for (const [prop, label] of [['glyph', 'Glyf'], ['label', 'Etikett'], ['sub', 'Underrad'], ['icon', 'PNG-filnamn']]) {
        field(grid, label, prop === 'icon' ? 'commit' : 'text', btn[prop],
            v => { if (v) btn[prop] = v; else delete btn[prop]; attach(); });
    }
    field(grid, 'Stil', 'select', btn.style || 'idle', v => { btn.style = v; attach(); }, styles);
    field(grid, 'Bekräftelse', 'select', btn.confirm || 'none', v => { btn.confirm = v; attach(); },
        [['none', 'Ingen'], ['hold', 'Håll'], ['hold2', 'Håll och tryck igen']]);
    field(grid, 'Inaktiv v2-knapp', 'check', btn.v2, v => { btn.v2 = v; attach(); });
    for (const [prop, title, tile] of [['action', 'Åtgärd', false], ['hold_action', 'Hållåtgärd', false], ['tile', 'Statusruta', true]]) {
        editObject(parent, title, btn[prop], tile, v => {
            if (v) btn[prop] = v; else delete btn[prop];
            attach(); renderButton();
        });
    }
    const controls = el('div', undefined, 'actions'); parent.append(controls);
    testControl(controls);
    controls.append(control('Töm knapp', () => { delete page.keys[key]; changed(); renderButton(); }));
    const move = group(parent, 'Flytta eller byt plats');
    let target = ui.page, pos = key + 1;
    field(move, 'Målsida', 'select', target, v => { target = v; }, 'pages');
    field(move, 'Målknapp (1–32)', 'number', pos, v => { pos = v; });
    move.append(control('Byt plats', () => {
        if (!Number.isInteger(pos) || pos < 1 || pos > 32) throw Error('Välj en knapp från 1 till 32.');
        swap({ page: ui.page, key }, { page: target, key: pos - 1 });
    }));
}
