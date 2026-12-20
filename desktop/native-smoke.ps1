# Exercise only controls belonging to a fresh portable fixture.
param([switch]$NativeOnly,[switch]$FromBuild,[ValidateSet("debug","release")][string]$BuildProfile="release",[string]$NpmCache)
$ErrorActionPreference='Stop'
$PSNativeCommandUseErrorActionPreference=$true
Add-Type -AssemblyName UIAutomationClient,UIAutomationTypes,UIAutomationClientsideProviders
$table=[UIAutomationClientsideProviders.UIAutomationClientSideProviders]::ClientSideProviderDescriptionTable
try { [System.Windows.Automation.ClientSettings]::RegisterClientSideProviders($table) }
catch [NullReferenceException] { [System.Windows.Automation.ClientSettings]::RegisterClientSideProviders($table) }
if (!('FiremTreeMeter' -as [type])) { Add-Type -Path "$PSScriptRoot\tests\TreeMeter.cs" }
function Wait-NativeElement([string]$Name,[switch]$Button) {
    $deadline=[DateTime]::UtcNow.AddSeconds(12)
    $pidCondition=[System.Windows.Automation.PropertyCondition]::new([System.Windows.Automation.AutomationElement]::ProcessIdProperty,$app.Id)
    $nameCondition=[System.Windows.Automation.PropertyCondition]::new([System.Windows.Automation.AutomationElement]::NameProperty,$Name)
    do {
        if($app.HasExited){throw "Unexpected exit $($app.ExitCode)"}
        $windows=[System.Windows.Automation.AutomationElement]::RootElement.FindAll([System.Windows.Automation.TreeScope]::Children,$pidCondition)
        foreach($win in $windows){
            try {
                foreach($el in $win.FindAll([System.Windows.Automation.TreeScope]::Descendants,$nameCondition)) {
                    if($Button -and $el.Current.ControlType -ne [System.Windows.Automation.ControlType]::Button){continue}
                    if($el.Current.IsEnabled -and !$el.Current.IsOffscreen){return $el}
                }
            } catch [System.Windows.Automation.ElementNotAvailableException] {}
        }
        Start-Sleep -Milliseconds 60
    } while([DateTime]::UtcNow -lt $deadline)
    foreach($win in $windows){
        Write-Warning $win.Current.Name
        $win.FindAll([System.Windows.Automation.TreeScope]::Descendants,[System.Windows.Automation.Condition]::TrueCondition) |
            Select-Object -First 110 | ForEach-Object { Write-Warning $_.Current.Name }
    }
    throw "Missing $Name"
}
function Invoke-FixtureRequest($method,$arguments) {
    $reply=@{jsonrpc="2.0";method="v1.$method";id=1;params=$arguments} | ConvertTo-Json -Depth 12 -Compress |
        & "$bin\firem-service.exe" $root $data | ConvertFrom-Json
    if($reply.error){throw $reply.error.message}
    return $reply.result
}
function Invoke-NativeButton([string]$Name) {
    $el=Wait-NativeElement $Name -Button
    $el.GetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern).Invoke()
}
$fixture=Join-Path ([IO.Path]::GetTempPath()) ("firem-native-"+[guid]::NewGuid())
$bin="$fixture\portable"
$data="$bin\FIREM-Data"
$root="$fixture\测试 工作区"
$version=(Get-Content "$PSScriptRoot\..\VERSION" -Raw).Trim()
try {
    $archive="$PSScriptRoot\..\target\distribution\FIREM-$version-portable.zip"
    if ($FromBuild) {
        New-Item -ItemType Directory $bin|Out-Null
        foreach ($file in "firem-desktop.exe","firem-service.exe") { Copy-Item -LiteralPath "$PSScriptRoot\..\target\$BuildProfile\$file" -Destination $bin }
        New-Item -ItemType File "$bin\portable.flag"|Out-Null
    } elseif ($NativeOnly) {
        # A deliberately minimal fixture, with no Tauri binary or WebView2 loader.
        New-Item -ItemType Directory $bin | Out-Null
        $zip=[IO.Compression.ZipFile]::OpenRead($archive)
        try {
            foreach($name in 'firem-desktop.exe','firem-service.exe','portable.flag') {
                [IO.Compression.ZipFileExtensions]::ExtractToFile($zip.GetEntry($name),"$bin\$name")
            }
        } finally { $zip.Dispose() }
    } else { Expand-Archive -LiteralPath $archive -DestinationPath $bin }
    if (!(Test-Path "$bin\portable.flag")) {throw 'Missing portable marker'}
    New-Item -ItemType Directory $data,"$root\api","$root\web","$root\.git"|Out-Null
    Set-Content "$data\workspace.txt" $root -Encoding utf8BOM
    $info="$root\api\.venv\Lib\site-packages\sample-1.0.dist-info"
    New-Item -ItemType Directory $info | Out-Null
    Set-Content "$root\api\.venv\pyvenv.cfg" "version = 3.12.0"
    Set-Content "$info\METADATA" @("Name: sample","Version: 1.0")
    Set-Content "$info\RECORD" @("sample-1.0.dist-info/METADATA,,","sample-1.0.dist-info/RECORD,,")
    Set-Content "$root\api\pyproject.toml" @("[project]", "dependencies = ['sample==2.0']")
    Set-Content "$root\web\package.json" '{"dependencies":{"demo":"^1.0.0"}}'
    if($NpmCache) {
        Copy-Item -LiteralPath $NpmCache -Destination "$data\npm-cache" -Recurse
        New-Item -ItemType Directory "$data\wheels"|Out-Null
        python -B -c "from pathlib import Path; import sys; sys.path.insert(0,sys.argv[1]); from changes_smoke import wheel; wheel(Path(sys.argv[2]),'1.0.0')" "$PSScriptRoot\..\crates\service\tests" "$data\wheels"
    }
    $app=[Diagnostics.Process]::Start("$bin\firem-desktop.exe")
    $meter=[FiremTreeMeter]::new($app.Id)
    $null=Wait-NativeElement '工作区已就绪'
    Invoke-NativeButton '切换侧栏'
    Invoke-NativeButton '切换侧栏'
    Invoke-NativeButton '扫描工作区'
    $all=Wait-NativeElement '全选当前结果'
    $all.GetCurrentPattern([System.Windows.Automation.TogglePattern]::Pattern).Toggle()
    Invoke-NativeButton '导入所选 (2)'
    $null=Wait-NativeElement '已导入 2 个组件'
    Invoke-NativeButton '测试 工作区'
    Invoke-NativeButton '收藏'
    $null=Wait-NativeElement '已收藏'
    $field=Wait-NativeElement '项目标签'
    $field.GetCurrentPattern([System.Windows.Automation.ValuePattern]::Pattern).SetValue("工具，开发")
    Invoke-NativeButton '保存标签'
    $null=Wait-NativeElement '标签已保存'
    Invoke-NativeButton '重新识别环境'
    $null=Wait-NativeElement '环境与依赖已刷新'
    Invoke-NativeButton '环境与依赖'
    $null=Wait-NativeElement '约束不符'
    $query=Wait-NativeElement '依赖名称'
    $query.GetCurrentPattern([System.Windows.Automation.ValuePattern]::Pattern).SetValue('SAMPLE')
    $null=Wait-NativeElement 'sample'
    foreach($decision in 'blocked','stale','failed','拒绝变更','批准并执行') {
        Invoke-NativeButton '新建变更'
        $lines=Wait-NativeElement '变更内容'
        $lines.GetCurrentPattern([System.Windows.Automation.ValuePattern]::Pattern).SetValue($(if($decision -eq 'blocked'){'-absent'}else{'-sample'}))
        Invoke-NativeButton '生成预览'
        if($decision -eq 'blocked'){
            $null=Wait-NativeElement '阻断    absent 没有可应用的版本变化'
            $win=[System.Windows.Automation.AutomationElement]::FromHandle($app.MainWindowHandle)
            $approve=$win.FindFirst([System.Windows.Automation.TreeScope]::Descendants,[System.Windows.Automation.PropertyCondition]::new([System.Windows.Automation.AutomationElement]::AutomationIdProperty,'Approve'))
            if(!$approve -or $approve.Current.IsEnabled){throw 'Blocked approval enabled'}
            Invoke-NativeButton '拒绝变更'
            $null=Wait-NativeElement '变更已拒绝'
            Invoke-NativeButton '环境与依赖'
            continue
        }
        $null=Wait-NativeElement '批准并执行'
        if($decision -eq 'stale'){
            Set-Content "$info\other.txt" "External update"
            Invoke-NativeButton '批准并执行'
            $null=Wait-NativeElement '计划已过期或环境已改变，请刷新并重新预览'
            if(!(Test-Path "$info\METADATA")){throw 'Stale plan applied'}
            Invoke-NativeButton '环境与依赖'
            continue
        }
        if($decision -eq 'failed'){
            Invoke-NativeButton '批准并执行'
            $null=Wait-NativeElement '执行失败'
            if(!(Test-Path "$info\METADATA")){throw 'Failed change damaged installation'}
            Remove-Item -LiteralPath "$info\other.txt"
            Invoke-NativeButton '环境与依赖'
            continue
        }
        if(!(Test-Path "$info\METADATA")){throw 'Preview modified installation'}
        Invoke-NativeButton $decision
        if($decision -eq '拒绝变更'){
            $null=Wait-NativeElement '变更已拒绝'
            if(!(Test-Path "$info\METADATA")){throw 'Rejection modified installation'}
            Invoke-NativeButton '环境与依赖'
        }
    }
    $null=Wait-NativeElement '变更已执行'
    if(Test-Path "$info\METADATA"){throw 'Approval did not apply'}
    Invoke-NativeButton '恢复到变更前'
    Invoke-NativeButton '取消'
    if(Test-Path "$info\METADATA"){throw 'Cancellation restored installation'}
    Invoke-NativeButton '恢复到变更前'
    Invoke-NativeButton '确认恢复'
    $null=Wait-NativeElement '环境已恢复'
    if((Get-Content "$info\METADATA") -notcontains 'Version: 1.0'){throw 'Restore failed'}
    Invoke-NativeButton '变更历史'
    $null=Wait-NativeElement '项目变更记录    ·    5'
    Invoke-NativeButton '环境与依赖'
    Invoke-NativeButton '选择环境'
    $node=Wait-NativeElement 'web    /    Node.js    node_modules'
    $node.GetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern).Invoke()
    $null=Wait-NativeElement 'demo'
    if($NpmCache) {
        foreach($pkg in 'picocolors==1.1.0','demopkg==1.0.0') {
            if($pkg.StartsWith('demopkg')){
                Invoke-NativeButton '选择环境'
                $py=Wait-NativeElement 'api    /    Python    .venv'
                $py.GetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern).Invoke()
                $null=Wait-NativeElement 'sample'
                $marker="$root\api\.venv\Lib\site-packages\demopkg-1.0.0.dist-info\METADATA"
            } else {$marker="$root\web\node_modules\picocolors\package.json"}
            Invoke-NativeButton '新建变更'
            $lines=Wait-NativeElement '变更内容'
            $lines.GetCurrentPattern([System.Windows.Automation.ValuePattern]::Pattern).SetValue($pkg)
            Invoke-NativeButton '生成预览'
            Invoke-NativeButton '批准并执行'
            $null=Wait-NativeElement '变更已执行'
            if(!(Test-Path $marker)){throw "Missing $pkg"}
            "Offline $pkg cumulative tree peak $($meter.Peak) including desktop $($meter.RootAtPeak)"
            Invoke-NativeButton '恢复到变更前'
            Invoke-NativeButton '确认恢复'
            $null=Wait-NativeElement '环境已恢复'
            if(Test-Path $marker){throw "Restore left $pkg"}
            Invoke-NativeButton '环境与依赖'
        }
    }
    $pidOfProject=(Invoke-FixtureRequest 'list' @{}).components[0].id
    $access=Invoke-FixtureRequest 'mcp' @{action='issue';projects=@($pidOfProject);label='RC9 fixture';confirm=$true;days=1;dependencies=$true}
    $ai=Invoke-FixtureRequest 'ai' @{id=$pidOfProject;action='get'}
    $ai.config.projectLevel=1
    $null=Invoke-FixtureRequest 'ai' @{id=$pidOfProject;action='save';revision=$ai.revision;config=$ai.config}
    $null=Invoke-FixtureRequest 'ai' @{id=$pidOfProject;action='preview';selection=@{directory='api';scope='.venv'}}
    Invoke-NativeButton '权限与服务'
    $null=Wait-NativeElement '检查迁移备份'
    $null=Wait-NativeElement '验证更新包'
    Invoke-NativeButton 'AI 审批'
    Invoke-NativeButton '拒绝请求'
    Invoke-NativeButton '确认拒绝'
    $null=Wait-NativeElement 'AI 请求已拒绝'
    Invoke-NativeButton 'MCP 授权'
    Invoke-NativeButton '撤销项目授权'
    Invoke-NativeButton '取消操作'
    $before=Invoke-FixtureRequest 'workspaceStatus' @{id=$pidOfProject}
    if($before.mcp.active -ne 1 -or $before.ai.pending -or $before.ai.used){throw 'Unexpected project permissions'}
    Invoke-NativeButton '撤销项目授权'
    Invoke-NativeButton '确认撤销'
    $null=Wait-NativeElement '已撤销此项目授权'
    Invoke-NativeButton 'MCP 审计'
    $null=Wait-NativeElement '本项目记录    ·    2'
    $after=Invoke-FixtureRequest 'workspaceStatus' @{id=$pidOfProject}
    if($after.mcp.active -or $after.background.configured){throw 'Grant remained or service initialized'}
    'Workspace status, AI rejection without sending, scoped revoke and audit passed'
    Invoke-NativeButton '项目概览'
    Invoke-NativeButton 'AI 辅助'
    Invoke-NativeButton '本地诊断'
    $null=Wait-NativeElement '诊断结果    ·    修复建议需另行审批'
    Invoke-NativeButton '重新读取'
    Invoke-NativeButton '预览外发内容'
    Invoke-NativeButton '拒绝外发'
    $null=Wait-NativeElement '已拒绝外发'
    Invoke-NativeButton '返回工作区'
    Invoke-NativeButton '快照与方案'
    $field=Wait-NativeElement '快照或方案名称'
    $field.GetCurrentPattern([System.Windows.Automation.ValuePattern]::Pattern).SetValue('RC10')
    Invoke-NativeButton '保存完整快照'
    $null=Wait-NativeElement '快照与方案已更新'
    Invoke-NativeButton '对比差异'
    Invoke-NativeButton '返回快照'
    Invoke-NativeButton '预览恢复'
    Invoke-NativeButton '拒绝计划'
    $null=Wait-NativeElement '恢复快照 · 已拒绝'
    'Native AI local advice, outbound rejection, snapshot creation, comparison and plan handoff passed'
    $slot=@{id=$pidOfProject;directory='api';scope='.venv'}
    $sampleFile="$root\api\.venv\rc8.txt"
    Set-Content $sampleFile 'initial'
    $snap=Invoke-FixtureRequest 'snapshot' ($slot+@{action='save';name='RC8'})
    Set-Content $sampleFile 'changed'
    $null=Invoke-FixtureRequest 'snapshot' ($slot+@{action='preview';snapshotId=$snap.snapshotId})
    Invoke-NativeButton '操作记录'
    Invoke-NativeButton '恢复快照 · 待审批'
    Invoke-NativeButton '批准计划'
    Invoke-NativeButton '返回复核'
    if((Get-Content $sampleFile) -ne 'changed'){throw 'Review modified environment'}
    Invoke-NativeButton '批准计划'
    Invoke-NativeButton '确认执行计划'
    $null=Wait-NativeElement '恢复快照 · 已恢复'
    if((Get-Content $sampleFile) -ne 'initial'){throw 'Snapshot restore failed'}
    Set-Content "$root\api\check.py" 'pass'
    New-Item -ItemType Directory "$root\api\__pycache__"|Out-Null
    $cacheFile="$root\api\__pycache__\check.cpython-312.pyc"
    Set-Content $cacheFile 'cache'
    foreach($decision in '拒绝计划','批准计划'){
        $null=Invoke-FixtureRequest 'resources' @{id=$pidOfProject;action='preview';operation='clean';items=@(@{directory='api';scope='__pycache__'})}
        Invoke-NativeButton '刷新记录'
        Invoke-NativeButton '清理缓存 · 待审批'
        Invoke-NativeButton $decision
        if($decision -eq '批准计划'){
            Invoke-NativeButton '确认执行计划'
            $null=Wait-NativeElement '清理缓存 · 已完成'
            if(Test-Path $cacheFile){throw 'Cache remained after approval'}
        } else {
            $null=Wait-NativeElement '清理缓存 · 已拒绝'
            if(!(Test-Path $cacheFile)){throw 'Cache removed without approval'}
        }
    }
    $old=Invoke-FixtureRequest 'automation' @{action='list'}
    $old.settings.mode='service'
    $saved=Invoke-FixtureRequest 'automation' @{action='save';settings=$old.settings;revision=$old.revision}
    $rule=$saved.settings.rules[0]
    $null=Invoke-FixtureRequest 'automation' @{action='run';ruleId=$rule.id;revision=$saved.revision}
    Invoke-NativeButton '刷新记录'
    Invoke-NativeButton "$($rule.name) · 排队中"
    Invoke-NativeButton '取消排队任务'
    $null=Wait-NativeElement "$($rule.name) · 已取消"
    'Snapshot review, approval, restore, cache rejection and cleanup, queued job cancellation passed'
    Invoke-NativeButton '关闭详情'
    Invoke-NativeButton '资源中心'
    $null=Wait-NativeElement '预览休眠'
    Invoke-NativeButton '返回工作区'
    Invoke-NativeButton 'MCP 接入'
    $null=Wait-NativeElement '签发只读令牌'
    Invoke-NativeButton '返回工作区'
    Invoke-NativeButton '后台与自动化'
    Invoke-NativeButton '新建规则'
    $field=Wait-NativeElement '规则名称'
    $field.GetCurrentPattern([System.Windows.Automation.ValuePattern]::Pattern).SetValue('RC10')
    Invoke-NativeButton '保存规则'
    $null=Wait-NativeElement '自动化设置已保存'
    $rules=(Invoke-FixtureRequest 'automation' @{action='list'}).settings.rules
    if(@($rules | Where-Object name -eq 'RC10').Count -ne 1){throw 'Rule missing or duplicated'}
    Invoke-NativeButton '返回工作区'
    Invoke-NativeButton '迁移与更新'
    $null=Wait-NativeElement '预览迁移'
    Invoke-NativeButton '返回工作区'
    'Native resources, MCP, automation rule save and migration navigation passed'
    Invoke-NativeButton '项目库'
    Invoke-NativeButton '仅看收藏'
    $inputField=Wait-NativeElement '搜索项目'
    $pattern=$inputField.GetCurrentPattern([System.Windows.Automation.ValuePattern]::Pattern)
    $pattern.SetValue("开发")
    $null=Wait-NativeElement '测试 工作区'
    $pattern.SetValue("missing-project")
    $null=Wait-NativeElement '没有匹配的结果'
    Invoke-NativeButton '清空搜索'
    $null=Wait-NativeElement '测试 工作区'
    $project=(& "$bin\firem-service.exe" $root $data list | ConvertFrom-Json).components
    if ($project.Count -ne 2 -or !$project[0].favorite -or $project[0].tags -notcontains '开发') { throw "Invalid grouped project" }
    $report=& "$bin\firem-service.exe" $root $data dependencies $project[0].id | ConvertFrom-Json
    if (!$report.checkedAt -or !$report.environments.Count) {throw "Environment refresh failed"}
    & {
        Invoke-NativeButton '测试 工作区'
        Invoke-NativeButton '从项目库移除'
        $dialog=Wait-NativeElement '确认移除'
        $yes=$dialog.FindFirst([System.Windows.Automation.TreeScope]::Descendants,
            [System.Windows.Automation.PropertyCondition]::new([System.Windows.Automation.AutomationElement]::AutomationIdProperty,'6'))
        $yes.GetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern).Invoke()
        $null=Wait-NativeElement '已从项目库移除，源码与环境已保留'
        $remaining=(& "$bin\firem-service.exe" $root $data list | ConvertFrom-Json).components
        if($remaining.Count -or !(Test-Path "$info\METADATA") -or !(Test-Path "$root\api\pyproject.toml")){
            throw 'Project removal failed to preserve files or clear index'
        }
        'Project removal preserved source and environment'
    }
    $meter.Dispose()
    "Processes at peak $($meter.PeakDetails)"
    if ($meter.Error -or !$meter.Samples -or $meter.Peak -ge 200000000) {throw "Native memory gate failed $($meter.Error) $($meter.Peak)"}
    "Peak tree private bytes {0:N1} MB, up to {1} processes" -f ($meter.PeakPrivateBytes/1000000),$meter.MaxProcesses
    "Native scan, import, favorite, tags, diagnostics, reject, apply and restore passed, tree peak {0:N1} MB ({1} samples)" -f ($meter.Peak/1000000),$meter.Samples
    Invoke-NativeButton '退出 FIREM'
    if(!$app.WaitForExit(8000) -or $app.ExitCode){throw "Exit failed"}
    'Standalone native fixture passed'
} finally {
    if ($meter) { $meter.Dispose() }
    foreach($p in @($app)) {
        if ($p -and !$p.HasExited -and $p.Path.StartsWith("$bin\")) { Stop-Process -InputObject $p; $p.WaitForExit() }
    }
    if ((Test-Path -LiteralPath $fixture) -and (Resolve-Path -LiteralPath $fixture).Path -eq [IO.Path]::GetFullPath($fixture)) {
        Remove-Item -LiteralPath $fixture -Recurse -Force
    }
}
