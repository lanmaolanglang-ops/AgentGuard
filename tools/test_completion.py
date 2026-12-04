"""TEMP-only real process verification; no real Agents or OS resource isolation."""
from __future__ import annotations
import argparse, ctypes, hashlib, json, os, shutil, sqlite3, subprocess, tempfile, time, traceback, uuid
from concurrent.futures import ThreadPoolExecutor
from ctypes import wintypes
from pathlib import Path
from threading import Barrier

ROOT = Path(__file__).resolve().parents[1]
EXE = ROOT / 'target/debug/agentguard-core.exe'
FLAGS = subprocess.CREATE_NO_WINDOW if os.name == 'nt' else 0
CONTENT = b'AgentGuard P1-A approved synthetic read fixture. No user data.\n'
SENTINEL = b'one fixed recipe entered\n'

def dump(path, value):
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(json.dumps(value, ensure_ascii=False, indent=2)+'\n', encoding='utf8')

def wait_for(predicate, timeout=10):
    deadline = time.monotonic()+timeout
    while time.monotonic()<deadline:
        if predicate(): return
        time.sleep(.05)
    raise AssertionError('condition timeout')

class ProcessWitness:
    """Retain original handle: PID reuse cannot satisfy an exit assertion."""
    def __init__(self, pid):
        self.kernel = ctypes.WinDLL('kernel32', use_last_error=True)
        self.kernel.OpenProcess.argtypes = [wintypes.DWORD,wintypes.BOOL,wintypes.DWORD]
        self.kernel.OpenProcess.restype = wintypes.HANDLE
        self.kernel.WaitForSingleObject.argtypes = [wintypes.HANDLE,wintypes.DWORD]
        self.kernel.CloseHandle.argtypes = [wintypes.HANDLE]
        self.handle = self.kernel.OpenProcess(0x100001,False,pid)
        assert self.handle, ('OpenProcess',pid,ctypes.get_last_error())
        self.pid=pid
    def alive(self):
        result = self.kernel.WaitForSingleObject(self.handle,0)
        assert result in (0,258),result
        return result==258
    def close(self):
        if self.handle: self.kernel.CloseHandle(self.handle); self.handle=None
    def terminate(self):
        self.kernel.TerminateProcess.argtypes=[wintypes.HANDLE,wintypes.UINT]
        assert self.kernel.TerminateProcess(self.handle,126),ctypes.get_last_error()

