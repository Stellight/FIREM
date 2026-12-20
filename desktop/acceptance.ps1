# Windows interactive acceptance. Run in a dedicated PowerShell 7 process.
param([ValidateSet("WPF","WinForms","WebView2")][string]$Compare,[switch]$AutoRender,[switch]$Baseline,[switch]$RC2,[switch]$RC3,[switch]$ActiveOnly,[switch]$TrayOnly,[switch]$ViewsOnly,[ValidateRange(1,20)][int]$Rounds=1,
      [ValidateRange(0,1440)][int]$SoakMinutes=0)
if ($SoakMinutes -and ($Compare -or $Baseline -or $RC2 -or $RC3 -or $ActiveOnly -or $TrayOnly -or $ViewsOnly)) {
    throw "Soak requires both packaged WPF modes and all views"
}
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true
Add-Type -AssemblyName UIAutomationClient,UIAutomationTypes
# Some PowerShell runtimes fail the first automatic proxy lookup for native controls.
Add-Type -AssemblyName UIAutomationClientsideProviders
$table = [UIAutomationClientsideProviders.UIAutomationClientSideProviders]::ClientSideProviderDescriptionTable
try { [System.Windows.Automation.ClientSettings]::RegisterClientSideProviders($table) }
catch [NullReferenceException] { [System.Windows.Automation.ClientSettings]::RegisterClientSideProviders($table) }
if (-not ('Firem.TrayTest' -as [type])) {
    Add-Type -Namespace Firem -Name TrayTest -MemberDefinition @"
[System.Runtime.InteropServices.DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr hwnd);
[System.Runtime.InteropServices.DllImport("user32.dll", CharSet=System.Runtime.InteropServices.CharSet.Unicode)]
static extern IntPtr FindWindowEx(IntPtr parent, IntPtr after, string name, string title);
[System.Runtime.InteropServices.DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr hwnd, out uint pid);
[System.Runtime.InteropServices.DllImport("user32.dll")] public static extern bool PostMessage(IntPtr hwnd,uint msg,IntPtr w,IntPtr l);
[System.Runtime.InteropServices.DllImport("user32.dll")] static extern int GetClassName(IntPtr hwnd,System.Text.StringBuilder name,int size);
[System.Runtime.InteropServices.DllImport("user32.dll")] static extern IntPtr SendMessage(IntPtr hwnd,uint msg,IntPtr w,IntPtr l);
[System.Runtime.InteropServices.DllImport("user32.dll",CharSet=System.Runtime.InteropServices.CharSet.Unicode)]
static extern int GetMenuString(IntPtr menu,uint id,System.Text.StringBuilder text,int size,uint flags);
[System.Runtime.InteropServices.DllImport("user32.dll")] static extern int GetMenuItemCount(IntPtr menu);
[System.Runtime.InteropServices.DllImport("user32.dll")] static extern uint GetMenuItemID(IntPtr menu,int pos);
static IntPtr notify;
public static bool NativeClick(uint owner, bool right) {
    notify=IntPtr.Zero;
    IntPtr window=IntPtr.Zero;
    while ((window=FindWindowEx(IntPtr.Zero,window,null,null))!=IntPtr.Zero) {
        uint pid;
        GetWindowThreadProcessId(window,out pid);
        if(pid!=owner) continue;
        var name=new System.Text.StringBuilder(256);
        GetClassName(window,name,256);
        if(!name.ToString().StartsWith("WindowsForms10.Window.0.",StringComparison.OrdinalIgnoreCase)) continue;
        // .NET Framework NotifyIcon.WM_TRAYMOUSEMESSAGE, sent only to the isolated fixture.
        PostMessage(window,2048,IntPtr.Zero,new IntPtr(right ? 0x205 : 0x202));
        notify=window;
    }
    return notify!=IntPtr.Zero;
}
public static string ExitMenu(uint owner) {
    var watch=System.Diagnostics.Stopwatch.StartNew();
    string seen="no menu";
    while(watch.ElapsedMilliseconds<3000) {
        IntPtr window = IntPtr.Zero;
        while ((window = FindWindowEx(IntPtr.Zero,window,null,null)) != IntPtr.Zero) {
            uint pid;
            GetWindowThreadProcessId(window,out pid);
            if (pid != owner) continue;
            var name=new System.Text.StringBuilder(256);
            GetClassName(window,name,256);
            if(name.ToString()!="#32768") continue;
            IntPtr menu=SendMessage(window,0x1e1,IntPtr.Zero,IntPtr.Zero);
            int count=GetMenuItemCount(menu);
            if(count<1) continue;
            var text=new System.Text.StringBuilder(256);
            GetMenuString(menu,(uint)(count-1),text,256,0x400);
            seen=text.ToString();
            if(!seen.Contains("退出 FIREM")) continue;
            // Deliver the verified command to this app only, without global keyboard input.
            uint command=GetMenuItemID(menu,count-1);
            if(command==0 || command>65535) continue;
            if(notify!=IntPtr.Zero) {
                PostMessage(notify,0x001f,IntPtr.Zero,IntPtr.Zero);
                PostMessage(notify,0x0111,new IntPtr(command),IntPtr.Zero);
                return seen;
            }
            IntPtr tray=IntPtr.Zero;
            while((tray=FindWindowEx(IntPtr.Zero,tray,"tray_icon_app",null))!=IntPtr.Zero) {
                GetWindowThreadProcessId(tray,out pid);
                if(pid!=owner) continue;
                PostMessage(tray,0x001f,IntPtr.Zero,IntPtr.Zero);
                PostMessage(tray,0x0111,new IntPtr(command),IntPtr.Zero);
                return seen;
            }
        }
        System.Threading.Thread.Sleep(2);
    }
    return seen;
}
public static bool Click(uint owner, bool right) {
    // Callback used by the pinned tray-icon 0.24.2. Only address the disposable test app.
    IntPtr window = IntPtr.Zero;
    while ((window = FindWindowEx(IntPtr.Zero,window,"tray_icon_app",null)) != IntPtr.Zero) {
        uint pid;
        GetWindowThreadProcessId(window,out pid);
        if (pid == owner) return PostMessage(window,6002,IntPtr.Zero,new IntPtr(right ? 0x205 : 0x202));
    }
    return false;
}
"@
}
function Wait-FiremMatch($condition) {
    $deadline = [DateTime]::UtcNow.AddSeconds(12)
    do {
        $app.Refresh()
        if ($app.HasExited) { throw 'Desktop exited unexpectedly' }
        if ($app.MainWindowHandle -ne [IntPtr]::Zero) {
            $window = [System.Windows.Automation.AutomationElement]::FromHandle($app.MainWindowHandle)
            $found = $window.FindFirst([System.Windows.Automation.TreeScope]::Descendants,$condition)
            if ($found) {return $found}
        }
        Start-Sleep -Milliseconds 10
    } while ([DateTime]::UtcNow -lt $deadline)
    if (!$window) { throw "Desktop has no visible window" }
    $names=$window.FindAll([System.Windows.Automation.TreeScope]::Descendants,[System.Windows.Automation.Condition]::TrueCondition)|ForEach-Object {$_.Current.Name}|Select-Object -First 26
    throw "Desktop element $condition ($name) not found. First elements $names"
}
function Wait-FiremButton([string]$name) {
    $byName=[System.Windows.Automation.PropertyCondition]::new([System.Windows.Automation.AutomationElement]::NameProperty,$name)
    $button=[System.Windows.Automation.PropertyCondition]::new([System.Windows.Automation.AutomationElement]::ControlTypeProperty,[System.Windows.Automation.ControlType]::Button)
    $enabled=[System.Windows.Automation.PropertyCondition]::new([System.Windows.Automation.AutomationElement]::IsEnabledProperty,$true)
    Wait-FiremMatch ([System.Windows.Automation.AndCondition]::new([System.Windows.Automation.Condition[]]@($byName,$button,$enabled)))
}
function Wait-FiremName($name) {
    Wait-FiremMatch ([System.Windows.Automation.PropertyCondition]::new(
        [System.Windows.Automation.AutomationElement]::NameProperty,$name))
}
function Get-FiremProcessIds {
    $children = Get-CimInstance Win32_Process -Property ProcessId,ParentProcessId,CreationDate
    $born = @{}
    foreach ($child in $children) { $born[[int]$child.ProcessId]=$child.CreationDate }
    $ids = @($app.Id)
    do {
        $more = @($children | Where-Object { $_.ParentProcessId -in $ids -and $_.ProcessId -notin $ids -and $_.CreationDate -ge $born[[int]$_.ParentProcessId] })
        $ids += @($more | ForEach-Object { $_.ProcessId })
    } while ($more.Count)
    if (!$native -and $ids.Count -lt 2) {throw "Missing WebView2 processes"}
    return $ids
}
function Measure-FiremDesktop {
    $ids = @(Get-FiremProcessIds)
    $stats = Get-CimInstance Win32_PerfFormattedData_PerfProc_Process | Where-Object { $_.IDProcess -in $ids }
    if ($stats.Count -ne $ids.Count) {throw 'Incomplete process sample'}
    foreach ($row in $stats) {
        "  {0} WS {1:N1} MiB, private {2:N1} MiB" -f $row.Name,($row.WorkingSet/1MB),($row.WorkingSetPrivate/1MB)
    }
    $total = ($stats | Measure-Object WorkingSet -Sum).Sum
    $private = ($stats | Measure-Object WorkingSetPrivate -Sum).Sum
    'Desktop tree {0} processes, working sets {1:N1} MiB, private working sets {2:N1} MiB' -f $ids.Count,($total/1MB),($private/1MB)
}

