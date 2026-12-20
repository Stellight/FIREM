# RC7 本地索引查询

在现有工作区与数据目录上使用所有者 JSON-RPC。入口为 `firem-service <工作区> <数据目录>`，每行一个请求。查询仅读取已保存的索引，不扫描工作区。未向 MCP 客户端添加工具或权限。示例中的 UUID 和路径应替换为当前工作区记录。

## 查询项目和依赖

~~~json
{"jsonrpc":"2.0","id":1,"method":"v1.projectSearch","params":{"query":"api 工具","tag":"工具","favorite":true,"kind":"Python","filter":{"name":"requests","mode":"direct"},"page":{"offset":0,"limit":20}}}
{"jsonrpc":"2.0","id":2,"method":"v1.dependencySearch","params":{"filter":{"name":"requests","installed":"2.32.3"}}}
{"jsonrpc":"2.0","id":3,"method":"v1.dependencySearch","params":{"id":"项目UUID","query":"req","filter":{"directory":"api","scope":".venv","mode":"different"}}}
~~~

- `projectSearch` 的 query 按空白拆词，各词均须在项目相对路径、组件搜索字段、技术栈或标签中出现，忽略大小写。可用 tag、kind、favorite 和 sleeping 精确筛选。按收藏优先、项目路径升序返回与 v1.library 相同的卡片字段。传入 filter 时至少一条依赖记录须同时满足其中所有条件。
- `dependencySearch` 跨项目反查要求 filter.name。提供项目 id 后可省略 name，用 query 做包名子串搜索，ASCII 字母忽略大小写，百分号与下划线为普通字符。差异项排在最前，之后是未验证、直接声明和其他依赖，同组按名称和位置排序。结果含项目 id、项目路径、组件目录、运行时标识、检查时间、声明、锁定、安装版本、状态、来源和直接引入方。
- filter 支持 name、installed、status、directory、scope 精确匹配以及 mode。name 使用索引中的完整键，例如 Python 的 `example-pkg` 或 npm 的 `parent/node_modules/child`。mode 可取 all、different、direct、installed、unknown。different 覆盖 missing、mismatch 和 lockMismatch。
- 项目查询、依赖查询、诊断查询共用 page，offset 从 0 开始，limit 默认为 60，可取 1 至 200。响应含 cached、items、total、offset 和 nextOffset。最后一页的 nextOffset 为 null。单次请求在同一 SQLite 读事务内取总数和数据。跨页期间刷新索引可能改变结果，需要从第一页重查。
- CLI 快捷命令 `search 关键词` 和 `uses 依赖名` 返回默认第一页。后续页使用 JSON-RPC。

## 环境详情

~~~json
{"jsonrpc":"2.0","id":4,"method":"v1.environmentSummary","params":{"id":"项目UUID"}}
{"jsonrpc":"2.0","id":5,"method":"v1.diagnostics","params":{"target":{"id":"项目UUID","directory":"api","scope":".venv"},"page":{"limit":60}}}
{"jsonrpc":"2.0","id":6,"method":"v1.dependencyPath","params":{"target":{"id":"项目UUID","directory":"api","scope":".venv"},"name":"urllib3"}}
~~~

- 环境概览提供项目最近检查时间、每个环境的 directory、checkedAt、packageCount、differences 和 runtime。runtime 含 diagnosticCount，省略 constraints 和 diagnostics，环境中省略 packages。无缓存时 environments 为空。
- v1.inspect 可选 summaryOnly=true，保留组件检查结果与快照警告。v1.decide 和 v1.restore 在 includeInspection=true 时也可传 summaryOnly=true 压缩随附检查结果。旧客户端默认保持完整响应。
- 引入路径按已缓存的 via 边反向广度优先查询，返回从直接声明到目标的 path。直接声明返回单元素数组，无法找到时返回空数组。去重防环，最多访问 4,096 个节点，触及限制时 truncated 为 true。
- 参数无效返回 -32602，项目不存在或不在当前工作区返回 -32004，环境或包已失效返回 -32006。
