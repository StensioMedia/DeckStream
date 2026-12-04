// Webbläsarprov med lokal testserver och isolerad Chromium-profil.
import assert from 'node:assert/strict';
import { createServer } from 'node:http';
import { mkdir, readFile } from 'node:fs/promises';
import path from 'node:path';
import { createRequire } from 'node:module';
import { fileURLToPath } from 'node:url';
import { testMcpDiscovery } from './test-editor-mcp.mjs';

const root = fileURLToPath(new URL('../', import.meta.url));
const require = createRequire(import.meta.url);
const { chromium } = require(process.env.PLAYWRIGHT_CORE_DIR || 'playwright-core');
const tmp = path.join(root, 'target', 'tmp');
await mkdir(tmp, { recursive: true });
process.env.TMP = process.env.TEMP = process.env.TMPDIR = tmp;
process.env.CHROME_LOG_FILE = tmp + "/chrome-debug.log";
const html = await readFile(path.join(root, 'web/index.html'));
const js = (await Promise.all(['editor', 'button-editor', 'settings', 'mcp-settings'].map(name =>
    readFile(path.join(root, 'web', name + '.js'), 'utf8')))).join('\n');
const css = await readFile(path.join(root, 'web/editor.css'));
const layout = {
    home: 'hem', pages: [{ id: 'hem', name: 'Hem', keys: { '0': { label: 'Start', action: { type: 'page', id: 'mer' } } } },
    { id: 'mer', name: 'Mer', keys: { '0': { label: 'Tillbaka', action: { type: 'back' } } } }]
};
const config = {
    brightness: 70, dim_brightness: 15, dim_after_s: 600, hold_ms: 1500, double_window_ms: 3000,
    permission_timeout_s: 110, port: 47600, psmux: { enabled: true }, ssh: {}, commands: {}, servers: {}, thresholds: {}, poll_s: {}
};
const state = { layout, config, revision: 1, page: 'hem', virtual: true, connected: false, sessions: [], queue: [], log: [] };
const png = 'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+j4hEAAAAASUVORK5CYII=';
const pressed = [];
let snapshot, rejectSave = false, requests = 0;
let nextPreview;
function endpoint(op, data) {
    switch (op) {
        case 'state': return state;
        case 'preview': return { keys: [png, ...Array(31).fill(null)], page: data.page };
        case 'save':
            if (rejectSave) throw Error('Konflikt vid sparning');
            assert.equal(data.revision, state.revision);
            snapshot = structuredClone(state.layout);
            state.layout = data.layout; state.config = data.config; state.revision++; return {};
        case 'undo': state.layout = snapshot; state.revision++; return {};
        case 'page': state.page = data.id; return {};
        case 'press': pressed.push(data.edge); return {};
        case 'secrets': return { names: [] };
        case 'mcp_tools': return { tools: [{ name: 'echo', description: 'Ofarligt mockverktyg', inputSchema: { type: 'object' } }] };
        case 'mcp_info': return { enabled: false, client_config: { mcpServers: { deckstream: { command: 'deckstream.exe', args: ['--mcp'] } } } };
        default: throw Error('Oväntat testanrop ' + op);
    }
}
const server = createServer(async (req, res) => {
    if (req.url.startsWith('/api/')) {
        try {
            assert.equal(req.headers['x-deckstream'], '1'); assert.equal(req.method, 'POST'); requests++;
            const chunks = []; for await (const chunk of req) chunks.push(chunk);
            if (req.url === '/api/preview' && nextPreview) {
                const handler = nextPreview;
                nextPreview = undefined;
                handler(res);
                return;
            }
            const result = endpoint(req.url.slice(5), JSON.parse(Buffer.concat(chunks)));
            res.writeHead(200, { 'Content-Type': 'application/json' }).end(JSON.stringify(result));
        } catch (error) { res.writeHead(400, { 'Content-Type': 'application/json' }).end(JSON.stringify({ error: error.message })); }
        return;
    }
    const assets = { '/ui': ['text/html', html], '/ui/editor.js': ['text/javascript', js], '/ui/editor.css': ['text/css', css] };
    const asset = assets[req.url];
    if (!asset) { res.writeHead(404).end(); return; }
    res.writeHead(200, { 'Content-Type': asset[0] + '; charset=utf-8' }).end(asset[1]);
});
await new Promise(resolve => server.listen(0, '127.0.0.1', resolve));
async function testDialogAndPreview(page) {
    await page.locator('#add-page').click();
    await page.locator('#prompt-value').fill('Ny sida');
    await page.locator('#prompt-value').press('Enter');
    await page.waitForFunction(() => document.querySelector('#page').selectedOptions[0]?.textContent === 'Ny sida');
    await page.locator('#rename-page').click();
    await page.locator('#prompt-value').fill('Avbrutet namn');
    await page.locator('#prompt-value').press('Escape');
    await page.locator('#prompt').waitFor({ state: 'hidden' });
    assert.equal(await page.locator('#page option:checked').textContent(), 'Ny sida');
    await page.locator('#page').selectOption('hem');
    await page.locator('.deck-key img').first().waitFor();
    const oldRequest = new Promise(resolve => { nextPreview = resolve; });
    await page.locator('#page').selectOption('mer');
    const delayed = await oldRequest;
    assert.equal(await page.locator('.deck-key img').count(), 0);
    assert.equal(await page.locator('.deck-key').first().textContent(), 'Tillbaka');
    const failure = 'Provfel i förhandsvisningen';
    const fail = res => res.writeHead(400, { 'Content-Type': 'application/json' }).end(JSON.stringify({ error: failure }));
    nextPreview = fail;
    await page.locator('#page').selectOption('hem');
    await page.getByText(failure, { exact: true }).waitFor();
    assert.equal(await page.locator('.deck-key').first().textContent(), 'Start');
    await page.locator('#page').selectOption('mer');
    await page.locator('.deck-key img').first().waitFor();
    fail(delayed);
    await page.waitForLoadState('networkidle');
    assert.equal(await page.locator('#notice').textContent(), '');
    await page.locator('#page').selectOption('hem');
}
async function dragToOtherPage(page, from, pageName, to) {
    const source = page.locator('.deck-key').nth(from);
    const destination = page.locator('.deck-key').nth(to);
    const tab = page.locator('#drop-pages').getByRole('button', { name: pageName, exact: true });
    const points = await Promise.all([source, tab, destination].map(async node => {
        const box = await node.boundingBox();
        return [box.x + box.width / 2, box.y + box.height / 2];
    }));
    await page.mouse.move(...points[0]); await page.mouse.down();
    await page.mouse.move(...points[1], { steps: 15 }); await page.mouse.move(...points[1]);
    await page.waitForFunction(name => document.querySelector('#page').selectedOptions[0].textContent === name, pageName);
    await page.mouse.move(...points[2], { steps: 15 }); await page.mouse.move(...points[2]);
    await page.mouse.up();
}
async function testIconFilename(page) {
    const icon = page.getByLabel('PNG-filnamn', { exact: true });
    const previews = [];
    const observe = req => {
        if (req.url().endsWith('/api/preview')) previews.push(req.postDataJSON());
    };
    page.on('request', observe);
    try {
        await icon.fill('prov-');
        await page.waitForTimeout(250);
        assert.ok(previews.every(data =>
            !data.layout?.pages.some(p => Object.values(p.keys).some(b => b.icon === 'prov-'))));
        const committed = page.waitForRequest(req => req.url().endsWith('/api/preview')
            && req.postDataJSON().layout?.pages.some(p =>
                Object.values(p.keys).some(b => b.icon === 'prov-stjarna.png')));
        await icon.fill('prov-stjarna.png');
        await icon.press('Tab');
        await committed;
        await icon.fill('');
        await icon.press('Tab');
    } finally { page.off('request', observe); }
}
async function testHookFeedback(page) {
    const install = page.locator('#hooks');
    const status = page.locator('#hooks-status');
    let received;
    const pending = new Promise(resolve => { received = resolve; });
    await page.route('**/api/install_hooks', route => received(route), { times: 1 });
    await install.click();
    const route = await pending;
    assert.deepEqual(route.request().postDataJSON(), {});
    assert.equal(await install.isDisabled(), true);
    assert.match(await status.textContent(), /Installerar/);
    await route.fulfill({ json: {} });
    await status.getByText(/är installerade/).waitFor();
    assert.ok(await status.evaluate(node => {
        const rect = node.getBoundingClientRect();
        return rect.top >= 0 && rect.bottom <= innerHeight;
    }));
    await page.route('**/api/install_hooks', route =>
        route.fulfill({ status: 400, json: { error: 'Kunde inte spara settings.json' } }), { times: 1 });
    await install.click();
    await status.getByText(/Installationen misslyckades.*settings.json/).waitFor();
    assert.equal(await install.isEnabled(), true);
}
async function testComputerSetup(page) {
    for (const [operation, button, status, outcome] of [
        ['setup_autostart', 'Aktivera autostart', '#autostart-status', 'Registrerad på detta testkonto'],
        ['setup_brain_ssh', 'Anslut Brain via SSH', '#brain-ssh-status', 'Test av äldre SSH-alias']
    ]) {
        await page.route('**/api/' + operation, route => {
            assert.deepEqual(route.request().postDataJSON(), {});
            return route.fulfill({ json: { message: outcome } });
        }, { times: 1 });
        await page.getByRole('button', { name: button, exact: true }).click();
        await page.locator(status).getByText(outcome, { exact: false }).waitFor();
    }
    await page.route('**/api/setup_brain_ssh', route =>
        route.fulfill({ status: 400, json: { error: 'Windows-fönstret kunde inte öppnas' } }), { times: 1 });
    await page.getByRole('button', { name: 'Anslut Brain via SSH' }).click();
    await page.locator('#brain-ssh-status.error').getByText(/kunde inte öppnas/).waitFor();
}
async function testMcpResultCards(page) {
    const text = '<img src=x onerror=alert(1)> Verktyget misslyckades';
    state.mcp_results = { echo: { error: true, text } };
    await page.getByRole('button', { name: 'Status', exact: true }).click();
    await page.evaluate(() => refreshState());
    const card = page.locator('#status-content section').filter({ has: page.getByRole('heading', { name: 'Senaste MCP-resultat', exact: true }) });
    await card.getByText('echo · fel', { exact: true }).waitFor();
    assert.equal(await card.locator('pre').textContent(), text);
    assert.equal(await card.locator('img').count(), 0);
    state.mcp_results.echo = { error: false, text: 'Slutfört' };
    await page.evaluate(() => refreshState());
    await card.getByText('echo · klart', { exact: true }).waitFor();
    assert.equal(await card.locator('pre').textContent(), 'Slutfört');
}
let browser;
try {
    browser = await chromium.launch({ executablePath: process.env.DECKSTREAM_CHROMIUM || undefined, headless: true });
    const page = await browser.newPage();
    page.setDefaultTimeout(5000);
    const errors = []; page.on('pageerror', err => errors.push(err.message));
    page.on('dialog', dialog => dialog.accept());
    await page.goto('http://127.0.0.1:' + server.address().port + '/ui');
    assert.equal(await page.locator('.deck-key').count(), 32);
    await testDialogAndPreview(page);
    await testIconFilename(page);
    await dragToOtherPage(page, 0, 'Mer', 3);
    assert.equal(await page.getByLabel('Etikett', { exact: true }).inputValue(), 'Start');
    await dragToOtherPage(page, 3, 'Hem', 0);
    assert.equal(await page.getByLabel('Etikett', { exact: true }).inputValue(), 'Start');
    await page.getByLabel('Etikett', { exact: true }).fill('Ändrad knapp');
    assert.equal(await page.locator('#test-press').isDisabled(), true);
    await page.locator('#save').click();
    await page.waitForFunction(() => document.getElementById('notice').textContent.includes('sparades'));
    assert.equal(state.layout.pages[0].keys[0].label, 'Ändrad knapp');
    await page.locator('#test-press').click();
    await page.waitForTimeout(100);
    assert.deepEqual(pressed, ['down', 'up']);
    await page.getByLabel('Målsida', { exact: true }).last().selectOption('mer');
    await page.getByLabel('Målknapp (1–32)').fill('2');
    await page.getByRole('button', { name: 'Byt plats', exact: true }).click();
    await page.locator('#save').click();
    await page.waitForFunction(() => document.querySelector('#save').disabled);
    await page.getByRole('button', { name: 'Ångra senaste' }).click();
    await page.waitForFunction(() => document.getElementById('notice').textContent.includes('ångrades'));
    assert.equal(state.layout.pages[0].keys[0].label, 'Ändrad knapp');
    await page.locator('#page').selectOption('hem');
    await page.locator('.deck-key').first().click();
    await page.getByLabel('Etikett', { exact: true }).fill('Behåll mitt utkast');
    rejectSave = true; await page.locator('#save').click();
    await page.waitForFunction(() => document.getElementById('notice').textContent.includes('Konflikt'));
    assert.equal(await page.getByLabel('Etikett', { exact: true }).inputValue(), 'Behåll mitt utkast');
    assert.equal(await page.locator('#save').isEnabled(), true);
    await page.getByRole('button', { name: 'Inställningar', exact: true }).click();
    assert.equal(await page.getByLabel('Ljusstyrka (%)', { exact: true }).inputValue(), '70');
    await testHookFeedback(page);
    await testComputerSetup(page);
    await page.getByRole('button', { name: 'Status', exact: true }).click();
    assert.equal(await page.getByText('Inga agentsessioner.').count(), 1);
    state.poll_errors = [{ message: 'Tidsgränsen passerades', tile: { server: 'brain' } }];
    await page.evaluate(() => refreshState());
    const selectedStatus = await page.evaluate(() => {
        const range = document.createRange();
        range.selectNodeContents(document.getElementById('status-content'));
        window.getSelection().removeAllRanges();
        window.getSelection().addRange(range);
        return window.getSelection().toString();
    });
    await page.evaluate(() => refreshState());
    assert.equal(await page.evaluate(() => window.getSelection().toString()), selectedStatus);
    await page.locator('#refresh').click();
    assert.equal(await page.evaluate(() => window.getSelection().isCollapsed), true);
    await page.context().grantPermissions(['clipboard-read', 'clipboard-write']);
    await page.locator('#copy-errors').click();
    await page.waitForFunction(() => document.getElementById('notice').textContent.includes('kopierats'));
    assert.equal(await page.evaluate(() => navigator.clipboard.readText()), JSON.stringify(state.poll_errors[0]));
    rejectSave = false;
    await page.getByRole('button', { name: 'Inställningar', exact: true }).click();
    await testMcpDiscovery(page);
    await testMcpResultCards(page);
    assert.deepEqual(errors, []); assert.ok(requests > 8);
    console.log('Redigerare: 32 knappar, redigering, testtryck, sidbyte, flytt, spara, ångra, konflikt och status verifierade.');
} finally {
    await browser?.close(); server.close(); server.closeAllConnections();
}
