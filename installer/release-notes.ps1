<# Returns what CHANGELOG.md says about a version. Fails if there is nothing, so that no version goes out without notes. #>
param([Parameter(Mandatory)] [string]$Version)
$ErrorActionPreference = 'Stop'

$changelog = Get-Content (Join-Path $PSScriptRoot '..\CHANGELOG.md') -Raw -Encoding UTF8
$heading = '^## ' + [regex]::Escape($Version) + '\s*?$'
$entry = [regex]::Match($changelog, '(?ms)' + $heading + '(.*?)(?=^## |\z)')
$notes = $entry.Groups[1].Value.Trim()
if (-not $notes) { throw "CHANGELOG.md says nothing about version $Version." }
$notes
