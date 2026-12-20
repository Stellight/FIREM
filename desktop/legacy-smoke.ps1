# PowerShell 7, Windows interactive session.
param([switch]$Portable)
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName UIAutomationClient,UIAutomationTypes
if (-not ('Firem.Window' -as [type])) {
    Add-Type -Name Window -Namespace Firem -MemberDefinition '[System.Runtime.InteropServices.DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr handle);'
}

$previous = $env:FIREM_TEST_DATA
$fixture = Join-Path ([IO.Path]::GetTempPath()) ("firem-ui-" + [guid]::NewGuid())
$bin = "$PSScriptRoot\..\target\debug"
$data = "$fixture\data"
if ($Portable) {
    $bin = "$fixture\portable"
    $data = "$bin\FIREM-Data"
}
$env:FIREM_TEST_DATA = $data
$exe = "$bin\firem-workbench.exe"

function Wait-FiremElement($kind, $pattern, $first = $false) {
    $deadline = [DateTime]::UtcNow.AddSeconds(15)
    do {
        Start-Sleep -Milliseconds 150
        $app.Refresh()
        if ($app.HasExited) { throw "Desktop exited with $($app.ExitCode)" }
        if (!$app.MainWindowHandle) { continue }
        $window = [System.Windows.Automation.AutomationElement]::FromHandle($app.MainWindowHandle)
        $found = $window.FindAll([System.Windows.Automation.TreeScope]::Descendants,
            [System.Windows.Automation.Condition]::TrueCondition) | Where-Object {
            $_.Current.ControlType.ProgrammaticName -eq "ControlType.$kind" -and
            $_.Current.Name -match $pattern -and $_.Current.IsEnabled
        }
        if ($found -and $first) { return $found | Select-Object -First 1 }
        if ($found) { return $found | Select-Object -Last 1 }
    } while ([DateTime]::UtcNow -lt $deadline)
    throw "Missing $kind matching $pattern"
}

function Invoke-FiremButton($pattern) {
    $button = Wait-FiremElement Button $pattern

    $patternObject = $null
    if ($button.TryGetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern, [ref]$patternObject)) {
        $patternObject.Invoke()
    } else {
        $button.GetCurrentPattern([System.Windows.Automation.TogglePattern]::Pattern).Toggle()
    }
}

