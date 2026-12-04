'use strict';
function mcpSettings(parent) {
    ui.config.mcp ??= { enabled: false, servers: {}, bindings: {} };
    const config = ui.config.mcp;
    const section = group(parent, 'MCP');
    setting(section, config, 'enabled', 'Låt MCP-klienter läsa och ändra DeckStream', 'check');
    section.append(el('p', 'Av som standard. Anslut lokala agenter med inställningen nedan. Knappkopplingar till externa MCP-servrar ställs in separat.'));
    section.append(control('Kopiera MCP-inställning för agent', async () => {
        if (ui.dirty) throw Error('Spara inställningarna först.');
        const info = await api('mcp_info', {});
        await navigator.clipboard.writeText(JSON.stringify(info.client_config, null, 2));
        tell('MCP-inställningen är kopierad. Lägg till den i agentens MCP-konfiguration.');
    }));
    for (const [id, server] of Object.entries(config.servers)) mcpServer(section, id, server);
    section.append(control('Lägg till MCP-server', async () => {
        const id = await asks('Id för MCP-server'); if (!id) return;
        insertId(config.servers, id, { transport: 'stdio', command: [], env_secrets: {}, timeout_s: 30 });
        changed(); renderSettings();
    }));
    for (const [id, binding] of Object.entries(config.bindings)) mcpBinding(section, id, binding);
    section.append(control('Lägg till MCP-koppling manuellt', async () => {
        const id = await asks('Id för MCP-koppling'); if (!id) return;
        insertId(config.bindings, id, { server: Object.keys(config.servers)[0] || '', tool: '', arguments: {}, confirm: 'hold' });
        changed(); renderSettings();
    }));
}
function mcpServer(parent, id, server) {
    const box = el('details'); box.append(el('summary', 'MCP-server: ' + id)); parent.append(box);
    field(box, 'Transport', 'select', server.transport, transport => {
        const next = transport === 'http' ? { transport, url: '', timeout_s: server.timeout_s } :
            { transport, command: [], env_secrets: {}, timeout_s: server.timeout_s };
        ui.mcpJsonDrafts.delete('server:' + id);
        ui.config.mcp.servers[id] = next; changed(); renderSettings();
    }, [['stdio', 'Lokalt program (stdio)'], ['http', 'Streamable HTTP']]);
    setting(box, server, 'timeout_s', 'MCP-tidsgräns (s)');
    if (server.transport === 'stdio') {
        setting(box, server, 'command', 'MCP-program och argument · ett per rad', 'list');
        field(box, 'MCP-arbetskatalog (valfri)', 'text', server.cwd, value => {
            if (value) server.cwd = value; else delete server.cwd; changed();
        });
        mcpJson(box, 'server:' + id, 'Miljövariabler → namn på hemligheter (JSON)', server.env_secrets || {}, value => { server.env_secrets = value; });
    } else {
        setting(box, server, 'url', 'MCP-adress', 'text');
        field(box, 'Bearer-hemlighetens namn (valfritt)', 'text', server.secret, value => {
            if (value) server.secret = value; else delete server.secret; changed();
        });
    }
    box.append(control('Hämta verktyg', async () => {
        if (ui.dirty) throw Error('Spara MCP-servern först.');
        const result = await api('mcp_tools', { server: id });
        const list = el('div'); box.append(list);
        for (const tool of result.tools || []) {
            list.append(control('Koppla ' + tool.name, async () => {
                const name = await asks('Id för knappens MCP-koppling'); if (!name) return;
                insertId(ui.config.mcp.bindings, name, { server: id, tool: tool.name, arguments: {}, confirm: 'hold' });
                changed(); renderSettings();
            }), el('p', tool.description || tool.name));
        }
        if (!result.tools?.length) list.append(el('p', 'Servern erbjuder inga verktyg.'));
        tell('MCP-verktygen har hämtats.');
    }));
    box.append(control('Ta bort MCP-server', () => {
        ui.mcpJsonDrafts.delete('server:' + id);
        delete ui.config.mcp.servers[id]; changed(); renderSettings();
    }));
}
function mcpBinding(parent, id, binding) {
    const box = el('details'); box.append(el('summary', 'MCP-koppling: ' + id)); parent.append(box);
    field(box, 'Kopplingens MCP-server', 'select', binding.server, value => { binding.server = value; changed(); },
        Object.keys(ui.config.mcp.servers));
    setting(box, binding, 'tool', 'MCP-verktygets namn', 'text');
    mcpJson(box, 'binding:' + id, 'Verktygsargument (JSON)', binding.arguments || {}, value => { binding.arguments = value; });
    setting(box, binding, 'confirm', 'MCP-kopplingens minsta bekräftelse', 'select',
        [['hold', 'Håll'], ['hold2', 'Håll och tryck igen'], ['none', 'Ingen (endast ett verktyg du litar på)']]);
    box.append(el('p', 'Serverns påstådda säkerhetsnivå ändrar aldrig bekräftelsen automatiskt. Resultatet visas under Status.'));
    box.append(control('Ta bort MCP-koppling', () => {
        ui.mcpJsonDrafts.delete('binding:' + id);
        delete ui.config.mcp.bindings[id]; changed(); renderSettings();
    }));
}
function mcpJson(parent, key, label, initial, apply) {
    const text = ui.mcpJsonDrafts.get(key) ?? JSON.stringify(initial, null, 2);
    const input = field(parent, label, 'area', text, text => {
        ui.mcpJsonDrafts.set(key, text);
        validateMcpJson(input, text, apply);
        changed();
    });
    input.dataset.mcpJson = '1';
    validateMcpJson(input, text, apply);
}
function validateMcpJson(input, text, apply) {
    try {
        const value = JSON.parse(text);
        if (!value || Array.isArray(value) || typeof value !== 'object') throw Error('Ange ett JSON-objekt.');
        input.setCustomValidity(''); apply(value);
    } catch { input.setCustomValidity('Ange ett giltigt JSON-objekt.'); }
}
