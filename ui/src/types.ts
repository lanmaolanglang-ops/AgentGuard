export const FLAG_NAMES = {
  telemetry_verified: '事件观察', pre_execution_block_verified: '执行前阻止',
  parameter_binding_verified: '参数绑定', single_use_grant_verified: '单次许可', os_isolation_verified: '系统隔离',
} as const;
export type Agent = { id:string; name:string; level:string; status:string; flags:Record<keyof typeof FLAG_NAMES,boolean>; scope:string|null };
export type Pending = { operation_id:string; snapshot_digest:string; grant_id:string; grant_state:string|null; grant_confirmation?:'confirmed'|'unknown'; execution_state?:string;
  risk:string; explanation:string; recipe:string; agent_id:string; target:string; max_bytes:number;
  expires_at_ms:number; evidence_scope:string; allow_enabled:boolean; continuous_authorization_available:boolean };
export type Execution = { operation_id:string; grant_state:string|null; grant_confirmation?:'confirmed'|'unknown'; execution_state:string; stage:string; explanation:string;
  result:null|Record<string,unknown>; cancel_requested:boolean; cancel_acknowledged:boolean; termination_confirmed:boolean; fixture_root:string };
export type Status = { core_epoch:string; pid:number; connected:boolean; authorization_available:boolean; agents:Agent[];
  pending:Pending[]; executions:Execution[]; last_error:unknown; scope:string; settings:{retention_days:number; max_bytes:number} };
export type Envelope<T> = {ok:boolean; result:T; error?:{code?:string;message?:string}|string|null};
export type ReplayEntry = {event:Record<string,unknown>; explanation:{version:string; verified_facts:string[]; agent_reason:string[]; inference:string[]; unknown:string[]}; receipt:{ingest_seq:number; segment_id:string; sequence:number; event_digest:string; chain_mac:string; duplicate:boolean}; verification:'current_activation_mac'|'historical_structure_only'};
export type HistoryReply = {entries:ReplayEntry[]; read_only:true; authorization_available:false; next_after_ingest:number|null; source_gaps?:{source_instance:string;first_missing:number;last_missing:number}[]; source_gaps_truncated?:boolean; pruned_segments?:number};
export const AGENT_NAMES = ['Codex','Claude Code','DeepSeek Harness','豆包 · App 工作模式','Reasonix Studio','WorkBuddy','ZCode'];
export const STATE_NAMES:Record<string,string> = {pending:'等待用户决定',reserved:'已批准，等待消费',consumed:'许可已消费',revoked:'已撤销',
  expired:'已过期',invalidated:'已失效',failed:'失败',proposed:'已提议',running:'执行中',succeeded:'执行返回成功',unknown:'结果未知',
  denied:'已拒绝',cancelled:'已取消',canceled:'已取消',completed:'已完成',prepared:'已准备，尚未派发',launch_authorized:'已授权派发，结果待确认'};
export const RISK_NAMES:Record<string,string> = {unknown:'风险未知',low:'低风险',medium:'中风险',high:'高风险',critical:'极高风险'};
export const stateName=(value:string|null|undefined)=>value==null?'授权状态未确认':STATE_NAMES[value]||value;