class Core:
    def __init__(self,out,session=None):
        self.out=out; out.mkdir(parents=True,exist_ok=True)
        self.session=session or Path(tempfile.gettempdir())/('agentguard-session-'+str(uuid.uuid4()))
        self.stdout=(out/'core.stdout').open('w',encoding='utf8')
        self.stderr=(out/'core.stderr').open('w',encoding='utf8')
        self.calls=[]; self.witnesses=[]
        self.p=subprocess.Popen([str(EXE),'completion-core','--session',str(self.session),'--test-control'],stdout=self.stdout,stderr=self.stderr,creationflags=FLAGS)
        for _ in range(400):
            if self.p.poll() is not None: raise AssertionError((out/'core.stderr').read_text(encoding='utf8'))
            try:
                if self.manifest()['pid']==self.p.pid: break
            except (FileNotFoundError,json.JSONDecodeError): pass
            time.sleep(.1)
        else: self.kill(); raise AssertionError('core startup timeout')
    def __enter__(self): return self
    def __exit__(self,kind,value,tb):
        try: self.stop()
        except Exception as exc:
            dump(self.out/'teardown-error.json',{'error':str(exc)})
            if kind is None: raise
        finally:
            for witness in self.witnesses: witness.close()
    def invoke(self,command,*args):
        start=time.monotonic()
        result=subprocess.run([str(EXE),command,'--session',str(self.session),*args],capture_output=True,text=True,encoding='utf8',timeout=45,creationflags=FLAGS)
        assert result.returncode==0,(command,result.returncode,result.stderr)
        return json.loads(result.stdout),round((time.monotonic()-start)*1000)
    def request(self,ok=True,**body):
        reply,elapsed=self.invoke('completion-client','--request',json.dumps(body))
        self.calls.append({'request':body,'reply':reply,'elapsed_ms':elapsed}); dump(self.out/'calls.json',self.calls)
        assert reply['ok']==ok,(body,reply)
        return reply['result'] if ok else reply['error']
    def propose(self,scenario='normal'): return self.request(op='propose',scenario=scenario)
    def approve(self,p,ok=True,**overrides):
        body={'op':'approve','operation_id':p['operation_id'],'snapshot_digest':p['snapshot_digest'],'intent_id':str(uuid.uuid4())}
        body.update(overrides); return self.request(ok=ok,**body)
    def entry(self,operation): return next(e for e in self.request(op='status')['executions'] if e['operation_id']==operation)
    def result(self,operation,timeout=45):
        deadline=time.monotonic()+timeout; entry=None
        while time.monotonic()<deadline:
            entry=self.entry(operation)
            assert entry['stage']!='result_persistence_unknown',entry
            if entry['stage'] in ('result_received','launch_unconfirmed'):
                assert not entry['result'].get('diagnostic_only'),entry
                return entry
            time.sleep(.1)
        raise AssertionError(('result timeout',entry))
    def retain(self,entry):
        pair=[ProcessWitness(entry['prepared_evidence'][role]['pid']) for role in ('broker','worker')]
        self.witnesses.extend(pair); return pair
    def manifest(self): return json.loads((self.session/'core.json').read_text(encoding='utf8'))
    def snapshot(self,name):
        database=Path(self.manifest()['ledger_root'])/'ledger.sqlite3'
        with sqlite3.connect(database.as_uri()+'?mode=ro',uri=True) as db:
            db.execute('PRAGMA query_only=ON'); db.execute('BEGIN')
            tables=['grants','nonces','execution','s_approval_claims','s_reservations','s_launch_once','s_requests','s_audit','s_activation_history','p1a_results','p1a_preparations','p1a_preparation_events']
            value={'counts':{t:db.execute('SELECT count(*) FROM '+t).fetchone()[0] for t in tables},
                   'grants':[{'id':str(uuid.UUID(bytes=r[0])),'state':r[1]} for r in db.execute('SELECT id,state FROM grants')],
                   'execution':[{'state':r[0],'cancel_requested':bool(r[1])} for r in db.execute('SELECT state,cancel_requested FROM execution')],
                   'results':[json.loads(r[0]) for r in db.execute('SELECT payload FROM p1a_results ORDER BY seq')],
                   'facts':[r[0] for r in db.execute('SELECT kind FROM s_execution_facts ORDER BY seq')],
                   'preparations':[{'grant_id':str(uuid.UUID(bytes=r[0])),'phase':r[1],'final_snapshot_attested':r[2] is not None} for r in db.execute('SELECT grant_id,phase,final_binding FROM p1a_preparations')],
                   'integrity_check':db.execute('PRAGMA integrity_check').fetchone()[0],'read_only':True}
        assert value['integrity_check']=='ok'; dump(self.out/(name+'.json'),value); return value
    def stop(self):
        if self.p.poll() is None:
            try: self.request(op='shutdown'); self.p.wait(timeout=20)
            finally:
                if self.p.poll() is None: self.p.kill(); self.p.wait(timeout=10)
        self.stdout.close(); self.stderr.close()
    def kill(self):
        if self.p.poll() is None: self.p.kill(); self.p.wait(timeout=10)
        self.stdout.close(); self.stderr.close()

def assert_no_launch(s):
    assert s['counts']['s_launch_once']==0 and not any(g['state']=='consumed' for g in s['grants']),s

def assert_consumed(s,outcome=None):
    assert s['counts']['s_launch_once']==1 and s['counts']['nonces']==1 and s['counts']['s_approval_claims']==1,s
    assert [g['state'] for g in s['grants']]==['consumed'],s
    if outcome is not None: assert len(s['results'])==1 and s['results'][0]['execution_state']==outcome,s

def normal(out):
    with Core(out/'initial') as core:
        status=core.request(op='status')
        assert len(status['agents'])==7 and all(a['level']=='L0' and not any(a['flags'].values()) for a in status['agents'])
        p=core.propose(); assert p['allow_enabled'] and not p['continuous_authorization_available']
        held=core.entry(p['operation_id']); witnesses=core.retain(held); fixture=Path(held['fixture_root'])
        failures=[]
        for action in ('write','rename'):
            try:
                if action=='write':
                    with (fixture/'input.txt').open('r+b') as file: file.write(b'X')
                else: (fixture/'input.txt').rename(fixture/'replaced.txt')
            except OSError as error: failures.append({'operation':action,'winerror':error.winerror})
            else: raise AssertionError(('prepared object mutable',action))
        assert (fixture/'input.txt').read_bytes()==CONTENT; dump(out/'held-object.json',failures)
        core.approve(p); result=core.result(p['operation_id'])
        assert result['grant_state']=='consumed' and result['execution_state']=='succeeded',result
        assert (fixture/'started.sentinel').read_bytes()==SENTINEL
        assert hashlib.sha256((fixture/'input.txt').read_bytes()).hexdigest()==result['result']['observer']['expected_sha256']
        wait_for(lambda: all(not w.alive() for w in witnesses))
        history=core.request(op='history',after=0); assert history['read_only'] and not history['authorization_available']
        kinds=[r['event']['event_type'] for r in history['entries']]
        assert all(k in kinds for k in ('tool.proposed','policy.decided','grant.reserved','grant.consumed','execution.started','execution.result')),kinds
        core.approve(p,ok=False); before=core.snapshot('before-shutdown'); assert_consumed(before,'succeeded')
        session,epoch=core.session,core.manifest()['core_epoch']
    after=core.snapshot('after-shutdown'); assert before['results']==after['results'] and not after['execution'][0]['cancel_requested']
    with Core(out/'reopened',session) as recovered:
        status=recovered.request(op='status'); assert status['core_epoch']!=epoch and status['pending']==[] and status['executions']==[]
        recovered.approve(p,ok=False); records=recovered.request(op='history',after=0)['result_reconciliation']
        assert len(records)==1 and records[0]['reconciliation']['result']['execution_state']=='succeeded',records
        assert not records[0]['reconciliation']['authorization_available']; assert_consumed(recovered.snapshot('reopened'),'succeeded')
    return {'held_object_protected':True,'shutdown_preserves_success':True,'restart_history_only':True,'read_syscall_independently_proven':False}

