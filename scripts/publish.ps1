param([string]$Owner = '')
$ErrorActionPreference = 'Stop'
function Run-Native {
    param([string]$Exe, [string[]]$ArgList)
    & $Exe @ArgList
    if ($LASTEXITCODE -ne 0) { throw "$Exe failed with exit code $LASTEXITCODE" }
}
Push-Location (Split-Path -Parent $PSScriptRoot)
try {
    Get-Command git, gh -ErrorAction Stop | Out-Null
    Run-Native -Exe gh -ArgList @('auth','status')
    if (-not (Test-Path .git)) { Run-Native -Exe git -ArgList @('init','-b','main') }
    $origin = & git remote get-url origin 2>$null
    if ($LASTEXITCODE -eq 0) { throw 'An origin remote already exists; refusing to publish automatically.' }
    $repo = if ($Owner) { "$Owner/Fdera" } else { 'Fdera' }
    Write-Host "This will create a PUBLIC GitHub repository: $repo"
    $answer = Read-Host 'Type Fdera to confirm public publication'
    if ($answer -cne 'Fdera') { throw 'Publication cancelled' }
    Run-Native -Exe git -ArgList @('add','--all')
    & git rev-parse --verify HEAD 2>$null | Out-Null
    if ($LASTEXITCODE -ne 0) { Run-Native -Exe git -ArgList @('commit','-m','chore: scaffold Fdera development control plane') }
    else {
        & git diff --cached --quiet
        if ($LASTEXITCODE -eq 1) { Run-Native -Exe git -ArgList @('commit','-m','chore: update Fdera scaffold') }
        elseif ($LASTEXITCODE -ne 0) { throw 'Unable to inspect staged changes' }
    }
    Run-Native -Exe gh -ArgList @('repo','create',$repo,'--public','--description','Local development control plane for humans and AI coding agents','--source','.','--remote','origin','--push')
    Run-Native -Exe gh -ArgList @('repo','view','--json','url','--jq','.url')
} finally { Pop-Location }
