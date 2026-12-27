# values.sh for Windows: the same lines, from Windows PowerShell 5 without administrator rights.
$ErrorActionPreference = 'Stop'
[Console]::OutputEncoding = [Text.Encoding]::UTF8
Add-Type -AssemblyName Microsoft.VisualBasic
$memory = New-Object Microsoft.VisualBasic.Devices.ComputerInfo
"memory_total $($memory.TotalPhysicalMemory)"
"memory_used $($memory.TotalPhysicalMemory - $memory.AvailablePhysicalMemory)"
"cores $([Environment]::ProcessorCount)"
$disk = [IO.DriveInfo]$HOME
"disk_total $($disk.TotalSize)"
"disk_used $($disk.TotalSize - $disk.TotalFreeSpace)"
# .NET finds the counters by their English names in every language of Windows, and much faster than WMI.
# An account without the right to read them gets no cpu_use, and - for the GPUs.
$engines = $memories = $null
try {
    $cpu = New-Object Diagnostics.PerformanceCounter 'Processor Information', '% Processor Time', '_Total'
    $cpu.NextValue() | Out-Null
    $category = New-Object Diagnostics.PerformanceCounterCategory 'GPU Engine'
    $before = try { $category.ReadCategory()['Utilization Percentage'] } catch { }
    Start-Sleep 1
    "cpu_use $([Math]::Round($cpu.NextValue()))"
    $engines = $category.ReadCategory()['Utilization Percentage']
    $memories = (New-Object Diagnostics.PerformanceCounterCategory 'GPU Adapter Memory').ReadCategory()['Dedicated Usage']
} catch { }
# DirectX lists the adapters of this start of Windows, with the id that the counters carry in their names.
foreach ($key in Get-ChildItem HKLM:\SOFTWARE\Microsoft\DirectX -ErrorAction SilentlyContinue) {
    $gpu = Get-ItemProperty $key.PSPath
    # Windows' own renderer runs on the CPU.
    if ($null -eq $gpu.AdapterLuid -or $gpu.VendorId -eq 0x1414) { continue }
    $id = 'luid_0x' + ('{0:X16}' -f $gpu.AdapterLuid).Insert(8, '_0x') + '_'
    $use = $used = '-'
    if ($before -and $engines) {
        # Each process has a counter for each engine. The busiest engine counts, as in Task Manager.
        $busy = @{}
        foreach ($now in $engines.Values) {
            if ($now.InstanceName -notlike "*$id*" -or -not $before.Contains($now.InstanceName)) { continue }
            $engine = $now.InstanceName -replace '^pid_\d+_'
            $busy[$engine] += [Diagnostics.CounterSample]::Calculate($before[$now.InstanceName].Sample, $now.Sample)
        }
        $use = [Math]::Min(100, [Math]::Round(($busy.Values | Measure-Object -Maximum).Maximum))
    }
    if ($memories) {
        $used = ($memories.Values | Where-Object InstanceName -like "$id*" | Measure-Object RawValue -Sum).Sum
    }
    "gpu $use $($gpu.DedicatedVideoMemory) $used $($gpu.Description)"
}
