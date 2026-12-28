# Installeert de app stil, maakt plaatjes, speelt een testfilm, werkt bij terwijl de app
# openstaat en verwijdert alles weer.
$ErrorActionPreference = 'Stop'
function Need($ok, $what) { if (!$ok) { throw "FOUT: $what" }; "goed: $what" }
$app = "$env:LOCALAPPDATA\Programs\Mediacentrum\Mediacentrum.exe"
$setup = "$PWD\windows\Mediacentrum-Setup.exe"
Start-Process $setup '/S' -Wait
Need (Test-Path $app) 'geinstalleerd'
Need (Test-Path "$env:APPDATA\Microsoft\Windows\Start Menu\Programs\Mediacentrum.lnk") 'snelkoppeling in Start'

New-Item -ItemType Directory -Force proef, data | Out-Null
& "$env:FFMPEG_DIR\bin\ffmpeg.exe" -v error -y -f lavfi -i testsrc2=s=1280x720:r=25 -f lavfi -i sine=440 -t 8 -c:v mpeg4 -c:a aac data\test.mp4
$env:MC_DIR = "$PWD\data"; $env:MC_FILM = "$PWD\data\test.mp4"
$p = Start-Process $app "--proef windows\proef.txt proef" -PassThru
Need ($p.WaitForExit(120000)) 'proef klaar'
Need ($p.ExitCode -eq 0) "proef zonder fouten ($($p.ExitCode))"
Get-ChildItem proef\*.png | ForEach-Object { "$($_.Name) $($_.Length)" }
Need ((Get-ChildItem proef\*.png).Count -eq 4) 'vier plaatjes'
$env:MC_FILM = $null
$p = Start-Process $app "--proef-stream https://devstreaming-cdn.apple.com/videos/streaming/examples/bipbop_16x9/bipbop_16x9_variant.m3u8" -PassThru
Need ($p.WaitForExit(60000)) 'stream klaar'
Get-Content data\logboek.txt -Tail 6
Need ($p.ExitCode -eq 0) 'stream via https speelt'

$p = Start-Process $app -PassThru
Start-Sleep 8
Need (!$p.HasExited) 'venster blijft open'
$s = Start-Process $setup '/S /OPNIEUW' -PassThru
Start-Sleep 3
Need (!$s.HasExited) 'installer wacht op de app'
$p.Kill()
$s.WaitForExit(60000) | Out-Null
Start-Sleep 4
$n = Get-Process Mediacentrum -ErrorAction SilentlyContinue
Need ($n -and $n.Id -ne $p.Id) 'na bijwerken weer geopend'
$n | Stop-Process -Force
Start-Sleep 1
Start-Process "$env:LOCALAPPDATA\Programs\Mediacentrum\Verwijderen.exe" '/S' -Wait
Start-Sleep 5
Need (!(Test-Path $app)) 'verwijderd'
