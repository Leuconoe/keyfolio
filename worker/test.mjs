import assert from "node:assert/strict";
import worker from "./index.mjs";
const env = { GITHUB_TOKEN: "github_pat_test", REPORT_LIMIT: {limit: async()=>({success:true})}, TOTAL_LIMIT: {limit: async()=>({success:true})} };
const call=(data,overrides={},path="/report",headers={})=>{
  const body=JSON.stringify(data);
  return worker.fetch(new Request("https://example.test"+path,{method:"POST",headers:{"Content-Type":"application/json","Content-Length":String(Buffer.byteLength(body)),...headers},body}),{...env,...overrides});
};
let calls=0;
globalThis.fetch = async (url,opts)=>{
  calls++;
  assert.equal(url,"https://api.github.com/repos/Leuconoe/keyfolio/issues");
  assert.equal(opts.method,"POST");
  assert.equal(opts.redirect,"manual");
  const data=JSON.parse(opts.body);
  assert.deepEqual(Object.keys(data),["title","body"]);
  assert.ok(!data.body.includes("@"));
  return Response.json({number:82},{status:201});
};
const valid={title:"스위치 등록",body:"@test 사진 오류",labels:["admin"],repo:"other/repo"};
assert.equal((await call(valid,{},"/other")).status,404);
assert.equal((await call(valid,{GITHUB_TOKEN:""})).status,503);
assert.equal((await call(valid,{GITHUB_TOKEN:"토큰이 아닌 값"})).status,503);
for (const [value,configured] of [[undefined,false],["invalid",false],[env.GITHUB_TOKEN,true]]) {
  const result = await worker.fetch(new Request("https://example.test/health"),{GITHUB_TOKEN:value});
  assert.equal(result.status,configured ? 200 : 503);
  assert.deepEqual(await result.json(),{configured});
}
assert.equal((await call({})).status,400);
assert.equal((await call(valid,{REPORT_LIMIT:{limit:async()=>({success:false})}})).status,429);
assert.equal((await call({...valid,body:"a".repeat(18000)})).status,413);
assert.equal((await call(valid)).status,201);
assert.equal(calls,1);
const origin="https://leuconoe.github.io";
const options=(site,method)=>worker.fetch(new Request("https://example.test/report",{
  method:"OPTIONS",headers:{Origin:site,"Access-Control-Request-Method":method,"Access-Control-Request-Headers":"content-type"}
}),env);
const preflight=await options(origin,"POST");
assert.equal(preflight.status,204);
assert.equal(preflight.headers.get("Access-Control-Allow-Origin"),origin);
assert.equal((await options(origin,"DELETE")).status,403);
assert.equal((await options(origin+".example","POST")).status,403);
assert.equal((await call(valid,{},"/report",{Origin:"null"})).status,403);
assert.equal((await call({...valid,body:"Bearer example"})).status,400);
assert.equal(calls,1);
for(const data of [valid,{}]){
  const result=await call(data,{},"/report",{Origin:origin});
  assert.equal(result.status,data===valid?201:400);
  assert.equal(result.headers.get("Access-Control-Allow-Origin"),origin);
}
assert.equal(calls,2);
for (const [status, error] of [[401,"github_auth"],[403,"github_access"],[404,"github_access"],[410,"issues_disabled"],[422,"github_validation"],[500,"github_response"]]) {
  globalThis.fetch = async () => new Response("private details", {status});
  const result = await call(valid);
  assert.equal(result.status, status === 422 ? 422 : status === 500 ? 502 : 503);
  assert.deepEqual(await result.json(), {error});
}
globalThis.fetch = async () => {throw new Error("private details")};
assert.deepEqual(await (await call(valid)).json(), {error:"github_connection"});
console.log("Worker tests OK");
