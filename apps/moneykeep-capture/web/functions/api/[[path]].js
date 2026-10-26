// Cloudflare Pages Function: forwards the phone's /api/* requests to the MoneyKeep
// capture server through Cloudflare Access (mobile-capture.md "Pages Function").
//
// Written from Cloudflare's documentation: Pages Functions routing (a `[[path]].js`
// file under functions/api/ matches every path below /api/), the `onRequest(context)`
// handler with `context.request` and `context.env` (environment variables and
// secrets), and Access service tokens (the `CF-Access-Client-Id` and
// `CF-Access-Client-Secret` request headers). The browser therefore talks only to its
// own origin, so no CORS preflight ever meets Access.
//
// Environment (Pages secrets): CAPTURE_API_ORIGIN (e.g. https://capture-api.example.com),
// CF_ACCESS_CLIENT_ID, CF_ACCESS_CLIENT_SECRET.

const MAX_BODY = 12 * 1024 * 1024;
// Request headers passed on; everything else (Cookie included) is dropped.
const FORWARDED = ["content-type", "authorization", "accept"];

function error(status, code, message) {
  return new Response(JSON.stringify({ error: { code, message } }), {
    status,
    headers: { "content-type": "application/json", "cache-control": "no-store" },
  });
}

/** The configured origin (`https://host[:port]`), or null. */
function configuredOrigin(value) {
  if (typeof value !== "string" || value.trim() === "") return null;
  try {
    const u = new URL(value.trim());
    if (u.protocol !== "https:" || u.username || u.password) return null;
    return u.origin;
  } catch {
    return null;
  }
}

/** Read a body of at most `limit` bytes; null when it is larger. */
async function readLimited(stream, limit) {
  if (!stream) return new Uint8Array(0);
  const reader = stream.getReader();
  const parts = [];
  let size = 0;
  for (;;) {
    const { done, value } = await reader.read();
    if (done) break;
    size += value.byteLength;
    if (size > limit) {
      try { await reader.cancel(); } catch { /* ignored */ }
      return null;
    }
    parts.push(value);
  }
  const out = new Uint8Array(size);
  let at = 0;
  for (const p of parts) {
    out.set(p, at);
    at += p.byteLength;
  }
  return out;
}

export async function onRequest(context) {
  const { request, env } = context;
  const origin = configuredOrigin(env.CAPTURE_API_ORIGIN);
  if (!origin || !env.CF_ACCESS_CLIENT_ID || !env.CF_ACCESS_CLIENT_SECRET) {
    return error(500, "not_configured", "The capture site is not configured yet.");
  }
  const url = new URL(request.url);
  if (!url.pathname.startsWith("/api/")) {
    return error(404, "not_found", "No such address.");
  }
  // Only ever the one configured origin: the path is appended as text and the
  // result's origin checked.
  let target;
  try {
    target = new URL(origin + url.pathname + url.search);
  } catch {
    return error(400, "bad_request", "Bad address.");
  }
  if (target.origin !== origin) {
    return error(400, "bad_request", "Bad address.");
  }
  const declared = Number(request.headers.get("content-length") || "0");
  if (declared > MAX_BODY) {
    return error(413, "too_large", "This upload is too large.");
  }
  let body;
  if (request.method !== "GET" && request.method !== "HEAD") {
    body = await readLimited(request.body, MAX_BODY);
    if (body === null) {
      return error(413, "too_large", "This upload is too large.");
    }
  }
  const headers = new Headers();
  for (const name of FORWARDED) {
    const v = request.headers.get(name);
    if (v) headers.set(name, v);
  }
  headers.set("CF-Access-Client-Id", env.CF_ACCESS_CLIENT_ID);
  headers.set("CF-Access-Client-Secret", env.CF_ACCESS_CLIENT_SECRET);
  let upstream;
  try {
    upstream = await fetch(target.toString(), {
      method: request.method,
      headers,
      body,
      redirect: "manual",
    });
  } catch {
    return error(502, "unreachable", "The capture server could not be reached.");
  }
  if (upstream.status >= 300 && upstream.status < 400) {
    // Access answers a refused service token with a redirect to its login page.
    return error(502, "access_refused", "Cloudflare Access refused the capture site's service token.");
  }
  const out = new Headers(upstream.headers);
  out.delete("set-cookie");
  out.set("cache-control", "no-store");
  return new Response(upstream.body, { status: upstream.status, headers: out });
}