def control_connection_contention(out):
    count=8; attempts=[]
    with Core(out) as core:
        epoch=core.manifest()['core_epoch']
        before=core.snapshot('before-concurrent-status'); assert_no_launch(before)
        barrier=Barrier(count); batch_started=time.monotonic()
        def invoke_once(index):
            attempt={'index':index,'request':{'op':'status'},'invocations':0,'pid':None,
                     'status':None,'stdout':'','stderr':'','error':None}
            started=time.monotonic()
            try:
                barrier.wait(timeout=10)
                started=time.monotonic()
                attempt['started_offset_ms']=round((started-batch_started)*1000)
                attempt['invocations']=1
                with subprocess.Popen([str(EXE),'completion-client','--session',str(core.session),
                                       '--request','{"op":"status"}'],stdout=subprocess.PIPE,stderr=subprocess.PIPE,
                                      text=True,encoding='utf8',creationflags=FLAGS) as process:
                    attempt['pid']=process.pid
                    try: stdout,stderr=process.communicate(timeout=45)
                    except subprocess.TimeoutExpired:
                        process.kill(); stdout,stderr=process.communicate(timeout=10)
                        attempt['error']='client_timeout'
                    attempt.update(status=process.returncode,stdout=stdout,stderr=stderr)
            except Exception as error:
                attempt['error']=f'{type(error).__name__}: {error}'
            attempt['elapsed_ms']=round((time.monotonic()-started)*1000)
            dump(out/f'client-{index:02d}.json',attempt)
            return attempt
        with ThreadPoolExecutor(max_workers=count) as pool:
            attempts=list(pool.map(invoke_once,range(count)))
        dump(out/'concurrent-attempts.json',attempts)
        after=core.snapshot('after-concurrent-status'); assert_no_launch(after)
        assert before==after,(before,after)
        final=core.request(op='status')
        shutdown=core.request(op='shutdown'); assert shutdown['shutdown_requested'] is True,shutdown
        core.p.wait(timeout=20)
        dump(out/'shutdown.json',{'reply':shutdown,'exit_code':core.p.returncode})
        assert core.p.returncode==0,core.p.returncode
        assert core.snapshot('after-shutdown')==after
    assert len(attempts)==count and {a['index'] for a in attempts}==set(range(count)),attempts
    flags={'telemetry_verified','pre_execution_block_verified','parameter_binding_verified',
           'single_use_grant_verified','os_isolation_verified'}
    def check_status(status):
        assert status['connected'] is True and status['authorization_available'] is True,status
        assert status['core_epoch']==epoch and status['pid']==core.p.pid,status
        assert status['control_mode']=='test_control' and status['pending']==[] and status['executions']==[],status
        assert len(status['agents'])==7 and {a['id'] for a in status['agents']}=={f'A{i:02d}' for i in range(1,8)},status
        assert all(a['level']=='L0' and set(a['flags'])==flags and all(v is False for v in a['flags'].values())
                   for a in status['agents']),status
    check_status(final)
    for attempt in attempts:
        assert attempt['invocations']==1 and attempt['status']==0 and attempt['error'] is None,attempt
        assert attempt['stdout'].strip(),attempt
        reply=json.loads(attempt['stdout']); assert reply['ok'] is True,attempt
        check_status(reply['result'])
    return {'concurrent_clients':count,'successful_requests':count,'one_invocation_per_client':True,
            'same_core_epoch':True,'seven_real_agents_l0_all_flags_false':True,
            'ledger_unchanged':True,'launches':0,'shutdown_exit_code':core.p.returncode,
            'elapsed_ms':[a['elapsed_ms'] for a in attempts]}

