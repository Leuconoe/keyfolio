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
  assert.deepEqual(await result.json(),{configured, images:false});
}
assert.equal((await call({})).status,400);
assert.equal((await call(valid,{REPORT_LIMIT:{limit:async()=>({success:false})}})).status,429);
assert.equal((await call({...valid,body:"a".repeat(18000)})).status,413);
assert.equal((await call(valid)).status,201);
assert.equal(calls,1);
const origin="https://leuconoe.github.io";
const options=(site,method,path="/report")=>worker.fetch(new Request("https://example.test"+path,{
  method:"OPTIONS",headers:{Origin:site,"Access-Control-Request-Method":method,"Access-Control-Request-Headers":"content-type"}
}),env);
const preflight=await options(origin,"POST");
assert.equal(preflight.status,204);
assert.equal((await options(origin,"POST","/report/images")).status,204);
assert.equal((await options("https://example.test","POST","/report/images")).status,403);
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
const storage = new Map();
const store = {
  async put(key,data,options) {
    assert.equal(options.expirationTtl,90*86400);
    storage.set(key,data);
  },
  async get(key) { return storage.get(key); },
  async delete(key) { storage.delete(key); }
};
const png = Buffer.from("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAAC0lEQVR4nGNgAAIAAAUAAXpeqz8AAAAASUVORK5CYII=","base64");
const submit = async (files,kv=store) => {
  const form = new FormData();
  form.set("title",valid.title);
  form.set("body",valid.body);
  for (const file of files) form.append("image",new Blob([file],{type:"image/png"}),"private-name.png");
  const request = new Request("https://example.test/report/images",{method:"POST",headers:{Origin:origin},body:form});
  request.headers.set("Content-Length",String((await request.clone().arrayBuffer()).byteLength));
  return worker.fetch(request,{...env,REPORT_IMAGES:kv});
};
let issue;
globalThis.fetch = async (url,opts)=>{
  assert.equal(url,"https://api.github.com/repos/Leuconoe/keyfolio/issues");
  issue=JSON.parse(opts.body);
  return Response.json({number:83},{status:201});
};
assert.equal((await submit([png],null)).status,503);
assert.equal((await call({...valid,images:["payload"]})).status,400);
for (const files of [[],[png,png,png,png],["<svg/>"],[png,png.subarray(0,36)],[Buffer.concat([png,png])],[Buffer.alloc(2097153)]])
  assert.equal((await submit(files)).status,400);
assert.equal(issue,undefined);
assert.equal(storage.size,0);
const exif = Buffer.from([0,0,0,3,101,88,73,102,1,2,3,0,0,0,0]);
const withMetadata = Buffer.concat([png.subarray(0,33),exif,png.subarray(33)]);
const result = await submit([withMetadata,png]);
assert.equal(result.status,201);
assert.equal(result.headers.get("Access-Control-Allow-Origin"),origin);
assert.equal(storage.size,2);
assert.ok(!issue.body.includes("private-name") && !issue.body.includes("@"));
assert.ok(issue.body.includes("\n\n    ＠test 사진 오류"));
const urls = [...issue.body.matchAll(/!\[첨부 화면 \d\]\((https:\/\/keyfolio-reports\.n-leuconoe\.workers\.dev\/attachments\/[0-9a-f-]+\.png)\)/g)].map(m=>m[1]);
assert.equal(new Set(urls).size,2);
const getImage = url=>worker.fetch(new Request(url),{REPORT_IMAGES:store});
const image = await getImage(urls[0]);
assert.equal(image.headers.get("Content-Type"),"image/png");
assert.equal(image.headers.get("X-Content-Type-Options"),"nosniff");
assert.deepEqual(Buffer.from(await image.arrayBuffer()),png);
assert.equal((await getImage(urls[0]+".html")).status,404);
storage.clear();
assert.equal((await getImage(urls[0])).status,404);
globalThis.fetch = async ()=>new Response("",{status:422});
assert.equal((await submit([png])).status,422);
assert.equal(storage.size,0);
assert.equal((await submit([png,png],{...store,async put(...args){
  if(storage.size) throw Error("full");
  await store.put(...args);
}})).status,503);
assert.equal(storage.size,0);
console.log("Worker tests OK");
