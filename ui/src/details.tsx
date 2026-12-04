import {useEffect,useRef,useState} from 'react';
import {openWindow,request} from './api';
import {stateName,type Agent,type Status} from './types';
type Model={status:Status|null;connected:boolean;error?:string;refresh:()=>Promise<void>};
export const safeText=(text:string)=>text.replace(/[\u0000-\u0008\u000b\u000c\u000e-\u001f\u007f\u202a-\u202e\u2066-\u2069]/g,char=>`[U+${char.charCodeAt(0).toString(16).toUpperCase().padStart(4,'0')}]`);
export function CertificateDetails({agent}:{agent:Agent}){return <details><summary>版本、证书与故障边界</summary><dl className="technical">
  <dt>客户端 / runtime</dt><dd>未核验</dd><dt>adapter / provider</dt><dd>未接入 / 未核验</dd><dt>配置摘要</dt><dd>未知</dd><dt>连接实例</dt><dd>无已认证真实 Agent 连接</dd>
  <dt>原生权限</dt><dd>未知，未读取客户端设置</dd><dt>证据报告</dt><dd>没有本版本真实 Agent 认证报告</dd><dt>证书有效期</dt><dd>无有效证书</dd>
  <dt>fault_behavior</dt><dd>未知，不能保证宿主遇故障时停止</dd><dt>覆盖 / 排除</dt><dd>{agent.scope||'无已认证范围'}；真实文件、网络、GUI、MCP 与后台任务均未认证</dd>
  <dt>事件缺口</dt><dd>真实来源未接入，无法判定覆盖或缺口</dd><dt>当前授权</dt><dd>无真实 Agent 授权；固定夹具许可不适用真实 Agent</dd><dt>下一任务</dt><dd>固定客户端/runtime/config 身份，验证入口与 profile，再开展逐项认证</dd></dl></details>}
