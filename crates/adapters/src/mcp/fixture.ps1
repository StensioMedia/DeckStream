$ErrorActionPreference = 'Stop'
if ($env:DECKSTREAM_MCP_TEST_MARKER) {
    [IO.File]::AppendAllText($env:DECKSTREAM_MCP_TEST_MARKER, "start:$PID`n")
}
while ($null -ne ($line = [Console]::ReadLine())) {
    $request = $line | ConvertFrom-Json
    if ($null -eq $request.id) { continue }
    $result = switch ($request.method) {
        'initialize' {
            @{
                protocolVersion = $request.params.protocolVersion
                capabilities = @{ tools = @{} }
                serverInfo = @{ name = 'deckstream-test'; version = '1' }
            }
        }
        'tools/list' {
            @{ tools = @(@{ name = 'echo'; inputSchema = @{ type = 'object' } }) }
        }
        'tools/call' {
            [IO.File]::AppendAllText($env:DECKSTREAM_MCP_TEST_MARKER, "call`n")
            if ($request.params.name -eq 'child') {
                $info = New-Object Diagnostics.ProcessStartInfo
                $info.FileName = 'powershell.exe'
                $info.Arguments = '-NoLogo -NoProfile -NonInteractive -Command "Start-Sleep -Seconds 60"'
                $info.UseShellExecute = $false
                $info.CreateNoWindow = $true
                $child = [Diagnostics.Process]::Start($info)
                [IO.File]::AppendAllText($env:DECKSTREAM_MCP_TEST_MARKER, "child:$($child.Id)`n")
            }
            if ($request.params.name -eq 'hang') { Start-Sleep -Seconds 60 }
            @{
                content = @(@{ type = 'text'; text = 'fixture' })
                structuredContent = @{ value = $env:DECKSTREAM_MCP_TEST_VALUE; pid = $PID }
            }
        }
        default { @{} }
    }
    $reply = @{ jsonrpc = '2.0'; id = $request.id; result = $result }
    [Console]::WriteLine(($reply | ConvertTo-Json -Compress -Depth 20))
}
