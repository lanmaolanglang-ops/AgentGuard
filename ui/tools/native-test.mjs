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
await writeFile(join(output,'native-binaries.json'),JSON.stringify(await Promise.all([exe,core].map(async path=>({path,sha256:createHash('sha256').update(await readFile(path)).digest('hex')}))),null,2));
const session=join(tmpdir(),`agentguard-session-${randomUUID()}`);
const port=await new Promise(resolvePort=>{const s=createServer();s.listen(0,'127.0.0.1',()=>{const p=s.address().port;s.close(()=>resolvePort(p));});});
const checks=[],errors=[],uia=[],browserErrors=[];let browser,child;
const bridgeLog=openSync(join(output,'native-bridge-timings.log'),'w');
const addCheck=name=>{checks.push(name);console.log(`PASS ${name}`);};
function uiaInspect(action=null){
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
$invoked=$false
foreach($r in $roots){
  if(('${(action||'').replaceAll("'","''")}' -eq '__close_approval__' -and $r.Current.Name -eq 'AgentGuard · 操作审批') -or ('${(action||'').replaceAll("'","''")}' -eq '__close_main__' -and $r.Current.Name -eq 'AgentGuard · 本地监督')){
    $windowPattern=$null
    if($r.TryGetCurrentPattern([System.Windows.Automation.WindowPattern]::Pattern,[ref]$windowPattern)){$windowPattern.Close();$invoked=$true;break}
  }
  $buttons=$r.FindAll([System.Windows.Automation.TreeScope]::Descendants,(New-Object System.Windows.Automation.PropertyCondition([System.Windows.Automation.AutomationElement]::ControlTypeProperty,[System.Windows.Automation.ControlType]::Button)))
  foreach($b in $buttons){
    $items+=@{window=$r.Current.Name;name=$b.Current.Name;enabled=$b.Current.IsEnabled;offscreen=$b.Current.IsOffscreen}
    if($b.Current.Name -eq '${(action||'').replaceAll("'","''")}' -and $b.Current.IsEnabled -and -not $b.Current.IsOffscreen -and -not $invoked){
      $pattern=$null
      if($b.TryGetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern,[ref]$pattern)){try{$b.SetFocus()}catch{};$pattern.Invoke();$invoked=$true}
    }
  }
}
@{windows=@($roots | ForEach-Object {try{$_.Current.Name}catch{}});buttons=$items;invoked=$invoked} | ConvertTo-Json -Depth 6 -Compress`;
  const result=spawnSync('powershell',['-NoProfile','-EncodedCommand',Buffer.from(script,'utf16le').toString('base64')],{encoding:'utf8',timeout:15000,windowsHide:true});
  if(result.status!==0)throw new Error(`UIA probe failed: ${result.stderr}`);
  const state=JSON.parse(result.stdout.replace(/^\uFEFF/,''));uia.push({action,state});
  if(action&&!state.invoked)throw new Error(`UIA button unavailable: ${action}`);
  return state;
}
const request=(page,body)=>page.evaluate(body=>window.__TAURI_INTERNALS__.invoke('core_request',{body}),body);
async function poll(test,ms=20000){const end=Date.now()+ms;let last;do{try{const value=await test();if(value)return value;}catch(e){last=e;}await new Promise(r=>setTimeout(r,150));}while(Date.now()<end);throw last||new Error('native_poll_timeout');}
try{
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
  await writeFile(join(output,'native-capability-denials.json'),JSON.stringify(blocked,null,2));addCheck('native_least_privilege_capabilities');
  uiaInspect('启动 / 重连 Core');
  await expect(main.getByRole('button',{name:'停止 Core'})).toBeVisible({timeout:20000});addCheck('actual_core_start_via_uia');
  const unauthorized=spawnSync(core,['completion-client','--session',session,'--request','{"op":"status"}'],{windowsHide:true,encoding:'utf8',timeout:35000});
  const deniedBridge=JSON.parse(unauthorized.stdout);expect(deniedBridge.ok).toBe(false);expect(deniedBridge.error.code).toBe('ui_image_mismatch');
  await writeFile(join(output,'native-untrusted-parent.json'),JSON.stringify(deniedBridge,null,2));addCheck('untrusted_cli_parent_rejected');
  await expect(main.locator('.level')).toHaveText(Array(7).fill('L0 · 未接入'));addCheck('seven_real_agents_l0');
  uiaInspect('提出固定测试读取');
  await expect(approval.getByRole('button',{name:'仅允许这一次'})).toBeEnabled({timeout:45000});
  await expect(approval.getByRole('button',{name:'拒绝',exact:true})).toBeFocused();addCheck('native_approval_default_reject_focus');
  await approval.screenshot({path:join(output,'native-approval.png'),fullPage:true});
  uiaInspect('拒绝');
  await poll(async()=>{const s=await request(main,{op:'status'});return s.result?.executions.some(e=>e.execution_state==='denied');});addCheck('actual_core_deny_before_launch');
  uiaInspect('提出固定测试读取');
  await expect(approval.getByRole('button',{name:'仅允许这一次'})).toBeEnabled({timeout:45000});
  uiaInspect('仅允许这一次');
  const completed=await poll(async()=>{const s=await request(main,{op:'status'});return s.result?.executions.find(e=>e.execution_state==='succeeded');},25000);
  addCheck('actual_single_use_approval_and_observed_execution');
  await writeFile(join(output,'native-execution.json'),JSON.stringify(completed,null,2));
  uiaInspect('打开浮窗');await expect(monitor.getByRole('button',{name:'打开主界面'})).toBeVisible();
  expect(uiaInspect().windows.some(name=>name.includes('实时状态'))).toBeTruthy();addCheck('native_floating_window');
  await monitor.screenshot({path:join(output,'native-monitor.png'),fullPage:true});
  // Native Window close hides auxiliaries; it never creates a new permit.
  uiaInspect('__close_approval__');
  await main.evaluate(()=>window.__TAURI_INTERNALS__.invoke('open_window',{window:'approval',operationId:null}));
  expect(uiaInspect().windows.some(name=>name.includes('操作审批'))).toBeTruthy();addCheck('approval_window_reopens_after_close');
  uiaInspect('操作历史');
  await expect(main.getByRole('article',{name:'只读审计记录'})).toBeVisible();
  await expect(main.getByText('已验证事实',{exact:true})).toBeVisible();
  await expect(main.getByRole('button',{name:'仅允许这一次'})).toHaveCount(0);addCheck('actual_i08_readonly_replay');
  uiaInspect('导出首个脱敏审计页');
  const exportNotice=main.getByText(/^已导出 \d+ 条脱敏记录：/);await expect(exportNotice).toBeVisible();
  const exportPath=(await exportNotice.innerText()).match(/：(.+?\.json)。/)?.[1];expect(exportPath).toBeTruthy();
  expect(resolve(exportPath).startsWith(resolve(session,'exports')+'\\')).toBe(true);
  const exported=JSON.parse(await readFile(exportPath,'utf8'));expect(exported.format).toBe('agentguard-redacted-audit-page-v1');expect(exported.authorization_available).toBe(false);expect(exported.partial_page).toBe(true);
  for(const row of exported.entries){expect(row.receipt).toBeUndefined();expect(row.event.operation).toBeUndefined();expect(row.event.session_id).toBeUndefined();}
  await writeFile(join(output,'native-export-verification.json'),JSON.stringify({path:exportPath,entries:exported.entries.length,next_after_ingest:exported.next_after_ingest,sha256:createHash('sha256').update(await readFile(exportPath)).digest('hex')},null,2));addCheck('actual_redacted_page_export');
  await main.screenshot({path:join(output,'native-history.png'),fullPage:true});
  uiaInspect('设置');
  await main.getByLabel('保留天数').fill('7');await main.getByLabel('最大容量（MiB）').fill('32');
  uiaInspect('保存留存设置');await expect(main.getByText('设置已由 Core 保存。')).toBeVisible();
  const saved=await request(main,{op:'status'});expect(saved.result.settings).toEqual({retention_days:7,max_bytes:33554432});addCheck('actual_core_retention_settings');
  uiaInspect('总览');uiaInspect('提出固定测试读取');
  await expect(approval.getByRole('button',{name:'仅允许这一次'})).toBeEnabled({timeout:45000});
  await main.screenshot({path:join(output,'native-main.png'),fullPage:true});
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
}catch(e){errors.push(e.stack||String(e));
  if(browser){for(const [i,p] of browser.contexts().flatMap(c=>c.pages()).entries()){
    try{await writeFile(join(output,`native-failure-${i}.txt`),p.url()+'\n'+await p.locator('body').innerText());await p.screenshot({path:join(output,`native-failure-${i}.png`),fullPage:true});
      const timings=await p.evaluate(()=>window.__uiTimings);await writeFile(join(output,`native-failure-${i}-timings.json`),JSON.stringify(timings,null,2));
      const status=await request(p,{op:'status'});await writeFile(join(output,`native-failure-${i}-status.json`),JSON.stringify(status,null,2));}catch{}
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
  await writeFile(join(output,'native-uia.json'),JSON.stringify(uia,null,2));
  await writeFile(join(output,'native-browser-errors.json'),JSON.stringify(browserErrors,null,2));
  closeSync(bridgeLog);
  const result={result:errors.length?'FAIL':'PASS',checks,errors,scope:'Actual Tauri windows, Windows UIA, actual Core/Broker/Worker/Observer dedicated synthetic fixture. No real agent account.',session};
  await writeFile(join(output,'native.json'),JSON.stringify(result,null,2));console.log(JSON.stringify(result));
}
if(errors.length)process.exitCode=1;
