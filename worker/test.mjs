import assert from "node:assert/strict";
import worker from "./index.mjs";
const env = { GITHUB_TOKEN: "test-only", REPORT_LIMIT: {limit: async()=>({success:true})}, TOTAL_LIMIT: {limit: async()=>({success:true})} };
const call=(data,overrides={},path="/report")=>{
  const body=JSON.stringify(data);
  return worker.fetch(new Request("https://example.test"+path,{method:"POST",headers:{"Content-Type":"application/json","Content-Length":String(Buffer.byteLength(body))},body}),{...env,...overrides});
};
let calls=0;
globalThis.fetch = async (url,opts)=>{
  calls++;
  assert.equal(url,"https://api.github.com/repos/Leuconoe/keyfolio/issues");
  assert.equal(opts.method,"POST");
  const data=JSON.parse(opts.body);
  assert.deepEqual(Object.keys(data),["title","body"]);
  assert.ok(!data.body.includes("@"));
  return Response.json({number:82},{status:201});
};
const valid={title:"스위치 등록",body:"@test 사진 오류",labels:["admin"],repo:"other/repo"};
assert.equal((await call(valid,{},"/other")).status,404);
assert.equal((await call(valid,{GITHUB_TOKEN:""})).status,503);
assert.equal((await call({})).status,400);
assert.equal((await call(valid,{REPORT_LIMIT:{limit:async()=>({success:false})}})).status,429);
assert.equal((await call({...valid,body:"a".repeat(18000)})).status,413);
assert.equal((await call(valid)).status,201);
assert.equal(calls,1);
console.log("Worker tests OK");
