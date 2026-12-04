// Körs mot en ny virtuell instans vars inloggningslänk lämnas av integrationstestet.
import assert from 'node:assert/strict';
import { createRequire } from 'node:module';
import { mkdir, readFile, writeFile } from 'node:fs/promises';
import { createServer } from 'node:net';
import { fileURLToPath } from 'node:url';
import { testMcpSettings } from './test-editor-mcp.mjs';

const url = new URL(process.env.DECKSTREAM_TEST_URL);
if (url.protocol !== 'http:' || url.hostname !== '127.0.0.1' || !url.searchParams.has('t')) {
    throw Error('Provet kräver integrationstestets lokala inloggningslänk.');
}
const tmp = fileURLToPath(new URL('../target/tmp', import.meta.url));
await mkdir(tmp, { recursive: true });
process.env.TMP = process.env.TEMP = process.env.TMPDIR = tmp;
process.env.CHROME_LOG_FILE = tmp + "/chrome-debug.log";
const require = createRequire(import.meta.url);
const { chromium } = require(process.env.PLAYWRIGHT_CORE_DIR || 'playwright-core');
const browser = await chromium.launch({ executablePath: process.env.DECKSTREAM_CHROMIUM, headless: true });
let page, original, testId;
async function api(op, data = {}) {
    const result = await page.evaluate(async ([op, data]) => {
        const res = await fetch('/api/' + op, {
            method: 'POST', headers: { 'Content-Type': 'application/json', 'X-DeckStream': '1' },
            body: JSON.stringify(data)
        });
        if (!res.ok) throw Error('API-fel ' + res.status);
        return res.json();
    }, [op, data]);
    return result;
}
async function save() {
    await page.locator('#save').click();
    await page.waitForFunction(() => document.querySelector('#save').disabled && !document.querySelector('main').inert);
    const status = await page.locator('#notice').textContent();
    assert.ok(!await page.locator('#notice').evaluate(n => n.classList.contains('error')), status);
}
async function prepare() {
    page = await browser.newPage();
    page.setDefaultTimeout(15000);
    page.on('dialog', d => d.accept());
    await page.goto(url.toString());
    original = await api('state');
    assert.equal(original.virtual, true, 'Integrationstestet kräver virtuell deck.');
    await page.waitForFunction(() => document.querySelector('#deck img')?.naturalWidth === 96);
    assert.equal(await page.locator('#deck .deck-key').count(), 32);
    await page.getByRole('button', { name: 'Ny sida', exact: true }).click();
    await page.locator('#prompt-value').fill('Webbläsarprov');
    await page.locator('#prompt button[value=ok]').click();
    await page.waitForFunction(() => document.querySelector('#page').selectedOptions[0]?.textContent === 'Webbläsarprov');
    testId = await page.locator('#page').inputValue();
    await page.getByLabel('Etikett', { exact: true }).fill('Öka ljuset');
    const action = page.getByRole('group', { name: 'Åtgärd', exact: true });
    await action.getByRole('combobox', { name: 'Typ', exact: true }).selectOption('brightness');
    await action.getByRole('spinbutton').fill('1');
    await save();
}
async function exercise() {
    const keys = page.locator('#deck .deck-key');
    await keys.nth(0).dragTo(keys.nth(1));
    await save();
    const state = await api('state');
    const moved = state.layout.pages.find(p => p.id === testId);
    assert.equal(moved.keys[1].label, 'Öka ljuset');
    assert.equal(moved.keys[0], undefined);
    await page.getByRole('button', { name: 'Visa på decken', exact: true }).click();
    await keys.nth(1).click();
    await page.locator('#test-press').click();
    await page.waitForFunction(async expected => {
        const r = await fetch('/api/state', { method: 'POST', headers: { 'X-DeckStream': '1' }, body: '{}' });
        return (await r.json()).brightness === expected;
    }, Math.min(100, state.brightness + 1));
    const after = await api('state');
    assert.equal(after.page, testId);
    assert.equal(after.brightness, Math.min(100, state.brightness + 1));
    await page.getByRole('button', { name: 'Status', exact: true }).click();
    assert.equal(await page.locator('#status-content').getByText('Åtgärdslogg').isVisible(), true);
    await page.locator('#status-content pre').filter({ hasText: 'brightness' }).waitFor();
}
async function testLinkedPageDeletion() {
    await page.getByRole('button', { name: 'Ny sida', exact: true }).click();
    await page.locator('#prompt-value').fill('Provmål');
    await page.locator('#prompt button[value=ok]').click();
    const pages = page.locator('#page');
    await page.waitForFunction(() => document.querySelector('#page').selectedOptions[0]?.textContent === 'Provmål');
    const target = await pages.inputValue();
    await pages.selectOption(testId);
    const key = page.locator('#deck .deck-key').nth(3);
    await key.click();
    const action = page.getByRole('group', { name: 'Åtgärd', exact: true });
    const type = action.getByRole('combobox', { name: 'Typ', exact: true });
    await type.selectOption('page');
    await action.getByLabel('Målsida').selectOption(target);
    await save();
    await pages.selectOption(target);
    await page.getByRole('button', { name: 'Ta bort sida', exact: true }).click();
    await page.getByText('Sidan används från Webbläsarprov. Flytta länken först.', { exact: true }).waitFor();
    assert.equal(await pages.inputValue(), target);
    const linked = (await api('state')).layout.pages;
    assert.ok(linked.some(p => p.id === target));
    assert.equal(linked.find(p => p.id === testId).keys[3].action.id, target);
    await pages.selectOption(testId);
    await key.click();
    await type.selectOption('back');
    await save();
    await pages.selectOption(target);
    await page.getByRole('button', { name: 'Ta bort sida', exact: true }).click();
    await save();
    assert.ok(!(await api('state')).layout.pages.some(p => p.id === target));
    await pages.selectOption(testId);
    console.log('Länkad sida skyddad och kunde tas bort efter att länken hade tagits bort.');
}
async function testSecretReplacement() {
    await page.getByRole('button', { name: 'Inställningar', exact: true }).click();
    const box = page.locator('#secrets');
    const field = box.getByLabel('Nytt värde', { exact: true });
    const name = 'webblasartest';
    const values = ['provvarde-ett', 'provvarde-tva'];
    for (const value of values) {
        await box.getByLabel('Namn', { exact: true }).fill(name);
        assert.equal(await field.getAttribute('type'), 'password');
        await field.fill(value);
        const refreshed = page.waitForResponse(r => r.url().endsWith('/api/secrets'));
        await box.getByRole('button', { name: 'Spara hemlighet' }).click();
        const response = await refreshed;
        assert.deepEqual(await response.json(), { names: [name] });
        await box.getByText(name, { exact: true }).waitFor();
        assert.equal(await field.inputValue(), '');
        const displayed = await box.innerText();
        assert.ok(values.every(v => !displayed.includes(v)));
    }
}
async function testPortChange() {
    const probe = createServer();
    await new Promise((resolve, reject) => probe.once('error', reject).listen(0, '127.0.0.1', resolve));
    const newPort = String(probe.address().port);
    await new Promise(resolve => probe.close(resolve));
    await page.getByRole('button', { name: 'Inställningar', exact: true }).click();
    await page.getByLabel('Lokal port', { exact: true }).fill(newPort);
    await Promise.all([
        page.waitForURL(location => location.port === newPort),
        page.locator('#save-config').click()
    ]);
    assert.equal((await api('state')).config.port, Number(newPort));
    await Promise.all([
        page.waitForURL(location => location.port === url.port),
        page.locator('#undo').click()
    ]);
    assert.equal((await api('state')).config.port, Number(url.port));
}
async function testLayoutRoundTrip() {
    const expected = (await api('state')).layout;
    const [download] = await Promise.all([
        page.waitForEvent('download'),
        page.getByRole('button', { name: 'Exportera layout', exact: true }).click()
    ]);
    assert.equal(download.suggestedFilename(), 'layout.json');
    const chunks = [];
    for await (const chunk of await download.createReadStream()) chunks.push(chunk);
    const exported = Buffer.concat(chunks);
    assert.deepEqual(JSON.parse(exported.toString('utf8')), expected);
    await page.getByRole('button', { name: 'Byt namn', exact: true }).click();
    await page.locator('#prompt-value').fill('Tillfälligt namn');
    await page.locator('#prompt button[value=ok]').click();
    await save();
    assert.equal((await api('state')).layout.pages.find(p => p.id === testId).name, 'Tillfälligt namn');
    await page.locator('#import-file').setInputFiles({
        name: 'layout.json', mimeType: 'application/json', buffer: exported
    });
    await page.getByText('Layout importerad till utkastet.', { exact: true }).waitFor();
    await save();
    assert.deepEqual((await api('state')).layout, expected);
    console.log('Exporterad layout återställd via import och verifierad efter sparning.');
}
async function testHoldAction() {
    await page.locator('#page').selectOption(testId);
    await page.locator('#deck .deck-key').nth(5).click();
    for (const [title, delta] of [['Åtgärd', '2'], ['Hållåtgärd', '-3']]) {
        const group = page.getByRole('group', { name: title, exact: true });
        await group.getByLabel('Typ', { exact: true }).selectOption('brightness');
        await group.getByRole('spinbutton').fill(delta);
    }
    await save();
    await page.locator('#show-page').click();
    const before = await api('state');
    const button = before.layout.pages.find(p => p.id === testId).keys[5];
    assert.equal(button.action.delta, 2);
    assert.equal(button.hold_action.delta, -3);
    const press = page.locator('#test-press');
    for (const [duration, expected] of [[0, before.brightness + 2], [before.config.hold_ms + 200, before.brightness - 1]]) {
        assert.ok(Number.isFinite(duration));
        await press.click({ delay: duration });
        await page.waitForFunction(async brightness => {
            const r = await fetch('/api/state', { method: 'POST', headers: { 'X-DeckStream': '1' }, body: '{}' });
            return (await r.json()).brightness === brightness;
        }, expected);
    }
    console.log('Separat hållåtgärd: korttryck gav +2 och långtryck -3 i virtuell ljusstyrka.');
}
async function testForbiddenHomeActions() {
    const before = await api('state');
    for (const variant of ['direkt', 'sekvens', 'håll']) {
        await page.locator('#page').selectOption(before.layout.home);
        await page.locator('#deck .deck-key').nth(0).click();
        await page.getByRole('button', { name: 'Töm knapp', exact: true }).click();
        let group = page.getByRole('group', { name: variant === 'håll' ? 'Hållåtgärd' : 'Åtgärd', exact: true });
        if (variant === 'sekvens') {
            await group.getByLabel('Typ', { exact: true }).selectOption('multi');
            await group.getByRole('button', { name: 'Lägg till steg' }).click();
            group = group.getByRole('group', { name: 'Steg 1' });
        }
        await group.getByLabel('Typ', { exact: true }).selectOption('text');
        await group.getByLabel('Text', { exact: true }).fill('/clear');
        assert.ok(await page.locator('#test-press').isDisabled());
        const reply = page.waitForResponse(r => r.url().endsWith('/api/save'));
        await page.locator('#save').click();
        assert.equal((await reply).ok(), false);
        await page.getByRole('status').filter({ hasText: 'får inte ligga på startsidan' }).waitFor();
        const after = await api('state');
        assert.equal(after.revision, before.revision);
        assert.deepEqual(after.layout, before.layout);
        await page.locator('#reload').click();
        await page.waitForFunction(() => document.querySelector('#save').disabled);
    }
    console.log('Tre otillåtna startknappar nekades vid sparning. Layout och revision förblev oförändrade.');
}
async function testExternalLayoutEdit() {
    const layoutFile = process.env.DECKSTREAM_TEST_LAYOUT;
    const layout = JSON.parse(await readFile(layoutFile, 'utf8'));
    const testPage = layout.pages.find(p => p.id === testId);
    assert.ok(original.virtual && testPage, 'Förväntade den isolerade testinstansens provsida');
    await page.getByRole('button', { name: 'Layout', exact: true }).click();
    await page.locator('#page').selectOption(testId);
    await page.locator('#deck .deck-key').nth(1).click();
    testPage.keys[1].label = 'Ändrad från fil';
    await writeFile(layoutFile, JSON.stringify(layout));
    await page.waitForFunction(() => document.querySelector('input[aria-label="Etikett"]')?.value === 'Ändrad från fil');
    const reloaded = await api('state');
    assert.equal(reloaded.layout.pages.find(p => p.id === testId).keys[1].label, 'Ändrad från fil');
    assert.ok(await page.locator('#save').isDisabled());
    console.log('Extern ändring av layout.json nådde både servern och den öppna redigeraren automatiskt.');
}
try {
    await prepare();
    await testLinkedPageDeletion();
    await testLayoutRoundTrip();
    await testHoldAction();
    await testForbiddenHomeActions();
    await page.locator('#page').selectOption(testId);
    await exercise();
    await testExternalLayoutEdit();
    await testSecretReplacement();
    await testMcpSettings({ page, api, testId, url });
    await testPortChange();
    console.log('Verklig Windows-app: PNG 96×96, redigering, dra och släpp, spara, navigering, testtryck, logg samt portbyte och ångra godkända.');
} finally {
    try {
        if (original?.virtual && testId) {
            const state = await api('state');
            await api('save', { revision: state.revision, layout: original.layout, config: original.config });
            await api('page', { id: original.page });
        }
    } finally { await browser.close(); }
}
