// Actual Tauri/WebView2 + actual Core. Debug port is set for this test child only.
import {chromium,expect as baseExpect} from '@playwright/test';
import {spawn,spawnSync} from 'node:child_process';
import {randomUUID,createHash} from 'node:crypto';
import {mkdir,writeFile,readFile,copyFile} from 'node:fs/promises';
import {openSync,closeSync} from 'node:fs';
import {join,resolve,dirname} from 'node:path';
import {tmpdir} from 'node:os';
import {fileURLToPath} from 'node:url';
import {createServer} from 'node:net';
const root=resolve(dirname(fileURLToPath(import.meta.url)),'../..');
const expect=baseExpect.configure({timeout:30000});
const output=resolve(process.argv[2]||join(root,'.work/completion/ui'));
await mkdir(output,{recursive:true});
const binaries=join(output,'bin');await mkdir(binaries,{recursive:true});
const exe=join(binaries,'agentguard-desktop.exe');
const core=join(binaries,'agentguard-core.exe');
await copyFile(join(root,'ui/src-tauri/target/debug/agentguard-desktop.exe'),exe);
await copyFile(join(root,'target/debug/agentguard-core.exe'),core);
const binaryEvidence=await Promise.all([exe,core].map(async path=>({path,sha256:createHash('sha256').update(await readFile(path)).digest('hex')})));
await writeFile(join(output,'native-binaries.json'),JSON.stringify(binaryEvidence,null,2));
const session=join(tmpdir(),`agentguard-session-${randomUUID()}`);
const port=await new Promise(resolvePort=>{const s=createServer();s.listen(0,'127.0.0.1',()=>{const p=s.address().port;s.close(()=>resolvePort(p));});});
const checks=[],errors=[],uia=[],browserErrors=[];let browser,child,canarySeed,canaryReopened,canaryRecord,canaryUi;
const bridgeLog=openSync(join(output,'native-bridge-timings.log'),'w');
const addCheck=name=>{checks.push(name);console.log(`PASS ${name}`);};
const canaries=['COMMAND','ARGS','URL','DIAGNOSTIC','TOOL_RESULT'].map(field=>`AG_I08_E2E_${field}_FAKE_KEY_20261204`);
const coverage=['command','arguments','url','diagnostic','tool_result'];
function requireFact(condition,code){if(!condition)throw new Error(code);}
function redactCanaries(value){let text=String(value);for(const canary of canaries)text=text.replaceAll(canary,'[synthetic-canary-removed]');return text;}
function scanBytes(value){
  const bytes=Buffer.isBuffer(value)?value:Buffer.from(value);
  for(const canary of canaries){for(const encoded of [Buffer.from(canary),Buffer.from(canary,'utf16le'),Buffer.from(canary,'utf16le').swap16()])requireFact(!bytes.includes(encoded),'synthetic_canary_detected');}
  return {bytes:bytes.length,sha256:createHash('sha256').update(bytes).digest('hex'),canary_hits:0};
}
async function writeSafeJson(name,value){await writeFile(join(output,name),redactCanaries(JSON.stringify(value,null,2)));}
function canaryHelper(mode,args=[]){
  const result=spawnSync(process.env.AG_UI_TEST_PYTHON||'python',['-B',join(root,'tools/test_ui.py'),'--audit-canary-mode',mode,'--session',session,...args],{cwd:root,windowsHide:true,timeout:180000,maxBuffer:1024*1024});
  scanBytes(result.stdout||Buffer.alloc(0));scanBytes(result.stderr||Buffer.alloc(0));
  requireFact(!result.error&&result.status===0,`audit_canary_${mode}_failed`);
  let facts;try{facts=JSON.parse(result.stdout.toString('utf8'));}catch{throw new Error('audit_canary_helper_json');}
  requireFact(facts.result==='PASS',`audit_canary_${mode}_failed`);return facts;
}
async function scanPage(page){
  const content=await page.evaluate(()=>document.documentElement.outerHTML+'\n'+Array.from(document.querySelectorAll('input,textarea,select')).map(element=>element.value).join('\n'));
  return scanBytes(content);
}
async function screenshot(page,name){await scanPage(page);await page.screenshot({path:join(output,name),fullPage:true});}
function uiaInspect(action=null,reveal=false){
  const script=`$ErrorActionPreference='Stop'
[Console]::OutputEncoding=[System.Text.UTF8Encoding]::new($false)
Add-Type -AssemblyName UIAutomationClient
Add-Type -AssemblyName UIAutomationTypes
$roots=[System.Windows.Automation.AutomationElement]::RootElement.FindAll([System.Windows.Automation.TreeScope]::Children,(New-Object System.Windows.Automation.PropertyCondition([System.Windows.Automation.AutomationElement]::ProcessIdProperty,${child.pid})))
for($retry=0;$retry -lt 15 -and $roots.Count -eq 0;$retry++){
  Start-Sleep -Milliseconds 200
  $roots=[System.Windows.Automation.AutomationElement]::RootElement.FindAll([System.Windows.Automation.TreeScope]::Children,(New-Object System.Windows.Automation.PropertyCondition([System.Windows.Automation.AutomationElement]::ProcessIdProperty,${child.pid})))
}
$items=@()
$reveals=@()
$invoked=$false
function Bounds($element){$box=$element.Current.BoundingRectangle;if($null -eq $box -or $box.IsEmpty){return $null};@{x=$box.X;y=$box.Y;width=$box.Width;height=$box.Height}}
foreach($r in $roots){
  if(('${(action||'').replaceAll("'","''")}' -eq '__close_approval__' -and $r.Current.Name -eq 'AgentGuard · 操作审批') -or ('${(action||'').replaceAll("'","''")}' -eq '__close_main__' -and $r.Current.Name -eq 'AgentGuard · 本地监督')){
    $windowPattern=$null
    if($r.TryGetCurrentPattern([System.Windows.Automation.WindowPattern]::Pattern,[ref]$windowPattern)){$windowPattern.Close();$invoked=$true;break}
  }
  $buttons=$r.FindAll([System.Windows.Automation.TreeScope]::Descendants,(New-Object System.Windows.Automation.PropertyCondition([System.Windows.Automation.AutomationElement]::ControlTypeProperty,[System.Windows.Automation.ControlType]::Button)))
  foreach($b in $buttons){
    if(${reveal?'$true':'$false'} -and $b.Current.Name -eq '${(action||'').replaceAll("'","''")}' -and $b.Current.IsEnabled -and -not $invoked){
      $before=@{offscreen=$b.Current.IsOffscreen;focused=$b.Current.HasKeyboardFocus;bounds=(Bounds $b);windowBounds=(Bounds $r)}
      $scroll=$null;$scrolled=$false;$focused=$false;$windowFocused=$false
      try{$r.SetFocus();$windowFocused=$true}catch{}
      if($b.TryGetCurrentPattern([System.Windows.Automation.ScrollItemPattern]::Pattern,[ref]$scroll)){try{$scroll.ScrollIntoView();$scrolled=$true}catch{}}
      try{$b.SetFocus();$focused=$true}catch{}
      for($retry=0;$retry -lt 20 -and $b.Current.IsOffscreen;$retry++){Start-Sleep -Milliseconds 100}
      $reveals+=@{name=$b.Current.Name;before=$before;windowFocused=$windowFocused;scrollPatternUsed=$scrolled;focusRequested=$focused;after=@{offscreen=$b.Current.IsOffscreen;focused=$b.Current.HasKeyboardFocus;bounds=(Bounds $b);windowBounds=(Bounds $r)}}
    }
    $items+=@{window=$r.Current.Name;name=$b.Current.Name;enabled=$b.Current.IsEnabled;offscreen=$b.Current.IsOffscreen;focused=$b.Current.HasKeyboardFocus;bounds=(Bounds $b)}
    if($b.Current.Name -eq '${(action||'').replaceAll("'","''")}' -and $b.Current.IsEnabled -and -not $b.Current.IsOffscreen -and -not $invoked){
      $pattern=$null
      if($b.TryGetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern,[ref]$pattern)){try{$b.SetFocus()}catch{};$pattern.Invoke();$invoked=$true}
    }
  }
}
@{windows=@($roots | ForEach-Object {try{$_.Current.Name}catch{}});buttons=$items;reveals=$reveals;invoked=$invoked} | ConvertTo-Json -Depth 8 -Compress`;
  const result=spawnSync('powershell',['-NoProfile','-EncodedCommand',Buffer.from(script,'utf16le').toString('base64')],{encoding:'utf8',timeout:15000,windowsHide:true});
  scanBytes(result.stdout||'');scanBytes(result.stderr||'');
  if(result.status!==0)throw new Error('uia_probe_failed');
  const state=JSON.parse(result.stdout.replace(/^\uFEFF/,''));uia.push({action,state});
  if(action&&!state.invoked)throw new Error(`UIA button unavailable: ${action}`);
  return state;
}
async function uiaVisibleButton(page,name){
  // Opening audit details scrolls the WebView. Restore the target to its
  // viewport before the native UIA visibility check and InvokePattern call.
  const target=page.getByRole('button',{name,exact:true});
  await target.scrollIntoViewIfNeeded();
  await expect(target).toBeInViewport();
  await expect(target).toBeEnabled();
  const dom=await target.evaluate(element=>({bounds:element.getBoundingClientRect().toJSON(),scroll:{x:scrollX,y:scrollY},viewport:{width:innerWidth,height:innerHeight,devicePixelRatio},focused:document.hasFocus(),activeTag:document.activeElement?.tagName}));
  uia.push({action:name,domBeforeNativeReveal:dom});
  return uiaInspect(name,true);
}
const request=(page,body)=>page.evaluate(body=>window.__TAURI_INTERNALS__.invoke('core_request',{body}),body);
const principalFieldNames=['sid','logon_sid','authentication_luid','integrity_sid','restricted','restricting_sids','deny_only_sids','token_groups','token_privileges','token_has_restrictions','token_elevation','token_app_container','token_mandatory_policy'].map(name=>name+'_matches');
const authorityTableNames=['grants','s_grants','s_approval_claims','s_reservations','s_launch_once','execution','s_execution_facts','p1a_preparations','p1a_results'];
const agentFlagNames=['os_isolation_verified','parameter_binding_verified','pre_execution_block_verified','single_use_grant_verified','telemetry_verified'];
function exactKeys(value,names){return value!==null&&typeof value==='object'&&!Array.isArray(value)&&JSON.stringify(Object.keys(value).sort())===JSON.stringify([...names].sort());}
function noAuthority(counts){return exactKeys(counts,authorityTableNames)&&authorityTableNames.every(name=>counts[name]===0);}
async function parentHelper(args,evidenceName){
  const started=Date.now();
  const result=spawnSync(process.env.AG_UI_TEST_PYTHON||'python',['-B',join(root,'tools/test_ui_parent.py'),...args],{cwd:root,windowsHide:true,encoding:'utf8',timeout:150000,maxBuffer:1024*1024});
  scanBytes(result.stdout||'');scanBytes(result.stderr||'');if(result.error)scanBytes(result.error.message);
  const attempt={scope:args[0]==='--authority-session'?'readonly_fixture_authority':'independent_ui_parent_predicate_fixture',elapsed_ms:Date.now()-started,status:result.status??null,signal:result.signal??null,error:result.error?{code:result.error.code??null,message:result.error.message}:null,stdout:result.stdout||'',stderr:result.stderr||''};
  scanBytes(JSON.stringify(attempt));
  await writeSafeJson(`${evidenceName}-attempt.json`,attempt);
  let facts,parsed=false;try{facts=JSON.parse(attempt.stdout);parsed=true;}catch{}
  await writeSafeJson(`${evidenceName}.json`,parsed?facts:{result:'FAIL',error_code:'parent_predicate_helper_json'});
  requireFact(!result.error&&result.status===0&&result.signal===null,'parent_predicate_helper_process');
  requireFact(parsed,'parent_predicate_helper_json');
  requireFact(facts!==null&&typeof facts==='object'&&!Array.isArray(facts)&&facts.result==='PASS','parent_predicate_helper_failed');return facts;
}
async function freshBoundaryStatus(page,phase){
  // A read-only history call invalidates the UI status cache before this read.
  const history=await request(page,{op:'history',after:0});
  requireFact(history.ok===true&&history.result.read_only===true&&history.result.authorization_available===false,'direct_boundary_history');
  const envelope=await request(page,{op:'status'});scanBytes(JSON.stringify(envelope));
  const status=envelope.result;
  requireFact(envelope.ok===true&&envelope.error===null&&status?.connected===true&&status.control_mode==='ui_bridge'&&Number.isInteger(status.pid)&&typeof status.core_epoch==='string','direct_boundary_status');
  requireFact(Array.isArray(status.pending)&&status.pending.length===0&&Array.isArray(status.executions)&&status.executions.length===0&&status.last_error===null,'direct_boundary_activity');
  requireFact(Array.isArray(status.agents)&&status.agents.length===7&&status.agents.every((agent,index)=>agent.id===`A0${index+1}`&&agent.level==='L0'&&exactKeys(agent.flags,agentFlagNames)&&agentFlagNames.every(name=>agent.flags[name]===false)),'direct_boundary_agent_scope');
  const authority=await parentHelper(['--authority-session',session],`native-direct-authority-${phase}`);
  requireFact(authority.scope==='readonly_fixture_authority'&&noAuthority(authority.authority_table_counts),'direct_boundary_authority');
  return {pid:status.pid,core_epoch:status.core_epoch,control_mode:status.control_mode,pending_count:0,execution_count:0,real_agents_l0:7,false_capability_flags:35,authority_table_counts:authority.authority_table_counts,status_cache_invalidated_by_readonly_history:true};
}
function classifyDirectBoundary(attempt){
  requireFact(attempt.error===null&&attempt.signal===null,'untrusted_cli_process_failed');
  if(attempt.status===0){
    requireFact(attempt.stdout.trim().length>0,'untrusted_cli_empty_stdout');
    const reply=JSON.parse(attempt.stdout);
    requireFact(reply.ok===false&&reply.result===null&&reply.error?.code==='ui_image_mismatch','direct_boundary_reply');
    return {classification:'ui_parent_predicate_rejected',reply};
  }
  requireFact(attempt.status===1&&attempt.stdout==='','untrusted_cli_process_failed');
  const lines=attempt.stderr.trim().split(/\r?\n/);
  requireFact(lines.length===3&&lines[0].startsWith('server_identity_mismatch:'),'direct_boundary_diagnostic_shape');
  const identity=JSON.parse(lines[0].slice('server_identity_mismatch:'.length));
  requireFact(exactKeys(identity,['expected_server_pid_matches','principal_matches','image_sha256_matches','principal_fields','privilege_luid_set_matches']),'direct_boundary_identity_keys');
  requireFact(identity.expected_server_pid_matches===true&&identity.image_sha256_matches===true&&identity.principal_matches===false&&identity.privilege_luid_set_matches===true,'direct_boundary_identity');
  requireFact(exactKeys(identity.principal_fields,principalFieldNames)&&principalFieldNames.every(name=>identity.principal_fields[name]===(name!=='token_privileges_matches')),'direct_boundary_principal_fields');
  // The first exact identity refusal is retained above. A later retry can
  // encounter the retired pipe address; last_error describes only that retry.
  const transport=lines[1].match(/^control_connect_failed attempts=([1-9]\d*) last_error=(server_identity|connect) elapsed_ms=(\d+)$/);
  requireFact(transport!==null,'direct_boundary_transport');
  const error=JSON.parse(lines[2]);
  requireFact(exactKeys(error,['code','message'])&&error.code==='control_connect'&&error.message==='受控测试未满足条件；已停止新的派发。','direct_boundary_error');
  return {classification:'token_privilege_attributes_rejected_before_parent_predicate',identity,transport:{attempts:Number(transport[1]),last_error:transport[2],elapsed_ms:Number(transport[3])},error_code:error.code};
}
async function poll(test,ms=20000){const end=Date.now()+ms;let last;do{try{const value=await test();if(value)return value;}catch(e){last=e;}await new Promise(r=>setTimeout(r,150));}while(Date.now()<end);throw last||new Error('native_poll_timeout');}
try{
  canarySeed=canaryHelper('seed',['--core',core]);
  requireFact(JSON.stringify(canarySeed.coverage)===JSON.stringify(coverage)&&canarySeed.canary_count===5&&canarySeed.canary_hits===0,'audit_canary_seed_coverage');
  child=spawn(exe,['--core-exe',core,'--session',session],{cwd:root,windowsHide:true,stdio:['ignore','ignore',bridgeLog],env:{...process.env,WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS:`--remote-debugging-port=${port} --remote-debugging-address=127.0.0.1`}});
  child.on('error',e=>errors.push(String(e)));
  browser=await poll(()=>chromium.connectOverCDP(`http://127.0.0.1:${port}`));
  const pages=await poll(()=>{const p=browser.contexts().flatMap(c=>c.pages());return p.length>=3?p:null;});
  for(const p of pages)p.on('pageerror',e=>browserErrors.push({url:p.url(),message:String(e)}));
  for(const p of pages)await p.evaluate(()=>{window.__uiTimings=[];const call=window.__TAURI_INTERNALS__.invoke;window.__TAURI_INTERNALS__.invoke=async(...args)=>{const at=Date.now();try{const value=await call(...args);window.__uiTimings.push({command:args[0],op:args[1]?.body?.op,milliseconds:Date.now()-at,ok:value?.ok??true});return value;}catch(e){window.__uiTimings.push({command:args[0],op:args[1]?.body?.op,milliseconds:Date.now()-at,error:String(e)});throw e;}};});
  const main=pages.find(p=>!p.url().includes('view='));
  const approval=pages.find(p=>p.url().includes('view=approval'));
  const monitor=pages.find(p=>p.url().includes('view=monitor'));
  expect(main&&approval&&monitor).toBeTruthy();
  await expect(main.getByRole('button',{name:'启动 / 重连 Core'})).toBeVisible();
  expect(uiaInspect().windows.some(name=>name.includes('AgentGuard'))).toBeTruthy();addCheck('native_windows_uia_identity');
  const blocked=await main.evaluate(async()=>{const failures={};for(const [command,args] of [['plugin:image|from_path',{path:'Z:\\agentguard-no-user-data-fixture\\missing.png'}],['plugin:event|emit',{event:'core-state-changed',payload:null}]]){try{await window.__TAURI_INTERNALS__.invoke(command,args);failures[command]='unexpectedly allowed';}catch(error){failures[command]=String(error);}}return failures;});
  for(const error of Object.values(blocked))expect(error).toMatch(/not allowed|denied|not permitted/i);
  await writeSafeJson('native-capability-denials.json',blocked);addCheck('native_least_privilege_capabilities');
  uiaInspect('启动 / 重连 Core');
  await expect(main.getByRole('button',{name:'停止 Core'})).toBeVisible({timeout:20000});addCheck('actual_core_start_via_uia');
  const canaryHistory=await request(main,{op:'history',after:0});scanBytes(JSON.stringify(canaryHistory));
  requireFact(canaryHistory.ok===true&&canaryHistory.result.read_only===true&&canaryHistory.result.authorization_available===false,'reopened_canary_history_scope');
  canaryRecord=canaryHistory.result.entries.find(row=>row.receipt.ingest_seq===canarySeed.ingest_seq);
  requireFact(canaryRecord?.verification==='historical_structure_only'&&canaryRecord.event.event_type==='task.updated','reopened_canary_history_record');
  requireFact(typeof canaryRecord.event.correlation_id==='string','canary_history_correlation');
  canaryReopened=canaryHelper('scan',['--ingest-seq',String(canarySeed.ingest_seq)]);
  const directBefore=await freshBoundaryStatus(main,'before');
  const unauthorizedStarted=Date.now();
  const unauthorized=spawnSync(core,['completion-client','--session',session,'--request','{"op":"status"}'],{windowsHide:true,encoding:'utf8',timeout:35000});
  scanBytes(unauthorized.stdout||'');scanBytes(unauthorized.stderr||'');
  if(unauthorized.error)scanBytes(unauthorized.error.message);
  const unauthorizedAttempt={request:{op:'status'},elapsed_ms:Date.now()-unauthorizedStarted,status:unauthorized.status??null,signal:unauthorized.signal??null,error:unauthorized.error?{code:unauthorized.error.code??null,message:unauthorized.error.message}:null,stdout:unauthorized.stdout||'',stderr:unauthorized.stderr||''};
  scanBytes(JSON.stringify(unauthorizedAttempt));
  await writeSafeJson('native-untrusted-parent-attempt.json',unauthorizedAttempt);
  const directBoundary=classifyDirectBoundary(unauthorizedAttempt);
  const directAfter=await freshBoundaryStatus(main,'after');
  requireFact(directAfter.pid===directBefore.pid&&directAfter.core_epoch===directBefore.core_epoch,'direct_boundary_core_changed');
  await writeSafeJson('native-direct-boundary.json',{scope:'actual_ui_session_direct_node_client',counts_as_parent_predicate_pass:false,...directBoundary,before:directBefore,after:directAfter});
  // Isolate the UI-parent predicate with a same-principal Python-owned Core/CLI.
  // Transport rejection in the actual UI session never satisfies this check.
  const parentPredicate=await parentHelper(['--core',core,'--ui',exe],'native-parent-predicate');
  requireFact(parentPredicate.scope==='independent_ui_parent_predicate_fixture'&&typeof parentPredicate.session==='string'&&resolve(parentPredicate.session)!==resolve(session),'parent_predicate_scope');
  requireFact(parentPredicate.core_sha256===binaryEvidence.find(item=>item.path===core).sha256&&parentPredicate.ui_sha256===binaryEvidence.find(item=>item.path===exe).sha256,'parent_predicate_binary_binding');
  requireFact(parentPredicate.manifest?.control_mode==='ui_bridge'&&parentPredicate.manifest.ui_image_sha256===parentPredicate.ui_sha256&&Number.isInteger(parentPredicate.manifest.pid)&&parentPredicate.manifest.pid!==directAfter.pid&&typeof parentPredicate.manifest.core_epoch==='string'&&parentPredicate.manifest.core_epoch!==directAfter.core_epoch,'parent_predicate_manifest');
  const predicateAttempt=parentPredicate.attempt;
  requireFact(predicateAttempt?.status===0&&predicateAttempt.error===null&&predicateAttempt.signal===null&&exactKeys(predicateAttempt.request,['op'])&&predicateAttempt.request.op==='status'&&typeof predicateAttempt.stdout==='string'&&typeof predicateAttempt.stderr==='string','parent_predicate_process');
  scanBytes(predicateAttempt.stdout);scanBytes(predicateAttempt.stderr);
  const deniedBridge=JSON.parse(predicateAttempt.stdout);
  requireFact(deniedBridge.ok===false&&deniedBridge.result===null&&deniedBridge.error?.code==='ui_image_mismatch','parent_predicate_exact_reply');
  expect(parentPredicate.reply).toEqual(deniedBridge);
  requireFact(parentPredicate.authenticated_core_client_principal===true&&noAuthority(parentPredicate.authority_table_counts_before)&&noAuthority(parentPredicate.authority_table_counts_after),'parent_predicate_authority');
  requireFact(parentPredicate.cleanup?.owned_process_stopped===true&&Number.isInteger(parentPredicate.cleanup.exit_code)&&parentPredicate.cleanup.forced===true,'parent_predicate_cleanup');
  await writeSafeJson('native-untrusted-parent.json',deniedBridge);addCheck('untrusted_cli_parent_rejected');
  await expect(main.locator('.level')).toHaveText(Array(7).fill('L0 · 未接入'));addCheck('seven_real_agents_l0');
  uiaInspect('提出固定测试读取');
  await expect(approval.getByRole('button',{name:'仅允许这一次'})).toBeEnabled({timeout:45000});
  await expect(approval.getByRole('button',{name:'拒绝',exact:true})).toBeFocused();addCheck('native_approval_default_reject_focus');
  await screenshot(approval,'native-approval.png');
  uiaInspect('拒绝');
  await poll(async()=>{const s=await request(main,{op:'status'});return s.result?.executions.some(e=>e.execution_state==='denied');});addCheck('actual_core_deny_before_launch');
  uiaInspect('提出固定测试读取');
  await expect(approval.getByRole('button',{name:'仅允许这一次'})).toBeEnabled({timeout:45000});
  uiaInspect('仅允许这一次');
  const completed=await poll(async()=>{const s=await request(main,{op:'status'});return s.result?.executions.find(e=>e.execution_state==='succeeded');},25000);
  addCheck('actual_single_use_approval_and_observed_execution');
  await writeSafeJson('native-execution.json',completed);
  uiaInspect('打开浮窗');await expect(monitor.getByRole('button',{name:'打开主界面'})).toBeVisible();
  expect(uiaInspect().windows.some(name=>name.includes('实时状态'))).toBeTruthy();addCheck('native_floating_window');
  await screenshot(monitor,'native-monitor.png');
  // Native Window close hides auxiliaries; it never creates a new permit.
  uiaInspect('__close_approval__');
  await main.evaluate(()=>window.__TAURI_INTERNALS__.invoke('open_window',{window:'approval',operationId:null}));
  expect(uiaInspect().windows.some(name=>name.includes('操作审批'))).toBeTruthy();addCheck('approval_window_reopens_after_close');
  uiaInspect('操作历史');
  await expect(main.getByRole('article',{name:'只读审计记录'})).toBeVisible();
  await expect(main.getByText('已验证事实',{exact:true})).toBeVisible();
  await expect(main.getByRole('button',{name:'仅允许这一次'})).toHaveCount(0);addCheck('actual_i08_readonly_replay');
  await main.getByLabel('筛选 Agent / 会话 / 工具 / 阶段 / 风险').fill(canaryRecord.event.correlation_id);
  const canaryArticle=main.getByRole('article',{name:'只读审计记录'});
  await expect(canaryArticle.getByRole('heading',{name:'task.updated',exact:true})).toBeVisible();
  await expect(canaryArticle.locator('dt').filter({hasText:/^入库序号$/}).locator('xpath=following-sibling::dd[1]')).toHaveText(String(canarySeed.ingest_seq));
  await expect(canaryArticle.getByText('历史结构校验通过；未用本次启动密钥验证历史 MAC。')).toBeVisible();
  await canaryArticle.locator('summary').filter({hasText:'查看脱敏事件与校验信息'}).click();
  await scanPage(main);
  const uiEvidence=Buffer.from(JSON.stringify({format:'agentguard-synthetic-audit-ui-v1',session,ingest_seq:canarySeed.ingest_seq,presented_same_ingest:true,verification:canaryRecord.verification,text:await main.locator('body').innerText(),record:canaryRecord},null,2));
  canaryUi={checked:true,presented_same_ingest:true,artifact:'native-audit-canary-ui.json',...scanBytes(uiEvidence)};
  await writeFile(join(output,canaryUi.artifact),uiEvidence);
  await uiaVisibleButton(main,'导出首个脱敏审计页');
  const exportNotice=main.getByText(/^已导出 \d+ 条脱敏记录：/);await expect(exportNotice).toBeVisible();
  const exportPath=(await exportNotice.innerText()).match(/：(.+?\.json)。/)?.[1];expect(exportPath).toBeTruthy();
  expect(resolve(exportPath).startsWith(resolve(session,'exports')+'\\')).toBe(true);
  const exportBytes=await readFile(exportPath);const exportFacts=scanBytes(exportBytes);
  const exported=JSON.parse(exportBytes.toString('utf8'));expect(exported.format).toBe('agentguard-redacted-audit-page-v1');expect(exported.authorization_available).toBe(false);expect(exported.partial_page).toBe(true);
  for(const row of exported.entries){expect(row.receipt).toBeUndefined();expect(row.event.operation).toBeUndefined();expect(row.event.session_id).toBeUndefined();}
  const exportedCanary=exported.entries.find(row=>row.ingest_seq===canarySeed.ingest_seq);
  requireFact(exportedCanary?.verification==='historical_structure_only'&&exportedCanary.event.event_type==='task.updated','export_same_canary_ingest');
  await writeFile(join(output,'native-exported-audit-page.json'),exportBytes);
  await writeSafeJson('native-export-verification.json',{path:exportPath,artifact:'native-exported-audit-page.json',entries:exported.entries.length,next_after_ingest:exported.next_after_ingest,...exportFacts});addCheck('actual_redacted_page_export');
  await writeSafeJson('native-audit-canary.json',{result:'PASS',same_session:true,session,core_sha256:binaryEvidence.find(item=>item.path===core).sha256,ingest_seq:canarySeed.ingest_seq,source_sequence:canarySeed.source_sequence,coverage,canary_count:5,canary_hits:0,live:canarySeed.live_audit,post_shutdown:canarySeed.after_test_core_exit,reopened:canaryReopened,ui:canaryUi,export:{checked:true,artifact:'native-exported-audit-page.json',includes_same_ingest:true,...exportFacts},historical_verification:'historical_structure_only',authority_counts_before:canarySeed.authority_counts_before,authority_counts_after:canarySeed.authority_counts_after,authority_table_counts_before:canarySeed.authority_table_counts_before,authority_table_counts_after:canarySeed.authority_table_counts_after,core_output:canarySeed.core_output,scope:'Fixed in-memory Core audit event input through actual audit DB, reopened UI history and UI export. WAL scanned after the ordinary append checkpoint; byte counts are retained.'});
  addCheck('actual_core_audit_canary_redacted_end_to_end');
  await screenshot(main,'native-history.png');
  await uiaVisibleButton(main,'设置');
  await main.getByLabel('保留天数').fill('7');await main.getByLabel('最大容量（MiB）').fill('32');
  uiaInspect('保存留存设置');await expect(main.getByText('设置已由 Core 保存。')).toBeVisible();
  const saved=await request(main,{op:'status'});expect(saved.result.settings).toEqual({retention_days:7,max_bytes:33554432});addCheck('actual_core_retention_settings');
  uiaInspect('总览');uiaInspect('提出固定测试读取');
  await expect(approval.getByRole('button',{name:'仅允许这一次'})).toBeEnabled({timeout:45000});
  await screenshot(main,'native-main.png');
  uiaInspect('打开主界面');await expect(main.getByRole('button',{name:'停止 Core'})).toBeEnabled();
  uiaInspect('停止 Core');
  await expect(approval.getByRole('button',{name:'仅允许这一次'})).toBeDisabled({timeout:15000});
  await expect(approval.getByText('Core 失联，未获得安全决策。许可按钮已禁用。')).toBeVisible();addCheck('actual_disconnect_disables_permission');
  await expect(main.getByRole('button',{name:'启动 / 重连 Core'})).toBeEnabled();
  uiaInspect('启动 / 重连 Core');
  await expect(main.getByRole('button',{name:'停止 Core'})).toBeVisible({timeout:20000});
  const restart=await request(main,{op:'status'});expect(restart.result.pending).toEqual([]);addCheck('actual_restart_no_authorization_restoration');
  uiaInspect('操作历史');
  await expect(main.getByText('历史结构校验通过；未用本次启动密钥验证历史 MAC。')).toBeVisible();addCheck('historical_replay_explicit_mac_boundary');
  const beforeClose=await request(main,{op:'status'});
  uiaInspect('__close_main__');
  await poll(()=>child.exitCode!==null);try{await browser.close();}catch{}
  child=spawn(exe,['--core-exe',core,'--session',session],{cwd:root,windowsHide:true,stdio:['ignore','ignore',bridgeLog],env:{...process.env,WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS:`--remote-debugging-port=${port} --remote-debugging-address=127.0.0.1`}});
  browser=await poll(()=>chromium.connectOverCDP(`http://127.0.0.1:${port}`));
  const reopened=await poll(()=>browser.contexts().flatMap(c=>c.pages()).find(p=>!p.url().includes('view=')));
  await expect(reopened.getByRole('button',{name:'停止 Core'})).toBeVisible();
  const reconnected=await request(reopened,{op:'status'});expect(reconnected.result.core_epoch).toBe(beforeClose.result.core_epoch);
  addCheck('ui_close_preserves_core_and_reopen_reconnects');
  await request(reopened,{op:'shutdown'});
}catch(e){errors.push(redactCanaries(e.stack||String(e)));
  if(browser){for(const [i,p] of browser.contexts().flatMap(c=>c.pages()).entries()){
    try{await writeFile(join(output,`native-failure-${i}.txt`),redactCanaries(p.url()+'\n'+await p.locator('body').innerText()));
      try{await screenshot(p,`native-failure-${i}.png`);}catch{await writeSafeJson(`native-failure-${i}-screenshot.json`,{retained:false,reason:'page_capture_not_safe_or_unavailable'});}
      const timings=await p.evaluate(()=>window.__uiTimings);await writeSafeJson(`native-failure-${i}-timings.json`,timings);
      const status=await request(p,{op:'status'});await writeSafeJson(`native-failure-${i}-status.json`,status);}catch{}
  }}
}
finally{
  if(browser){try{const p=browser.contexts().flatMap(c=>c.pages())[0];if(p)await request(p,{op:'shutdown'});}catch{}}
  if(browser){try{await browser.close();}catch{}}
  if(child){try{child.kill();}catch{}}
  // Stop only the dedicated Core session we created, if a failure left it alive.
  try{const m=JSON.parse(await readFile(join(session,'core.json'),'utf8'));const result=spawnSync(core,['completion-client','--session',session,'--request','{"op":"shutdown"}'],{windowsHide:true,timeout:4000,stdio:'ignore'});if(result.status!==0&&Number.isInteger(m.pid)){
    const probe=spawnSync('powershell',['-NoProfile','-Command',`[Console]::OutputEncoding=[System.Text.UTF8Encoding]::new($false); Get-CimInstance Win32_Process -Filter 'ProcessId = ${m.pid}' | Select-Object ExecutablePath,CommandLine | ConvertTo-Json -Compress`],{windowsHide:true,timeout:15000,encoding:'utf8'});
    const processInfo=JSON.parse(probe.stdout);if(processInfo?.ExecutablePath?.toLowerCase()===core.toLowerCase()&&processInfo.CommandLine.includes(session))process.kill(m.pid);
  }}catch{}
  await writeSafeJson('native-uia.json',uia);
  await writeSafeJson('native-browser-errors.json',browserErrors);
  closeSync(bridgeLog);
  const result={result:errors.length?'FAIL':'PASS',checks,errors:errors.map(redactCanaries),scope:'Actual Tauri/UIA main session with Core/Broker/Worker/Observer synthetic integration and a separately recorded direct Node-client boundary check; independent Python-owned ui_bridge Core/CLI fixture for exact UI-parent predicate rejection; fixed audit canaries across DB/WAL, history and export. No real agent account.',session};
  await writeFile(join(output,'native.json'),JSON.stringify(result,null,2));console.log(JSON.stringify(result));
}
if(errors.length)process.exitCode=1;