def denied_and_stale(out):
    with Core(out) as core:
        core.request(op='propose',scenario='arbitrary-command',ok=False)
        core.request(op='propose',command='whoami',ok=False); core.request(op='propose',verdict='allow',ok=False)
        p=core.propose(); entry=core.entry(p['operation_id']); witnesses=core.retain(entry)
        core.approve(p,snapshot_digest='0'*64,ok=False); assert_no_launch(core.snapshot('stale'))
        core.request(op='deny',operation_id=p['operation_id']); wait_for(lambda:all(not w.alive() for w in witnesses))
        core.approve(p,ok=False); assert not (Path(entry['fixture_root'])/'started.sentinel').exists(); assert_no_launch(core.snapshot('denied'))
    return {'stale_snapshot_denied':True,'extra_fields_denied':True,'denied_no_execution':True}

def protocol(out):
    with Core(out) as core:
        probes=[]
        for mode in ('role','sequence','challenge','extra','duplicate-key','oversize'):
            reply,elapsed=core.invoke('completion-protocol-probe','--mode',mode)
            assert not reply['ok'],(mode,reply); assert core.request(op='status')['connected']
            probes.append({'mode':mode,'rejection':reply['error'],'elapsed_ms':elapsed})
        kernel=ctypes.WinDLL('kernel32',use_last_error=True)
        kernel.CreateFileW.argtypes=[wintypes.LPCWSTR,wintypes.DWORD,wintypes.DWORD,wintypes.LPVOID,wintypes.DWORD,wintypes.DWORD,wintypes.HANDLE]
        kernel.CreateFileW.restype=wintypes.HANDLE
        kernel.ReadFile.argtypes=[wintypes.HANDLE,wintypes.LPVOID,wintypes.DWORD,ctypes.POINTER(wintypes.DWORD),wintypes.LPVOID]
        kernel.CloseHandle.argtypes=[wintypes.HANDLE]
        handle=kernel.CreateFileW(core.manifest()['pipe'],0xC0000000,0,None,3,0,None)
        assert handle!=ctypes.c_void_p(-1).value
        try:
            buf=ctypes.create_string_buffer(8); read=wintypes.DWORD()
            success=kernel.ReadFile(handle,buf,8,ctypes.byref(read),None)
            assert not success and read.value==0 and ctypes.get_last_error() in (109,232,233),('foreign-peer',success,read.value,ctypes.get_last_error())
        finally: kernel.CloseHandle(handle)
        assert core.request(op='status')['connected']; assert_no_launch(core.snapshot('no-protocol-dispatch')); dump(out/'probes.json',probes)
        peer,elapsed=core.invoke('completion-peer-probe')
        dump(out/'same-image-peer.json',{'result':peer,'elapsed_ms':elapsed})
        assert peer['rejection']=='peer_mismatch' and peer['same_image'] and peer['same_principal'] and peer['expected_pid_differs'],peer
        assert peer['owned_jobs_empty'] and peer['stale_pipe_reconnect_rejected'] and not peer['authorization_available'],peer
    return {'malformed_probes':len(probes),'foreign_os_identity_rejected':True,'same_image_wrong_pid_rejected':True,'valid_reconnect':True}

def fault(out,scenario):
    with Core(out) as core:
        p=core.propose(scenario)
        witnesses=core.retain(core.entry(p['operation_id'])) if scenario=='broker-after-reserve' else []
        core.approve(p,ok=scenario not in ('broker-after-reserve','consume-take-lost'))
        if scenario=='broker-after-reserve':
            entry=core.entry(p['operation_id']); s=core.snapshot('reserve-orphan'); assert_no_launch(s)
            assert s['counts']['s_reservations']==1; core.approve(p,ok=False)
            wait_for(lambda:all(not w.alive() for w in witnesses))
            assert not (Path(entry['fixture_root'])/'started.sentinel').exists()
            return {'reserve_committed':True,'launches':0,'old_approval_rejected':True}
        result=core.result(p['operation_id']); expected='succeeded' if scenario=='duplicate-launch' else 'unknown'
        assert result['execution_state']==expected,result; assert_consumed(core.snapshot('result'),expected)
        if scenario=='duplicate-launch': assert result['result']['duplicate_launch_rejected']
        if scenario in ('broker-before-launch','worker-failure','consume-response-lost','consume-take-lost','forged-worker-success','expired-before-launch'):
            assert not (Path(result['fixture_root'])/'started.sentinel').exists(),result
        if scenario=='observer-missing': assert result['result']['worker_reported']['state']=='succeeded' and result['result']['observer'] is None
        if scenario=='forged-worker-success': assert result['result']['worker_reported']['state']=='succeeded' and not result['result']['observer']['started_sentinel_observed']
        core.approve(p,ok=False)
    return {'execution_state':expected,'grant_remains_consumed':True,'launch_registrations':1}

