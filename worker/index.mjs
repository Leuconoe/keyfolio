const endpoint = "https://api.github.com/repos/Leuconoe/keyfolio/issues";
const reply = (status, data = {}) => Response.json(data, {
  status, headers: { "Cache-Control": "no-store" }
});

export default {
  async fetch(request, env) {
    const path = new URL(request.url).pathname;
    if (path === "/health" && request.method === "GET")
      return reply(env.GITHUB_TOKEN ? 200 : 503, {configured: !!env.GITHUB_TOKEN});
    if (path !== "/report") return reply(404);
    if (request.method !== "POST") return reply(405);
    if (!env.GITHUB_TOKEN) return reply(503);
    if (!/^application\/json(?:;|$)/i.test(request.headers.get("Content-Type") || "")) return reply(415);
    const size = Number(request.headers.get("Content-Length"));
    if (!Number.isInteger(size) || size < 1 || size > 16384) return reply(413);
    const ip = request.headers.get("CF-Connecting-IP") || "unknown";
    if (!(await env.REPORT_LIMIT.limit({key: ip})).success) return reply(429);
    const data = await request.json().catch(() => null);
    if (!data || typeof data.title !== "string" || typeof data.body !== "string") return reply(400);
    const title = data.title.trim(), body = data.body.trim();
    if (!title || title.length > 100 || /[\r\n]/.test(title) || !body || body.length > 3000) return reply(400);
    if (/(github_pat_|gh[pousr]_|-----BEGIN .*PRIVATE KEY)/i.test(title + body)) return reply(400);
    if (!(await env.TOTAL_LIMIT.limit({key: "reports"})).success) return reply(429);
    // 외부 입력은 인용된 본문으로만 전달한다. 저장소, 경로, 작업, 라벨은 변경할 수 없다.
    const literal = body.replaceAll("@", "＠").replace(/^/gm, "    ");
    try {
      const result = await fetch(endpoint, {
        method: "POST", redirect: "error",
        headers: {
          "Authorization": "Bearer " + env.GITHUB_TOKEN,
          "Accept": "application/vnd.github+json",
          "User-Agent": "Keyfolio-Reports",
          "Content-Type": "application/json"
        },
        body: JSON.stringify({
          title: "[Keyfolio] " + title.replaceAll("@", "＠"),
          body: "Keyfolio 앱에서 접수된 외부 사용자 신고입니다. 작성자 계정은 접수 담당 계정입니다.\n\n" + literal
        })
      });
      if (result.status !== 201) return reply(502);
      const {number} = await result.json();
      return Number.isSafeInteger(number) ? reply(201, {number}) : reply(502);
    } catch { return reply(502); }
  }
};
