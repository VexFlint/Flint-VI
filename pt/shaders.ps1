# Compiles the path tracing's shaders, several at a time, next to their sources.
#   -Only paths,look   only those.   -Big   more than 2.1 million pixels per frame (DLAA at 1440p, DLSS Quality at 4K).
#   -Notes   writes the vehicles and panes that rays met in the log (slower).
param([string]$Dxc='',[switch]$Big,[switch]$Notes,[string[]]$Only=@(),[int]$Threads=8)
$ErrorActionPreference='Stop'
$full="$(Split-Path $PSScriptRoot)\crates\larp-gpu\src\full_pt"
if(!$Dxc){$Dxc=Get-ChildItem "${env:ProgramFiles(x86)}\Windows Kits\10\bin\*\x64\dxc.exe" -ErrorAction SilentlyContinue | Sort-Object FullName | Select-Object -Last 1 -ExpandProperty FullName}
if(!$Dxc){throw 'dxc.exe was not found: install the Windows SDK, or give its path with -Dxc.'}
# file, entry, output, options
$jobs=@'
path cellsFind cellsFind
path paths paths
stages tally tally
stages tallyMore tallyMore
stages tallyNone tallyNone
stages cellsAim cellsAim
stages cellsSettle cellsSettle
stages hints hints
stages aim aim
stages shoot shoot
stages shade shade -DLIGHT_ONES
stages shadeHeavy shadeHeavy -DHEAVY
stages leafSun leafSun
stages goOn goOn -DGOING
stages settle settle
stages choose choose
stages look look
stages mix mix
stages evenFind evenFind
stages even even
path skin skin
path fog fog
trace settings settings
trace ready ready
trace grid grid
trace notes notes
trace sunTrace sunTrace
trace sunCompose sunCompose
gather begin begin
gather gbufferFull gbufferFullA
gather gbufferFull gbufferFullB -DGATHER_B
gather paint paintA -DPAINT
gather paint paintB -DPAINT -DGATHER_B
scene records records
sun sunRecords sunRecords
sun sunInputs sunInputs
night nightInputs nightInputs
materials materials materials
materials series series
lamps lampsBegin lampsBegin
lamps lampsMask lampsMask
lamps lampsCopy lampsCopy
lamps sky sky
lamps skyFine skyFine
lamps clouds clouds
instead putLight putLight -DLIGHT
instead putWaves putWaves -DWAVES
instead putGleam putGleam -DGLEAM -DTABLES
instead putGleam putGleamB -DGLEAM -DBLUR
instead wideCone wideCone -DCONE
instead noProbes noProbes -DPROBES
instead noTiles noTiles -DTILES
instead lampsSame lampsSame -DSAME
instead lampsNone lampsNone -DLAMPS -DTABLES
instead lampsKnown lampsKnown -DLAMPS -DTABLES
instead lampsTaken lampsTaken -DLAMPS -DTABLES
instead fogLight fogLight -DFOG
matter matter matter
matter matter matterLists -D LISTS
pane glassInputs glassInputs
pane noPanes noPanes -DTILES
pane glassPut glassPut -DPUT
glass glassFind glassFind
glass glassTally glassTally
glass glassTrace glassTrace
glass glassMix glassMix
pane waterBegin waterBegin -DWATER
pane waterInputs waterInputs -DWATER
pane waterPut waterPut -DPUT -DWATER
glass waterFind waterFind -DWATER
glass waterTally waterTally -DWATER
glass waterTrace waterTrace -DWATER
glass waterMix waterMix -DWATER
'@ -split "`r?`n" | Where-Object {$_} | ForEach-Object {,($_ -split ' ')}
$Only=@($Only | ForEach-Object {$_ -split ','} | Where-Object {$_})
if($Only.Count){$jobs=@($jobs | Where-Object {$Only -contains $_[2]})}
$logs=Join-Path ([IO.Path]::GetTempPath()) "pt-shaders-$PID"; New-Item -ItemType Directory -Force $logs | Out-Null
$run=@(); $bad=0
function Close-Job($r){
  $r.p.WaitForExit()
  if($r.p.ExitCode){$script:bad++; Write-Output "FAILED $($r.n)"; Get-Content "$logs\$($r.n).txt" | Select-String 'error' -Context 0,3 | Select-Object -First 4 | Out-String | Write-Output}
}
foreach($j in $jobs){
  while(@($run | Where-Object {!$_.p.HasExited}).Count -ge $Threads){Start-Sleep -Milliseconds 40}
  $o=@($j | Select-Object -Skip 3); if($Big){$o+='-DBIG'}; if($Notes){$o+='-DNOTES'}
  $a="-T cs_6_6 -E $($j[1]) -O3 -Ges -WX -HV 2021 $($o -join ' ') -Fo `"$full\$($j[2]).dxil`" `"$full\$($j[0]).hlsl`""
  $p=Start-Process $Dxc $a -NoNewWindow -PassThru -RedirectStandardError "$logs\$($j[2]).txt" -RedirectStandardOutput "$logs\$($j[2]).out"
  $null=$p.Handle # without it the exit code is lost
  $run+=@{p=$p;n=$j[2]}
}
foreach($r in $run){Close-Job $r; if($bad -ge 2){break}}
Remove-Item -Recurse -Force $logs
Write-Output "$($jobs.Count-$bad) shaders out of $($jobs.Count)"
exit $bad
