<#
.SYNOPSIS
    Read-only before/after integrity check for the ROM folders ROMnomicon imports from.

.DESCRIPTION
    Snapshot  Hashes every file under -Source (SHA-256) and writes a manifest to
              testing\UI\results. The manifest is written to a .partial file and
              renamed only when complete.
    Verify    Rehashes -Source and compares it with the newest snapshot (or -Manifest).
              Reports changed, missing, and new files and writes a report beside it.

    Source files are only opened for reading. Results stay out of Git because they
    list your ROM filenames.

.EXAMPLE
    powershell -NoProfile -ExecutionPolicy Bypass -File .\Test-SourceIntegrity.ps1 -Action Snapshot
#>
[CmdletBinding()]
param(
    [Parameter(Mandatory)][ValidateSet('Snapshot', 'Verify')][string]$Action,
    [string]$Source = 'D:\RetroGames\ROMS',
    [string]$Manifest
)

$ErrorActionPreference = 'Stop'
$Source = [IO.Path]::GetFullPath($Source).TrimEnd('\')
$Results = Join-Path $PSScriptRoot 'results'
New-Item -ItemType Directory -Force $Results | Out-Null
$stamp = Get-Date -Format 'yyyyMMdd_HHmmss'

function Get-Inventory {
    $files = @(Get-ChildItem -LiteralPath $Source -Recurse -File -Force)
    $total = ($files | Measure-Object Length -Sum).Sum
    if (-not $total) { $total = 1 }
    $done = 0L
    $i = 0
    foreach ($f in $files) {
        $i++
        Write-Progress -Activity "Hashing $Source" -Status ("{0}/{1} files, {2:N1} of {3:N1} GB - {4}" -f $i, $files.Count, ($done / 1GB), ($total / 1GB), $f.Name) -PercentComplete ([math]::Min(100, $done * 100 / $total))
        $stream = [IO.File]::Open($f.FullName, 'Open', 'Read', 'ReadWrite')
        try {
            $sha = [Security.Cryptography.SHA256]::Create()
            $hash = (($sha.ComputeHash($stream) | ForEach-Object { $_.ToString('x2') }) -join '')
            $sha.Dispose()
        } finally { $stream.Dispose() }
        $done += $f.Length
        [pscustomobject]@{
            Path     = $f.FullName.Substring($Source.Length + 1)
            Size     = $f.Length
            Modified = $f.LastWriteTimeUtc.ToString('o')
            SHA256   = $hash
        }
    }
    Write-Progress -Activity "Hashing $Source" -Completed
}

switch ($Action) {
    'Snapshot' {
        $final = Join-Path $Results "source-snapshot-$stamp.csv"
        $partial = "$final.partial"
        Write-Host "Hashing every file under $Source (read-only). This can take several minutes." -ForegroundColor Cyan
        $rows = @(Get-Inventory)
        $rows | Export-Csv -LiteralPath $partial -NoTypeInformation -Encoding UTF8
        Move-Item -LiteralPath $partial -Destination $final
        Write-Host ("SNAPSHOT COMPLETE: {0} files, {1:N2} GB" -f $rows.Count, (($rows | Measure-Object Size -Sum).Sum / 1GB)) -ForegroundColor Green
        Write-Host "Manifest: $final"
    }
    'Verify' {
        if (-not $Manifest) {
            $latest = Get-ChildItem -LiteralPath $Results -Filter 'source-snapshot-*.csv' | Sort-Object Name | Select-Object -Last 1
            if (-not $latest) { throw 'No snapshot found. Run -Action Snapshot before testing.' }
            $Manifest = $latest.FullName
        }
        Write-Host "Comparing $Source with $Manifest" -ForegroundColor Cyan
        $before = @{}
        foreach ($r in Import-Csv -LiteralPath $Manifest) { $before[$r.Path] = $r }
        $now = @(Get-Inventory)
        $lines = New-Object System.Collections.Generic.List[string]
        $seen = @{}
        foreach ($r in $now) {
            $seen[$r.Path] = $true
            $old = $before[$r.Path]
            if (-not $old) { $lines.Add("NEW      $($r.Path)") }
            elseif ($old.SHA256 -ne $r.SHA256) { $lines.Add("CHANGED  $($r.Path)") }
        }
        foreach ($p in $before.Keys) { if (-not $seen[$p]) { $lines.Add("MISSING  $p") } }
        $report = Join-Path $Results "source-verify-$stamp.txt"
        $summary = if ($lines.Count -eq 0) {
            "RESULT: PASS - $($now.Count) files under $Source are byte-for-byte unchanged since $(Split-Path $Manifest -Leaf)."
        } else {
            "RESULT: FAIL - $($lines.Count) difference(s) under $Source since $(Split-Path $Manifest -Leaf)."
        }
        @($summary) + $lines | Set-Content -LiteralPath $report -Encoding UTF8
        $lines | ForEach-Object { Write-Host $_ -ForegroundColor Red }
        Write-Host $summary -ForegroundColor $(if ($lines.Count) { 'Red' } else { 'Green' })
        Write-Host "Report: $report"
        Write-Host 'NEW or CHANGED files you made yourself since the snapshot are expected; anything else, report it.'
        if ($lines.Count) { exit 1 }
    }
}
