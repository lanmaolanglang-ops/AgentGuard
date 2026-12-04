import {defineConfig} from '@playwright/test';
const evidence=process.env.AG_UI_EVIDENCE_DIR||'../.work/completion/ui';
export default defineConfig({
  testDir:'./tests',fullyParallel:false,workers:1,timeout:20000,
  use:{baseURL:'http://127.0.0.1:5173',channel:'msedge',viewport:{width:1180,height:760},headless:true},
  reporter:[['list'],['json',{outputFile:`${evidence}/playwright.json`}]],
  outputDir:`${evidence}/playwright-artifacts`,
  webServer:{command:'npm run dev -- --port 5173 --strictPort',url:'http://127.0.0.1:5173',reuseExistingServer:false,timeout:20000},
});
