'use strict';
function setting(box, obj, key, label, kind = 'number', opts) {
    return field(box, label, kind, obj[key], value => { obj[key] = value; changed(); }, opts);
}
function serverSettings(parent) {
    const section = group(parent, 'Servrar');
    for (const [id, server] of Object.entries(ui.config.servers || {})) {
        const details = el('details'); details.append(el('summary', id)); section.append(details);
        setting(details, server, 'ssh_alias', 'SSH-alias', 'text'); setting(details, server, 'url', 'HTTP-adress', 'text');
        details.append(control('Ta bort server', () => {
            if (!confirm('Ta bort servern ”' + id + '” från utkastet?')) return;
            delete ui.config.servers[id]; changed(); renderSettings();
        }));
    }
    section.append(control('Lägg till server', async () => {
        const id = await asks('Id för ny server');
        if (!id) return;
        ui.config.servers ??= {};
        insertId(ui.config.servers, id, { ssh_alias: id, url: '' }); changed(); renderSettings();
    }));
}
function insertId(map, id, value) {
    if (Object.hasOwn(map, id)) throw Error('Det id:t finns redan.');
    Object.defineProperty(map, id, { value, enumerable: true, writable: true, configurable: true });
}
function commandSettings(parent) {
    const section = group(parent, 'Kommandon');
    for (const [id, cmd] of Object.entries(ui.config.commands || {})) {
        const box = el('details'); box.append(el('summary', id)); section.append(box);
        setting(box, cmd, 'label', 'Etikett', 'text');
        setting(box, cmd, 'run', 'Program och argument · ett per rad', 'list');
        field(box, 'Arbetskatalog', 'text', cmd.cwd, v => { if (v) cmd.cwd = v; else delete cmd.cwd; changed(); });
        setting(box, cmd, 'timeout_s', 'Tidsgräns (s)');
        setting(box, cmd, 'detached', 'Starta fristående', 'check');
        setting(box, cmd, 'confirm', 'Minsta bekräftelse', 'select', [['none', 'Ingen'], ['hold', 'Håll'], ['hold2', 'Håll och tryck igen']]);
        box.append(control('Ta bort kommando', () => {
            if (!confirm('Ta bort kommandot ”' + id + '” från utkastet?')) return;
            delete ui.config.commands[id]; changed(); renderSettings();
        }));
    }
    section.append(control('Lägg till kommando', async () => {
        const id = await asks('Id för nytt kommando'); if (!id) return;
        ui.config.commands ??= {};
        insertId(ui.config.commands, id, { run: [], label: id, timeout_s: 30, detached: false, confirm: 'none' });
        changed(); renderSettings();
    }));
}
function renderSettings() {
    const parent = $('config-fields');
    parent.replaceChildren();
    const config = ui.config;
    const device = group(parent, 'Deck och knapptryck');
    for (const [key, label] of [
        ['brightness', 'Ljusstyrka (%)'], ['dim_brightness', 'Dämpad ljusstyrka (%)'], ['dim_after_s', 'Dämpa efter (s)'],
        ['hold_ms', 'Hålltid (ms)'], ['double_window_ms', 'Tid för andra tryck (ms)'], ['permission_timeout_s', 'Vänta på behörighet (s)']
    ]) setting(device, config, key, label);
    const access = group(parent, 'Anslutning och status');
    setting(access, config, 'port', 'Lokal port');
    access.append(el('p', 'När du byter port flyttas redigeraren dit. Installera Claude Code-hooks igen för att använda den nya porten.'));
    setting(access, config.ssh, 'executable', 'SSH-program', 'text');
    setting(access, config.ssh, 'connect_timeout_s', 'Anslutningstid SSH (s)');
    setting(access, config.ssh, 'timeout_s', 'Tidsgräns SSH (s)');
    for (const [key, label] of [['http', 'HTTP-intervall (s)'], ['ssh_metrics', 'SSH-intervall (s)'], ['cmd', 'Kommandointervall (s)']])
        setting(access, config.poll_s, key, label);
    setting(access, config.thresholds, 'warn', 'Varningsgräns (%)');
    setting(access, config.thresholds, 'error', 'Felgräns (%)');
    serverSettings(parent); commandSettings(parent); mcpSettings(parent);
    const mux = group(parent, 'psmux');
    setting(mux, config.psmux, 'enabled', 'Aktiverad', 'check');
    setting(mux, config, 'pane_env', 'Miljövariabel för panel-id', 'text');
    for (const [key, label] of [['send_text', 'Skicka text'], ['send_key', 'Skicka tangent'], ['focus', 'Välj panel']])
        setting(mux, config.psmux, key, label + ' · ett argument per rad', 'list');
    const rules = group(parent, 'Behörighetsfrågor');
    setting(rules, config, 'dangerous_always_patterns', 'Blockera Alltid för dessa mönster · ett per rad', 'list');
}
async function loadSecrets() {
    const result = await api('secrets');
    const box = $('secrets'); box.replaceChildren();
    for (const name of result.names) {
        const row = el('div', undefined, 'toolbar'); row.append(el('span', name));
        row.append(control('Ta bort', async () => {
            if (!confirm('Ta bort hemligheten ”' + name + '”?')) return;
            await api('secret_delete', { name }); await loadSecrets();
        })); box.append(row);
    }
    let name = '';
    const form = el('div', undefined, 'toolbar'); box.append(form);
    field(form, 'Namn', 'text', '', v => { name = v.trim(); });
    const value = field(form, 'Nytt värde', 'password', '', () => { });
    value.autocomplete = 'new-password';
    form.append(control('Spara hemlighet', async () => {
        if (!name || !value.value) throw Error('Ange namn och nytt värde.');
        const request = api('secret_set', { name, value: value.value });
        value.value = '';
        await request; await loadSecrets(); tell('Hemligheten sparades.');
    }));
}
function statusList(parent, title, items, row, empty) {
    const card = el('section', undefined, 'card'); card.append(el('h2', title));
    if (!items?.length) card.append(el('p', empty));
    else { const list = el('ul'); for (const item of items) { const li = el('li'); row(li, item); list.append(li); } card.append(list); }
    parent.append(card);
}
function renderStatus() {
    const parent = $('status-content');
    const selection = window.getSelection();
    if (selection && !selection.isCollapsed && selection.rangeCount
        && selection.getRangeAt(0).intersectsNode(parent)) return;
    parent.replaceChildren();
    const live = ui.live;
    const info = el('div', undefined, 'card');
    info.append(el('h2', 'Deck'), el('p', $('connection').textContent), el('p', 'Sida: ' + live.page),
        el('p', 'Ljusstyrka: ' + live.brightness + ' %' + (live.dimmed ? ' · dämpad' : '')));
    parent.append(info);
    statusList(parent, 'Sessioner', live.sessions, (li, s) => {
        const states = { idle: 'Vilar', working: 'Arbetar', awaiting_permission: 'Väntar på tillstånd', awaiting_input: 'Väntar på svar', done: 'Klar' };
        li.textContent = (s.name || s.id) + ' · ' + (states[s.state] || s.state) + (s.pane ? ' · ' + s.pane : '');
    }, 'Inga agentsessioner.');
    statusList(parent, 'Behörighetskö', live.queue, (li, q) => {
        li.append(el('span', q.tool + ' · ' + q.summary + ' '), control('Välj i kön', async () => {
            await api('select_request', { id: q.id }); tell('Frågan vald på decken.'); await refreshState();
        }));
    }, 'Inga väntande frågor.');
    statusList(parent, 'Pollningsfel', live.poll_errors || live.errors || [], (li, item) => {
        li.textContent = typeof item === 'string' ? item : JSON.stringify(item);
    }, 'Inga rapporterade fel.');
    const log = el('section', undefined, 'card wide'); log.append(el('h2', 'Åtgärdslogg'));
    statusList(parent, 'Senaste MCP-resultat', Object.entries(live.mcp_results || {}), (li, [id, result]) => {
        li.append(el('strong', id + (result.error ? ' · fel' : ' · klart')), el('pre', result.text));
    }, 'Inga MCP-anrop ännu.');
    const entries = (live.log || []).slice(-100).map(item => typeof item === 'string' ? item : JSON.stringify(item));
    log.append(el('pre', entries.length ? entries.join('\n') : 'Inga loggade åtgärder.')); parent.append(log);
}
function encodeBytes(bytes) {
    let binary = '';
    for (let offset = 0; offset < bytes.length; offset += 8192) binary += String.fromCharCode(...bytes.subarray(offset, offset + 8192));
    return btoa(binary);
}
function setupButton(id, operation, pending, success, question) {
    const button = $(id), status = $(id + '-status');
    listen(button, 'click', async () => {
        if (question && !confirm(question)) return;
        button.disabled = true;
        status.classList.remove('error');
        status.textContent = pending;
        try {
            const result = await api(operation, {});
            status.textContent = result.message || success;
        } catch (error) {
            status.classList.add('error');
            status.textContent = (operation === 'uninstall_hooks' ? 'Borttagningen misslyckades. ' : 'Installationen misslyckades. ') + error.message;
        } finally {
            button.disabled = false;
        }
    });
}
function initSettings() {
    listen($('copy-errors'), 'click', async () => {
        window.getSelection()?.removeAllRanges();
        renderStatus();
        const errors = ui.live.poll_errors || ui.live.errors || [];
        const text = errors.length
            ? errors.map(item => typeof item === 'string' ? item : JSON.stringify(item)).join('\n')
            : 'Inga rapporterade fel.';
        await navigator.clipboard.writeText(text);
        tell('Pollningsfelen har kopierats.');
    });
    listen($('upload'), 'click', async () => {
        const file = $('icon-file').files[0];
        if (!file) throw Error('Välj en PNG-fil först.');
        if (file.size > 1450000) throw Error('Ikonen är för stor för uppladdning. Välj en mindre PNG.');
        const data = encodeBytes(new Uint8Array(await file.arrayBuffer()));
        await api('icon', { name: file.name, data }); $('icon-file').value = '';
        tell('Ikonen ' + file.name + ' är tillgänglig som PNG-filnamn.');
    });
    setupButton('hooks', 'install_hooks', 'Installerar Claude Code-hooks…',
        'Claude Code-hooks är installerade. Starta Claude i en ny psmux-panel.',
        'Installera DeckStreams hooks i Claude Code? De använder deckstream.exe och hämtar autentisering från ditt Windows-konto. Befintliga inställningar säkerhetskopieras.');
    setupButton('unhook', 'uninstall_hooks', 'Tar bort Claude Code-hooks…',
        'DeckStreams hooks har tagits bort. Starta om Claude.',
        'Ta bort DeckStreams egna hooks från Claude Code?');
    setupButton('autostart', 'setup_autostart', 'Registrerar autostart…',
        'DeckStream startar vid din nästa Windows-inloggning med den här datakatalogen.');
    setupButton('brain-ssh', 'setup_brain_ssh', 'Öppnar SSH-inställningen…',
        'Fortsätt i Windows-fönstret. Anslutningen använder servern brain i dina sparade inställningar.');
}
