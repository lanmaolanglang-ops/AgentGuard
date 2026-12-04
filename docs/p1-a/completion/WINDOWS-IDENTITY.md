# Windows 只读身份取证

`core/windows.rs` 使用只读进程句柄和 TOKEN_QUERY，查询进程创建时间、镜像摘要、用户/登录 SID、认证与修改 LUID、完整性 SID、实际组属性、restricting SID、deny-only SID、当前权限属性、过滤状态、提升类型、AppContainer 状态及 mandatory policy。token digest 对这些观测值及 TokenId 编码；查询前后 ModifiedId/TokenId 不一致则拒绝。该证据描述所观测令牌，不证明沙箱或资源隔离。

`removed_privileges` 保持冻结 Schema 所需数组，但不从当前令牌推断历史删除项。没有原始令牌基准时不声明任何移除，额外 evidence 明确记录 `unknown_no_original_token_baseline`。`IsTokenRestricted` 的原有含义保留：它检查 restricting SID；单独的 `TokenHasRestrictions` 记录令牌是否曾被过滤。

`os_boot_id()` 对公开 WMI `Win32_OperatingSystem.LastBootUpTime` 转换后的 UTC ticks 和 `CSName` 派生 UUIDv5。它是来自真实 OS 重启时间的本机启动标识，**不是 Windows 原生 BootIdentifier**。机器名不输出或记录。查询使用固定系统路径 Windows PowerShell、禁 profile、固定常量查询及强命名 .NET System.Management 程序集，不接受用户文本；10 秒超时、失败或不唯一结果均拒绝，不生成随机替代。成功结果只缓存在当前进程内。独立进程测试核对同一启动的派生值相等；本轮未通过实际重启验证变化。机器改名等不一致将导致失配拒绝，而非延续旧授权。

`timestamp_utc()` 调用 GetSystemTime 生成审计展示时间；此墙钟值不替代授权单调截止或启动 epoch。

`parent_identity(pid)` 使用公开 Toolhelp 进程快照读取 Windows 记录的父 PID，先保留子进程身份，再枚举父关系，要求父创建时间不晚于子进程并重验双方存活、创建时间、令牌和镜像。返回的父身份继续保留真实进程句柄，供 UI bridge 连接生命周期重验。真实新建子进程测试与 PID 0/无效 PID 拒绝测试已通过。该关系用于候选登记的 UI bridge 路由；同主体有权通过扩展进程启动属性指定父进程时，不能将它视作抗同主体任意操控的安全隔离。

`handle_granted_access(BorrowedHandle)` 从已加载的 `ntdll.dll` 动态解析官方公开的 `NtQueryObject`，只查询 `ObjectBasicInformation` 的 `PUBLIC_OBJECT_BASIC_INFORMATION.GrantedAccess`。不将 `GENERIC_READ` 请求值或映射常量冒充 OS 观测值。缺符号、NT 错误或返回结构尺寸变化均拒绝；不查询私有信息类，不改变句柄、令牌或文件权限。独立只读/只写文件句柄测试已验证返回值区别及实际读写位。调用方负责校验允许掩码并在 manifest 中记录真实值。

2026-12-04 已实际读取的 Microsoft 官方说明：

- [Win32_OperatingSystem](https://learn.microsoft.com/en-us/windows/win32/cimwin32prov/win32-operatingsystem)：LastBootUpTime 是系统最近重启时间；CSName 是所属计算机名称。
- [TOKEN_GROUPS](https://learn.microsoft.com/en-us/windows/win32/api/winnt/ns-winnt-token_groups)：deny-only 属性为 `0x10`，参与拒绝 ACE 检查。
- [TOKEN_INFORMATION_CLASS](https://learn.microsoft.com/en-us/windows/win32/api/winnt/ne-winnt-token_information_class)：RestrictedSids、Privileges、HasRestrictions 等返回实际令牌信息。
- [IsTokenRestricted](https://learn.microsoft.com/en-us/windows/win32/api/securitybaseapi/nf-securitybaseapi-istokenrestricted)：没有 restricting SID 时，即使令牌经过过滤也可返回 false。
- [NtQueryObject](https://learn.microsoft.com/en-us/windows/win32/api/winternl/nf-winternl-ntqueryobject)：公开 basic information 中的实际访问掩码与返回长度，并要求动态链接到 Ntdll.dll；实现不假设静态导入可用。

当前开发边界：只读观测、固定配方合成控制链；未创建限制令牌、改变安全主体、提升能力标志或宣称 OS 隔离。