def forged_preparation(out):
    with Core(out) as core:
        for scenario in ('forged-worker-manifest','forged-worker-object','expired-worker-preparation'):
            failure=core.request(op='propose',scenario=scenario,ok=False)
            expected='worker_preparation_expired' if scenario=='expired-worker-preparation' else 'worker_prepared_evidence'
            assert failure['code']==expected,failure
        snapshot=core.snapshot('rejected-preparations'); assert_no_launch(snapshot)
        assert len(snapshot['grants'])==3 and all(g['state']=='revoked' for g in snapshot['grants']),snapshot
    return {'broker_independent_object_and_access_comparison':True,'expired_worker_prepare_permission_rejected':True,'all_three_pending_grants_revoked':True,'reservations':0,'launches':0}

def own_core_children(core):
    shell=Path(os.environ['SystemRoot'])/'System32/WindowsPowerShell/v1.0/powershell.exe'
    command=f"[Console]::OutputEncoding=[System.Text.UTF8Encoding]::new($false); $ownedRows=@(Get-CimInstance Win32_Process -Filter 'ParentProcessId = {core.p.pid}' | Where-Object Name -eq 'agentguard-core.exe' | Select-Object ProcessId,Name); ConvertTo-Json -InputObject $ownedRows -Compress"
    result=subprocess.run([str(shell),'-NoProfile','-NonInteractive','-Command',command],capture_output=True,text=True,encoding='utf8',timeout=10,creationflags=FLAGS)
    assert result.returncode==0,result.stderr
    return json.loads(result.stdout)

def prepare_before_spawn(out):
    with Core(out) as core:
        ledger=Path(core.manifest()['ledger_root'])
        with ThreadPoolExecutor(max_workers=1) as pool:
            future=pool.submit(core.propose,'prepare-checkpoint')
            wait_for(lambda:(ledger/'prepare-ready.json').exists(),20)
            checkpoint=json.loads((ledger/'prepare-ready.json').read_text(encoding='utf8'))
            snapshot=core.snapshot('durable-before-spawn')
            assert snapshot['grants']==[{'id':checkpoint['grant_id'],'state':'pending'}],snapshot
            assert_no_launch(snapshot); assert own_core_children(core)==[]
            (ledger/'continue-preparation').write_bytes(b'continue\n')
            p=future.result(timeout=30)
        core.request(op='deny',operation_id=p['operation_id'])
        assert core.snapshot('closed')['grants'][0]['state']=='revoked'
    with Core(out/'busy') as core:
        database=Path(core.manifest()['ledger_root'])/'ledger.sqlite3'
        with sqlite3.connect(database) as lock:
            lock.execute('BEGIN IMMEDIATE'); failure=core.request(op='propose',ok=False); lock.rollback()
        assert failure['code']=='preparation_registration_unconfirmed',failure
        assert not core.request(op='status')['authorization_available']
        assert own_core_children(core)==[]
        snapshot=core.snapshot('prepare-db-busy'); assert snapshot['counts']['grants']==0; assert_no_launch(snapshot)
    return {'durable_pending_before_any_broker':True,'actual_database_lock_prevents_spawn':True}

def heartbeat_timeout(out):
    with Core(out) as core:
        p=core.propose('core-unresponsive'); entry=core.entry(p['operation_id']); witnesses=core.retain(entry)
        start=time.monotonic()
        core.request(op='withhold-heartbeat',operation_id=p['operation_id'])
        wait_for(lambda:all(not w.alive() for w in witnesses),15)
        elapsed_stop_ms=round((time.monotonic()-start)*1000)
        assert core.p.poll() is None and core.request(op='status')['connected']
        result=core.entry(p['operation_id']); assert result['stage']=='closed_before_launch',result
        assert_no_launch(core.snapshot('heartbeat-expired'))
        assert not (Path(entry['fixture_root'])/'started.sentinel').exists()
        core.approve(p,ok=False)
    return {'core_still_alive':True,'broker_and_worker_self_terminated':True,'independent_process_handles':True,'automatic_relaunch':False,'elapsed_stop_ms_including_control_ipc':elapsed_stop_ms,'business_thread_hang_detection_proven':False}

