# RC9 权限、维护和后台状态

这些是本地所有者接口。MCP 客户端仍只能调用原有只读工具。启动服务时若携带 MCP 令牌，仍需显式使用 MCP 模式。

## 状态与权限记录

~~~json
{"jsonrpc":"2.0","id":1,"method":"v1.workspaceStatus","params":{"id":"项目UUID"}}
{"jsonrpc":"2.0","id":2,"method":"v1.accessLog","params":{"kind":"ai","id":"项目UUID","status":"pending","page":{"limit":20,"offset":0}}}
{"jsonrpc":"2.0","id":3,"method":"v1.accessLog","params":{"kind":"grants","id":"项目UUID"}}
{"jsonrpc":"2.0","id":4,"method":"v1.accessLog","params":{"kind":"mcp","clientId":"客户端UUID"}}
~~~

- v1.workspaceStatus 在同一次读取事务中汇总 maintenance、background、mcp 和 ai。id 可选。省略时 ai 为空，mcp 统计工作区有有效授权的客户端。指定时仅统计该项目授权，另有模型名、提供商、有效级别、过去 24 小时的请求用量与待审批数量。维护和后台状态始终按工作区统计。命令行 `firem-service <工作区> <数据目录> status` 返回不指定项目时的结果。
- v1.accessLog 支持 [RC7 分页参数](queries.md)，按时间倒序，同秒按记录号倒序。kind 为 ai、grants 或 mcp。status 精确匹配。ai 和 grants 必须给出当前工作区项目 id。grants 与 mcp 还可按 clientId 筛选。未关联项目的 MCP 拒绝记录只在工作区审计中可见。
- ai 返回最近 90 天内的审批元数据，包括计划标识、模型、级别、是否涉及源码、请求时间与用量。超过 600 秒的待审批计划显示 expired。grants 反映尚有关联的客户端，mcp 展示历史授权动作和工具调用结果。列表不返回密钥、令牌、摘要、请求正文、工具输入或源码。

## AI 复核与 MCP 撤权

~~~json
{"jsonrpc":"2.0","id":5,"method":"v1.ai","params":{"action":"review","id":"项目UUID","planId":"计划UUID","selection":{"directory":"api","scope":".venv"}}}
{"jsonrpc":"2.0","id":6,"method":"v1.mcp","params":{"action":"revokeProject","id":"项目UUID","clientId":"客户端UUID","confirm":true}}
~~~

- AI review 需要原 selection，包括原有的源码范围。服务重新检查配置、权限、额度、上下文和有效期，复核成功返回原预览内容和 expiresAt。此响应可能含用户选定的源码，应仅在当前审批界面展示。复核不保存新计划、不续期、不发送模型请求。批准仍需 decide 和原 selection，含源码时另需 approveSource=true。拒绝只需传项目、计划标识及 approve=false。
- MCP revokeProject 在同一事务中删除一个项目授权并记录 revoke_project。其他项目保留，最后一个授权移除后客户端不再可用。原 revoke 仍用于停用整个客户端。重复撤权或跨工作区请求失败。

## 后台与迁移

~~~json
{"jsonrpc":"2.0","id":7,"method":"v1.automation","params":{"action":"status"}}
{"jsonrpc":"2.0","id":8,"method":"v1.maintenance","params":{"op":"status"}}
{"jsonrpc":"2.0","id":9,"method":"v1.maintenance","params":{"op":"inspectBackup","path":"D:\\Backups\\FIREM.json"}}
~~~

- automation 的 status 不建立默认规则、不抢占工作进程锁、不恢复作业。mode 为目标模式，worker 为上次报告的工作进程模式。15 秒内有工作进程心跳时 online 为真。state 可为 manual、online、offline、stale、switching。心跳超时时 watching 为假。queued、running、failed 为现有记录数量，failed 包含中断。nextDue 只考虑非手动模式中已启用的定时规则。实际 Windows 服务账户预检继续使用 service-check。
- maintenance 的 status 返回项目数、休眠数、导出条件、空目标条件、规则导入条件、当前版本与更新密钥模式。文件无需作为该操作的输入。
- inspectBackup 在 16 MiB 范围内检查备份格式、项目标识、相对路径、组件归属、标签与规则结构，不扫描目标目录或提交变更，不发放迁移令牌。输出汇总和 requiresPreview。真实导入仍须 preview 检查映射和本地证据，再通过 apply 显式确认。preview 与 apply 增加 summary，含项目、组件、冲突项目数、副本选项和规则选项。
- verify 按当前构建的更新密钥验证同名 .sig 和包文件，成功后额外返回 platform、size、package 和 relation。relation 为 older、same 或 newer。测试密钥结果由 testKey 标明。接口不下载或执行安装包。
