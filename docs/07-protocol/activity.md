# RC8 操作记录与计划复核

现有本地所有者 JSON-RPC 接口。没有新增 MCP 授权、数据库迁移或自动执行入口。

## 分页查询

~~~json
{"jsonrpc":"2.0","id":1,"method":"v1.activity","params":{"id":"项目UUID","kind":"snapshot","status":"pending","page":{"offset":0,"limit":20}}}
{"jsonrpc":"2.0","id":2,"method":"v1.activity","params":{"kind":"automation","ruleId":"规则标识","status":"failed"}}
~~~

- 参数均可省略。默认查询当前工作区，指定 id 后只返回当前项目的记录。全局盘点任务仅出现在工作区查询。kind 可取 snapshot、resources 或 automation。status 精确匹配当前状态，ruleId 仅用于自动化。依赖变更仍由 v1.history 管理。
- 返回 cached、items、total、offset、nextOffset。页大小默认 60，范围 1 至 200。时间为 Unix 秒。按创建时间倒序，同秒按类别、表内记录号倒序稳定排列。单次请求读取同一事务与同一过期判断时间。记录增删时从首屏刷新。
- 每条记录包含 kind、id、status、created。恢复记录另有 planId、directory、scope、operation、snapshotId、label、checkpoint。资源记录含 planId、operation、expiresAt。自动化记录含 jobId、ruleId、label、directory、trigger、started、finished 和 note。无对应值的字段为 null。历史仅覆盖当前数据库保留的记录。
- 查询不启动工作进程，不初始化自动化设置，不读取快照文件或盘点磁盘。列表中的 pending 仅表示计划状态，执行前仍要复核现场。

## 恢复和资源审批

~~~json
{"jsonrpc":"2.0","id":3,"method":"v1.snapshot","params":{"action":"review","id":"项目UUID","directory":"api","scope":".venv","planId":"计划UUID"}}
{"jsonrpc":"2.0","id":4,"method":"v1.resources","params":{"action":"list","id":"项目UUID"}}
{"jsonrpc":"2.0","id":5,"method":"v1.resources","params":{"action":"review","id":"项目UUID","planId":"计划UUID"}}
~~~

1. preview 创建计划。review 复用原计划标识，不创建第二份计划，也不延长有效期。快照复核重新读取目标、方案与现场基线，返回 diff。资源复核按保存的请求重新检查共享引用、允许范围、内容指纹与目录，返回原操作和 items。失败后请核对现场并重新预览。
2. 显式决定时调用相同方法，action 改为 decide，使用复核的标识并传入布尔值 approve。服务再次验证状态和基线。资源接口兼容旧版只传 planId 的客户端，提供 id 时还要匹配原项目。有效期为创建后 900 秒，超时的待审批资源计划在列表中显示 expired。资源执行遇到基线过期会记录 stale。
3. 快照恢复与资源唤醒成功后可传 includeInspection=true 同时接收 inspection，搭配 summaryOnly=true 省略依赖和诊断明细。自动复查失败时返回 inspectionWarning，先核对操作状态，避免重复审批。恢复成功的 checkpoint 标识保护快照。
4. 资源 list 的 id 可选。返回 projects、uniqueBytes 和 cleanableBytes。仍对整个工作区检查目录边界、重定向与硬链接，最后筛选项目。uniqueBytes 是当前盘点按工作区去重归属的字节数，cleanableBytes 是允许清理的缓存逻辑字节数，不保证物理释放量。

## 后台任务

v1.automation 的 cancel 除 jobId 外可携带项目 id 和 ruleId，所有条件必须匹配同一条排队任务。retry 需当前 revision、ruleId 和失败或中断的 jobId。重新入队前检查项目、组件、收藏条件和休眠状态。工作区级盘点只接受其工作区任务。现有 list、run 和规则编辑协议保留。

## RC10 中断核对

快照与资源的 decide 成功和拒绝响应均含 planId 和 status。自动化的 save、run、retry、cancel 返回与 list 相同的工作区报告，status 是后台状态对象。

若进程退出后记录仍为 applying，可在项目操作记录中选择「核对中断状态」。本地所有者调用 v1.snapshot 或 v1.resources，传入 action=reconcile、项目 id、planId、confirm=true。服务尝试获取数据目录中的项目独占锁，执行中或无法取得锁时返回 -32102。不匹配当前工作区、项目、计划或执行状态时拒绝更新。

成功返回原 planId 与 status=interrupted。操作仅改变计划记录，保留保护快照和目录现场。中断可能发生在文件切换前或切换后。请先核实当前环境与保护快照，或在资源中心重新盘点，再生成新的恢复或唤醒计划。
