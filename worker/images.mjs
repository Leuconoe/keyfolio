const maxSize = 2 * 1024 * 1024;
const lifetime = 90 * 86400;
const publicBase = "https://keyfolio-reports.n-leuconoe.workers.dev/attachments/";
const imagePath = /^\/attachments\/([0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}\.png)$/;

// 두 클라이언트가 다시 인코딩한 RGB/RGBA PNG만 받는다. 부가 정보 청크는 저장하지 않는다.
async function screenshot(file) {
  if (typeof file === "string" || file.type !== "image/png" || file.size > maxSize) return null;
  const bytes = new Uint8Array(await file.arrayBuffer());
  if (bytes.length < 57 || ![137,80,78,71,13,10,26,10].every((v,i)=>bytes[i] === v)) return null;
  const data = new DataView(bytes.buffer);
  const chunks = [bytes.subarray(0,8)];
  let pixels = false;
  for (let i=8, count=0; i+12<=bytes.length && count<1024; count++) {
    const size = data.getUint32(i);
    const end = i + 12 + size;
    if (end > bytes.length) return null;
    const kind = String.fromCharCode(...bytes.subarray(i+4,i+8));
    if (i === 8) {
      if (kind !== "IHDR" || size !== 13 || bytes[24] !== 8 || ![2,6].includes(bytes[25])) return null;
      if ([data.getUint32(16),data.getUint32(20)].some(n=>!n || n>1280)) return null;
      if (bytes[26] || bytes[27] || bytes[28] > 1) return null;
    } else if (kind === "IEND") {
      if (!pixels || size || end !== bytes.length) return null;
      chunks.push(bytes.subarray(i,end));
      return new Blob(chunks).arrayBuffer();
    } else if (kind === "IDAT") {
      pixels ||= size > 0;
    } else if (!(bytes[i+4] & 32)) return null;
    if (kind === "IHDR" || kind === "IDAT") chunks.push(bytes.subarray(i,end));
    i = end;
  }
  return null;
}

export async function parseReport(request) {
  const form = await request.formData();
  const files = form.getAll("image");
  if (!files.length || files.length > 3) return null;
  const images = await Promise.all(files.map(screenshot));
  if (images.some(image=>!image)) return null;
  const body = form.get("body");
  if (typeof body !== "string") return null;
  // Browsers serialize form line endings as CRLF. Count the same characters as the editor.
  return {title:form.get("title"),body:body.replaceAll("\r\n","\n"),images};
}

export async function serveImage(request, store, path) {
  const key = imagePath.exec(path)?.[1];
  if (!key || !store || !["GET","HEAD"].includes(request.method)) return new Response(null,{status:404});
  const bytes = await store.get(key,"arrayBuffer");
  if (!bytes) return new Response(null,{status:404, headers:{"Cache-Control":"no-store"}});
  return new Response(request.method === "HEAD" ? null : bytes,{headers:{
    "Content-Type":"image/png", "X-Content-Type-Options":"nosniff",
    "Content-Security-Policy":"default-src 'none'; sandbox",
    "Cache-Control":"public, max-age=300"
  }});
}

export async function storeImages(store, images, keys) {
  if (!images.length) return "";
  for (const image of images) {
    const key = crypto.randomUUID()+".png";
    await store.put(key,image,{expirationTtl:lifetime});
    keys.push(key);
  }
  return "\n\n첨부 화면 (90일 보관)\n\n" +
    keys.map((key,i)=>`![첨부 화면 ${i+1}](${publicBase}${key})`).join("\n\n");
}

export function discardImages(store, keys) {
  return Promise.allSettled(keys.map(key=>store.delete(key)));
}
