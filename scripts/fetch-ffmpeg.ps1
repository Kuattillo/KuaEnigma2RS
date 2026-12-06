# Descarga ffmpeg para compilar la versión portable de Windows.
# Uso: powershell -ExecutionPolicy Bypass -File scripts/fetch-ffmpeg.ps1
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$assets = Join-Path $root 'assets'
New-Item -ItemType Directory -Force -Path $assets | Out-Null
$zip = Join-Path $env:TEMP 'ffmpeg-win64.zip'
$work = Join-Path $env:TEMP 'ffmpeg-win64'
Write-Host 'Descargando ffmpeg (build essentials de gyan.dev)...'
Invoke-WebRequest 'https://www.gyan.dev/ffmpeg/builds/ffmpeg-release-essentials.zip' -OutFile $zip
if (Test-Path $work) { Remove-Item -Recurse -Force $work }
Expand-Archive $zip -DestinationPath $work -Force
$exe = Get-ChildItem $work -Recurse -Filter ffmpeg.exe | Select-Object -First 1
if (-not $exe) { throw 'No se encontró ffmpeg.exe en el ZIP descargado' }
Copy-Item $exe.FullName (Join-Path $assets 'ffmpeg.exe') -Force
Write-Host "Listo: $assets\ffmpeg.exe"
