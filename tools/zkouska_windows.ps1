# Spustí Šuplík se zkušebními fotkami, ověří náhledy a vyfotí obrazovku. S -Aktualizovat nejdřív nechá program aktualizovat.
param([string]$Program, [string]$Snimek = 'okno', [switch]$Aktualizovat)
$ErrorActionPreference = 'Stop'
$Program = (Resolve-Path $Program).Path
mkdir snimky -Force | Out-Null
$foto = Join-Path $env:RUNNER_TEMP "foto-$Snimek\Dovolená u moře"; $data = Join-Path $env:RUNNER_TEMP "data-$Snimek"
mkdir $foto, $data -Force | Out-Null
Add-Type -AssemblyName System.Drawing, System.Windows.Forms
foreach ($i in 1..12) {
  $b = New-Object Drawing.Bitmap 1600, 1200; $g = [Drawing.Graphics]::FromImage($b)
  $g.Clear([Drawing.Color]::FromArgb(40 + $i * 15, 120, 220 - $i * 12))
  $g.FillEllipse([Drawing.Brushes]::Gold, 100 * $i, 200, 400, 400); $g.Dispose()
  $b.Save((Join-Path $foto "IMG_$i.jpg"), [Drawing.Imaging.ImageFormat]::Jpeg); $b.Dispose()
}
Copy-Item src-tauri/tests/data/zkouska.heic (Join-Path $foto 'iphone.HEIC')
$env:SUPLIK_DATA = $data
$env:PYTHONUTF8 = 1 # jinak Python ve Windows nevypíše „ů“
$env:FOTO = Split-Path $foto
python -c "import json,os,sqlite3; c=sqlite3.connect(os.path.join(os.environ['SUPLIK_DATA'],'suplik.db')); c.execute('CREATE TABLE settings(key TEXT PRIMARY KEY, value TEXT NOT NULL)'); c.executemany('INSERT INTO settings VALUES(?,?)',[('folders',json.dumps([os.environ['FOTO']])),('onboarded','true'),('min_size','0')]); c.commit()"
$pred = (Get-FileHash $Program).Hash
if ($Aktualizovat) {
  # Nová verze se po výměně spustí sama a zdědí nastavení zkoušky.
  $p = Start-Process $Program '--aktualizovat' -PassThru -Wait:$false
  if (-not $p.WaitForExit(180000)) { throw 'Aktualizace nedoběhla.' }
  if ((Get-FileHash $Program).Hash -eq $pred) { throw 'Program se nevyměnil.' }
  $m = curl.exe -sSfL "https://github.com/$env:GITHUB_REPOSITORY/releases/latest/download/aktualizace.json" | ConvertFrom-Json
  if ((Get-FileHash $Program).Hash -ne $m.files.windows.sha256) { throw 'Po výměně to není vydaný soubor.' }
} else { Start-Process $Program }
Start-Sleep 25
$bezi = Get-Process | Where-Object { $_.Path -eq $Program }
$s = [Windows.Forms.Screen]::PrimaryScreen.Bounds
$b = New-Object Drawing.Bitmap $s.Width, $s.Height; $g = [Drawing.Graphics]::FromImage($b)
$g.CopyFromScreen(0, 0, 0, 0, $b.Size); $b.Save("$PWD/snimky/$Snimek.png")
if (-not $bezi) { throw 'Šuplík neběží.' }
python -c "import os,sqlite3; n=sqlite3.connect(os.path.join(os.environ['SUPLIK_DATA'],'suplik.db')).execute('SELECT count(*), sum(length(thumb_v)>0) FROM photos').fetchone(); print('fotek, náhledů:', n); assert n==(13,13)"
if ($LASTEXITCODE) { throw 'Náhledy nesedí.' }
if ($Aktualizovat -and (Get-ChildItem (Split-Path $Program) -Force -Filter '*.stary')) { throw 'Stará verze se neuklidila.' }
$bezi | Stop-Process
Write-Host "V pořádku: $Program"
