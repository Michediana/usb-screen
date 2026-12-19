# Installa (o aggiorna) USB Screen per l'utente corrente, senza installer e senza amministratore:
#   - copia target\release\usb-screen.exe in %LOCALAPPDATA%\Programs\USB Screen
#   - crea il collegamento "USB Screen" nel menu Start
#   - se l'avvio con Windows è attivo, lo fa puntare alla copia installata
#   - se la dashboard era in esecuzione, la riavvia dalla copia installata
#
# Uso (dalla cartella del progetto, dopo cargo build --release):
#   powershell -NoProfile -ExecutionPolicy Bypass -File .\installer\installa.ps1

$ErrorActionPreference = 'Stop'

$src = Join-Path $PSScriptRoot '..\target\release\usb-screen.exe'
$dir = Join-Path $env:LOCALAPPDATA 'Programs\USB Screen'
$exe = Join-Path $dir 'usb-screen.exe'
$runKey = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run'
$runName = 'usb-screen'
$shortcut = Join-Path $env:APPDATA 'Microsoft\Windows\Start Menu\Programs\USB Screen.lnk'

if (-not (Test-Path $src)) { throw "Non trovo $src : esegui prima cargo build --release" }
$src = (Resolve-Path $src).Path

function Get-UsbScreen { @(Get-CimInstance Win32_Process -Filter "Name = 'usb-screen.exe'") }

# Il pannello aperto dalla copia installata bloccherebbe la sostituzione dell'exe.
$panel = Get-UsbScreen | Where-Object { $_.ExecutablePath -eq $exe -and $_.CommandLine -notmatch '--dashboard' }
if ($panel) { throw "Chiudi il pannello di USB Screen e rilancia lo script." }

# Ferma la dashboard in modo pulito (dopo il fotogramma in corso), ovunque sia installata.
$wasRunning = [bool](Get-UsbScreen | Where-Object { $_.CommandLine -match '--dashboard' })
if ($wasRunning) {
    Write-Host 'Fermo la dashboard...'
    Start-Process -FilePath $src -ArgumentList 'stop' -Wait -WindowStyle Hidden
    $deadline = (Get-Date).AddSeconds(15)
    while (Get-UsbScreen | Where-Object { $_.CommandLine -match '--dashboard' }) {
        if ((Get-Date) -gt $deadline) { throw 'La dashboard non si è fermata entro 15 secondi.' }
        Start-Sleep -Milliseconds 200
    }
}

New-Item -ItemType Directory -Force -Path $dir | Out-Null
Copy-Item -Path $src -Destination $exe -Force
Write-Host "Installato: $exe"

$shell = New-Object -ComObject WScript.Shell
$lnk = $shell.CreateShortcut($shortcut)
$lnk.TargetPath = $exe
$lnk.WorkingDirectory = $dir
$lnk.IconLocation = "$exe,0"
$lnk.Description = 'Pannello di controllo dello schermo USB'
$lnk.Save()
Write-Host "Collegamento nel menu Start: $shortcut"

# Stesso formato di src/pannello/autostart.rs, così il pannello vede l'opzione attiva.
$current = (Get-ItemProperty -Path $runKey -Name $runName -ErrorAction SilentlyContinue).$runName
if ($current) {
    Set-ItemProperty -Path $runKey -Name $runName -Value ('"{0}" --avvio' -f $exe)
    Write-Host 'Avvio con Windows: attivo, ora punta alla copia installata.'
} else {
    Write-Host 'Avvio con Windows: non attivo (si attiva dal pannello).'
}

if ($wasRunning) {
    Start-Process -FilePath $exe -ArgumentList '--avvio'
    Write-Host 'Dashboard riavviata dalla copia installata.'
}
Write-Host 'Fatto.'