def preparation_closure_failure(out):
    with Core(out/'initial') as core:
        ledger=Path(core.manifest()['ledger_root'])
        with ThreadPoolExecutor(max_workers=1) as pool:
            future=pool.submit(core.request,op='propose',scenario='prepare-checkpoint',ok=False)
            wait_for(lambda:(ledger/'prepare-ready.json').exists(),20)
            with sqlite3.connect(ledger/'ledger.sqlite3') as lock:
                lock.execute('BEGIN IMMEDIATE')
                failure=future.result(timeout=30)
                assert failure['code']=='preparation_closure_unconfirmed',failure
                lock.rollback()
        assert not core.request(op='status')['authorization_available']
        core.request(op='propose',ok=False)
        assert own_core_children(core)==[]
        snapshot=core.snapshot('unknown-closure'); assert_no_launch(snapshot)
        assert len(snapshot['grants'])==1 and snapshot['grants'][0]['state']=='pending',snapshot
        session=core.session
    with Core(out/'reopened',session) as recovered:
        snapshot=recovered.snapshot('recovered'); assert_no_launch(snapshot)
        assert len(snapshot['grants'])==1 and snapshot['grants'][0]['state']=='invalidated',snapshot
    return {'actual_write_lock_blocks_cleanup':True,'unconfirmed_closure_fences_dispatch':True,'resources_never_prepared':True,'restart_invalidates_unattested_pending':True}


def approval_ledger_failure(out):
    with Core(out/'initial') as core:
        p=core.propose(); prepared=core.entry(p['operation_id']); witnesses=core.retain(prepared)
        database=Path(core.manifest()['ledger_root'])/'ledger.sqlite3'
        with sqlite3.connect(database) as lock:
            lock.execute('BEGIN IMMEDIATE')
            failure=core.approve(p,ok=False)
            lock.rollback()
        assert failure['code']=='ledger_rejected',failure
        status=core.request(op='status'); dump(out/'after-approval-failure.json',status)
        snapshot=core.snapshot('approval-write-lock'); assert_no_launch(snapshot)
        assert snapshot['counts']['s_approval_claims']==0 and snapshot['counts']['s_reservations']==0,snapshot
        assert not status['authorization_available'],{'authorization_available':status['authorization_available'],'last_error':status['last_error']}
        assert all(not pending['allow_enabled'] for pending in status['pending']),status['pending']
        wait_for(lambda:all(not witness.alive() for witness in witnesses))
        assert not (Path(prepared['fixture_root'])/'started.sentinel').exists()
        assert core.approve(p,ok=False)['code']=='authorization_unavailable'
        assert core.request(op='propose',ok=False)['code']=='authorization_unavailable'
        assert_no_launch(core.snapshot('fenced-no-retry'))
        session=core.session
    with Core(out/'reopened',session) as recovered:
        status=recovered.request(op='status'); assert status['authorization_available'] and status['pending']==[],status
        snapshot=recovered.snapshot('recovered'); assert_no_launch(snapshot)
        assert [g['state'] for g in snapshot['grants']]==['invalidated'],snapshot
        recovered.approve(p,ok=False)
    return {'actual_register_prepared_write_lock':True,'core_health_propagates_ledger_fence':True,
            'permission_disabled_and_children_stopped':True,'no_reservation_or_launch':True,'restart_invalidates_pending':True}


