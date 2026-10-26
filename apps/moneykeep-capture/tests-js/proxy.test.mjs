// mobile-capture.md AT18: the Pages Function forwards only to CAPTURE_API_ORIGIN, adds
// the two service token headers, strips cookies and refuses a 13 MB body.
// Run: node --test apps/moneykeep-capture/tests-js/   (Node 18+: fetch, Request,
// Response and Headers are built in; no packages needed).
import { test } from "node:test";
import assert from "node:assert/strict";
import { onRequest } from "../web/functions/api/[[path]].js";

const env = {
  CAPTURE_API_ORIGIN: "https://capture-api.example.test",
  CF_ACCESS_CLIENT_ID: "client-id.access",
  CF_ACCESS_CLIENT_SECRET: "client-secret-value",
};

function withFetch(reply, fn) {
  const calls = [];
  const saved = globalThis.fetch;
  globalThis.fetch = async (url, init) => {
    calls.push({ url, init });
    return reply(url, init);
  };
  return fn(calls).finally(() => {
    globalThis.fetch = saved;
  });
}

const ok = () =>
  new Response('{"ok":true}', {
    status: 200,
    headers: { "content-type": "application/json", "set-cookie": "a=b" },
  });

test("forwards to the configured origin with the service token, without cookies", () =>
  withFetch(ok, async (calls) => {
    const request = new Request("https://capture.example.test/api/v1/expenses?x=1", {
      method: "POST",
      headers: {
        "content-type": "application/json",
        authorization: "Bearer phone-token",
        cookie: "CF_Authorization=secret-cookie",
        "x-other": "dropped",
      },
      body: '{"client_id":"c"}',
    });
    const resp = await onRequest({ request, env });
    assert.equal(resp.status, 200);
    assert.equal(resp.headers.get("set-cookie"), null);
    assert.equal(calls.length, 1);
    const { url, init } = calls[0];
    assert.equal(url, "https://capture-api.example.test/api/v1/expenses?x=1");
    assert.equal(init.method, "POST");
    assert.equal(init.headers.get("cf-access-client-id"), "client-id.access");
    assert.equal(init.headers.get("cf-access-client-secret"), "client-secret-value");
    assert.equal(init.headers.get("authorization"), "Bearer phone-token");
    assert.equal(init.headers.get("content-type"), "application/json");
    assert.equal(init.headers.get("cookie"), null);
    assert.equal(init.headers.get("x-other"), null);
    assert.equal(new TextDecoder().decode(init.body), '{"client_id":"c"}');
  }));

test("never forwards anywhere else", () =>
  withFetch(ok, async (calls) => {
    for (const path of ["//evil.example.test/api/v1/lists", "/other", "/api/../x"]) {
      const resp = await onRequest({
        request: new Request("https://capture.example.test" + path),
        env,
      });
      if (calls.length > 0) {
        assert.ok(calls.every((c) => c.url.startsWith(env.CAPTURE_API_ORIGIN + "/")), path);
      } else {
        assert.ok(resp.status >= 400, path);
      }
    }
    const unset = await onRequest({
      request: new Request("https://capture.example.test/api/v1/lists"),
      env: { ...env, CAPTURE_API_ORIGIN: "http://plain.example.test" },
    });
    assert.equal(unset.status, 500);
  }));

test("refuses a 13 MB body", () =>
  withFetch(ok, async (calls) => {
    const big = new Uint8Array(13 * 1024 * 1024);
    const declared = await onRequest({
      request: new Request("https://capture.example.test/api/v1/receipts", {
        method: "POST",
        headers: { "content-type": "image/jpeg", "content-length": String(big.length) },
        body: big,
      }),
      env,
    });
    assert.equal(declared.status, 413);
    // Streamed without a length.
    const stream = new ReadableStream({
      start(c) {
        for (let i = 0; i < 13; i++) c.enqueue(new Uint8Array(1024 * 1024));
        c.close();
      },
    });
    const streamed = await onRequest({
      request: new Request("https://capture.example.test/api/v1/receipts", {
        method: "POST",
        headers: { "content-type": "image/jpeg" },
        body: stream,
        duplex: "half",
      }),
      env,
    });
    assert.equal(streamed.status, 413);
    assert.equal(calls.length, 0);
  }));

test("a redirect from Access is reported, not followed", () =>
  withFetch(
    () => new Response(null, { status: 302, headers: { location: "https://team.cloudflareaccess.com/login" } }),
    async () => {
      const resp = await onRequest({
        request: new Request("https://capture.example.test/api/v1/lists"),
        env,
      });
      assert.equal(resp.status, 502);
    },
  ));
