<#
Makes sure that GitHub has tested exactly this commit, so that a release does not have to repeat it.
Waits for tests that are still running.
#>
param(
    [Parameter(Mandatory)] [string]$Repository,
    [Parameter(Mandatory)] [string]$Commit,
    [string]$Workflow = 'test.yml',
    [int]$TimeoutMinutes = 30,
    [int]$PollSeconds = 15
)
$ErrorActionPreference = 'Stop'

$deadline = (Get-Date).AddMinutes($TimeoutMinutes)
while ($true) {
    # Only pushes, because pull requests test the result of a merge instead of the commit.
    $status, $conclusion = gh run list --repo $Repository --workflow $Workflow --commit $Commit --event push `
        --limit 1 --json 'status,conclusion' --jq '.[] | .status, .conclusion'
    if ($LASTEXITCODE -ne 0) { throw 'GitHub could not be asked about the tests.' }
    if (-not $status) { throw "$Commit was never tested. Push it to a branch first." }
    if ($status -eq 'completed') { break }
    if ((Get-Date) -gt $deadline) { throw "The tests of $Commit did not finish in $TimeoutMinutes minutes." }
    Write-Host "The tests are still running ($status)."
    Start-Sleep -Seconds $PollSeconds
}
if ($conclusion -ne 'success') { throw "The tests of $Commit ended with: $conclusion." }
Write-Host "The tests of $Commit have passed."
