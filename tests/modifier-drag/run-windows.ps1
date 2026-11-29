param([string]$TempRoot = [IO.Path]::GetTempPath())

$ErrorActionPreference = 'Stop'
if ([Diagnostics.Process]::GetCurrentProcess().SessionId -eq 0) {
    throw 'Run drag fixtures in an interactive Windows session, not SSH Session 0.'
}
$root = (Resolve-Path -LiteralPath $TempRoot).ProviderPath
$temp = Join-Path $root ('awm-' + [Guid]::NewGuid().ToString('N').Substring(0, 8))
$socket = Join-Path $temp 'aether-00000000-0000-0000-0000-000000000000.sock'
if ([Text.Encoding]::UTF8.GetByteCount($socket) -ge 108) {
    throw 'Fixture socket path is too long. Set -TempRoot to a shorter writable path.'
}
$wmRepo = (Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '../../aetherwm')).ProviderPath
$previousTemp = $env:TEMP
$previousTmp = $env:TMP
$previousConfig = $env:KOMOREBI_CONFIG_HOME
New-Item -ItemType Directory -Path $temp | Out-Null
try {
    $env:TEMP = $temp
    $env:TMP = $temp
    $env:KOMOREBI_CONFIG_HOME = Join-Path $temp 'config'
    New-Item -ItemType Directory -Path $env:KOMOREBI_CONFIG_HOME | Out-Null
    Push-Location -LiteralPath $wmRepo
    try {
        foreach ($suite in 'process_event::tests', 'hypr::binds::tests::modifier_',
                'hypr::binds::drag_motion::tests', 'modifier_drag_route::tests', 'placement_lane::tests') {
            & cargo test --locked -p komorebi --lib $suite -- --test-threads=1
            if ($LASTEXITCODE -ne 0) { throw "Drag test suite '$suite' failed." }
        }
    } finally {
        Pop-Location
    }
} finally {
    $env:TEMP = $previousTemp
    $env:TMP = $previousTmp
    $env:KOMOREBI_CONFIG_HOME = $previousConfig
    Remove-Item -LiteralPath $temp -Recurse -Force
}
