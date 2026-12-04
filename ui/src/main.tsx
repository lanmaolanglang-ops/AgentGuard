import {useEffect,useRef,useState} from 'react';
import {createRoot} from 'react-dom/client';
import {listen} from '@tauri-apps/api/event';
import {isMutating,openWindow,request,startCore} from './api';
import {AGENT_NAMES,FLAG_NAMES,RISK_NAMES,stateName,type Agent,type Execution,type HistoryReply,type Pending,type Status} from './types';
import './style.css';
import {AuthorizationDetails,CapabilityExamples,CertificateDetails,NotificationSetting,OverviewFacts,RiskNotifications,SafetyStates,safeText} from './details';
import {exportHistory} from './api';
import {invoke} from '@tauri-apps/api/core';

type Model={status:Status|null;connected:boolean;error:string;refresh:()=>Promise<void>};
function connectionError(error:unknown){const message=String(error);return message.includes('连接不允许')?'连接不允许：当前会话的 UI 身份或控制模式不匹配。':message.includes('会话定位文件无效')?'会话定位文件无效，未启动 Core。请检查本地 AgentGuard 配置。':'Core 失联 · 未获得安全决策，所有许可操作已禁用。';}
function useCore():Model {
  const [status,setStatus]=useState<Status|null>(null),[connected,setConnected]=useState(false),[error,setError]=useState('');
  const inFlight=useRef(false),alive=useRef(true),generation=useRef(0),refreshQueued=useRef(false);
  const refresh=async(force=false)=>{if(inFlight.current||isMutating()){if(force)refreshQueued.current=true;return;}inFlight.current=true;const started=generation.current;try{
    const next=await request<Status>({op:'status'});
    if(!next || !Array.isArray(next.agents)||!Array.isArray(next.pending)||!Array.isArray(next.executions)||next.connected!==true)throw new Error('Core 状态无效。');
    if(alive.current&&started===generation.current){setStatus(next);setConnected(true);setError('');}
  }catch(error){if(alive.current&&started===generation.current){setConnected(false);setError(connectionError(error));}}
  finally{inFlight.current=false;if(refreshQueued.current&&alive.current&&!isMutating()){refreshQueued.current=false;void refresh();}}};
  useEffect(()=>{alive.current=true;const visibleRefresh=()=>{if(!document.hidden)void refresh()};
    const changed=listen('core-state-changed',()=>{generation.current++;setConnected(false);void refresh(true)});
    visibleRefresh();const timer=setInterval(visibleRefresh,1500);document.addEventListener('visibilitychange',visibleRefresh);window.addEventListener('focus',visibleRefresh);return()=>{alive.current=false;clearInterval(timer);document.removeEventListener('visibilitychange',visibleRefresh);window.removeEventListener('focus',visibleRefresh);void changed.then(fn=>fn()).catch(()=>{});};},[]);
  return {status,connected,error,refresh};
}
function StatusBanner({model}:{model:Model}){return <div className={`connection ${model.connected?'online':'offline'}`} role="status">
  <span className="status-dot"/>{model.connected?'Core 已连接 · 仅受控夹具范围':'Core 未连接 · 许可不可用'}
  {model.status&&<span className="minor">epoch {model.status.core_epoch.slice(0,8)}</span>}</div>}
function Risk({value}:{value:string}){return <span className={`risk risk-${value}`}>{RISK_NAMES[value]||'风险未知'}</span>}
function ErrorNotice({text}:{text:string}){return text?<p className="error-notice" role="alert">{text}</p>:null}
function EvidenceNote(){return <p className="scope-note">受控夹具验证 · 真实 Agent 均未接入。批准只适用于本次固定读取，不改变七款 Agent 的保护等级。</p>}

