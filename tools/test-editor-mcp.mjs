import assert from 'node:assert/strict';

const serverId = 'mcp-webblasarprov', bindingId = 'mcp-provkoppling';

async function prompt(page, button, answer) {
    await page.getByRole('button', { name: button, exact: true }).click();
    await page.locator('#prompt-value').fill(answer);
    await page.locator('#prompt button[value=ok]').click();
}
async function expand(page, title) {
    const box = page.locator('details').filter({ has: page.getByText(title, { exact: true }) });
    if (!await box.evaluate(node => node.open)) await box.locator('summary').click();
    return box;
}
async function saveSettings(page) {
    await page.locator('#save-config').click();
    await page.waitForFunction(() => document.querySelector('#save-config').disabled && !document.querySelector('main').inert);
    assert.ok(!await page.locator('#notice').evaluate(n => n.classList.contains('error')), await page.locator('#notice').textContent());
}
async function definitions(page, api) {
    await page.getByRole('button', { name: 'Inställningar', exact: true }).click();
    assert.equal(await page.getByLabel('Låt MCP-klienter läsa och ändra DeckStream').isChecked(), false);
    await prompt(page, 'Lägg till MCP-server', serverId);
    let server = await expand(page, 'MCP-server: ' + serverId);
    await server.getByLabel('MCP-program och argument · ett per rad').fill('deckstream-mcp-test-must-never-run.exe\n--fixture');
    await server.getByLabel('Miljövariabler → namn på hemligheter (JSON)').fill('{"TEST_TOKEN":"webblasartest"}');
    await prompt(page, 'Lägg till MCP-koppling manuellt', bindingId);
    const binding = await expand(page, 'MCP-koppling: ' + bindingId);
    assert.equal(await binding.getByLabel('MCP-kopplingens minsta bekräftelse').inputValue(), 'hold');
    assert.equal(await binding.getByLabel('Kopplingens MCP-server').inputValue(), serverId);
    await binding.getByLabel('MCP-verktygets namn').fill('echo');
    await binding.getByLabel('Verktygsargument (JSON)').fill('{"message":"hej","nested":{"enabled":true},"count":2}');
    await page.getByLabel('Låt MCP-klienter läsa och ändra DeckStream').check();
    await saveSettings(page);
    let config = (await api('state')).config.mcp;
    assert.equal(config.enabled, true);
    assert.deepEqual(config.servers[serverId].command, ['deckstream-mcp-test-must-never-run.exe', '--fixture']);
    assert.deepEqual(config.servers[serverId].env_secrets, { TEST_TOKEN: 'webblasartest' });
    assert.deepEqual(config.bindings[bindingId], {
        server: serverId, tool: 'echo', arguments: { message: 'hej', nested: { enabled: true }, count: 2 }, confirm: 'hold'
    });
    server = await expand(page, 'MCP-server: ' + serverId);
    await server.getByLabel('Transport', { exact: true }).selectOption('http');
    server = await expand(page, 'MCP-server: ' + serverId);
    await server.getByLabel('MCP-adress', { exact: true }).fill('http://127.0.0.1:9/mcp');
    await server.getByLabel('Bearer-hemlighetens namn (valfritt)').fill('webblasartest');
    await saveSettings(page);
    config = (await api('state')).config.mcp;
    assert.deepEqual(config.servers[serverId], { transport: 'http', url: 'http://127.0.0.1:9/mcp', secret: 'webblasartest', timeout_s: 30 });
}
async function invalidJson(page, api) {
    const before = await api('state');
    let binding = await expand(page, 'MCP-koppling: ' + bindingId);
    await binding.getByLabel('Verktygsargument (JSON)').fill('{"unfinished":');
    let saves = 0;
    const observe = request => { if (request.url().endsWith('/api/save')) saves++; };
    page.on('request', observe);
    try {
        await page.locator('#save-config').click();
        await page.getByText('Rätta JSON-fältet i MCP-inställningarna före sparning.', { exact: true }).waitFor();
        assert.equal(saves, 0);
        assert.equal((await api('state')).revision, before.revision);
        await page.getByRole('button', { name: 'Layout', exact: true }).click();
        await page.getByRole('button', { name: 'Inställningar', exact: true }).click();
        binding = await expand(page, 'MCP-koppling: ' + bindingId);
        assert.equal(await binding.getByLabel('Verktygsargument (JSON)').inputValue(), '{"unfinished":', 'Ogiltig JSON får inte tappas vid flikbyte.');
        await page.locator('#save-config').click();
        assert.equal(saves, 0, 'Ogiltig JSON ska fortfarande spärra sparning efter omritning.');
        await binding.getByLabel('Verktygsargument (JSON)').fill('{"corrected":true}');
        await saveSettings(page);
        assert.equal((await api('state')).config.mcp.bindings[bindingId].arguments.corrected, true);
    } finally { page.off('request', observe); }
}
async function copyAndToolError(page, api, url) {
    await page.context().grantPermissions(['clipboard-read', 'clipboard-write']);
    await page.getByRole('button', { name: 'Kopiera MCP-inställning för agent', exact: true }).click();
    await page.getByText('MCP-inställningen är kopierad. Lägg till den i agentens MCP-konfiguration.', { exact: true }).waitFor();
    const text = await page.evaluate(() => navigator.clipboard.readText());
    assert.deepEqual(JSON.parse(text), (await api('mcp_info')).client_config);
    assert.ok(!text.includes(url.searchParams.get('t')));
    assert.ok(!/Bearer |DECKSTREAM_TOKEN|mcp-token|hook-token|provvarde-ett|provvarde-tva/.test(text));
    const server = await expand(page, 'MCP-server: ' + serverId);
    const response = page.waitForResponse(r => r.url().endsWith('/api/mcp_tools'));
    await server.getByRole('button', { name: 'Hämta verktyg', exact: true }).click();
    const result = await response;
    assert.equal(result.status(), 400);
    assert.match((await result.json()).error, /virtuellt provläge/);
    await page.getByRole('status').filter({ hasText: 'virtuellt provläge' }).waitFor();
}
async function buttonAction(page, api, testId) {
    await page.getByRole('button', { name: 'Layout', exact: true }).click();
    await page.locator('#page').selectOption(testId);
    await page.locator('#deck .deck-key').nth(6).click();
    await page.locator('#fields').getByLabel('Etikett', { exact: true }).fill('MCP-prov');
    const action = page.getByRole('group', { name: 'Åtgärd', exact: true });
    await action.getByLabel('Typ', { exact: true }).selectOption('mcp');
    await action.getByLabel('MCP-koppling', { exact: true }).selectOption(bindingId);
    await page.locator('#save').click();
    await page.waitForFunction(() => document.querySelector('#save').disabled && !document.querySelector('main').inert);
    const state = await api('state');
    assert.deepEqual(state.layout.pages.find(p => p.id === testId).keys[6].action, { type: 'mcp', id: bindingId });
    assert.equal(state.config.mcp.bindings[bindingId].confirm, 'hold');
}
export async function testMcpSettings({ page, api, testId, url }) {
    await definitions(page, api);
    await invalidJson(page, api);
    await copyAndToolError(page, api, url);
    await buttonAction(page, api, testId);
    console.log('MCP-redigerare: stdio/HTTP, argument, hållkrav, JSON-spärr, tokenfri agentkonfiguration och virtuell anslutningsspärr verifierade.');
}
export async function testMcpDiscovery(page) {
    await saveSettings(page);
    await prompt(page, 'Lägg till MCP-server', serverId);
    let server = await expand(page, 'MCP-server: ' + serverId);
    await server.getByLabel('MCP-program och argument · ett per rad').fill('never-execute-this-test.exe');
    await saveSettings(page);
    server = await expand(page, 'MCP-server: ' + serverId);
    await server.getByRole('button', { name: 'Hämta verktyg', exact: true }).click();
    await server.getByRole('button', { name: 'Koppla echo', exact: true }).click();
    await page.locator('#prompt-value').fill(bindingId);
    await page.locator('#prompt button[value=ok]').click();
    const binding = await expand(page, 'MCP-koppling: ' + bindingId);
    assert.equal(await binding.getByLabel('MCP-kopplingens minsta bekräftelse').inputValue(), 'hold');
    assert.equal(await binding.getByLabel('MCP-verktygets namn').inputValue(), 'echo');
    assert.equal(await binding.getByLabel('Kopplingens MCP-server').inputValue(), serverId);
    await saveSettings(page);
    console.log('MCP-verktygslista skapade en knappkoppling med hållkrav.');
}
