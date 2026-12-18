# Run by playscope.exe from the folder it is installed in: -Dir is the lhm folder, -Data where the diagnostics go,
# -Parent the app's process id. System32 and ProgramFiles come from Windows APIs in the app. It stops when the app does.
param([string]$Dir, [string]$Data, [int]$Parent, [string]$System32, [string]$ProgramFiles, [switch]$TuningOnly)
$ErrorActionPreference = 'Stop'
$System32 = if ($System32) { $System32 } else { [Environment]::SystemDirectory }
$ProgramFiles = if ($ProgramFiles) { $ProgramFiles } else { [Environment]::GetFolderPath([Environment+SpecialFolder]::ProgramFiles) }
$inv = [Globalization.CultureInfo]::InvariantCulture
try { [Diagnostics.Process]::GetCurrentProcess().PriorityClass = 'BelowNormal' } catch {}
function Say($s) { [Console]::Out.WriteLine($s); [Console]::Out.Flush() }
# Inventory is read once per match on this helper process, never on the game/sampler thread.
# Registry queries avoid Win32_Product (which can trigger MSI repair). Only known tool names leave this helper.
$info = @{ diagnostics_status = 'partial' }
function InfoValue($v) { return (([string]$v -replace '[\r\n\t]', ' ').Trim()) }
try {
  $cpu = Get-CimInstance Win32_Processor | Select-Object -First 1
  $os = Get-CimInstance Win32_OperatingSystem
  $info.cpu = $cpu.Name; $info.cpu_cores = $cpu.NumberOfCores; $info.cpu_threads = $cpu.NumberOfLogicalProcessors
  $info.ram_gb = [Math]::Round($os.TotalVisibleMemorySize / 1MB, 1)
  $info.windows = $os.Caption + ' / build ' + $os.BuildNumber
  $active = (Get-ItemProperty 'HKLM:\SYSTEM\CurrentControlSet\Control\Power\User\PowerSchemes' -ErrorAction SilentlyContinue).ActivePowerScheme
  $plan = if ($active) { (Get-ItemProperty ('HKLM:\SYSTEM\CurrentControlSet\Control\Power\User\PowerSchemes\' + $active) -ErrorAction SilentlyContinue).FriendlyName } else { '' }
  $info.power_plan = if ($plan -and $plan -notlike '@*') { $plan } else { $active }
  $info.diagnostics_status = 'available'
} catch {}
if (-not $TuningOnly) {
$known = @(
  @('MSI Afterburner', 'MSI Afterburner', @('MSIAfterburner')),
  @('Fan Control', 'Fan ?Control', @('FanControl')),
  @('AMD Ryzen Master', 'Ryzen Master', @('AMD Ryzen Master', 'RyzenMaster')),
  @('AMD Software', 'AMD Software|AMD Adrenalin', @('RadeonSoftware')),
  @('Intel XTU', 'Extreme Tuning Utility|Intel.*XTU', @('XtuService', 'XTU')),
  @('HWiNFO', 'HWiNFO', @('HWiNFO64', 'HWiNFO32')),
  @('GPU Tweak', 'GPU Tweak', @('GPUTweakIII', 'GPUTweakII')),
  @('EVGA Precision', 'EVGA Precision', @('PrecisionX_x64', 'PrecisionX1')),
  @('RivaTuner Statistics Server', 'RivaTuner Statistics Server', @('RTSS')),
  @('LibreHardwareMonitor', 'LibreHardwareMonitor|Libre Hardware Monitor', @('LibreHardwareMonitor'))
)
try {
  $apps = @(foreach ($path in @('HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\*', 'HKLM:\SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall\*', 'HKCU:\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\*')) {
    Get-ItemProperty $path -ErrorAction SilentlyContinue | Where-Object { $_.DisplayName }
  })
  $running = @(Get-Process -ErrorAction SilentlyContinue | Select-Object -ExpandProperty ProcessName -Unique)
  $installedTools = @(); $runningTools = @()
  foreach ($tool in $known) {
    $app = $apps | Where-Object { $_.DisplayName -match $tool[1] } | Select-Object -First 1
    if ($app) { $installedTools += (InfoValue ($tool[0] + ' ' + $app.DisplayVersion)) }
    if (@($running | Where-Object { $tool[2] -contains $_ }).Count) { $runningTools += $tool[0] }
  }
  $info.tools_installed = if ($installedTools.Count) { $installedTools -join '; ' } else { 'None detected in uninstall registry' }
  $info.tools_running = if ($runningTools.Count) { $runningTools -join '; ' } else { 'None detected at match start' }
} catch { $info.tools_installed = 'Detection unavailable'; $info.tools_running = 'Detection unavailable' }
$info | ConvertTo-Json | Set-Content -Path (Join-Path $Data 'diagnostics-latest.json') -ErrorAction SilentlyContinue
Say ("info`t" + (($info.Keys | Sort-Object | ForEach-Object { $_ + '=' + (InfoValue $info[$_]) }) -join "`t"))
}
# NVIDIA's power limit from nvidia-smi, which comes with its driver: "name, limit W, default W" per card.
# The offset from the default is recorded like AMD's power-limit percentage. Clock offsets aren't readable here.
function NvidiaTuning($lines) {
  $rows = @($lines | Where-Object { $_ -and $_.Trim() })
  if ($rows.Count -ne 1) { return @{ tuning_status = $(if ($rows.Count) { 'multiple NVIDIA GPUs' } else { 'NVIDIA query unavailable' }) } }
  $f = @($rows[0] -split ',' | ForEach-Object { $_.Trim() })
  $out = @{ tuning_status = 'available'; tuning_gpu = (InfoValue $f[0]) }
  $limit = 0.0; $default = 0.0; $ci = [Globalization.CultureInfo]::InvariantCulture; $n = [Globalization.NumberStyles]::Float
  if ($f.Count -ge 3 -and [double]::TryParse($f[1], $n, $ci, [ref]$limit) -and [double]::TryParse($f[2], $n, $ci, [ref]$default) -and $default -gt 0) {
    $out.tuning_power_limit_pct = [string][Math]::Round(($limit / $default - 1) * 100)
    $out.tuning_default_power_limit_pct = '0'
  }
  return $out
}
# NVIDIA's own version number from the Windows one: 32.0.15.6636 is 566.36.
function NvidiaVersion($driver) {
  $d = ([string]$driver) -replace '\.', ''
  if ($d -notmatch '^\d{5,}$') { return '' }
  $d = $d.Substring($d.Length - 5)
  return $d.Substring(0, 3) + '.' + $d.Substring(3)
}
# Prefer the graphics card over the CPU's built-in graphics ("AMD Radeon(TM) Graphics").
$gpus = @(Get-CimInstance Win32_VideoController -ErrorAction SilentlyContinue | Where-Object { $_.Name -match 'Radeon|NVIDIA|GeForce|Quadro|Arc' })
$gpu = @($gpus | Where-Object { $_.Name -match 'RX |NVIDIA|GeForce|Quadro|Arc' }) + $gpus | Select-Object -First 1
$adr = ''
try {
  $adr = (Get-ChildItem 'HKLM:\SYSTEM\CurrentControlSet\Control\Class\{4d36e968-e325-11ce-bfc1-08002be10318}' -ErrorAction SilentlyContinue |
    ForEach-Object { Get-ItemProperty $_.PSPath -ErrorAction SilentlyContinue } |
    Where-Object { $_.DriverDesc -eq $gpu.Name } | Select-Object -First 1).RadeonSoftwareVersion
} catch {}
$nv = if ($gpu.Name -match 'NVIDIA|GeForce|Quadro') { NvidiaVersion $gpu.DriverVersion } else { '' }
Say ("info`tgpu=" + $gpu.Name + "`tdriver=" + $gpu.DriverVersion + "`tadrenalin=" + $adr + "`tnvidia=" + $nv)
if ($nv) {
  $smi = Join-Path $System32 'nvidia-smi.exe'
  if (-not (Test-Path -LiteralPath $smi) -and $ProgramFiles) {
    $alt = Join-Path $ProgramFiles 'NVIDIA Corporation\NVSMI\nvidia-smi.exe'
    if (Test-Path -LiteralPath $alt) { $smi = $alt }
  }
  $lines = @()
  try {
    if (Test-Path -LiteralPath $smi) {
      $smiRun = New-Object Diagnostics.Process
      $smiRun.StartInfo.FileName = $smi
      $smiRun.StartInfo.Arguments = '--query-gpu=name,power.limit,power.default_limit --format=csv,noheader,nounits'
      $smiRun.StartInfo.UseShellExecute = $false; $smiRun.StartInfo.RedirectStandardOutput = $true; $smiRun.StartInfo.CreateNoWindow = $true
      $null = $smiRun.Start()
      $read = $smiRun.StandardOutput.ReadToEndAsync()
      if ($smiRun.WaitForExit(5000)) { $lines = $read.Result -split "`r?`n" } else { try { $smiRun.Kill() } catch {} }
    }
  } catch {}
  $t = NvidiaTuning $lines
  Say ("info`t" + (($t.Keys | Sort-Object | ForEach-Object { $_ + '=' + $t[$_] }) -join "`t"))
}
if ($TuningOnly) {
  Say ("info`tcpu=" + (InfoValue $info.cpu) + "`tram_gb=" + $info.ram_gb)
  exit
}
if (-not (Test-Path -LiteralPath (Join-Path $Dir 'LibreHardwareMonitorLib.dll'))) {
  $info.sensors_status = 'LibreHardwareMonitor library not installed'
  $info | ConvertTo-Json | Set-Content -Path (Join-Path $Data 'diagnostics-latest.json') -ErrorAction SilentlyContinue
  Say "info`tsensors_status=LibreHardwareMonitor library not installed"
  exit 0
}
# PowerShell only looks for dependencies in its own folder, so load every DLL in lhm\ up front and answer
# lookups (including other versions of the same library) from those.
try {
$loaded = @{}
foreach ($f in Get-ChildItem -LiteralPath $Dir -Filter *.dll) {
  try { $a = [Reflection.Assembly]::LoadFrom($f.FullName); $loaded[$a.GetName().Name] = $a } catch {}
}
[AppDomain]::CurrentDomain.add_AssemblyResolve({ param($s, $e) $loaded[(New-Object Reflection.AssemblyName $e.Name).Name] })
$c = New-Object LibreHardwareMonitor.Hardware.Computer
$c.IsCpuEnabled = $true; $c.IsGpuEnabled = $true; $c.IsMemoryEnabled = $true
# Motherboard fans are sampled every 10 s; CPU/GPU/memory retain the existing 2 s cadence.
# USB fan-controller and storage probing remain disabled. No control setters are called.
$c.IsMotherboardEnabled = $true
$c.Open()
function Children($hardware) {
  foreach ($h in $hardware) { $h; Children $h.SubHardware }
}
$hardware = @(Children $c.Hardware)
foreach ($h in $hardware) { try { $h.Update() } catch {} }
Say "info`tsensors_status=available"
# Every sensor name and its initial value, so the mapping below can be checked against this PC.
$hardware | ForEach-Object { $h = $_; $_.Sensors | ForEach-Object { "{0} | {1} | {2} | {3} | {4}" -f $h.HardwareType, $h.Name, $_.SensorType, $_.Name, $_.Value } } |
  Set-Content -Path (Join-Path $Data 'sensors-found.txt') -ErrorAction SilentlyContinue
$map = @(
  @('cpu_temp',    'Cpu',  'Temperature', @('Core (Tctl/Tdie)', 'Core (Tctl)', 'CPU Package', 'Package')),
  @('cpu_power',   'Cpu',  'Power',       @('Package', 'CPU Package')),
  @('cpu_load',    'Cpu',  'Load',        @('CPU Total')),
  @('gpu_temp',    'Gpu*', 'Temperature', @('GPU Core')),
  @('gpu_hotspot', 'Gpu*', 'Temperature', @('GPU Hot Spot')),
  @('gpu_power',   'Gpu*', 'Power',       @('GPU Package', 'GPU Power')),
  @('gpu_clock',   'Gpu*', 'Clock',       @('GPU Core')),
  @('gpu_load',    'Gpu*', 'Load',        @('GPU Core')),
  @('gpu_vram_mb', 'Gpu*', 'SmallData',   @('GPU Memory Used', 'D3D Dedicated Memory Used')),
  @('gpu_voltage', 'Gpu*', 'Voltage',     @('GPU Core')),
  @('gpu_mem_clock', 'Gpu*', 'Clock',     @('GPU Memory')),
  @('gpu_fan_rpm', 'Gpu*', 'Fan',         @('GPU Fan', 'GPU Fan 1')),
  @('gpu_fan_pct', 'Gpu*', 'Control', @('GPU Fan', 'GPU Fan 1')),
  @('gpu_memory_temp', 'Gpu*', 'Temperature', @('GPU Memory', 'GPU Memory Junction')),
  @('ram_load', 'Memory', 'Load', @('Memory')),
  @('cpu_clock',   'Cpu',  'Clock',       @('Cores (Average)')),
  @('cpu_clock_eff', 'Cpu', 'Clock',      @('Cores (Average Effective)'))
)
# Highest requested core voltage (VID) across the CPU's cores.
$vids = @($c.Hardware | Where-Object { "$($_.HardwareType)" -eq 'Cpu' } | ForEach-Object { $_.Sensors } |
  Where-Object { "$($_.SensorType)" -eq 'Voltage' -and $_.Name -like 'Core #* VID' })
function NormGpu($s) { return (([string]$s) -replace '^(NVIDIA|AMD)\s+', '').Trim() }
$wantGpu = NormGpu $gpu.Name
$gpuHws = @($c.Hardware | Where-Object { "$($_.HardwareType)" -like 'Gpu*' })
$dgpu = @($gpuHws | Where-Object { $_.Name -eq $gpu.Name -or ($wantGpu -and (NormGpu $_.Name) -eq $wantGpu) })
if (-not $dgpu.Count -and $nv) { $dgpu = @($gpuHws | Where-Object { "$($_.HardwareType)" -eq 'GpuNvidia' }) }
if (-not $dgpu.Count) { $dgpu = @($gpuHws | Where-Object { $_.Name -match 'RX |NVIDIA|GeForce|Quadro|Arc' }) }
$pick = @{}
foreach ($m in $map) {
  foreach ($n in $m[3]) {
    $hw = if ($m[1] -eq 'Gpu*' -and $dgpu.Count) { $dgpu } else { $hardware | Where-Object { "$($_.HardwareType)" -like $m[1] } }
    $s = $hw | ForEach-Object { $_.Sensors } |
      Where-Object { "$($_.SensorType)" -eq $m[2] -and $_.Name -eq $n } | Select-Object -First 1
    if ($s) { $pick[$m[0]] = $s; break }
  }
}
$fanIndex = 0
foreach ($h in $hardware) {
  foreach ($sensor in @($h.Sensors | Where-Object { "$($_.SensorType)" -eq 'Fan' } | Sort-Object Identifier)) {
    if ($fanIndex -ge 8) { break }
    $fanIndex++
    $key = 'fan_' + $fanIndex + '_rpm'
    $pick[$key] = $sensor
    $info['fan_' + $fanIndex + '_name'] = InfoValue ($h.Name + ' / ' + $sensor.Name)
    Say ("info`t" + 'fan_' + $fanIndex + '_name=' + $info['fan_' + $fanIndex + '_name'])
  }
}
$info.sensors_status = 'available'
$info | ConvertTo-Json | Set-Content -Path (Join-Path $Data 'diagnostics-latest.json') -ErrorAction SilentlyContinue
$boardTick = 0
while (Get-Process -Id $Parent -ErrorAction SilentlyContinue) {
  $timer = [Diagnostics.Stopwatch]::StartNew()
  foreach ($h in $hardware) {
    if ("$($h.HardwareType)" -in @('Motherboard', 'SuperIO', 'EmbeddedController') -and ($boardTick % 5) -ne 0) { continue }
    try { $h.Update() } catch {}
  }
  $boardTick++
  $parts = @(foreach ($k in $pick.Keys) { $v = $pick[$k].Value; if ($v -ne $null) { $k + '=' + ([double]$v).ToString('0.000', $inv) } })
  $vmax = ($vids | ForEach-Object { $_.Value } | Where-Object { $_ -ne $null } | Measure-Object -Maximum).Maximum
  if ($vmax -ne $null) { $parts += 'cpu_vid_max=' + ([double]$vmax).ToString('0.000', $inv) }
  $timer.Stop()
  $parts += 'sensor_poll_ms=' + $timer.Elapsed.TotalMilliseconds.ToString('0.000', $inv)
  Say ("s`t" + ($parts -join "`t"))
  Start-Sleep -Seconds 2
}
} catch {
  $err = InfoValue ($_.Exception.Message)
  $info.sensors_status = 'unavailable'
  if ($err) { $info.sensors_error = $err }
  $info | ConvertTo-Json | Set-Content -Path (Join-Path $Data 'diagnostics-latest.json') -ErrorAction SilentlyContinue
  Say ("info`tsensors_status=unavailable" + $(if ($err) { "`tsensors_error=" + $err } else { '' }))
} finally {
  if ($c) { try { $c.Close() } catch {} }
}