function Approval({model,pending,onDone}:{model:Model;pending:Pending;onDone:()=>void}){
  const [snapshot,setSnapshot]=useState(pending),[now,setNow]=useState(Date.now()),[busy,setBusy]=useState(false),[error,setError]=useState(''),[result,setResult]=useState('');
  const deny=useRef<HTMLButtonElement>(null),actionLock=useRef(false);
  useEffect(()=>{setSnapshot(pending);setError('');setResult('');actionLock.current=false;deny.current?.focus();},[pending.operation_id]);
  useEffect(()=>{const timer=setInterval(()=>setNow(Date.now()),250);return()=>clearInterval(timer);},[]);
  const current=model.status?.pending.find(p=>p.operation_id===snapshot.operation_id);
  const changed=!!current&&current.snapshot_digest!==snapshot.snapshot_digest;
  const differences=current?(['agent_id','recipe','target','max_bytes'] as const).filter(key=>snapshot[key]!==current[key]).map(key=>({key,before:String(snapshot[key]),after:String(current[key])})):[];
  const seconds=Math.max(0,Math.ceil((snapshot.expires_at_ms-now)/1000));
  const allowed=model.connected&&model.status?.authorization_available===true&&!!current?.allow_enabled&&current.grant_state==='pending'&&current.grant_confirmation!=='unknown'&&!model.status.executions.some(e=>e.execution_state==='blocked_but_side_effect_observed')&&!changed&&seconds>0&&!busy&&!result;
  const act=async(op:'approve'|'deny')=>{if(actionLock.current || (op==='approve'&&!allowed))return;actionLock.current=true;setBusy(true);setError('');try{
    const reply=await request<Execution>({op,operation_id:snapshot.operation_id,...(op==='approve'?{snapshot_digest:snapshot.snapshot_digest,intent_id:crypto.randomUUID()}:{} )});
    if(op==='approve'&&(!reply||reply.grant_confirmation==='unknown'||!['reserved','consumed'].includes(reply.grant_state||''))){setError('授权状态未确认；是否执行尚未确认。界面不会自动重试。');setResult('本窗口已停止提交决定。请在主界面和历史中核对结果。');}
    else setResult(op==='approve'?'仅此操作已批准；执行状态由后续证据单独确认。':reply.grant_state==='revoked'?'尚未消费的授权已撤销。':'拒绝已提交；请以 Core 返回状态核对。');
    await model.refresh();onDone();
  }catch{setError('请求未获确认，结果未知。请核对当前状态；界面不会自动重试。');setResult('本窗口已停止提交决定。请在主界面和历史中核对结果。');await model.refresh();}
  finally{setBusy(false);}};
  const facts=[['想做什么',`固定 recipe ${snapshot.recipe} · 读取最多 ${snapshot.max_bytes} 字节`],
    ['为什么做','受控测试请求。没有采信 Agent 自报理由。'],['影响范围',snapshot.target],
    ['能否撤销','未消费许可可撤销。已读取的数据不能因取消而收回。'],['最坏结果','测试文件内容被读取；已读数据无法撤回。范围不含用户文件。'],
    ['已验证',snapshot.explanation],['Agent 的说法','无；不是来自真实 Agent 的操作请求。'],
    ['仍未知','真实 Agent 入口、OS 隔离及生产环境的资源覆盖尚未认证。'],['更安全的方式','拒绝本次请求，或检查脱敏操作与范围后再作单次决定。']];
  return <section className="approval-content" aria-label="操作审批">
    <div className="section-heading"><div><h2>确认这一次读取</h2><p>AgentGuard · 等待许可的固定受控操作</p></div><Risk value={snapshot.risk}/></div>
    <div className="approval-meta"><span>状态：{stateName(current?current.grant_state:snapshot.grant_state)}</span><span>{seconds>0?`剩余 ${seconds} 秒`:'本次请求已过期'}</span></div>
    {!model.connected&&<ErrorNotice text="Core 失联，未获得安全决策。许可按钮已禁用。"/>}
    {!current&&<ErrorNotice text="本次请求已结束，重新提议需重新确认。原批准不可再用。"/>}
    {changed&&<div className="warning-notice snapshot-change"><p>操作快照已经改变，旧批准失效。</p><dl>{differences.map(diff=><div key={diff.key}><dt>{{agent_id:'主体',recipe:'操作配方',target:'目标路径（脱敏）',max_bytes:'读取上限'}[diff.key]}</dt><dd>原：{safeText(diff.before)}<br/>现：{safeText(diff.after)}</dd></div>)}</dl>{!differences.length&&<p>脱敏字段外的绑定摘要已变化；Core 未提供 command / args / cwd / identity 的原值差异，不能推断这些字段未变。</p>}<button onClick={()=>current&&setSnapshot(current)}>重新查看当前请求</button></div>}
    <dl className="risk-facts">{facts.map(([title,body])=><div key={title}><dt>{title}</dt><dd>{safeText(body)}</dd></div>)}</dl>
    <details><summary>查看脱敏绑定与授权范围</summary><dl className="technical"><dt>操作 ID</dt><dd>{snapshot.operation_id}</dd><dt>快照摘要</dt><dd>{snapshot.snapshot_digest}</dd><dt>授权次数</dt><dd>仅一次；连续授权不可用</dd><dt>到期时间</dt><dd>{new Date(snapshot.expires_at_ms).toLocaleString('zh-CN')}</dd></dl></details>
    <ErrorNotice text={error}/>{result&&<p role="status" className="notice">{result}</p>}
    <footer className="approval-actions"><button ref={deny} disabled={!model.connected||busy||!!result||!current} onClick={()=>void act('deny')}>拒绝</button>
      <button disabled title="当前没有独立的安全预览 recipe">只读预览不可用</button>
      <button className="primary" disabled={!allowed} onClick={()=>void act('approve')}>{busy?'正在核对参数和授权…':'仅允许这一次'}</button></footer>
    <p className="minor">关闭窗口不产生许可。倒计时结束不会自动允许。</p>
  </section>;
}

