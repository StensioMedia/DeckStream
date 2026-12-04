$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot -Parent
$source = Get-ChildItem "$root/crates","$root/tools","$root/web","$root/server-scripts" -Recurse -File -Include *.rs,*.ps1,*.mjs,*.js,*.css,*.html,*.py,*.sh,deck-run |
    Where-Object FullName -NotMatch '[\\/]target[\\/]'
foreach ($file in $source) {
    $lines = @(Get-Content -LiteralPath $file.FullName)
    if ($lines.Count -gt 400) { throw "$($file.FullName) har fler än 400 rader." }
    if ($file.Extension -in '.css','.html') { continue }
    if ($file.Extension -eq '.py') {
        # Pythonblock avslutas vid lägre eller samma indrag. Tomrader efter ett block ingår inte.
        for ($i = 0; $i -lt $lines.Count; $i++) {
            if ($lines[$i] -notmatch '^(\s*)(?:async\s+)?def\s+\w+\(') { continue }
            $indent = $Matches[1].Length
            $last = $i
            for ($j = $i + 1; $j -lt $lines.Count; $j++) {
                if ([string]::IsNullOrWhiteSpace($lines[$j])) { continue }
                if ($lines[$j] -match '^\s*#') { continue }
                if ($lines[$j] -match '^(\s*)\S' -and $Matches[1].Length -le $indent) { break }
                $last = $j
            }
            if ($last - $i + 1 -gt 60) { throw "$($file.FullName) rad $($i+1): fler än 60 rader." }
        }
        continue
    }
    if ($file.Extension -eq '.ps1') {
        $tokens = $null
        $errors = $null
        $ast = [Management.Automation.Language.Parser]::ParseFile($file.FullName,[ref]$tokens,[ref]$errors)
        if ($errors.Count) { throw $errors[0] }
        $functions = $ast.FindAll({
            param($node)
            $node -is [Management.Automation.Language.FunctionDefinitionAst]
        }, $true)
        foreach ($function in $functions) {
            $span = $function.Extent
            if ($span.EndLineNumber - $span.StartLineNumber + 1 -gt 60) {
                throw "$($file.FullName) rad $($span.StartLineNumber): fler än 60 rader."
            }
        }
        continue
    }
    # Rustfmt och JS-källorna placerar avslutande klammer i öppningsradens kolumn.
    $start = -1
    for ($i = 0; $i -lt $lines.Count; $i++) {
        $line = $lines[$i]
        if ($start -lt 0 -and $file.Extension -in '.mjs','.js' -and
            $line -match '^(\s*)(?:(?:async\s+)?function\s+\w+\(|.*?=>\s*\{\s*$)') {
            $indent = $Matches[1]
            $start = $i
        }
        if ($start -lt 0 -and ($file.Extension -eq '.sh' -or $file.Name -eq 'deck-run') -and
            $line -match '^(\s*)(?:function\s+)?[\w-]+\s*\(\s*\)\s*\{') {
            $indent = $Matches[1]
            $start = $i
        }
        if ($start -lt 0 -and $line -match '^(\s*)(?:pub(?:\([^)]*\))?\s+)?(?:(?:async|unsafe|const|extern(?:\s+"[^"]*")?)\s+)*fn\s+\w+') {
            $indent = $Matches[1]
            $start = $i
        }
        if ($start -lt 0) { continue }
        if ($i - $start + 1 -gt 60) { throw "$($file.FullName) rad $($start+1): fler än 60 rader." }
        if ($line -match "^$indent\}" -or ($i -eq $start -and $line -match '\}\s*$') -or
            ($line -match ';\s*$' -and ($lines[$start..$i] -join ' ') -notmatch '\{')) {
            $start = -1
        }
    }
}
Write-Host 'Storlekskontroll godkänd.'
