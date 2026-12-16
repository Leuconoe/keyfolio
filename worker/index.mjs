import {parseReport, serveImage, storeImages, discardImages} from "./images.mjs";
const isReport = path => path === "/report" || path === "/report/images";
const endpoint = "https://api.github.com/repos/Leuconoe/keyfolio/issues";
const reply = (status, data = {}) => Response.json(data, {
  status, headers: { "Cache-Control": "no-store" }
});

export default {
  async fetch(request, env) {
    const path = new URL(request.url).pathname;
    if (path.startsWith("/attachments/")) return serveImage(request,env.REPORT_IMAGES,path);
    const origin = request.headers.get("Origin");
    const web = "https://leuconoe.github.io";
    if (origin !== null && origin !== web) return reply(403);
    if (request.method === "OPTIONS") {
      if (origin !== web || !isReport(path) || request.headers.get("Access-Control-Request-Method") !== "POST") return reply(403);
      return new Response(null, {status:204, headers:{
        "Access-Control-Allow-Origin":web,
        "Access-Control-Allow-Methods":"POST",
        "Access-Control-Allow-Headers":"Content-Type",
        "Access-Control-Max-Age":"600",
        "Vary":"Origin"
      }});
    }
    const response = await handle(request,env,path);
    if (origin === web) response.headers.set("Access-Control-Allow-Origin",web);
    response.headers.set("Vary","Origin");
    return response;
  }
};

async function handle(request, env, path) {
    const token = env.GITHUB_TOKEN?.trim();
    const configured = /^github_pat_[a-zA-Z0-9_]+$/.test(token ?? "");
    if (path === "/health" && request.method === "GET")
      return reply(configured ? 200 : 503, {configured, images:!!env.REPORT_IMAGES});
    if (!isReport(path)) return reply(404);
    if (request.method !== "POST") return reply(405);
    if (!configured) return reply(503, {error:"token_configuration"});
    const withImages = path === "/report/images";
    if (withImages && !env.REPORT_IMAGES) return reply(503,{error:"image_configuration"});
    const type = withImages ? /^multipart\/form-data;/i : /^application\/json(?:;|$)/i;
    if (!type.test(request.headers.get("Content-Type") || "")) return reply(415);
    const size = Number(request.headers.get("Content-Length"));
    if (!Number.isInteger(size) || size < 1 || size > (withImages ? 3 * 2 * 1024 * 1024 + 32768 : 16384)) return reply(413);
    const ip = request.headers.get("CF-Connecting-IP") || "unknown";
    if (!(await env.REPORT_LIMIT.limit({key: ip})).success) return reply(429);
    const data = await (withImages ? parseReport(request) : request.json()).catch(() => null);
    if (!withImages && data?.images !== undefined) return reply(400);
    if (!data || typeof data.title !== "string" || typeof data.body !== "string") return reply(400);
    const title = data.title.trim(), body = data.body.trim();
    if (!title || title.length > 100 || /[\r\n]/.test(title) || !body || body.length > 3000) return reply(400);
    if (/(github_pat_|gh[pousr]_|-----BEGIN .*PRIVATE KEY|bearer )/i.test(title + body)) return reply(400);
    if (new TextEncoder().encode(JSON.stringify({title,body})).length > 16384) return reply(413);
    if (!(await env.TOTAL_LIMIT.limit({key: "reports"})).success) return reply(429);
    // 외부 입력은 인용된 본문으로만 전달한다. 저장소, 경로, 작업, 라벨은 변경할 수 없다.
    const literal = body.replaceAll("@", "＠").replace(/^/gm, "    ");
    const keys = [];
    let attachments;
    try {
      attachments = await storeImages(env.REPORT_IMAGES, data.images ?? [], keys);
    } catch {
      await discardImages(env.REPORT_IMAGES,keys);
      return reply(503,{error:"image_storage"});
    }
    try {
      const result = await fetch(endpoint, {
        method: "POST", redirect: "manual",
        headers: {
          "Authorization": "Bearer " + token,
          "Accept": "application/vnd.github+json",
          "User-Agent": "Keyfolio-Reports",
          "Content-Type": "application/json"
        },
        body: JSON.stringify({
          title: "[Keyfolio] " + title.replaceAll("@", "＠"),
          body: "Keyfolio 앱에서 접수된 외부 사용자 신고입니다. 작성자 계정은 접수 담당 계정입니다.\n\n" + literal + attachments
        })
      });
      if (result.status !== 201) await discardImages(env.REPORT_IMAGES,keys);
      // GitHub 응답 본문과 인증 정보는 공개하지 않는다.
      if (result.status === 401) return reply(503, {error:"github_auth"});
      if (result.status === 403 || result.status === 404) return reply(503, {error:"github_access"});
      if (result.status === 410) return reply(503, {error:"issues_disabled"});
      if (result.status === 422) return reply(422, {error:"github_validation"});
      if (result.status !== 201) return reply(502, {error:"github_response"});
      const {number} = await result.json();
      return Number.isSafeInteger(number) ? reply(201, {number}) : reply(502);
    } catch { return reply(502, {error:"github_connection"}); }
}