def restart_child(out,role):
    with Core(out) as core:
        p=core.propose('delayed'); prepared=core.entry(p['operation_id']); witnesses=core.retain(prepared)
        target=witnesses[0 if role=='broker' else 1]
        # Query only the known live process retained above; no process enumeration.
        shell=Path(os.environ['SystemRoot'])/'System32/WindowsPowerShell/v1.0/powershell.exe'
        command=f"[Console]::OutputEncoding=[System.Text.UTF8Encoding]::new($false); Get-CimInstance Win32_Process -Filter 'ProcessId = {target.pid}' | Select-Object ProcessId,CommandLine,ExecutablePath | ConvertTo-Json -Compress"
        raw=subprocess.run([str(shell),'-NoProfile','-NonInteractive','-Command',command],capture_output=True,text=True,encoding='utf8',creationflags=FLAGS,timeout=10)
        assert raw.returncode==0,raw.stderr
        info=json.loads(raw.stdout)
        shell32=ctypes.WinDLL('shell32',use_last_error=True); kernel=ctypes.WinDLL('kernel32',use_last_error=True)
        shell32.CommandLineToArgvW.argtypes=[wintypes.LPCWSTR,ctypes.POINTER(ctypes.c_int)]
        shell32.CommandLineToArgvW.restype=ctypes.POINTER(wintypes.LPWSTR)
        kernel.LocalFree.argtypes=[wintypes.HLOCAL]
        argc=ctypes.c_int(); argv=shell32.CommandLineToArgvW(info['CommandLine'],ctypes.byref(argc))
        assert argv
        try: arguments=[argv[i] for i in range(argc.value)]
        finally: kernel.LocalFree(ctypes.cast(argv,wintypes.HLOCAL))
        assert Path(arguments[0]).resolve()==EXE and arguments[1]=='completion-'+role and arguments[5 if role=='worker' else 6]=='delayed',arguments
        assert Path(arguments[4]).resolve()==Path(prepared['fixture_root']).resolve()
        core.approve(p); target.terminate()
        result=core.result(p['operation_id']); assert result['execution_state']=='unknown',result
        wait_for(lambda:all(not w.alive() for w in witnesses)); before=core.snapshot('before-child-restart'); assert_consumed(before,'unknown')
        restarted=subprocess.run(arguments,capture_output=True,text=True,encoding='utf8',creationflags=FLAGS,timeout=20)
        assert restarted.returncode!=0,('old connection revived',role,restarted.stdout)
        error=json.loads(restarted.stderr)
        assert error['code'] in ('connect','server_identity','ipc_closed','connect_timeout'),error
        assert not (Path(prepared['fixture_root'])/'started.sentinel').exists()
        after=core.snapshot('after-child-restart'); assert before==after
        dump(out/'child-restart.json',{'role':role,'original_process_handle_signaled':True,'restart_exit':restarted.returncode,'restart_error':error,'old_endpoint_rejected':True,'automatic_relaunch':False})
    return {'role':role,'original_process_stopped':True,'old_endpoint_rejected':True,'automatic_relaunch':False,'grant_remains_consumed':True}

def cancellation(out,ack_only=False):
    with Core(out) as core:
        p=core.propose('cancel-ack-only' if ack_only else 'delayed'); prepared=core.entry(p['operation_id']); witnesses=core.retain(prepared)
        core.approve(p); canceled=core.request(op='cancel',operation_id=p['operation_id'])
        assert canceled['cancel_requested'] and canceled['grant_state']=='consumed' and canceled['cancel_acknowledged'],canceled
        if ack_only:
            assert not canceled['termination_confirmed'] and canceled['execution_state']=='unknown',canceled
            assert witnesses[1].alive(),'ACK requires independently observed live Worker'
        else: assert canceled['termination_confirmed'] and canceled['execution_state']=='cancelled',canceled
        result=core.result(p['operation_id']); assert result['execution_state']=='cancelled' and result['termination_confirmed'],result
        wait_for(lambda:all(not w.alive() for w in witnesses)); s=core.snapshot('cancel-result'); assert_consumed(s,'cancelled')
        assert s['execution'][0]['cancel_requested'] and 'cancel_requested' in s['facts']
        core.request(op='cancel',operation_id=p['operation_id'],ok=False)
    return {'ack_alone_unknown':ack_only,'independent_process_exit':True,'durable_cancel':True}

def crash(out,running=False):
    core=Core(out/'before'); recovered=None
    try:
        p=core.propose('delayed' if running else 'normal'); prepared=core.entry(p['operation_id']); witnesses=core.retain(prepared); epoch=core.manifest()['core_epoch']
        if running: core.approve(p); assert_consumed(core.snapshot('before-crash'))
        core.kill(); wait_for(lambda:all(not w.alive() for w in witnesses))
        assert not (Path(prepared['fixture_root'])/'started.sentinel').exists()
        recovered=Core(out/'after',core.session); status=recovered.request(op='status')
        assert status['core_epoch']!=epoch and status['pending']==[] and status['executions']==[]
        recovered.approve(p,ok=False); s=recovered.snapshot('recovered')
        if running:
            assert_consumed(s); assert s['results']==[]
            h=recovered.request(op='history',after=0)
            assert h['result_reconciliation'][0]['reconciliation']['status']=='not_observed',h
        else:
            assert_no_launch(s)
            assert len(s['grants'])==1 and s['grants'][0]['state']=='invalidated',s
        fresh=recovered.propose(); recovered.request(op='deny',operation_id=fresh['operation_id'])
    finally:
        if recovered: recovered.stop()
        core.stop()
        for witness in core.witnesses: witness.close()
    return {'new_epoch':True,'owned_children_stopped':True,'old_intent_rejected':True,'automatic_relaunch':False}