function AgentList({model}:{model:Model}){
  const [selected,setSelected]=useState('A01');
  const rows=AGENT_NAMES.map((name,i)=>model.status?.agents.find(a=>a.id===`A0${i+1}`)||{id:`A0${i+1}`,name,level:'L0',status:'未接入',scope:null,flags:Object.fromEntries(Object.keys(FLAG_NAMES).map(k=>[k,false]))} as Agent);
  const current=rows.find(a=>a.id===selected)!;
  return <section className="agent-section"><div className="section-heading"><h2>Agent 接入状态</h2><span className="minor">7 个固定入口</span></div>
    <div className="agents-table" role="table" aria-label="七款 Agent 状态"><div className="agent-head" role="row"><span>Agent</span><span>当前状态</span><span>有效保护范围</span></div>
      {rows.map(agent=><button key={agent.id} className={`agent-row ${selected===agent.id?'selected':''}`} onClick={()=>setSelected(agent.id)} aria-pressed={selected===agent.id}>
        <span><strong>{agent.name}</strong>{agent.id==='A04'&&<small>Windows 客户端构建待确认</small>}</span><span className="level">{agent.level} · {agent.status}</span><span className="minor">{agent.scope||'无已认证范围'}<small className="row-flags">{Object.entries(FLAG_NAMES).map(([key,label])=>`${label} ${model.connected&&agent.flags[key as keyof typeof FLAG_NAMES]?'已验证':'未验证'}`).join(' · ')}</small></span>
      </button>)}</div>
    <div className="agent-detail"><h3>{current.name} · 能力核验</h3><div className="flags">{Object.entries(FLAG_NAMES).map(([key,label])=><span key={key}>{label}<b>{model.connected&&current.flags[key as keyof typeof FLAG_NAMES]?'已验证':'未验证'}</b></span>)}</div>
      <p className="minor">client / runtime / adapter / provider / config：未核验 · 下一步：固定版本来源与 profile 验证。没有事件不等于任务已结束。</p><CertificateDetails agent={current}/></div>
  </section>;
}

