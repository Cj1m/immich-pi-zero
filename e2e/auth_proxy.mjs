#!/usr/bin/env node
// This server accepts a session only from the immich_access_token cookie.
// Upstream e2e sends Authorization: Bearer. The proxy copies that token onto
// the cookie so the unmodified suite can sign in.

import http from 'node:http';
import net from 'node:net';

const listenPort = Number(process.env.E2E_PROXY_PORT || 2285);
const targetPort = Number(process.env.E2E_SERVER_PORT || 2287);
const targetHost = '127.0.0.1';

function injectCookie(headers) {
  const next = { ...headers };
  const authorization = next.authorization;
  if (!authorization || !authorization.toLowerCase().startsWith('bearer ')) {
    return next;
  }
  const token = authorization.slice(7).trim();
  if (!token) {
    return next;
  }
  const cookie = next.cookie || '';
  if (!cookie.split(';').some((part) => part.trim().startsWith('immich_access_token='))) {
    next.cookie = cookie ? `${cookie}; immich_access_token=${token}` : `immich_access_token=${token}`;
  }
  return next;
}

const server = http.createServer((req, res) => {
  const headers = injectCookie(req.headers);
  const proxy = http.request(
    {
      hostname: targetHost,
      port: targetPort,
      path: req.url,
      method: req.method,
      headers,
    },
    (upstream) => {
      res.writeHead(upstream.statusCode || 502, upstream.headers);
      upstream.pipe(res);
    },
  );
  proxy.on('error', (error) => {
    if (!res.headersSent) {
      res.writeHead(502, { 'content-type': 'text/plain' });
    }
    res.end(String(error));
  });
  req.pipe(proxy);
});

server.on('upgrade', (req, socket, head) => {
  const headers = injectCookie(req.headers);
  const upstream = net.connect(targetPort, targetHost, () => {
    let raw = `${req.method} ${req.url} HTTP/1.1\r\n`;
    for (const [name, value] of Object.entries(headers)) {
      if (value === undefined) continue;
      if (Array.isArray(value)) {
        for (const item of value) raw += `${name}: ${item}\r\n`;
      } else {
        raw += `${name}: ${value}\r\n`;
      }
    }
    raw += '\r\n';
    upstream.write(raw);
    if (head && head.length) upstream.write(head);
    socket.pipe(upstream);
    upstream.pipe(socket);
  });
  upstream.on('error', () => socket.destroy());
  socket.on('error', () => upstream.destroy());
});

server.listen(listenPort, '::', () => {
  console.error(`e2e auth proxy listening on ${listenPort} -> ${targetPort}`);
});