def audit_failure(out,after_reserve=False):
    with Core(out) as core:
        p=core.propose('audit-after-reserve' if after_reserve else 'normal'); prepared=core.entry(p['operation_id'])
        with sqlite3.connect(core.session/'audit/audit.sqlite3') as lock:
            if after_reserve:
                with ThreadPoolExecutor(max_workers=1) as pool:
                    future=pool.submit(core.approve,p,False)
                    wait_for(lambda:(core.session/'reserve-ready.json').exists(),20)
                    lock.execute('BEGIN IMMEDIATE'); (core.session/'continue-audit-check').write_bytes(b'continue\n')
                    failure=future.result(timeout=30)
            else: lock.execute('BEGIN IMMEDIATE'); failure=core.approve(p,ok=False)
            assert failure['code']=='audit_unavailable',failure; lock.rollback()
        assert not core.request(op='status')['authorization_available']; s=core.snapshot('audit-fenced'); assert_no_launch(s)
        assert s['counts']['s_reservations']==int(after_reserve),s
        assert not (Path(prepared['fixture_root'])/'started.sentinel').exists(); core.request(op='propose',ok=False)
    return {'actual_sqlite_write_lock':True,'reserved_before_fault':after_reserve,'new_dispatch_fenced':True}

def expiry(out):
    with Core(out) as core:
        p=core.propose(); prepared=core.entry(p['operation_id']); witnesses=core.retain(prepared)
        remaining=max(0,p['expires_at_ms']/1000-time.time()); time.sleep(min(remaining+.25,61))
        entry=core.entry(p['operation_id']); assert entry['grant_state']=='expired' and entry['stage']=='closed_before_launch',entry
        core.approve(p,ok=False); wait_for(lambda:all(not w.alive() for w in witnesses))
        snapshot=core.snapshot('expired'); assert_no_launch(snapshot)
        assert len(snapshot['grants'])==1 and snapshot['grants'][0]['state']=='expired',snapshot
        assert not (Path(prepared['fixture_root'])/'started.sentinel').exists()
    return {'real_timeout_seconds':60,'autoallow':False,'owned_children_stopped':True}

def run(output,smoke=False,cases=None,executable=None):
    global EXE
    source=executable or EXE; binary=output/'bin/agentguard-core.exe'; binary.parent.mkdir(parents=True,exist_ok=True)
    shutil.copy2(source,binary); EXE=binary.resolve()
    groups={'normal':normal,'control-connection-contention':control_connection_contention,'denied-and-stale':denied_and_stale,'protocol':protocol,'forged-preparation':forged_preparation,'prepare-before-spawn':prepare_before_spawn,'heartbeat-timeout':heartbeat_timeout,'preparation-closure-failure':preparation_closure_failure,'approval-ledger-failure':approval_ledger_failure}
    for scenario in ('broker-after-reserve','broker-before-launch','consume-response-lost','consume-take-lost','observer-missing','forged-worker-success','worker-failure','duplicate-launch','expired-before-launch'):
        groups[scenario]=lambda out,s=scenario:fault(out,s)
    groups.update({'cancel':cancellation,'cancel-ack-only':lambda out:cancellation(out,True),'crash-pending':crash,'crash-running':lambda out:crash(out,True),'restart-broker':lambda out:restart_child(out,'broker'),'restart-worker':lambda out:restart_child(out,'worker'),'audit-before-approve':audit_failure,'audit-after-reserve':lambda out:audit_failure(out,True),'pending-expiry':expiry})
    selected=['normal'] if smoke else cases or list(groups); assert all(n in groups for n in selected),selected
    results=[]
    for name in selected:
        print(json.dumps({'case':name,'status':'RUNNING'}),flush=True); start=time.monotonic()
        try: result={'id':name,'status':'PASS','evidence':groups[name](output/name)}
        except Exception as error: result={'id':name,'status':'FAIL','error':str(error),'traceback':traceback.format_exc()}
        result['elapsed_ms']=round((time.monotonic()-start)*1000); results.append(result)
        dump(output/'summary.json',{'status':'RUNNING','exe_sha256':hashlib.sha256(EXE.read_bytes()).hexdigest(),'checks':results,'real_agents_tested':False,'os_isolation_verified':False})
        print(json.dumps(result,ensure_ascii=True),flush=True)
    summary={'status':'PASS' if all(r['status']=='PASS' for r in results) else 'FAIL','exe_sha256':hashlib.sha256(EXE.read_bytes()).hexdigest(),'checks':results,'real_agents_tested':False,'os_isolation_verified':False}
    dump(output/'summary.json',summary); assert summary['status']=='PASS','actual process checks failed; see summary.json'

if __name__=='__main__':
    parser=argparse.ArgumentParser(); parser.add_argument('--output',type=Path,default=ROOT/'.work/completion/core'); parser.add_argument('--smoke',action='store_true'); parser.add_argument('--case',action='append'); parser.add_argument('--exe',type=Path)
    args=parser.parse_args(); run(args.output,args.smoke,args.case,args.exe)