function Executions({model}:{model:Model}){
  const [error,setError]=useState(''),[busy,setBusy]=useState('');
  const cancel=async(id:string)=>{setBusy(id);setError('');try{await request({op:'cancel',operation_id:id});await model.refresh();}catch{setError('取消结果未确认；请查看终止证据。');}finally{setBusy('');}};
  return <section><h2>授权与执行</h2>{!model.status?.executions.length?<p className="empty">尚无派发记录。授权消费与执行结果将分别显示。</p>:model.status.executions.map(item=><article className="execution" key={item.operation_id}>
    <div className="section-heading"><h3>操作 {item.operation_id.slice(0,8)}</h3><button disabled={!model.connected||!!busy||item.cancel_requested||!['launch_authorized','running','unknown'].includes(item.execution_state)} onClick={()=>void cancel(item.operation_id)}>{busy===item.operation_id?'正在请求取消…':'取消在途操作'}</button></div>
    <dl className="execution-states"><dt>授权</dt><dd>{stateName(item.grant_state)}</dd><dt>执行</dt><dd>{stateName(item.execution_state)}</dd><dt>阶段</dt><dd>{item.stage}</dd></dl>
    <p>{item.explanation}</p><p className="minor">取消请求：{item.cancel_requested?'已提出':'无'} · 取消确认：{item.cancel_acknowledged?'已确认':'未确认'} · 进程终止：{item.termination_confirmed?'已确认':'未确认'}</p>
    {item.result&&<details><summary>结果证据</summary><pre>{JSON.stringify(item.result,null,2)}</pre></details>}
  </article>)}<ErrorNotice text={error}/></section>;
}