$fixture = Join-Path ([IO.Path]::GetTempPath()) ("firem-rc-" + [guid]::NewGuid())
$bin = "$fixture\portable"
$data = "$bin\FIREM-Data"
$work = "$fixture\work"
try {
    $version = (Get-Content "$PSScriptRoot\..\VERSION" -Raw).Trim()
    $native = !($Baseline -or $RC2 -or $RC3 -or $Compare -eq "WebView2")
    if (($native -or $Compare) -and !('FiremTreeMeter' -as [type])) { Add-Type -Path "$PSScriptRoot\tests\TreeMeter.cs" }
    $readyLabel = if ($native -or $Compare) { "pkg-0" } else { "下一页" }
    if ($RC3) { $version="1.0.0-rc.3" }
    if ($RC2) { $version="1.0.0-rc.2" }
    if ($Baseline) {
        $version="1.0.0-rc.1"
        $readyLabel="显示更多（已显示 60 / 1000）"
    }
    $exe="firem-desktop.exe"
    if ($Compare) {
        $exe=@{WPF="firem-desktop.exe";WinForms="firem-winforms.exe";WebView2="firem-workbench.exe"}[$Compare]
        New-Item -ItemType Directory $bin | Out-Null
        $payload=@($exe,'firem-service.exe')
        if($Compare -eq "WebView2"){ $payload+='WebView2Loader.dll' }
        foreach ($file in $payload) {
            Copy-Item -LiteralPath "$PSScriptRoot\..\target\release\$file" -Destination $bin
        }
        New-Item -ItemType File "$bin\portable.flag" | Out-Null
        "Engine $Compare $version"
    } else {
        Expand-Archive -LiteralPath "$PSScriptRoot\..\target\distribution\FIREM-$version-portable.zip" -DestinationPath $bin
    }
    if (!(Test-Path "$bin\portable.flag")) {throw 'Missing portable marker'}
    New-Item -ItemType Directory $data,$work | Out-Null
    Set-Content "$data\workspace.txt" $work -NoNewline
    python -X utf8 "$PSScriptRoot\..\crates\service\tests\release_smoke.py" --seed-ui $fixture

    # Deny enumeration of one disposable child only, restore its ACL before cleanup.
    $denied = New-Item -ItemType Directory "$work\denied"
    $original = Get-Acl -LiteralPath $denied.FullName
    $acl = Get-Acl -LiteralPath $denied.FullName
    $acl.AddAccessRule([Security.AccessControl.FileSystemAccessRule]::new(
        [Security.Principal.WindowsIdentity]::GetCurrent().User,'ListDirectory','Deny'))
    try {
        Set-Acl -LiteralPath $denied.FullName -AclObject $acl
        $scan = '{"jsonrpc":"2.0","id":1,"method":"v1.scan"}' | & "$bin\firem-service.exe" $work $data | ConvertFrom-Json
        if ($scan.result.skipped -ne 1 -or $scan.result.components.Count -ne 1000) {throw "Permission fallback failed"}
        'Permission fallback passed'
    } finally {
        Set-Acl -LiteralPath $denied.FullName -AclObject $original
    }

    foreach ($pass in 1,2) {
        if ($pass -eq 2) {
            $state = '{"jsonrpc":"2.0","id":2,"method":"v1.automation","params":{"action":"list"}}' | & "$bin\firem-service.exe" $work $data | ConvertFrom-Json
            $settings = $state.result.settings
            $settings.mode = "tray"
            $settings.rules = @($settings.rules | Where-Object trigger -eq "change")
            $params = @{action="save";revision=$state.result.revision;settings=$settings}
            $changed = @{jsonrpc="2.0";id=3;method="v1.automation";params=$params} | ConvertTo-Json -Depth 8 -Compress | & "$bin\firem-service.exe" $work $data | ConvertFrom-Json
            if ($changed.result.settings.mode -ne "tray") {throw "Tray configuration failed"}
        }
        $timer = [Diagnostics.Stopwatch]::StartNew()
        # UI Automation needs a visible, interactive top-level window.
        $arguments=if ($AutoRender -and $Compare -eq 'WPF') { '--auto-render' } else { '' }
        $app = [Diagnostics.Process]::Start("$bin\$exe",$arguments)
        try {
            $null = Wait-FiremName $readyLabel
            $firstPage=$timer.ElapsedMilliseconds
            "Pass $pass first page $firstPage ms"

            if (!$TrayOnly -and !$ViewsOnly) {
                $field = Wait-FiremMatch ([System.Windows.Automation.PropertyCondition]::new(
                    [System.Windows.Automation.AutomationElement]::ControlTypeProperty,[System.Windows.Automation.ControlType]::Edit))
                $inputPattern = $field.GetCurrentPattern([System.Windows.Automation.ValuePattern]::Pattern)
                $times = foreach ($i in 990..999) {
                    $timer.Restart()
                    $inputPattern.SetValue("pkg-$i")
                    $null = Wait-FiremName "pkg-$i"
                    $timer.ElapsedMilliseconds
                }
                "Search through UI Automation (ms) $times"
                $inputPattern.SetValue('')
                $null = Wait-FiremName $readyLabel
                # Sample live working sets during 60 edits and 12 clears, not just after the workload.
                $ids = @(Get-FiremProcessIds)
                $samples = [Collections.Generic.List[double]]::new()
                $latency = [Collections.Generic.List[double]]::new()
                $cpuStart = (Get-Process -Id $ids | Measure-Object CPU -Sum).Sum
                $elapsed = [Diagnostics.Stopwatch]::StartNew()
                $meter = if ($native -or $Compare) { [FiremTreeMeter]::new($app.Id) }
                foreach ($step in 0..(72*$Rounds-1)) {
                    $i=$step%72
                    $q = if ($i%6 -eq 5) { "" } else { "pkg-$(900+$i)" }
                    $timer.Restart()
                    $inputPattern.SetValue($q)
                    if ($q) {$null = Wait-FiremName $q} else {$null = Wait-FiremName $readyLabel}
                    $latency.Add($timer.Elapsed.TotalMilliseconds)
                    $samples.Add((Get-Process -Id $ids | Measure-Object WorkingSet64 -Sum).Sum / 1MB)
                    Start-Sleep -Milliseconds 90
                }
                if ($meter) {
                    $meter.Dispose()
                    if ($meter.Error -or !$meter.Samples) { throw "Invalid sampler $($meter.Error)" }
                    "Processes at peak $($meter.PeakDetails)"
                    "Tree peak {0:N1} MB over {1} samples, up to {2} processes" -f ($meter.Peak/1000000),$meter.Samples,$meter.MaxProcesses
                    if ($native -and $meter.Peak -ge 200000000) { throw "Process tree reached 200 MB" }
                }
                $cpuEnd = (Get-Process -Id $ids | Measure-Object CPU -Sum).Sum
                'Active CPU {0:N2} seconds over {1:N2} seconds' -f ($cpuEnd-$cpuStart),$elapsed.Elapsed.TotalSeconds
                $after = @(Get-FiremProcessIds)
                if (Compare-Object $ids $after) {throw 'Process tree changed during active sampling'}
                $mid=$samples.Count/2
                $p95=[Math]::Ceiling($samples.Count*0.95)-1
                $ws = $samples | Sort-Object
                $ms = $latency | Sort-Object
                'Active {0} processes, median {1:N1} MiB, peak {2:N1} MiB, latency median {3:N1} ms, p95 {4:N1} ms' -f $ids.Count,(($ws[$mid-1]+$ws[$mid])/2),$ws[-1],(($ms[$mid-1]+$ms[$mid])/2),$ms[$p95]
                if ($native -and ($ws[-1]*1MB -ge 200000000)) { throw "Native active working set exceeded 200 MB" }
                if ($Compare) {
                    $result = [ordered]@{
                        engine=if ($AutoRender -and $Compare -eq 'WPF') {'WPF-auto'} else {$Compare}
                        mode=if ($pass -eq 1) {'manual'} else {'tray'}
                        firstPageMs=$firstPage
                        edits=$samples.Count
                        samples=$meter.Samples
                        medianMB=[math]::Round(($ws[$mid-1]+$ws[$mid])*1MB/2000000,1)
                        peakMB=[math]::Round([math]::Max($ws[-1]*1MB,[double]$meter.Peak)/1000000,1)
                        medianMs=[math]::Round(($ms[$mid-1]+$ms[$mid])/2,1)
                        p95Ms=[math]::Round($ms[$p95],1)
                        cpuSeconds=[math]::Round($cpuEnd-$cpuStart,2)
                        durationSeconds=[math]::Round($elapsed.Elapsed.TotalSeconds,2)
                    }
                    'FIREM_RESULT '+($result | ConvertTo-Json -Compress)
                }
                if ($ActiveOnly) {break}
                if ($Compare) {continue}
                Start-Sleep -Seconds 2
                Measure-FiremDesktop
                Start-Sleep -Seconds 14
                "Idle memory after 16 seconds"
                Measure-FiremDesktop
                if (!$Baseline) {
                    if ($RC3 -or $native) {
                        $window = [System.Windows.Automation.AutomationElement]::FromHandle($app.MainWindowHandle)
                        $more = $window.FindFirst([System.Windows.Automation.TreeScope]::Descendants,
                            [System.Windows.Automation.PropertyCondition]::new(
                            [System.Windows.Automation.AutomationElement]::NameProperty,"展开本页剩余项目"))
                        if ($more) { 'Expand remaining cards'; $more.GetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern).Invoke() }
                        $null = Wait-FiremName 'pkg-151'
                    }
                    $next=Wait-FiremName "下一页"
                    $next.GetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern).Invoke()
                    $null = Wait-FiremName "pkg-16"
                    $back=Wait-FiremName "上一页"
                    $back.GetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern).Invoke()
                    $null = Wait-FiremName "pkg-0"
                }
            }
            if ($native -and !$TrayOnly) {
                $meter=[FiremTreeMeter]::new($app.Id)
                $views=if($Compare -eq 'WinForms') { 'pkg-0','关闭详情','扫描工作区','项目库' }
                else { 'pkg-0','环境与依赖','下一页依赖','上一页依赖','安全变更','权限与服务','MCP 审计','关闭详情','扫描工作区','项目库' }
                $cycle=0
                $duration=[Diagnostics.Stopwatch]::StartNew()
                do {
                    if ($SoakMinutes) {
                        foreach ($query in @("pkg-$(900+$cycle%100)",'pkg-99','pkg-999','')) {
                            $inputPattern.SetValue($query)
                            $null=Wait-FiremName $(if($query){$query}else{$readyLabel})
                        }
                    }
                    foreach ($name in $views) {
                        $element=Wait-FiremButton $name
                        $element.GetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern).Invoke()
                        $ready=@{'pkg-0'='重新识别环境';'环境与依赖'='dep-0';'下一页依赖'='61 – 100 / 100';'上一页依赖'='1 – 60 / 100';'安全变更'='变更历史';'权限与服务'='检查迁移备份';'MCP 审计'='本项目记录    ·    0';'关闭详情'='pkg-0';'扫描工作区'='全选当前结果';'项目库'='pkg-0'}[$name]
                        $null=Wait-FiremName $ready
                        Start-Sleep -Milliseconds 250
                    }
                    $cycle++
                    if ($SoakMinutes) {
                        $app.Refresh()
                        "Soak pass={0} cycle={1} seconds={2:F1} desktopBytes={3} privateBytes={4} handles={5} treePeakBytes={6} samples={7}" -f $pass,$cycle,$duration.Elapsed.TotalSeconds,$app.WorkingSet64,$app.PrivateMemorySize64,$app.HandleCount,$meter.Peak,$meter.Samples
                        if ($meter.Error -or $meter.Peak -ge 200000000) {throw "Soak failed $($meter.Error) $($meter.Peak)"}
                    }
                } while ($duration.Elapsed.TotalMinutes -lt $SoakMinutes)
                $meter.Dispose()
                "View processes at peak $($meter.PeakDetails)"
                if ($meter.Error -or !$meter.Samples -or $meter.Peak -ge 200000000) {throw "Details or scan failed memory gate $($meter.Peak) $($meter.Error)"}
                "Details and scan preview tree peak {0:N1} MB, {1} processes" -f ($meter.Peak/1000000),$meter.MaxProcesses
            }
            if ($ViewsOnly) {break}
            $handle = $app.MainWindowHandle
            if ($native) {
                if (![Firem.TrayTest]::PostMessage($handle,0x0112,0xf060,0)) {throw "Window close command failed"}
            } elseif (!$app.CloseMainWindow()) {throw 'Close failed'}
            Start-Sleep -Milliseconds 500
            if ($app.HasExited) {throw "Desktop exited on close with $($app.ExitCode)"}
            if ([Firem.TrayTest]::IsWindowVisible($handle)) {throw 'Hide failed'}
            $timer.Restart()
            $clicked = if ($native) { [Firem.TrayTest]::NativeClick($app.Id,$false) } else { [Firem.TrayTest]::Click($app.Id,$false) }
            if (!$clicked) {throw 'Tray not found'}
            while (![Firem.TrayTest]::IsWindowVisible($handle)) {
                if ($timer.ElapsedMilliseconds -gt 5000) {throw 'Tray timeout'}
                Start-Sleep -Milliseconds 5
            }
            "Tray callback to visible $($timer.ElapsedMilliseconds) ms"
            $null = Wait-FiremName $readyLabel
            if ($pass -eq 2) {
                if ($native) {
                    if (![Firem.TrayTest]::PostMessage($handle,0x0112,0xf060,0)) {throw "Window close command failed"}
                } elseif (!$app.CloseMainWindow()) {throw "Second close failed"}
                Start-Sleep -Milliseconds 100
                $child = Get-CimInstance Win32_Process -Filter "ParentProcessId=$($app.Id) AND Name='firem-service.exe'"
                if (!$child) {throw "Tray worker missing"}
                $worker = Get-Process -Id $child.ProcessId
                $clicked = if ($native) { [Firem.TrayTest]::NativeClick($app.Id,$true) } else { [Firem.TrayTest]::Click($app.Id,$true) }
                if (!$clicked) {throw "Tray menu unavailable"}
                $selected=[Firem.TrayTest]::ExitMenu($app.Id)
                Write-Output "Menu item $selected"
                if (!$app.WaitForExit(8000)) {throw "Desktop did not exit"}
                if ($app.ExitCode -ne 0) {throw "Desktop exit code $($app.ExitCode)"}
                if (!$worker.WaitForExit(8000)) {
                    throw 'Tray exit or worker shutdown failed'
                }
                'Explicit tray exit and worker shutdown passed'
            }
        } catch {
            Write-Warning $_
            throw
        } finally {
            if ($meter) { $meter.Dispose() }
            if (!$app.HasExited) { Stop-Process -InputObject $app; $app.WaitForExit() }
        }
    }
} finally {
    if ((Test-Path -LiteralPath $fixture) -and (Resolve-Path -LiteralPath $fixture).Path -eq [IO.Path]::GetFullPath($fixture)) {
        for ($retry=0; $retry -lt 20; $retry++) {
            try {
                Remove-Item -LiteralPath $fixture -Recurse -Force
                break
            } catch [System.IO.IOException] {
                if ($retry -eq 19) {throw}
                Start-Sleep -Milliseconds 250
            }
        }
    }
}
