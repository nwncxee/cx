# Windows twin of sign-index.sh: writes a plugins folder's index.txt -- one "id version file sha512" line for each
# plugin's plugin.json and the files it names (a shader plugin's stage, a native plugin's library and every helper,
# ADR 0900) -- and signs it with Windows' own ssh-keygen under the cx-plugins namespace. Needs nothing beyond
# PowerShell 5.1 and the OpenSSH client Windows 10/11 ship. Run it after reviewing every file the index will vouch for.
#
# Usage (PowerShell):  .\sign-index.ps1 -Plugins "$HOME\Documents\Neverwinter Nights\plugins" -Key "$HOME\.ssh\cx-plugins-signing"
param(
    [string]$Plugins = (Join-Path $HOME 'Documents\Neverwinter Nights\plugins'),
    [Parameter(Mandatory = $true)][string]$Key
)
$ErrorActionPreference = 'Stop'
if (-not (Test-Path -LiteralPath $Plugins -PathType Container)) { throw "no plugins folder at $Plugins" }
if (-not (Test-Path -LiteralPath $Key -PathType Leaf)) { throw "no private key at $Key (the file without .pub)" }
if (-not (Get-Command ssh-keygen -ErrorAction SilentlyContinue)) { throw 'ssh-keygen not found: add Windows'' OpenSSH Client (Settings > Apps > Optional features)' }

$lines = New-Object System.Collections.Generic.List[string]
foreach ($dir in Get-ChildItem -LiteralPath $Plugins -Directory | Sort-Object Name) {
    $manifest = Join-Path $dir.FullName 'plugin.json'
    if (-not (Test-Path -LiteralPath $manifest)) { continue }
    $m = Get-Content -LiteralPath $manifest -Raw | ConvertFrom-Json
    $files = @('plugin.json')
    foreach ($k in 'stage', 'library') { if ($m.PSObject.Properties.Name -contains $k) { $files += $m.$k } }
    if ($m.PSObject.Properties.Name -contains 'helpers') { $files += $m.helpers }
    foreach ($f in $files) {
        $path = Join-Path $dir.FullName $f
        if (-not (Test-Path -LiteralPath $path -PathType Leaf)) { throw "$($m.id): $f is missing from $($dir.FullName)" }
        $hash = (Get-FileHash -LiteralPath $path -Algorithm SHA512).Hash.ToLowerInvariant()
        $lines.Add("$($m.id) $($m.version) $f $hash")
    }
    Write-Host "  $($m.id) $($m.version): $($files.Count) file(s)"
}
if ($lines.Count -eq 0) { throw "no plugin folders with a plugin.json under $Plugins" }

$index = Join-Path $Plugins 'index.txt'
# an index left by an earlier run may be read-only or hidden, which WriteAllText refuses to overwrite
Remove-Item -LiteralPath $index, "$index.sig" -Force -ErrorAction SilentlyContinue
try { [System.IO.File]::WriteAllText($index, '', (New-Object System.Text.UTF8Encoding($false))) }
catch { throw "cannot write $index -- if Windows Security's Controlled folder access is on, allow powershell.exe through it (Protection history shows the block): $($_.Exception.Message)" }
# LF endings and no BOM: CX hashes and verifies these exact bytes
[System.IO.File]::WriteAllText($index, ($lines -join "`n") + "`n", (New-Object System.Text.UTF8Encoding($false)))
& ssh-keygen -Y sign -f $Key -n cx-plugins $index
if ($LASTEXITCODE -ne 0 -or -not (Test-Path -LiteralPath "$index.sig")) { throw 'ssh-keygen did not sign the index (wrong passphrase or key?)' }
Write-Host ">> $($lines.Count) file(s) vouched for; $index and index.txt.sig written" -ForegroundColor Green