function History({model}:{model:Model}){
  const [history,setHistory]=useState<HistoryReply|null>(null),[error,setError]=useState(''),[filter,setFilter]=useState(''),[step,setStep]=useState(0),[busy,setBusy]=useState(false),[hasMore,setHasMore]=useState(false),[evidence,setEvidence]=useState('all'),[exportMessage,setExportMessage]=useState('');
  const load=async(more=false)=>{setBusy(true);try{const result=await request<HistoryReply>({op:'history',after:more?history?.next_after_ingest||0:0});if(result.read_only!==true||result.authorization_available!==false||!Array.isArray(result.entries))throw new Error();setHistory(more&&history?{...result,entries:[...history.entries,...result.entries]}:result);if(!more)setStep(0);setHasMore(result.next_after_ingest!==null);setError('');}catch{setError('历史读取失败。回放不执行任何操作。');}finally{setBusy(false);}};
  useEffect(()=>{if(model.connected)void load();},[model.connected]);
  const entries=(history?.entries||[]).filter(row=>JSON.stringify(row).includes(filter)&&(evidence==='all'||row.verification===evidence));
  const entry=entries[Math.min(step,entries.length-1)];
  const value=(key:string)=>{const item=entry?.event[key];return typeof item==='string'?safeText(item):item===null||item===undefined?'未知':safeText(JSON.stringify(item))};
  const saveExport=async()=>{setBusy(true);try{const saved=await exportHistory(0);setExportMessage(`已导出 ${saved.entries} 条脱敏记录：${saved.path}。${saved.next_after_ingest===null?'该次读取无下一页。':`仅本页；下一游标 ${saved.next_after_ingest}。`}不含许可、MAC、原始操作或完整会话。`)}catch{setError('脱敏导出未完成；不会退回原文导出。')}finally{setBusy(false)}};
  return <section><div className="section-heading"><div><h2>操作历史与回放</h2><p>只读回放 · 不恢复许可 · 不执行原操作</p></div><button disabled={!model.connected||busy} onClick={()=>void load()}>刷新记录</button></div>
    <label className="filter">筛选 Agent / 会话 / 工具 / 阶段 / 风险<input value={filter} onChange={e=>{setFilter(e.target.value);setStep(0)}} placeholder="输入明确字段或标识"/></label>
    <div className="history-controls"><label>证据类型<select value={evidence} onChange={e=>{setEvidence(e.target.value);setStep(0)}}><option value="all">全部证据</option><option value="current_activation_mac">当前启动期 MAC</option><option value="historical_structure_only">历史结构校验</option></select></label><button disabled={!model.connected||busy} onClick={()=>void saveExport()}>导出首个脱敏审计页</button></div>{exportMessage&&<p role="status">{exportMessage}</p>}
    <p className="minor">回放保持暂停，使用上一/下一事件逐步查看。按入库顺序显示；事件原始阶段与接收时间分列，迟到证据不会倒写原决定。</p>
    {!!history?.source_gaps?.length&&<p className="warning-notice">来源事件存在 {history.source_gaps.length} 处缺口；不能据此推断没有发生操作。</p>}
    {history?.source_gaps_truncated&&<p className="warning-notice">缺口列表已达到显示限制。</p>}
    {!!history?.pruned_segments&&<p className="minor">{history.pruned_segments} 个观察记录段已按留存策略清理；当前回放不代表完整历史。</p>}
    <ErrorNotice text={error}/>{busy&&!entries.length?<p className="empty" role="status">正在读取脱敏审计记录…</p>:!entries.length?<p className="empty">当前没有符合条件的历史记录。执行一项受控操作后可在这里逐事件核对。</p>:<>
      <div className="replay-bar"><button disabled={step===0} onClick={()=>setStep(step-1)}>上一事件</button><span role="status">{step+1} / {entries.length}</span><button disabled={step>=entries.length-1} onClick={()=>setStep(step+1)}>下一事件</button></div>
      <article className="replay-entry" aria-label="只读审计记录"><div className="section-heading"><h3>{value('event_type')}</h3><Risk value={value('risk_level')}/></div>
        <dl className="technical"><dt>接收时间</dt><dd>{value('received_at')}</dd><dt>入库序号</dt><dd>{entry.receipt.ingest_seq}</dd><dt>事件来源</dt><dd>{value('source')}</dd><dt>因果阶段</dt><dd>{value('event_type')}</dd><dt>事件时间</dt><dd>{value('occurred_at')}</dd><dt>操作关联</dt><dd>{value('correlation_id')}</dd><dt>执行状态</dt><dd>{stateName(value('execution_state'))}</dd></dl>
        <p className="minor verification">{entry.verification==='current_activation_mac'?'当前 Core 启动期的 MAC 校验通过。':'历史结构校验通过；未用本次启动密钥验证历史 MAC。'}</p>
        <dl className="risk-facts">{([['verified_facts','已验证事实'],['agent_reason','Agent 的说法'],['inference','系统推断'],['unknown','仍未知']] as const).map(([key,label])=><div key={key}><dt>{label}</dt><dd>{entry.explanation[key]?.length?entry.explanation[key].map((line,i)=><p key={i}>{safeText(line)}</p>):'没有此类证据'}</dd></div>)}</dl>
        <details><summary>查看脱敏事件与校验信息</summary><pre>{safeText(JSON.stringify(entry,null,2))}</pre></details>
      </article>
    </>}{hasMore&&<button disabled={!model.connected||busy} onClick={()=>void load(true)}>加载后续记录</button>}</section>;
}

