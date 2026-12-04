$ErrorActionPreference = 'Stop'
$system = [Environment]::SystemDirectory
$ssh = Join-Path $system 'OpenSSH/ssh.exe'
$add = Join-Path $system 'OpenSSH/ssh-add.exe'
$key = Join-Path ([Environment]::CurrentDirectory) 'ssh/brain/deck'
$code = 1

function Get-BrainSettings([string]$dataDir) {
    $config = Get-Content -LiteralPath (Join-Path $dataDir 'config.json') -Raw -Encoding UTF8 | ConvertFrom-Json
    $layout = Get-Content -LiteralPath (Join-Path $dataDir 'layout.json') -Raw -Encoding UTF8 | ConvertFrom-Json
    $alias = $config.servers.brain.ssh_alias
    if ($alias -isnot [string] -or $alias -notmatch '^[a-zA-Z0-9][a-zA-Z0-9._@:-]*$') {
        throw 'Ange ett SSH-alias utan blanksteg eller kommandotext för servern brain under Inställningar och spara först.'
    }
    $units = @(foreach ($page in $layout.pages) {
        foreach ($entry in $page.keys.PSObject.Properties) {
            $tile = $entry.Value.tile
            if ($tile.type -eq 'ssh_metrics' -and $tile.server -eq 'brain' -and $tile.show -eq 'service') {
                $tile.name
            }
        }
    }) | Sort-Object -Unique
    $units = @($units)
    if (@($units).Count -ne 1 -or $units[0] -isnot [string] -or $units[0] -notmatch '^[a-zA-Z0-9][a-zA-Z0-9@_.:-]*$') {
        throw 'Lägg till exakt ett övervakat tjänstenamn för servern brain i layoutens SSH-tjänsterutor och spara först.'
    }
    return @{ Target = $alias; Unit = @($units)[0] }
}

function Enable-UserAgent {
    $svc = Get-Service -Name ssh-agent -ErrorAction SilentlyContinue
    if (!$svc) { throw 'Windows saknar tjänsten OpenSSH Authentication Agent. Kontrollera att Windows OpenSSH-klient är installerad.' }
    if ($svc.Status -eq 'Running' -and $svc.StartType -eq 'Automatic') { return }
    Write-Host 'Windows ber om tillstånd att starta ssh-agent och sätta den till Automatisk.'
    # Endast dessa fasta sc.exe-anrop körs som administratör. Nyckel och datakatalog används i användarprocessen.
    $serviceCommand = @'
$sc = [IO.Path]::Combine([Environment]::SystemDirectory, 'sc.exe')
& $sc config ssh-agent start= auto
if ($LASTEXITCODE -ne 0) { exit 1 }
& $sc start ssh-agent
if ($LASTEXITCODE -in 0,1056) { exit 0 }
exit 1
'@
    $encoded = [Convert]::ToBase64String([Text.Encoding]::Unicode.GetBytes($serviceCommand))
    $ps = Join-Path $system 'WindowsPowerShell/v1.0/powershell.exe'
    $result = Start-Process -FilePath $ps -ArgumentList '-NoProfile','-NonInteractive','-EncodedCommand',$encoded -WorkingDirectory $system -Verb RunAs -WindowStyle Hidden -Wait -PassThru
    if ($result.ExitCode -ne 0) { throw 'Windows kunde inte ställa in ssh-agent. Kontrollera administratörsbehörigheten.' }
    $svc.WaitForStatus('Running', [TimeSpan]::FromSeconds(15))
}

function Test-BrainMetrics([bool]$onlyBrainKey) {
    $options = '-T -o BatchMode=yes -o StrictHostKeyChecking=yes -o UpdateHostKeys=no -o ConnectTimeout=5 -o ForwardAgent=no -o ClearAllForwardings=yes -o PermitLocalCommand=no'
    if ($onlyBrainKey) { $options += ' -o IdentitiesOnly=yes -i "' + $key + '.pub"' }
    $start = [Diagnostics.ProcessStartInfo]::new($ssh, "$options -- $target metrics")
    $start.UseShellExecute = $false
    $start.RedirectStandardOutput = $true
    $process = [Diagnostics.Process]::Start($start)
    try {
        $response = $process.StandardOutput.ReadToEndAsync()
        if (!$process.WaitForExit(10000)) {
            $process.Kill()
            throw 'Servern svarade inte med mätvärden inom tio sekunder.'
        }
        if ($process.ExitCode -ne 0) {
            throw 'SSH misslyckades. Vid värdnyckelfel: be serveradministratören köra ssh-keygen -lf /etc/ssh/ssh_host_ed25519_key.pub i serverkonsolen. Jämför fingeravtrycket via en betrodd kanal och registrera den verifierade publika värdnyckeln i Windows OpenSSH:s known_hosts innan du försöker igen.'
        }
        $metrics = $response.GetAwaiter().GetResult() | ConvertFrom-Json
    } finally { $process.Dispose() }
    $state = $metrics.services.$unit
    if ($state -isnot [string] -or !$state.Trim()) { throw "SSH-svaret saknar status för $unit." }
    return $state
}

try {
    $Host.UI.RawUI.WindowTitle = 'DeckStream – SSH-inställning'
    $settings = Get-BrainSettings ([Environment]::CurrentDirectory)
    $target = $settings.Target
    $unit = $settings.Unit
    Write-Host "Ställ in SSH för $target och övervaka $unit"
    $user = [Security.Principal.WindowsPrincipal]::new([Security.Principal.WindowsIdentity]::GetCurrent())
    if ($user.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)) {
        throw 'Starta om DeckStream som vanlig användare innan du ställer in SSH-nyckeln.'
    }
    foreach ($file in @($ssh, $add)) {
        if (!(Test-Path -LiteralPath $file -PathType Leaf)) { throw "Windows OpenSSH-klient saknas: $file" }
    }
    $brainDir = Split-Path -Parent $key
    foreach ($path in @((Split-Path -Parent $brainDir), $brainDir, $key, "$key.pub")) {
        $item = Get-Item -LiteralPath $path -Force -ErrorAction SilentlyContinue
        if (!$item -or ($path -in @($key, "$key.pub") -and $item.PSIsContainer)) {
            throw "Det dedikerade nyckelparet deck och deck.pub saknas eller är ofullständigt i $brainDir. Följ serverguiden i manualen."
        }
        if ($item.Attributes -band [IO.FileAttributes]::ReparsePoint) { throw "Oväntad länk i nyckelns sökväg: $path" }
    }
    Enable-UserAgent
    & $add -T "$key.pub"
    if ($LASTEXITCODE -ne 0) {
        Write-Host 'Ange nyckelns lösenfras om Windows ssh-add frågar.'
        & $add $key
        if ($LASTEXITCODE -ne 0) { throw 'ssh-add kunde inte läsa in SSH-nyckeln.' }
        & $add -T "$key.pub"
        if ($LASTEXITCODE -ne 0) { throw 'ssh-agent kunde inte verifiera det angivna nyckelparet.' }
    }
    $null = Test-BrainMetrics $true
    $state = Test-BrainMetrics $false
    Write-Host "Klart. Windows OpenSSH hämtade status utan inmatning från $target. $unit är $state."
    Write-Host 'Anslutningen använder servern brain och dess tjänsteruta i dina sparade inställningar.'
    $code = 0
} catch {
    Write-Host ("Installationen kunde inte slutföras. " + $_.Exception.Message) -ForegroundColor Red
}
$null = Read-Host 'Tryck Enter för att stänga'
exit $code