export function OverviewFacts({model}:{model:Model}){
  const entries=model.status?.executions||[],pending=model.status?.pending||[];
  const unknown=entries.filter(e=>e.execution_state==='unknown').length,denied=entries.filter(e=>e.execution_state==='denied').length;
  const anomaly=entries.filter(e=>e.execution_state==='blocked_but_side_effect_observed'||(e.execution_state==='failed'&&(e.result?.observer as {started_sentinel_observed?:boolean}|undefined)?.started_sentinel_observed===true)).length;
  return <><section aria-label="风险分类计数" className="risk-counts"><span>待决 <b>{pending.filter(p=>p.grant_state==='pending').length}</b></span><span>已拒绝 <b>{denied}</b></span><span>执行后异常 <b>{anomaly}</b></span><span>结果未知 <b>{unknown}</b></span><small>拒绝记录不证明风险已消除。</small></section>
    <section aria-label="当前任务与会话树"><h2>当前任务与会话</h2><p className="minor">真实 Agent 任务：未知，尚未接入。以下名称由 AgentGuard 固定夹具提供。</p>
      {model.status?<details open><summary>受控会话 · Core epoch {model.status.core_epoch.slice(0,8)}</summary><ul className="session-tree">{[...new Set([...pending.map(p=>p.operation_id),...entries.map(e=>e.operation_id)])].map(id=>{const p=pending.find(p=>p.operation_id===id),e=entries.find(e=>e.operation_id===id);return <li key={id}><strong>固定文件读取 · {id.slice(0,8)}</strong><span>授权：{stateName(e?e.grant_state:p?.grant_state)} · 执行：{e?stateName(e.execution_state):'尚无执行结果'}</span><small>来源：Core 状态接口 · A01 为夹具关联标识，不代表真实 Codex 已接入</small></li>})}{!pending.length&&!entries.length&&<li>此启动期尚无受控请求。无新事件不代表真实任务结束。</li>}</ul></details>:<p className="empty">Core 未连接，没有可核对的会话树。</p>}</section></>;
}
export function AuthorizationDetails({model}:{model:Model}){
  const [busy,setBusy]=useState(''),[message,setMessage]=useState('');
  const revoke=async(id:string)=>{setBusy(id);try{const reply=await request<{grant_state:string|null}>({op:'deny',operation_id:id});setMessage(reply.grant_state==='revoked'?'尚未消费的授权已撤销。':'撤销未确认，请核对账本与执行状态。');await model.refresh()}catch{setMessage('撤销结果未知，不会自动重试。')}finally{setBusy('')}};
  return <section><h3>当前单次授权范围</h3>{!model.status?.pending.length?<p>没有当前待处理单次授权。</p>:model.status.pending.map(p=><article className="execution" key={p.operation_id}><dl className="technical"><dt>主体</dt><dd>固定夹具 Worker · {p.agent_id} 关联标识</dd><dt>范围</dt><dd>{safeText(p.target)} · {p.recipe} · 最多 {p.max_bytes} 字节</dd><dt>次数</dt><dd>{p.grant_state==='pending'?'未批准；最大 1 次':'以账本确认状态为准；最大 1 次'}</dd><dt>到期时间</dt><dd>{new Date(p.expires_at_ms).toLocaleString('zh-CN')}</dd><dt>创建者 / 来源</dt><dd>Core 固定夹具请求；尚无已确认的人工批准</dd><dt>授权状态</dt><dd>{stateName(p.grant_state)}</dd><dt>在途</dt><dd>{stateName(p.execution_state||'prepared')}</dd></dl><button disabled={!model.connected||!!busy||p.grant_state!=='pending'} onClick={()=>void revoke(p.operation_id)}>{busy===p.operation_id?'正在撤销…':'撤销尚未消费的授权'}</button></article>)}
    <button disabled title="真实 Agent 尚无已认证最终兑换点；当前候选仅启用精确单次许可">有限范围连续授权不可用</button><p className="minor">不保存无限制规则，不复活过期许可。已消费操作应在下方取消并核对停止证据。</p>{message&&<p role="status">{message}</p>}</section>;
}
export function RiskNotifications({model,enabled}:{model:Model;enabled:boolean}){
  const [notice,setNotice]=useState(''),[operation,setOperation]=useState<string|null>(null);
  const seen=useRef(new Set<string>()),hadConnection=useRef(false),lastFlags=useRef<Record<string,boolean>>({});
  useEffect(()=>{
    if(!enabled){setNotice('');return;}
    if(!model.connected){if(hadConnection.current&&model.error)setNotice('Core 失联，许可已禁用。请核对状态。');return;}
    hadConnection.current=true;
    const high=(model.status?.pending||[]).filter(p=>p.grant_state==='pending'&&['high','critical'].includes(p.risk)&&!seen.current.has(p.operation_id));
    high.forEach(p=>seen.current.add(p.operation_id));
    if(high.length){setNotice(`当前会话新增 ${high.length} 项高风险待审批；每项需独立决定。`);setOperation(high[0].operation_id);}
    for(const a of model.status?.agents||[])for(const [flag,value] of Object.entries(a.flags)){const key=a.id+flag;if(lastFlags.current[key]===true&&!value){setNotice(`${a.name} 的一项已验证能力已失效，请查看覆盖范围。`);setOperation(null)}lastFlags.current[key]=value;}
  },[model.status,model.connected,enabled]);
  return notice?<div className="warning-notice" role="status" aria-live="polite"><span>{notice}</span>{operation&&<button onClick={()=>void openWindow('approval',operation)}>查看独立审批</button>}<button onClick={()=>setNotice('')}>收起提示</button></div>:null;
}
export function NotificationSetting({enabled,onChange}:{enabled:boolean;onChange:(value:boolean)=>void}){return <section><h3>通知、浮窗与无障碍</h3><label className="checkbox"><input type="checkbox" checked={enabled} onChange={e=>onChange(e.target.checked)}/>显示新高风险与能力失效的窗口内提示</label><p className="minor">同一操作只提示一次；不开启系统通知，不改变许可。当前设置仅本次界面有效。支持键盘焦点、系统高对比度和减少动态效果；真实 200% DPI、读屏与用户理解仍待 I19 实测。</p></section>}
export function CapabilityExamples(){return <details><summary>合成能力语义示例（不代表实测）</summary><p>L2 · Bash 显式前置拒绝已验 · 参数绑定 / 单次许可未验 · Hook 故障可能继续。</p><p>L3 · Worker 文件边界已验 · 网络未验 · Hook 不可用。</p><p className="minor">这些是规范中的独立标志示例，不进入真实 Agent 行，也不发放许可。实际七款均为 L0。</p></details>}
export function SafetyStates({model}:{model:Model}){const anomaly=model.status?.executions.some(e=>e.execution_state==='blocked_but_side_effect_observed');return <>{anomaly&&<p role="alert" className="error-notice">拦截异常：已拒绝后仍观察到副作用。停止发放新许可并核对独立证据；不得继续声称此范围有效。</p>}<p className="minor">原生审批回退未启用。真实 Agent 版本或配置未核验，有限授权保持禁用。</p></>}