function Settings({model}:{model:Model}){
  const [days,setDays]=useState(model.status?.settings.retention_days||30),[mb,setMb]=useState(Math.round((model.status?.settings.max_bytes||1073741824)/1048576));
  const [message,setMessage]=useState(''),[busy,setBusy]=useState(false);
  const save=async()=>{setBusy(true);try{await request({op:'settings',retention_days:days,max_bytes:mb*1048576});await model.refresh();setMessage('设置已由 Core 保存。');}catch{setMessage('设置未保存，请检查范围或连接状态。');}finally{setBusy(false);}};
  return <section className="settings"><h2>数据与本地留存</h2><p>仅保存脱敏审计。容量策略不会静默丢弃关键授权证据。</p><label>保留天数<input type="number" min="1" max="3650" value={days} onChange={e=>setDays(Number(e.target.value))}/></label><label>最大容量（MiB）<input type="number" min="1" max="16384" value={mb} onChange={e=>setMb(Number(e.target.value))}/></label><button className="primary" disabled={!model.connected||busy||days<1||days>3650||mb<1||mb>16384} onClick={()=>void save()}>保存留存设置</button><p role="status">{message}</p><hr/><h3>版本与保护范围</h3><p>七款 Agent 的客户端版本和 profile 尚未认证。当前固定 recipe 只处理本次专用夹具。</p><p className="minor">原始秘密、完整工具输出和 Agent 正文不作为默认审计内容。Observe 的独立留存设置见其启动说明。</p></section>;
}

