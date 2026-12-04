import {invoke} from '@tauri-apps/api/core';
import type {Envelope} from './types';
let mutations=0;
export const isMutating=()=>mutations>0;
export async function request<T>(body:Record<string,unknown>):Promise<T>{
  const mutation=!['status','history'].includes(String(body.op));if(mutation)mutations++;
  try{
  const value=await invoke<Envelope<T>>('core_request',{body});
  if(!value || value.ok!==true) throw new Error(typeof value?.error==='object' ? value.error?.message||'Core 拒绝了请求。' : '未获得安全决策。');
  return value.result;
  }finally{if(mutation)mutations--;}
}
export async function startCore(){
  const value=await invoke<Envelope<unknown>>('start_core');
  if(!value?.ok) throw new Error('Core 启动未确认。');
}
export async function openWindow(window:string,operationId?:string){
  await invoke('open_window',{window,operationId:operationId||null});
}
export const exportHistory=(after:number)=>invoke<{path:string;entries:number;next_after_ingest:number|null}>('export_history',{after});