try {
    if ($Portable) {
        $version = (Get-Content "$PSScriptRoot\src-tauri\tauri.conf.json" -Raw | ConvertFrom-Json).version
        Expand-Archive -LiteralPath "$PSScriptRoot\..\target\distribution\FIREM-$version-portable.zip" -DestinationPath $bin
        if (!(Test-Path "$bin\portable.flag")) { throw "Missing portable marker" }
    }
    New-Item -ItemType Directory "$fixture\work\.git","$fixture\work\api","$fixture\work\web","$data" | Out-Null
    New-Item -ItemType Directory "$fixture\work\api\.venv\Lib\site-packages\sample-1.0.dist-info" | Out-Null
    Set-Content "$fixture\work\api\.venv\pyvenv.cfg" "version = 3.12.0"
    Set-Content "$fixture\work\api\.venv\Lib\site-packages\sample-1.0.dist-info\METADATA" @("Name: sample","Version: 1.0")
    Set-Content "$fixture\work\api\.venv\Lib\site-packages\sample-1.0.dist-info\RECORD" @("sample-1.0.dist-info/METADATA,,","sample-1.0.dist-info/RECORD,,")
    Set-Content "$fixture\work\api\pyproject.toml" @("[project]", "dependencies = ['sample==2.0']")
    Set-Content "$fixture\work\web\package.json" '{}'
    Set-Content "$data\workspace.txt" "$fixture\work" -Encoding utf8BOM
    foreach ($pass in 1,2) {
        if ($pass -eq 2) {
            $request = @{jsonrpc="2.0";id=1;method="v1.preview";params=@{id=$saved;directory="api";scope=".venv";changes=@(@{name="sample";version=$null})}} | ConvertTo-Json -Compress -Depth 6
            $answer = $request | & "$bin\firem-service.exe" "$fixture\work" "$data" | ConvertFrom-Json
            if (!$answer.result.planId) { throw "Preview failed" }
        }
        $timer = [Diagnostics.Stopwatch]::StartNew()
        $app = Start-Process -FilePath $exe -WindowStyle Hidden -PassThru
        try {
            $null = Wait-FiremElement Button "^迁移与更新$"
            Write-Output "Pass $pass ready after $($timer.ElapsedMilliseconds) ms"
            if ($pass -eq 1) {
                $fast = Wait-FiremElement CheckBox "^使用 Everything 加速$"
                $fast.GetCurrentPattern([System.Windows.Automation.TogglePattern]::Pattern).Toggle()
                $nameField = Wait-FiremElement Edit "Everything 实例名"
                $nameField.GetCurrentPattern([System.Windows.Automation.ValuePattern]::Pattern).SetValue("missing-$([guid]::NewGuid())")
                Invoke-FiremButton "^扫描工作区$"
                $null = Wait-FiremElement Text "已使用原生扫描"
                $null = Wait-FiremElement CheckBox '^web$'
                $api = Wait-FiremElement CheckBox '^api$'
                $api.GetCurrentPattern([System.Windows.Automation.TogglePattern]::Pattern).Toggle()
                Invoke-FiremButton '^导入所选 \(1\)$'
                $null = Wait-FiremElement Text '^已导入 1 个组件$'
            }
            Invoke-FiremButton 'work work Python.*1 个组件$'
            $null = Wait-FiremElement Text '^pyproject\.toml$'
            $id = (Wait-FiremElement Text '^[a-f0-9-]{36}$' $true).Current.Name
            if ($pass -eq 2 -and $id -ne $saved) { throw 'Project UUID changed' }
            $saved = $id
            $null = Wait-FiremElement Text '静态检查'
            if ($pass -eq 1) {
                $aiConfig = @{provider="ollama";endpoint="http://127.0.0.1:1/api/chat";model="offline-test";projectLevel=2;modelLevel=2;verified=$true;dailyLimit=1;maxTokens=512}
                $aiRequest = @{jsonrpc="2.0";id=1;method="v1.ai";params=@{id=$saved;action="save";revision="";config=$aiConfig}} | ConvertTo-Json -Compress -Depth 6
                $aiSave = $aiRequest | & "$bin\firem-service.exe" "$fixture\work" "$data" | ConvertFrom-Json
                if ($aiSave.result.level -ne 2) { throw "AI test config failed" }
                Set-Content "$fixture\work\api\app.py" "import sample"
                Invoke-FiremButton '^AI 辅助$'
                Invoke-FiremButton '^模型配置$'
                Invoke-FiremButton '^保存模型配置$'
                $null=Wait-FiremElement Text '已保存项目模型配置'
                $attach=Wait-FiremElement CheckBox '附加选定源码片段'
                $attach.GetCurrentPattern([System.Windows.Automation.TogglePattern]::Pattern).Toggle()
                $file=Wait-FiremElement Edit '相对当前组件的路径'
                $file.GetCurrentPattern([System.Windows.Automation.ValuePattern]::Pattern).SetValue('app.py')
                Invoke-FiremButton '^预览模型请求$'
                $null=Wait-FiremElement CheckBox '允许此次源码外发'
                Invoke-FiremButton '^拒绝发送$'
                $null=Wait-FiremElement Text '已拒绝，未发送数据'
                Invoke-FiremButton '^本地规则诊断$'
                Invoke-FiremButton '^预览修复$'
                $null=Wait-FiremElement Text '已生成离线修复预览'
                Invoke-FiremButton '^拒绝计划$'
                $null=Wait-FiremElement Button '已拒绝'
                Invoke-FiremButton '^新建变更$'
                $field = Wait-FiremElement Edit '^包名$'
                $field.GetCurrentPattern([System.Windows.Automation.ValuePattern]::Pattern).SetValue('sample')
                $field = Wait-FiremElement Edit '^精确版本$'
                $field.GetCurrentPattern([System.Windows.Automation.ValuePattern]::Pattern).SetValue('2.0')
                Invoke-FiremButton '^预览变更$'
                $null = Wait-FiremElement Button '批准并执行'
                Invoke-FiremButton '^拒绝计划$'
                $null = Wait-FiremElement Button '已拒绝'
                Invoke-FiremButton '^快照与方案$'
                $snapshot = Wait-FiremElement Edit '^快照名称$'
                $snapshot.GetCurrentPattern([System.Windows.Automation.ValuePattern]::Pattern).SetValue('基线一')
                Invoke-FiremButton '^保存快照$'
                Invoke-FiremButton '^从此创建方案$'
                $profile = Wait-FiremElement Edit '^方案名称$'
                $profile.GetCurrentPattern([System.Windows.Automation.ValuePattern]::Pattern).SetValue('测试环境')
                Invoke-FiremButton '^保存方案$'
                $null=Wait-FiremElement Button '^切换$'
                Invoke-FiremButton '^运行时与依赖$'
                Invoke-FiremButton '^收藏$'
                $null = Wait-FiremElement Button '^已收藏$'
                $field = Wait-FiremElement Edit '项目标签'
                $field.GetCurrentPattern([System.Windows.Automation.ValuePattern]::Pattern).SetValue('个人，工具')
                Invoke-FiremButton '^保存标签$'
                $null = Wait-FiremElement Text '^标签已保存$'
                Invoke-FiremButton '^关闭详情$'
                New-Item -ItemType Directory "$fixture\work\api\__pycache__" | Out-Null
                Set-Content "$fixture\work\api\app.py" "pass"
                Set-Content "$fixture\work\api\__pycache__\app.cpython-312.pyc" "cache"
                Invoke-FiremButton '^迁移与更新$'
                $null = Wait-FiremElement Button '^选择备份$'
                $null = Wait-FiremElement Button '^选择更新包$'
                Invoke-FiremButton '^后台与自动化$'
                Invoke-FiremButton '^新增规则$'
                $field=Wait-FiremElement Edit '规则名称'
                $field.GetCurrentPattern([System.Windows.Automation.ValuePattern]::Pattern).SetValue('测试定时规则')
                Invoke-FiremButton '^保存规则$'
                $null=Wait-FiremElement Text '测试定时规则'
                Invoke-FiremButton '^托盘后台$'
                $null=Wait-FiremElement Text '文件监听中'
                Invoke-FiremButton '^按需$'
                $null=Wait-FiremElement Text '按需运行'
                Invoke-FiremButton '^MCP 接入$'
                $field=Wait-FiremElement Edit '客户端名称'
                $field.GetCurrentPattern([System.Windows.Automation.ValuePattern]::Pattern).SetValue('IDE test')
                $share=Wait-FiremElement CheckBox '^work$'
                $share.GetCurrentPattern([System.Windows.Automation.TogglePattern]::Pattern).Toggle()
                Invoke-FiremButton '^核对授权'
                Invoke-FiremButton '^确认签发$'
                $null=Wait-FiremElement Edit '一次性显示的令牌'
                Invoke-FiremButton '^已保存，隐藏令牌$'
                Invoke-FiremButton '^撤销授权$'
                Invoke-FiremButton '^确认撤销$'
                $null=Wait-FiremElement Text '已撤销'
                Invoke-FiremButton '^资源中心$'
                $box=Wait-FiremElement CheckBox '__pycache__'
                $box.GetCurrentPattern([System.Windows.Automation.TogglePattern]::Pattern).Toggle()
                Invoke-FiremButton '^预览清理'
                Invoke-FiremButton '^确认清理$'
                $null=Wait-FiremElement Text '已清理选中的缓存'
                if (Test-Path "$fixture\work\api\__pycache__") { throw "Cache cleanup failed" }
                Invoke-FiremButton '^休眠项目$'
                Invoke-FiremButton '^确认休眠$'
                Invoke-FiremButton '^唤醒项目$'
                Invoke-FiremButton '^确认唤醒$'
                $null=Wait-FiremElement Text '项目已唤醒'
                Invoke-FiremButton '^项目库'
                Invoke-FiremButton '^仅看收藏$'
                $null = Wait-FiremElement Button '个人.*工具'
            } else {
                $null = Wait-FiremElement Button '^已收藏$'
                $field = Wait-FiremElement Edit '项目标签'
                if ($field.GetCurrentPattern([System.Windows.Automation.ValuePattern]::Pattern).Current.Value -ne '个人，工具') { throw 'Tags changed' }
                Invoke-FiremButton '^批准并执行$'
                $null = Wait-FiremElement Button '^恢复到变更前$'
                $meta = "$fixture\work\api\.venv\Lib\site-packages\sample-1.0.dist-info\METADATA"
                if (Test-Path $meta) { throw "Approved removal failed" }
                Invoke-FiremButton '^恢复到变更前$'
                Invoke-FiremButton '^确认恢复$'
                $null = Wait-FiremElement Button '已恢复'
                if (!(Test-Path $meta)) { throw "Restore failed" }
                Set-Content "$fixture\work\api\.venv\extra.txt" "local changes"
                Invoke-FiremButton '^快照与方案$'
                Invoke-FiremButton '^比较差异$'
                $null=Wait-FiremElement Text '文件及目录差异'
                Invoke-FiremButton '^切换$'
                Invoke-FiremButton '^确认切换方案$'
                $null=Wait-FiremElement Text '环境已恢复'
                if (Test-Path "$fixture\work\api\.venv\extra.txt") {throw "Profile switch failed"}
                Invoke-FiremButton '^从项目库移除$'
                Invoke-FiremButton '^确认移除$'
                $null = Wait-FiremElement Text '已从项目库移除'
                if (!(Test-Path "$fixture\work\api\pyproject.toml")) { throw 'Source removed' }
            }
            $handle = $app.MainWindowHandle
            if (!$app.CloseMainWindow()) { throw 'Close failed' }
            Start-Sleep -Milliseconds 800
            if ($app.HasExited -or [Firem.Window]::IsWindowVisible($handle)) { throw 'Close to tray failed' }
        } finally {
            if (!$app.HasExited) { Stop-Process -InputObject $app; $app.WaitForExit() }
        }
    }
    Write-Output "Desktop smoke test passed ($saved)"
} finally {
    $env:FIREM_TEST_DATA = $previous
    if ((Test-Path -LiteralPath $fixture) -and (Resolve-Path -LiteralPath $fixture).Path -eq [IO.Path]::GetFullPath($fixture)) {
        Remove-Item -LiteralPath $fixture -Recurse -Force
    }
}