function Main({model}:{model:Model}){
  const [page,setPage]=useState('总览'),[busy,setBusy]=useState(false),[message,setMessage]=useState(''),[notifications,setNotifications]=useState(true);
  useEffect(()=>{window.scrollTo(0,0)},[page]);
  const execute=async(action:()=>Promise<unknown>)=>{setBusy(true);setMessage('');try{await action();await model.refresh();}catch{setMessage('操作未确认；请检查 Core 状态和当前记录。');}finally{setBusy(false);}};
  const propose=async()=>{setBusy(true);setMessage('');let pending:Pending|undefined;try{pending=await request<Pending>({op:'propose',scenario:'normal'});await model.refresh();}catch{setMessage('请求未确认；请检查当前记录，避免重复提交。');}finally{setBusy(false);}if(pending)void openWindow('approval',pending.operation_id).catch(()=>setMessage('审批窗口未确认打开；可在待处理审批中重新查看。'));};
  return <div className="desktop"><aside><div className="brand">AgentGuard</div><p className="brand-sub">本地监督与有限授权</p><nav aria-label="主要导航">{['总览','操作历史','授权规则','设置'].map(name=><button key={name} className={page===name?'active':''} aria-current={page===name?'page':undefined} onClick={()=>setPage(name)}>{name}</button>)}</nav><div className="sidebar-bottom"><span>Windows · P1-A 候选</span><small>保护状态以有效证据为准</small></div></aside>
    <main><header><div><h1>{page}</h1><StatusBanner model={model}/></div><div className="header-actions"><button onClick={()=>void openWindow('monitor')}>打开浮窗</button>{!model.connected?<button className="primary" disabled={busy} onClick={()=>void execute(startCore)}>启动 / 重连 Core</button>:<button disabled={busy} onClick={()=>void execute(()=>request({op:'shutdown'}))}>停止 Core</button>}</div></header>
      <EvidenceNote/><RiskNotifications model={model} enabled={notifications}/><ErrorNotice text={model.error||message}/>{busy&&<p className="notice" role="status">正在等待 Core 完成请求；请勿重复提交。</p>}
      {page==='总览'&&<><section className="pending-section"><div className="section-heading"><h2>待处理审批 <span className="count">{model.status?.pending.filter(p=>p.grant_state==='pending').length||0}</span></h2><button disabled={!model.connected||busy||!model.status?.authorization_available} onClick={()=>void propose()}>提出固定测试读取</button></div>
        {model.status?.pending.length?model.status.pending.map(p=><div className="pending-row" key={p.operation_id}><div><strong>{safeText(p.target)}</strong><p>{stateName(p.grant_state)} · {p.recipe} · 仅一次</p></div><Risk value={p.risk}/><button disabled={!model.connected} onClick={()=>void openWindow('approval',p.operation_id)}>查看并决定</button></div>):<p className="empty">没有待处理请求。受控测试读取会先进入等待确认，不会自动派发。</p>}</section><AgentList model={model}/><OverviewFacts model={model}/><SafetyStates model={model}/><Executions model={model}/></>}
      {page==='操作历史'&&<History model={model}/>}{page==='授权规则'&&<><h2>单次许可与在途操作</h2><p>本候选只提供精确单次批准。连续授权与真实 Agent 路线尚未启用。</p><AuthorizationDetails model={model}/><Executions model={model}/></>}{page==='设置'&&<><Settings model={model}/><NotificationSetting enabled={notifications} onChange={setNotifications}/><CapabilityExamples/></>}
    </main></div>;
}
function Monitor({model}:{model:Model}){const [selected,setSelected]=useState(AGENT_NAMES[0]);const pending=model.status?.pending.filter(p=>p.grant_state==='pending')||[];const executions=model.status?.executions||[];const unknown=executions.filter(e=>e.execution_state==='unknown').length;const running=executions.filter(e=>['running','launch_authorized'].includes(e.execution_state)).length;const operation=pending.length?'已提出读取，等待决定':unknown?`${unknown} 项结果未知`:running?`${running} 项已派发，待结果证据`:executions.length?'无待审批操作；历史可查':'等待受控请求';return <main className="monitor"><div className="section-heading"><h1>AgentGuard</h1><button onClick={()=>void invoke('hide_monitor')}>收起</button><button onClick={()=>void openWindow('main')}>打开主界面</button></div><StatusBanner model={model}/><label className="monitor-agent">所选 Agent <select value={selected} onChange={e=>setSelected(e.target.value)}>{AGENT_NAMES.map(name=><option key={name}>{name}</option>)}</select></label><p><b>任务</b>未知 · 真实 Agent 未接入</p><p><b>操作</b> {operation}</p><p><b>保护</b> L0 · 真实 Agent 未接入</p><p><b>需你确认</b> {pending.length} 项 · 在途夹具 {running} 项</p><details><summary>来源与最近事件</summary><p>操作状态来自 Core 固定夹具；真实 Agent 活跃数、任务及最近事件时间未知。此状态不能用作真实任务完成证据。</p></details>{pending.length>0&&<button className="primary" disabled={!model.connected} onClick={()=>void openWindow('approval',pending[0].operation_id)}>查看待审批操作</button>}</main>}
function ApprovalWindow({model}:{model:Model}){
  const [selected,setSelected]=useState<string|null>(null);
  const retained=useRef<Pending|null>(null);
  useEffect(()=>{const promise=listen<string>('selected-operation',e=>{setSelected(e.payload);void model.refresh();});return()=>{void promise.then(fn=>fn()).catch(()=>{});};},[]);
  const live=model.status?.pending.find(p=>p.operation_id===selected)||(!selected?model.status?.pending.find(p=>p.grant_state==='pending'||p.grant_confirmation==='unknown'):undefined);
  if(live)retained.current=live;
  const pending=live||((!selected||retained.current?.operation_id===selected)?retained.current:undefined);
  return <main className="approval-window"><StatusBanner model={model}/><EvidenceNote/>{pending?<Approval model={model} pending={pending} onDone={()=>{}}/>:<section><h1>没有可审批的请求</h1><p>请求可能已经结束、失效或 Core 尚未连接。历史记录不能重新发放许可。</p><button onClick={()=>void openWindow('main')}>查看主界面状态</button></section>}</main>;
}
function App(){const model=useCore();const view=new URLSearchParams(location.search).get('view');return view==='approval'?<ApprovalWindow model={model}/>:view==='monitor'?<Monitor model={model}/>:<Main model={model}/>}
createRoot(document.getElementById('root')!).render(<App/>);
