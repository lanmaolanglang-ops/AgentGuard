import {test,expect,type Page} from '@playwright/test';
const evidence=process.env.AG_UI_EVIDENCE_DIR||'../.work/completion/ui';
const operation='81f32390-06a5-4b34-b20e-568604ea70d5';
async function bridge(page:Page,options:{connected?:boolean;expires?:number;approvalError?:boolean;approvalUnconfirmed?:boolean;risk?:string;target?:string;historyGaps?:boolean}={}){
  await page.addInitScript(({operation,options})=>{
    const flags={telemetry_verified:false,pre_execution_block_verified:false,parameter_binding_verified:false,single_use_grant_verified:false,os_isolation_verified:false};
    const pending={operation_id:operation,snapshot_digest:'a'.repeat(64),grant_id:'02d4567e-ab85-4e2b-899e-1886294c2cbb',grant_state:'pending',execution_state:'prepared',risk:options.risk||'low',explanation:'已核对固定夹具文件对象。',recipe:'file.read.v1',agent_id:'A01',target:options.target||'本次受控测试文件 input.txt',max_bytes:4096,expires_at_ms:Date.now()+(options.expires??60000),evidence_scope:'approved synthetic fixture',allow_enabled:true,continuous_authorization_available:false};
    const state={connected:options.connected!==false,calls:[] as any[],approvalError:options.approvalError===true,status:{core_epoch:'73d2b0e3-f9a3-41ce-a579-c5e4bf89cf24',pid:999,connected:true,authorization_available:true,agents:['Codex','Claude Code','DeepSeek Harness','豆包 · App 工作模式','Reasonix Studio','WorkBuddy','ZCode'].map((name,i)=>({id:`A0${i+1}`,name,level:'L0',status:'未接入',scope:null,flags})),pending:[pending],executions:[],last_error:null,scope:'approved_fixed_fixture',settings:{retention_days:30,max_bytes:1073741824}}};
    (window as any).auditTest=state;
    (window as any).__TAURI_INTERNALS__={transformCallback:()=>1,unregisterCallback:()=>{},invoke:async(command:string,args:any)=>{
      if(command.startsWith('plugin:event|'))return 1;
      if(command==='open_window'){state.calls.push({command,...args});return;}
      if(command==='hide_monitor'){state.calls.push({command});return;}
      if(command==='export_history'){state.calls.push({command,...args});return {path:'C:\\dedicated-session\\exports\\redacted-audit-test.json',entries:1,next_after_ingest:15};}
      if(command==='start_core'){state.connected=true;return {ok:true,result:state.status};}
      const body=args?.body;state.calls.push(body);
      if(!state.connected)throw new Error('unavailable');
      if(body.op==='status')return {ok:true,result:structuredClone(state.status)};
      if(body.op==='approve'||body.op==='deny'){
        await new Promise(r=>setTimeout(r,300));
        if(state.approvalError)throw new Error('result lost');
        if(options.approvalUnconfirmed)return {ok:true,result:{operation_id:operation,grant_state:null,grant_confirmation:'unknown',execution_state:'unknown'}};
        return {ok:true,result:{operation_id:operation,grant_state:body.op==='approve'?'consumed':'revoked',execution_state:'unknown'}};
      }
      if(body.op==='settings'){state.status.settings={retention_days:body.retention_days,max_bytes:body.max_bytes};return {ok:true,result:state.status.settings};}
      if(body.op==='history')return {ok:true,result:{read_only:true,authorization_available:false,next_after_ingest:null,source_gaps:options.historyGaps?[{source_instance:'73d2b0e3-f9a3-41ce-a579-c5e4bf89cf24',first_missing:2,last_missing:4},{source_instance:'73d2b0e3-f9a3-41ce-a579-c5e4bf89cf24',first_missing:7,last_missing:8}]:[],source_gaps_truncated:options.historyGaps===true,pruned_segments:options.historyGaps?3:0,entries:[{event:{event_type:'tool.proposed',received_at:'2026-12-04T00:00:00Z',risk_level:'low',correlation_id:operation,execution_state:'prepared'},explanation:{version:'zh-audit-1',verified_facts:['固定对象身份已核验'],agent_reason:['<script>window.injected=true</script>'],inference:['尚无结果证据'],unknown:['执行结果未知']},receipt:{ingest_seq:1,segment_id:'synthetic',sequence:1,event_digest:'a'.repeat(64),chain_mac:'b'.repeat(64),duplicate:false},verification:'historical_structure_only'}]}};
      return {ok:true,result:pending};
    }};
  },{operation,options});
}
test('seven real agents remain L0 with all five flags false',async({page})=>{
  await bridge(page);await page.goto('/');
  await expect(page.getByRole('table',{name:'七款 Agent 状态'}).getByRole('button')).toHaveCount(7);
  await expect(page.locator('.level')).toHaveText(Array(7).fill('L0 · 未接入'));
  await expect(page.locator('.row-flags')).toHaveCount(7);
  for(const flags of await page.locator('.row-flags').all())expect((await flags.innerText()).match(/未验证/g)).toHaveLength(5);
  for(const button of await page.locator('.agent-row').all()){await button.click();await expect(page.locator('.flags b')).toHaveText(Array(5).fill('未验证'));}
  await page.screenshot({path:`${evidence}/main-contract.png`,fullPage:true});
});
test('reject receives default focus and approval binds exact snapshot once',async({page})=>{
  await bridge(page);await page.goto('/?view=approval');
  await expect(page.getByRole('button',{name:'拒绝',exact:true})).toBeFocused();
  await page.getByRole('button',{name:'仅允许这一次',exact:true}).click();
  await expect(page.getByRole('button',{name:'正在核对参数和授权…'})).toBeDisabled();
  await expect(page.getByText('仅此操作已批准；执行状态由后续证据单独确认。')).toBeVisible();
  const calls=await page.evaluate(()=>(window as any).auditTest.calls.filter((c:any)=>c.op==='approve'));
  expect(calls).toHaveLength(1);expect(calls[0].snapshot_digest).toBe('a'.repeat(64));expect(calls[0].operation_id).toBe(operation);expect(calls[0].intent_id).toMatch(/^[a-f0-9-]{36}$/);
});
test('default Enter submits only rejection',async({page})=>{
  await bridge(page);await page.goto('/?view=approval');
  await expect(page.getByRole('button',{name:'拒绝',exact:true})).toBeFocused();
  await page.keyboard.press('Enter');
  await expect(page.getByText('尚未消费的授权已撤销。')).toBeVisible();
  const calls=await page.evaluate(()=>(window as any).auditTest.calls.filter((c:any)=>['approve','deny'].includes(c.op)));
  expect(calls).toEqual([{op:'deny',operation_id:operation}]);
});
test('rapid double click sends only one bound approval',async({page})=>{
  await bridge(page);await page.goto('/?view=approval');
  await page.getByRole('button',{name:'仅允许这一次'}).dblclick();
  await expect(page.getByText('仅此操作已批准；执行状态由后续证据单独确认。')).toBeVisible();
  const calls=await page.evaluate(()=>(window as any).auditTest.calls.filter((c:any)=>c.op==='approve'));
  expect(calls).toHaveLength(1);expect(calls[0].snapshot_digest).toBe('a'.repeat(64));
});
test('high risk long target keeps nine facts readable and preview disabled',async({page})=>{
  const target='专用合成目录/'+'无空格长路径'.repeat(80)+'/input.txt';
  await bridge(page,{risk:'high',target});await page.setViewportSize({width:760,height:800});await page.goto('/?view=approval');
  await expect(page.locator('.risk-high')).toBeVisible();
  await expect(page.locator('.risk-facts>div')).toHaveCount(9);
  for(const title of ['想做什么','为什么做','影响范围','能否撤销','最坏结果','已验证','Agent 的说法','仍未知','更安全的方式'])await expect(page.locator('.risk-facts dt').filter({hasText:new RegExp(`^${title}$`)})).toBeVisible();
  await expect(page.getByText(target,{exact:true})).toBeVisible();
  await expect(page.getByRole('button',{name:'只读预览不可用'})).toBeDisabled();
  expect(await page.evaluate(()=>document.documentElement.scrollWidth<=window.innerWidth)).toBe(true);
  // The sticky actions may overlay content while scrolling; each final fact
  // must be scrollable above the action bar and remain readable.
  for(const title of ['仍未知','更安全的方式']){
    const fact=page.locator('.risk-facts>div').filter({has:page.locator('dt').filter({hasText:new RegExp(`^${title}$`)})});
    await fact.evaluate(element=>element.scrollIntoView({block:'center'}));
    const bounds=await fact.boundingBox(),actions=await page.locator('.approval-actions').boundingBox();
    expect(bounds&&actions&&bounds.y+bounds.height<=actions.y).toBeTruthy();
  }
  await page.screenshot({path:`${evidence}/approval-high-risk-long-text.png`,fullPage:true});
});
test('disconnect disables permit while preserving visible request',async({page})=>{
  await bridge(page);await page.goto('/?view=approval');await expect(page.getByRole('button',{name:'仅允许这一次'})).toBeEnabled();
  await page.evaluate(()=>{(window as any).auditTest.connected=false});
  await expect(page.getByRole('button',{name:'仅允许这一次'})).toBeDisabled();
  await expect(page.getByText('Core 失联，未获得安全决策。许可按钮已禁用。')).toBeVisible();
});
test('changed snapshot disables old decision until user reviews new snapshot',async({page})=>{
  await bridge(page);await page.goto('/?view=approval');await expect(page.getByRole('button',{name:'仅允许这一次'})).toBeEnabled();
  await page.evaluate(()=>{const p=(window as any).auditTest.status.pending[0];p.snapshot_digest='b'.repeat(64);p.target='新脱敏目标 input-2.txt';p.max_bytes=1024;});
  await expect(page.getByRole('button',{name:'仅允许这一次'})).toBeDisabled();
  await expect(page.getByText('原：本次受控测试文件 input.txt',{exact:false})).toBeVisible();
  await expect(page.getByText('现：新脱敏目标 input-2.txt',{exact:false})).toBeVisible();
  await page.getByRole('button',{name:'重新查看当前请求'}).click();
  await expect(page.getByRole('button',{name:'仅允许这一次'})).toBeEnabled();
  await page.screenshot({path:`${evidence}/approval-contract.png`,fullPage:true});
});
test('unconfirmed ledger grant replaces stale pending label and cannot permit',async({page})=>{
  await bridge(page);await page.goto('/?view=approval');await expect(page.getByRole('button',{name:'仅允许这一次'})).toBeEnabled();
  await page.evaluate(()=>{const p=(window as any).auditTest.status.pending[0];p.grant_state=null;p.grant_confirmation='unknown';p.allow_enabled=false;});
  await expect(page.getByText('状态：授权状态未确认',{exact:true})).toBeVisible();
  await expect(page.getByRole('button',{name:'仅允许这一次'})).toBeDisabled();
  expect(await page.evaluate(()=>(window as any).auditTest.calls.some((c:any)=>c.op==='approve'))).toBe(false);
});
test('ended request retains its last snapshot and cannot reuse approval',async({page})=>{
  await bridge(page);await page.goto('/?view=approval');await expect(page.getByRole('button',{name:'仅允许这一次'})).toBeEnabled();
  await page.evaluate(()=>{(window as any).auditTest.status.pending=[];});
  await expect(page.getByText('本次请求已结束，重新提议需重新确认。原批准不可再用。')).toBeVisible();
  await expect(page.getByRole('button',{name:'仅允许这一次'})).toBeDisabled();
});
test('expiry never approves automatically',async({page})=>{
  await bridge(page,{expires:700});await page.goto('/?view=approval');
  await expect(page.getByText('本次请求已过期')).toBeVisible();
  await expect(page.getByRole('button',{name:'仅允许这一次'})).toBeDisabled();
  expect(await page.evaluate(()=>(window as any).auditTest.calls.some((c:any)=>c.op==='approve'))).toBe(false);
});
test('lost approval reply becomes unknown and never automatically retries',async({page})=>{
  await bridge(page,{approvalError:true});await page.goto('/?view=approval');await page.getByRole('button',{name:'仅允许这一次'}).click();
  await expect(page.getByRole('alert')).toContainText('结果未知');await expect(page.getByRole('button',{name:'仅允许这一次'})).toBeDisabled();
  expect(await page.evaluate(()=>(window as any).auditTest.calls.filter((c:any)=>c.op==='approve').length)).toBe(1);
});
test('successful transport with unconfirmed grant never displays approved',async({page})=>{
  await bridge(page,{approvalUnconfirmed:true});await page.goto('/?view=approval');await page.getByRole('button',{name:'仅允许这一次'}).click();
  await expect(page.getByRole('alert')).toContainText('授权状态未确认');
  await expect(page.getByText('仅此操作已批准；执行状态由后续证据单独确认。')).toHaveCount(0);
  await expect(page.getByRole('button',{name:'仅允许这一次'})).toBeDisabled();
});
test('L0 certificates and fixture session tree expose absent evidence',async({page})=>{
  await bridge(page);await page.goto('/');
  await expect(page.getByRole('region',{name:'当前任务与会话树'})).toContainText('真实 Agent 任务：未知');
  await expect(page.getByRole('region',{name:'风险分类计数'})).toContainText('拒绝记录不证明风险已消除');
  await page.evaluate(()=>{(window as any).auditTest.status.executions=[{operation_id:'before-start',execution_state:'failed',grant_state:'invalidated',result:null},{operation_id:'observed',execution_state:'blocked_but_side_effect_observed',grant_state:'revoked',result:null}]});
  await expect(page.getByRole('region',{name:'风险分类计数'})).toContainText('执行后异常 1');
  await page.getByText('版本、证书与故障边界',{exact:true}).click();
  for(const text of ['无有效证书','未知，不能保证宿主遇故障时停止','没有本版本真实 Agent 认证报告'])await expect(page.getByText(text,{exact:true})).toBeVisible();
});
test('high risk notice deduplicates and settings can disable it',async({page})=>{
  await bridge(page,{risk:'high'});await page.goto('/');
  await expect(page.getByText('当前会话新增 1 项高风险待审批；每项需独立决定。')).toHaveCount(1);
  await page.getByRole('button',{name:'收起提示'}).click();await page.waitForTimeout(1800);
  await expect(page.getByText('当前会话新增 1 项高风险待审批；每项需独立决定。')).toHaveCount(0);
  await page.getByRole('button',{name:'设置',exact:true}).click();await page.getByRole('checkbox',{name:'显示新高风险与能力失效的窗口内提示'}).uncheck();
  await expect(page.getByRole('checkbox')).not.toBeChecked();
});
test('authorization scope stays single use and local export names partial page',async({page})=>{
  await bridge(page);await page.goto('/');await page.getByRole('button',{name:'授权规则',exact:true}).click();
  await expect(page.getByRole('button',{name:'有限范围连续授权不可用'})).toBeDisabled();await expect(page.getByText('未批准；最大 1 次')).toBeVisible();
  await page.getByRole('button',{name:'撤销尚未消费的授权'}).click();await expect(page.getByText('尚未消费的授权已撤销。')).toBeVisible();
  await page.getByRole('button',{name:'操作历史',exact:true}).click();await page.getByRole('button',{name:'导出首个脱敏审计页'}).click();
  await expect(page.getByText('仅本页；下一游标 15。',{exact:false})).toBeVisible();
  expect(await page.evaluate(()=>(window as any).auditTest.calls.find((c:any)=>c.command==='export_history'))).toEqual({command:'export_history',after:0});
});
test('bidirectional and control characters render visible markers',async({page})=>{
  await bridge(page,{target:'safe\u202Eexe\u0007.txt'});await page.goto('/?view=approval');
  await expect(page.getByText('safe[U+202E]exe[U+0007].txt',{exact:true})).toBeVisible();
});
test('history renders separate evidence classes as text and contains no permit action',async({page})=>{
  await bridge(page);await page.goto('/');await page.getByRole('button',{name:'操作历史',exact:true}).click();
  await expect(page.getByRole('article',{name:'只读审计记录'})).toBeVisible();
  await expect(page.getByText('历史结构校验通过；未用本次启动密钥验证历史 MAC。')).toBeVisible();
  await expect(page.getByText('<script>window.injected=true</script>',{exact:true})).toBeVisible();
  expect(await page.evaluate(()=>(window as any).injected)).toBeUndefined();
  await expect(page.getByRole('button',{name:'仅允许这一次'})).toHaveCount(0);
  for(const name of ['已验证事实','Agent 的说法','系统推断','仍未知'])await expect(page.getByText(name,{exact:true})).toBeVisible();
});
test('history discloses source gaps truncation and pruned segments without granting authority',async({page})=>{
  await bridge(page,{historyGaps:true});await page.goto('/');await page.getByRole('button',{name:'操作历史',exact:true}).click();
  await expect(page.getByText('来源事件存在 2 处缺口；不能据此推断没有发生操作。',{exact:true})).toBeVisible();
  await expect(page.getByText('缺口列表已达到显示限制。',{exact:true})).toBeVisible();
  await expect(page.getByText('3 个观察记录段已按留存策略清理；当前回放不代表完整历史。',{exact:true})).toBeVisible();
  await expect(page.getByText('只读回放 · 不恢复许可 · 不执行原操作',{exact:true})).toBeVisible();
  await expect(page.getByRole('article',{name:'只读审计记录'})).toBeVisible();
  await expect(page.getByText('历史结构校验通过；未用本次启动密钥验证历史 MAC。',{exact:true})).toBeVisible();
  for(const name of ['仅允许这一次','撤销尚未消费的授权','取消在途操作'])await expect(page.getByRole('button',{name,exact:true})).toHaveCount(0);
  await page.getByRole('button',{name:'刷新记录',exact:true}).click();
  await expect(page.getByRole('button',{name:'刷新记录',exact:true})).toBeEnabled();
  await expect(page.getByText('来源事件存在 2 处缺口；不能据此推断没有发生操作。',{exact:true})).toBeVisible();
  const calls=await page.evaluate(()=>(window as any).auditTest.calls);
  expect(calls.filter((call:any)=>call?.op==='history')).toEqual([{op:'history',after:0},{op:'history',after:0}]);
  expect(calls.every((call:any)=>['status','history'].includes(call?.op))).toBe(true);
  await page.screenshot({path:`${evidence}/history-gaps-contract.png`,fullPage:true});
});
test('retention settings submit actual core fields',async({page})=>{
  await bridge(page);await page.goto('/');await page.getByRole('button',{name:'设置',exact:true}).click();
  await page.getByLabel('保留天数').fill('7');await page.getByLabel('最大容量（MiB）').fill('32');await page.getByRole('button',{name:'保存留存设置'}).click();
  await expect(page.getByText('设置已由 Core 保存。')).toBeVisible();
  expect(await page.evaluate(()=>(window as any).auditTest.calls.find((c:any)=>c.op==='settings'))).toEqual({op:'settings',retention_days:7,max_bytes:33554432});
});
test('floating monitor names fixed fixture scope and opens selected operation',async({page})=>{
  await bridge(page);await page.setViewportSize({width:380,height:360});await page.goto('/?view=monitor');
  await expect(page.getByText('L0 · 真实 Agent 未接入',{exact:false})).toBeVisible();
  expect(await page.evaluate(()=>document.documentElement.scrollHeight<=window.innerHeight)).toBe(true);
  await page.getByRole('button',{name:'查看待审批操作'}).click();
  expect(await page.evaluate(()=>(window as any).auditTest.calls.find((c:any)=>c.command==='open_window'))).toEqual({command:'open_window',window:'approval',operationId:operation});
  await page.screenshot({path:`${evidence}/monitor-contract.png`,fullPage:true});
});
