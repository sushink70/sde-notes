# Backend APIs: The Complete Mental-Model Guide

> Goal of this document: not to memorize tools, but to build an accurate **mental model** of how a backend API works from the moment a user taps a button until bytes come back, and of every layer that can break, slow down, or be attacked along the way. Once the model is right, frameworks and languages become interchangeable details.

---

## Table of Contents

0. [How to Use This Guide & The Core Mental Model](#0-how-to-use-this-guide--the-core-mental-model)
1. [What a Backend API Actually Is](#1-what-a-backend-api-actually-is)
2. [Networking Foundations](#2-networking-foundations)
3. [HTTP in Depth](#3-http-in-depth)
4. [API Styles: REST, GraphQL, gRPC, WebSocket, SSE, Webhooks](#4-api-styles)
5. [REST API Design in Depth](#5-rest-api-design-in-depth)
6. [Anatomy of a Backend Service (Internal Architecture)](#6-anatomy-of-a-backend-service)
7. [Real Production Architecture (End to End)](#7-real-production-architecture-end-to-end)
8. [Data Layer](#8-data-layer)
9. [Caching](#9-caching)
10. [Authentication & Authorization](#10-authentication--authorization)
11. [API Security](#11-api-security)
12. [Concurrency Models & Server Internals](#12-concurrency-models--server-internals)
13. [Async Processing, Queues & Event-Driven Design](#13-async-processing-queues--event-driven-design)
14. [Reliability & Resilience Patterns](#14-reliability--resilience-patterns)
15. [Scalability & Distributed-Systems Fundamentals](#15-scalability--distributed-systems-fundamentals)
16. [Observability](#16-observability)
17. [Testing Strategy](#17-testing-strategy)
18. [Deployment, Infrastructure & DevOps](#18-deployment-infrastructure--devops)
19. [Gateways, Service Mesh, BFF](#19-gateways-service-mesh-bff)
20. [Performance Engineering](#20-performance-engineering)
21. [API Documentation, Contracts & Lifecycle](#21-api-documentation-contracts--lifecycle)
22. [The Significance of Rust and Go in Backend Engineering](#22-the-significance-of-rust-and-go-in-backend-engineering)
23. [Putting It Together: Thinking Checklist, Design Walkthrough, Roadmap, Glossary](#23-putting-it-together)

---

## 0. How to Use This Guide & The Core Mental Model

### 0.1 The five questions behind every backend decision

Every backend design question reduces to five questions. Keep them in your head:

| # | Question | Examples of what it covers |
|---|----------|----------------------------|
| 1 | **Where does state live?** | DB, cache, memory, client, token, queue |
| 2 | **What happens when it fails?** | Timeouts, retries, partial failure, crash mid-request |
| 3 | **What happens when it's slow?** | Backpressure, queues, timeouts, load shedding |
| 4 | **What happens when it's hostile?** | Auth, validation, rate limits, injection |
| 5 | **What happens when it's 100x bigger?** | Statelessness, sharding, caching, async |

### 0.2 The central mental model: a request is a *journey through queues*

A backend is not "code that answers questions". It is a **pipeline of queues and resources**:

```
 Request ──► [queue] ──► CPU ──► [queue] ──► DB conn ──► [queue] ──► Disk/Network ──► Response
```

Each arrow is a place where waiting happens. Performance engineering is finding which queue is longest. Reliability engineering is deciding what happens when any queue is full or any resource disappears. Security engineering is deciding who is allowed to enter the pipeline at all.

### 0.3 Three universal truths

1. **The network is unreliable.** Packets drop, connections reset, DNS lies, peers die mid-sentence. Design for it.
2. **State is the hard part.** Stateless compute is easy to scale. Everything difficult (consistency, transactions, caching, ordering) comes from state.
3. **Every abstraction leaks.** ORMs leak SQL, SQL leaks disk, frameworks leak HTTP, HTTP leaks TCP. Knowing one layer below where you work is what separates debugging in minutes from debugging in days.

### 0.4 Vocabulary used in this guide

- **Client**: anything that sends requests (browser, mobile app, another service, CLI).
- **Server / service**: process that listens and responds.
- **Endpoint**: a URL + method (e.g. `GET /users/42`).
- **Payload / body**: data carried in a request or response.
- **Latency**: time for one request. **Throughput**: requests per second. **Concurrency**: requests in flight at once.
- **Idempotent**: doing it N times has the same effect as doing it once.
- **Stateless**: server keeps no per-client memory between requests (the request carries everything needed).

---

## 1. What a Backend API Actually Is

### 1.1 Definition

An **API (Application Programming Interface)** is a *contract*: "if you send me a message in this shape, I will do this and reply in that shape." A **backend API** is that contract exposed by a server program so that other programs (frontends, mobile apps, partner systems, other services) can use the business capabilities and data of a system without knowing how it is implemented.

```
  Frontend / Mobile / Partner / Service
                |
                |   contract (URLs, methods, schemas, errors, auth)
                v
        +---------------+
        |  Backend API  |   <- hides: DB, caches, queues, 3rd party calls, logic
        +---------------+
```

### 1.2 What a backend is responsible for

| Responsibility | Why it can't live in the client |
|----------------|----------------------------------|
| **Business rules** | Clients can be modified by attackers; server is the trust boundary |
| **Persistence** | Browsers/phones are ephemeral; data must outlive devices |
| **Authentication / Authorization** | Secrets and permission decisions must be server-side |
| **Integration** | Payment gateways, email, SMS, other internal systems need secret keys |
| **Coordination** | Many users act on shared data; someone must serialize/resolve conflicts |
| **Heavy compute** | Search, ML inference, reports, media processing |

> **Golden rule: never trust the client.** Anything the client sends (including "hidden" fields, JWT contents it can read, prices, user IDs) must be validated again on the server.

### 1.3 Types of "backend API" you will meet

| Type | Audience | Typical protocol |
|------|----------|------------------|
| Public API | External developers (Stripe, Twilio) | REST/JSON, webhooks |
| Private/first-party API | Your own web/mobile apps | REST, GraphQL |
| Internal service API | Service-to-service | gRPC, REST, messaging |
| Partner API | B2B integrations | REST, SOAP, files, webhooks |
| Admin/ops API | Internal tooling | REST |

### 1.4 The complete life of one request (high-level)

```
 User taps "Pay"
      |
      v
 [1] Client builds request  (JSON body, Authorization header)
      |
 [2] DNS lookup  api.shop.com -> 203.0.113.10
      |
 [3] TCP handshake (SYN, SYN-ACK, ACK)  [QUIC for HTTP/3]
      |
 [4] TLS handshake (certs, keys)   -> encrypted channel
      |
 [5] HTTP request sent over the channel
      |
 [6] CDN / WAF / DDoS shield  (edge)
      |
 [7] Load balancer picks a healthy server
      |
 [8] API gateway: authN, rate limit, routing
      |
 [9] Service process: middleware -> router -> handler
      |
 [10] Business logic -> DB / cache / other services / queue
      |
 [11] Response built (status, headers, body)
      |
 [12] Travels back through all layers; client renders
```

Each numbered step is covered in detail in this guide.

---

## 2. Networking Foundations

### 2.1 The layered model (what you really need)

```
 +-----------------------------------------------------------+
 | Application   HTTP, gRPC, WebSocket, DNS, SMTP            |  <- you write this
 +-----------------------------------------------------------+
 | Security      TLS (encryption, identity)                  |
 +-----------------------------------------------------------+
 | Transport     TCP (reliable stream)  /  UDP (datagrams)   |  <- QUIC = UDP + reliability + TLS
 +-----------------------------------------------------------+
 | Network       IP (addressing, routing)                    |
 +-----------------------------------------------------------+
 | Link/Physical Ethernet, Wi-Fi, fiber                      |
 +-----------------------------------------------------------+
```

### 2.2 IP, ports, sockets

- **IP address** identifies a machine (IPv4 `203.0.113.10`, IPv6 `2001:db8::1`).
- **Port** (0-65535) identifies a program on that machine. HTTP 80, HTTPS 443, Postgres 5432, MySQL 3306, Redis 6379.
- **Socket** = the OS object for one endpoint of a connection, identified by the 4-tuple `(src IP, src port, dst IP, dst port)`.
- A server `bind()`s to a port, `listen()`s, then `accept()`s connections; each accepted connection is a new socket.

### 2.3 DNS (Domain Name System)

DNS converts `api.shop.com` to an IP.

```
 Client ──► Stub resolver (OS cache) ──► Recursive resolver (ISP / 8.8.8.8 / 1.1.1.1)
                                              |
                          +-------------------+-------------------+
                          v                   v                   v
                     Root servers  ──►   .com TLD servers  ──►  shop.com authoritative NS
                                                                   returns A / AAAA / CNAME
```

Record types: `A` (IPv4), `AAAA` (IPv6), `CNAME` (alias), `MX` (mail), `TXT` (verification, SPF), `NS` (name servers), `SRV` (service+port), `ALIAS/ANAME` (CNAME-at-apex).

**TTL** controls caching. Low TTL = faster failover, more lookups. DNS is also a cheap load-balancing/failover tool (multiple A records, GeoDNS, latency-based routing) but is *slow to react* because of caching.

**Failure mode**: DNS is a frequent hidden dependency. Cache lookups in long-lived clients properly and always have timeouts on resolution.

### 2.4 TCP (Transmission Control Protocol)

TCP gives a **reliable, ordered byte stream**. Key mechanics:

```
 Client                          Server
   | ---- SYN (seq=x) ------------> |
   | <--- SYN-ACK (seq=y, ack=x+1)- |
   | ---- ACK (ack=y+1) ----------> |      <- 1 RTT before data
   |  ... data flows ...            |
   | ---- FIN ---------------------> |     <- close
```

- **Reliability**: sequence numbers + acknowledgments + retransmission.
- **Flow control**: receiver's window prevents overwhelming the receiver.
- **Congestion control**: sender slows when loss detected (Cubic, BBR).
- **Slow start**: new connections start slow; reusing connections (keep-alive) avoids paying this again.
- **Head-of-line (HOL) blocking**: one lost packet stalls everything behind it on that connection.
- **TIME_WAIT**: closed connections linger; very high connection churn can exhaust ephemeral ports.
- **Nagle's algorithm / TCP_NODELAY**: batching small writes; latency-sensitive services set `TCP_NODELAY`.
- **Backlog**: the kernel queue of completed-but-not-yet-`accept()`ed connections; if your app is slow to accept, new connections are dropped/reset.

### 2.5 UDP and QUIC

- **UDP**: no connection, no ordering, no retransmission. Used for DNS, video, games.
- **QUIC**: built on UDP; implements reliability, congestion control, and TLS 1.3 itself, with **independent streams** (no cross-stream HOL blocking) and **connection migration** (survives Wi-Fi to cellular switch). This is the transport for **HTTP/3**.

### 2.6 TLS (Transport Layer Security)

Provides **confidentiality** (encryption), **integrity** (tamper detection), **authentication** (server proves identity via certificate).

```
 Client                                   Server
   | -- ClientHello (versions, ciphers, key share, SNI) -->
   | <-- ServerHello + Certificate + key share + Finished --
   | -- Finished ------------------------------------------>
   |  === encrypted application data (HTTP) ===
```

- **TLS 1.3**: 1-RTT handshake (0-RTT resumption possible, with replay risk, only for idempotent requests).
- **Certificate chain**: leaf -> intermediate -> root CA trusted by the client OS/browser. Issued by CAs (Let's Encrypt automates it).
- **SNI**: client says which hostname it wants, so one IP can host many certs.
- **mTLS (mutual TLS)**: *both* sides present certs; used for service-to-service identity.
- **TLS termination**: usually done at the load balancer/gateway; traffic inside may be plain (less secure) or re-encrypted (zero trust).
- **HSTS** header forces browsers to always use HTTPS.

### 2.7 Connection management (very important in practice)

Opening a connection costs: DNS + TCP (1 RTT) + TLS (1 RTT) = **2-3 round trips before the first byte of data**. Therefore:

- **Keep-alive / connection reuse**: reuse a connection for many requests.
- **Connection pooling** in HTTP clients and DB drivers.
- **HTTP/2 multiplexing**: many requests on one connection.
- **Timeouts at every stage**: connect timeout, TLS timeout, read/write timeout, idle timeout, overall deadline.

> A missing timeout is the single most common cause of production cascading failures. "Infinite" is not a valid timeout.

### 2.8 Latency reality (numbers every engineer should know)

| Operation | Approx. time |
|-----------|--------------|
| L1 cache reference | ~1 ns |
| Main memory reference | ~100 ns |
| SSD random read | ~50-150 µs |
| Round trip inside same datacenter | ~0.5 ms |
| Read 1 MB sequentially from SSD | ~1 ms |
| Disk (HDD) seek | ~5-10 ms |
| Cross-continent round trip | ~100-200 ms |

Takeaway: **network hops and disk are millions of times slower than memory.** Reducing the *number of round trips* usually beats micro-optimizing code.

---

## 3. HTTP in Depth

HTTP is a request/response, text-oriented (HTTP/1.x) or binary-framed (HTTP/2, 3) application protocol. It is *stateless by design*.

### 3.1 Anatomy of a request and response

```
 REQUEST                                       RESPONSE
 ---------------------------------------      ---------------------------------------
 POST /v1/orders HTTP/1.1                      HTTP/1.1 201 Created
 Host: api.shop.com                            Content-Type: application/json
 Authorization: Bearer eyJhbGciOi...           Location: /v1/orders/9001
 Content-Type: application/json                ETag: "a1b2c3"
 Accept: application/json                      Cache-Control: no-store
 Idempotency-Key: 7c9e6679-...                 X-Request-Id: 5f1d...
 User-Agent: shop-ios/3.2                      Content-Length: 58
 Content-Length: 61                            
                                               {"id":9001,"status":"pending","total":4999}
 {"items":[{"sku":"A1","qty":2}]}
```

Parts: **request line** (method, target, version), **headers**, blank line, optional **body**; **status line**, headers, body.

### 3.2 Methods and their semantics

| Method | Purpose | Safe? (no side effects) | Idempotent? | Has body? |
|--------|---------|:----:|:----:|:----:|
| GET | Retrieve | Yes | Yes | No (by convention) |
| HEAD | GET without body | Yes | Yes | No |
| OPTIONS | Capabilities / CORS preflight | Yes | Yes | No |
| POST | Create / non-idempotent action | No | **No** | Yes |
| PUT | Replace whole resource | No | Yes | Yes |
| PATCH | Partial update | No | Not guaranteed | Yes |
| DELETE | Remove | No | Yes | Usually no |

**Why idempotency matters**: networks fail *after* the server did the work but *before* the client got the reply. The client must retry. Idempotent methods are safe to retry automatically; POST is not (double charge!) unless you add an **Idempotency-Key** (section 14.6).

### 3.3 Status codes (grouped, with when-to-use)

| Range | Meaning | Key codes |
|-------|---------|-----------|
| 1xx | Informational | 100 Continue, 101 Switching Protocols (WebSocket upgrade) |
| 2xx | Success | **200** OK, **201** Created (+`Location`), **202** Accepted (async, not done yet), **204** No Content |
| 3xx | Redirect | 301 Permanent, 302/307 Temporary (307 keeps method), 308 Permanent (keeps method), **304** Not Modified (cache validation) |
| 4xx | Client's fault | **400** Bad Request (malformed), **401** Unauthenticated (who are you?), **403** Forbidden (I know you, no), **404** Not Found, **405** Method Not Allowed, **409** Conflict (state/version conflict), **410** Gone, **412** Precondition Failed (ETag mismatch), **413** Payload Too Large, **415** Unsupported Media Type, **422** Unprocessable (valid syntax, invalid semantics), **429** Too Many Requests (+`Retry-After`) |
| 5xx | Server's fault | **500** Internal Error, **502** Bad Gateway (upstream sent garbage), **503** Service Unavailable (overloaded/maintenance), **504** Gateway Timeout (upstream too slow) |

Common confusion: **401 vs 403.** 401 = "I don't know who you are" (missing/invalid credentials). 403 = "I know who you are and you're not allowed."

### 3.4 Important headers

**Request:** `Host`, `Authorization`, `Accept` (what I can read), `Content-Type` (what I'm sending), `Content-Length`, `User-Agent`, `Cookie`, `If-None-Match` / `If-Modified-Since` (conditional GET), `If-Match` (optimistic concurrency), `Range`, `Accept-Encoding` (gzip, br), `Origin`, `X-Forwarded-For` / `Forwarded` (original client IP behind proxies, **spoofable unless set by your trusted proxy**), `Idempotency-Key`, `traceparent` (W3C trace context).

**Response:** `Content-Type`, `Content-Encoding`, `Location`, `Set-Cookie`, `Cache-Control`, `ETag`, `Last-Modified`, `Retry-After`, `Vary`, `WWW-Authenticate`, `Strict-Transport-Security`, CORS headers (`Access-Control-*`), `Content-Security-Policy`, `X-Content-Type-Options: nosniff`.

### 3.5 HTTP versions

| | HTTP/1.1 | HTTP/2 | HTTP/3 |
|---|---|---|---|
| Format | Text | Binary frames | Binary frames |
| Transport | TCP | TCP | **QUIC (UDP)** |
| Multiplexing | No (one request at a time per connection; browsers open ~6 conns) | **Yes** (streams on one connection) | Yes, **no cross-stream HOL blocking** |
| Header compression | No | HPACK | QPACK |
| Server push | n/a | Existed, now effectively deprecated | n/a |
| Typical use | Legacy, simple, debugging | Default for most APIs/browsers | Mobile/high-loss networks |

HOL blocking: HTTP/1.1 has *application-level* HOL (request 2 waits for response 1). HTTP/2 fixes that but still has *TCP-level* HOL (one lost packet stalls all streams). HTTP/3 fixes that too.

### 3.6 Caching (HTTP-level)

```
 Client ──GET /img/1──► Server
        ◄─ 200, ETag:"v7", Cache-Control: max-age=3600 ─

 (within 1 hour: served from local cache, no network)

 After expiry:
 Client ──GET /img/1, If-None-Match:"v7"──► Server
        ◄───────── 304 Not Modified (no body) ─────────
```

`Cache-Control` directives: `max-age`, `s-maxage` (shared caches/CDN), `no-cache` (must revalidate), `no-store` (never store: use for sensitive data), `private` (browser only), `public`, `immutable`, `stale-while-revalidate`, `stale-if-error`. **`Vary`** tells caches which request headers change the response (e.g. `Vary: Accept-Encoding, Authorization`). Forgetting `Vary` causes cache poisoning / leaking one user's data to another.

### 3.7 Content negotiation, encoding, and streaming

- **Content negotiation**: `Accept` / `Content-Type` choose JSON vs XML vs Protobuf.
- **Compression**: `Accept-Encoding: gzip, br, zstd` -> `Content-Encoding`. Compress text; don't compress already-compressed (images, video).
- **Chunked transfer** (HTTP/1.1) and **streaming bodies** allow responses of unknown length.
- **Range requests** (`Range: bytes=0-1023`, `206 Partial Content`) enable resumable downloads and video seeking.
- **Multipart/form-data** for file uploads; for large files prefer **pre-signed URLs** so uploads go straight to object storage, bypassing your servers.

### 3.8 CORS (Cross-Origin Resource Sharing)

Browsers enforce the **same-origin policy**: JS on `https://app.com` cannot read responses from `https://api.com` unless `api.com` opts in. CORS is that opt-in.

```
 Browser (page at https://app.com)                    API (https://api.com)
   | -- OPTIONS /orders (preflight) ---------------------> |
   |    Origin: https://app.com                            |
   |    Access-Control-Request-Method: POST                |
   |    Access-Control-Request-Headers: authorization      |
   | <-- 204                                               |
   |     Access-Control-Allow-Origin: https://app.com      |
   |     Access-Control-Allow-Methods: GET, POST           |
   |     Access-Control-Allow-Headers: authorization       |
   |     Access-Control-Max-Age: 600                       |
   | -- POST /orders (real request) ---------------------> |
```

Facts to remember: CORS protects **browsers**, not your API (curl ignores it); it is *not* authentication; never combine `Allow-Origin: *` with credentials; reflect only an allow-list of origins.

### 3.9 Cookies

`Set-Cookie: sid=abc; HttpOnly; Secure; SameSite=Lax; Path=/; Max-Age=3600`

- `HttpOnly`: JS can't read it (blocks XSS theft).
- `Secure`: HTTPS only.
- `SameSite=Strict|Lax|None`: controls cross-site sending (CSRF defense).
- `Domain/Path`: scope. `__Host-` prefix: strongest binding.

### 3.10 URL anatomy

```
 https://user@api.shop.com:443/v1/orders/42/items?status=open&limit=20#frag
 \___/   \__/ \__________/ \_/ \_________________/ \_______________/ \__/
scheme userinfo   host    port        path              query       fragment (client-only, never sent)
```

Path = *what*; query = *how to filter/sort/page*; body = *data*; headers = *metadata*. Percent-encode special characters.

---

## 4. API Styles

### 4.1 Overview

| Style | Shape | Strength | Weakness | Best for |
|-------|-------|----------|----------|----------|
| **REST** | Resources + HTTP verbs | Simple, cacheable, ubiquitous tooling | Over/under-fetching, many round trips | Public APIs, CRUD systems |
| **GraphQL** | One endpoint, client-specified query | Fetch exactly what you need, one round trip, strong schema | Caching harder, N+1 risk, query-cost attacks, complexity | Complex UIs, many client types |
| **gRPC** | Protobuf over HTTP/2, RPC-style | Fast, typed, streaming, codegen | Not browser-native (needs gRPC-Web), less human-debuggable | Internal service-to-service |
| **WebSocket** | Persistent bidirectional channel | Real-time, low overhead per message | Stateful connections complicate scaling | Chat, live collab, games |
| **SSE (Server-Sent Events)** | Server -> client stream over HTTP | Simple, auto-reconnect | One-directional | Live feeds, notifications, LLM token streaming |
| **Webhooks** | Server calls *your* URL on events | Push without polling | You must verify, retry, dedupe | Payments, CI, integrations |
| **SOAP** | XML envelope, WSDL | Formal contracts, WS-* security | Verbose, heavy | Legacy enterprise/banking |
| **JSON-RPC / tRPC** | Call named procedures | Simple typed calls | Less web-native semantics | Internal/full-stack TS |

### 4.2 REST (Representational State Transfer)

Defined by Roy Fielding's constraints: **client-server**, **stateless**, **cacheable**, **uniform interface** (resources identified by URIs, manipulated through representations, self-descriptive messages, HATEOAS), **layered system**, optional code-on-demand. In practice "REST API" usually means "JSON over HTTP with resource-oriented URLs". Section 5 goes deep.

### 4.3 GraphQL

```
 POST /graphql
 {
   "query": "query($id: ID!){ user(id:$id){ name orders(first:3){ id total } } }",
   "variables": {"id": "42"}
 }
```

Concepts: **schema** (types), **query** (read), **mutation** (write), **subscription** (live), **resolvers** (functions that fetch each field).

- **N+1 problem**: resolving `orders` per user triggers one DB query per user. Fix with **DataLoader** (batching + per-request caching).
- **Security/perf**: enforce depth limits, complexity/cost limits, persisted queries, disable introspection for public prod when appropriate, rate limit by cost rather than request count.
- **Caching**: everything is `POST /graphql` so HTTP caching is lost; use persisted queries (GET), CDN keyed on query hash, or client-side normalized caches.
- **Errors**: HTTP 200 with an `errors` array is normal; partial data is possible.

### 4.4 gRPC

```
 // user.proto
 service UserService {
   rpc GetUser (GetUserRequest) returns (User);
   rpc ListUsers (ListUsersRequest) returns (stream User);   // server streaming
   rpc Chat (stream Msg) returns (stream Msg);               // bidirectional
 }
 message GetUserRequest { int64 id = 1; }
 message User { int64 id = 1; string name = 2; }
```

- **Protocol Buffers**: compact binary, schema-first, forward/backward compatible if you follow rules (never reuse field numbers; add optional fields; don't change types).
- Four modes: unary, server-stream, client-stream, bidirectional.
- Built-in: **deadlines** (propagated across hops), **cancellation**, **metadata** (headers), **interceptors** (middleware), health checking, reflection.
- Codegen produces strongly typed clients/servers in many languages.
- Load balancing caveat: HTTP/2 long-lived connections defeat L4 load balancers (all calls pile on one backend). Use **L7/gRPC-aware** balancing or client-side balancing.

### 4.5 WebSockets

Starts as HTTP, upgrades:

```
 GET /ws HTTP/1.1
 Upgrade: websocket
 Connection: Upgrade
 Sec-WebSocket-Key: ...           ──►   101 Switching Protocols
                                        (now framed, bidirectional, long-lived TCP)
```

Scaling challenges: connections are **stateful** and long-lived, so each consumes memory/file descriptors; you need sticky routing or a pub/sub backplane (Redis, NATS, Kafka) so a message published on server A reaches clients connected to server B; heartbeats (ping/pong) detect dead peers; authentication happens at connect time (and token expiry must be handled).

### 4.6 Server-Sent Events (SSE)

`Content-Type: text/event-stream`; server writes `data: ...\n\n` lines forever; browser `EventSource` reconnects automatically with `Last-Event-ID`. Excellent for one-way streaming (notifications, progress, AI token streams) and works through normal HTTP infrastructure.

### 4.7 Webhooks

You register a URL; the provider POSTs events to it. Requirements for **receiving** webhooks safely:

1. **Verify signature** (HMAC of the raw body with shared secret + timestamp to prevent replay).
2. **Respond fast** (2xx within seconds) and process asynchronously via a queue.
3. **Be idempotent**: providers retry and may deliver duplicates or out of order; dedupe by event ID.
4. Expect retries with exponential backoff; log everything.

For **sending** webhooks: signed payloads, retry with backoff, dead-letter, per-endpoint circuit breaking, a delivery log UI.

### 4.8 Choosing

```
 Public, many consumers, cacheable CRUD ............ REST
 Many client shapes, complex nested data ........... GraphQL
 Internal, performance + strict contracts .......... gRPC
 Bi-directional real-time .......................... WebSocket
 One-way live updates .............................. SSE
 Notify external systems of events ................. Webhooks
```

Default: **REST/JSON for external, gRPC (or REST) for internal, add the others when a real need appears.**

---

## 5. REST API Design in Depth

### 5.1 Resources and URLs

Model **nouns**, not verbs. Collections are plural.

```
 GET    /v1/users                 list
 POST   /v1/users                 create
 GET    /v1/users/42              read one
 PUT    /v1/users/42              replace
 PATCH  /v1/users/42              partial update
 DELETE /v1/users/42              delete
 GET    /v1/users/42/orders       sub-resource (limit nesting to ~2 levels)
```

Non-CRUD actions: either model as a resource (`POST /v1/orders/42/cancellation`) or a clear action sub-path (`POST /v1/orders/42:cancel`, Google style). Be consistent; use lowercase, hyphens, no trailing slashes, no file extensions, no verbs in paths like `/getUser`.

### 5.2 Request design

- **Path params** identify the resource; **query params** filter/sort/paginate; **body** carries the representation; **headers** carry cross-cutting metadata.
- Use `application/json` with consistent naming (`snake_case` or `camelCase`; pick one globally).
- IDs: avoid sequential integers in public APIs (enumeration risk, leaks volume); use UUIDv7/ULID (time-sortable) or opaque strings.
- Dates: **ISO 8601 / RFC 3339 in UTC** (`2026-12-05T11:05:00Z`). Money: integer minor units + currency code (`{"amount": 4999, "currency":"INR"}`), never floats.
- Enums as strings; booleans as booleans; avoid magic nulls (distinguish "absent", "null", and "empty").

### 5.3 PUT vs PATCH

- **PUT** replaces the entire resource: missing fields are reset. Idempotent.
- **PATCH** modifies parts. Two formats: **JSON Merge Patch** (RFC 7396: send changed fields, `null` deletes) and **JSON Patch** (RFC 6902: list of operations `[{"op":"replace","path":"/name","value":"A"}]`).

### 5.4 Pagination

| Strategy | How | Pros | Cons |
|----------|-----|------|------|
| **Offset/limit** | `?limit=20&offset=40` | Simple, jump to page N | Slow on large offsets (DB scans+discards), inconsistent when rows inserted/deleted during paging |
| **Page number** | `?page=3&per_page=20` | Familiar | Same as offset |
| **Cursor/keyset** | `?limit=20&after=eyJpZCI6MTAwfQ` | Fast (uses index), stable under writes | No random page jump |

Keyset SQL: `WHERE (created_at, id) < (:c, :i) ORDER BY created_at DESC, id DESC LIMIT 20`. Return `next_cursor` (opaque, base64) and always cap `limit`.

### 5.5 Filtering, sorting, searching, field selection

`?status=open&created_after=2026-01-01&sort=-created_at,name&fields=id,name&q=laptop`. Whitelist allowed fields (never pass user input into column names or raw SQL). Use `expand=customer` for embedding related objects instead of forcing extra requests.

### 5.6 Error handling (a consistent error contract)

Use **RFC 9457 Problem Details** (`application/problem+json`):

```json
{
  "type": "https://api.shop.com/errors/validation",
  "title": "Validation failed",
  "status": 422,
  "detail": "One or more fields are invalid.",
  "instance": "/v1/orders",
  "request_id": "5f1d7c2e",
  "errors": [
    {"field": "items[0].qty", "code": "min", "message": "must be >= 1"}
  ]
}
```

Rules: correct status code; stable machine-readable `code`; human `message`; **never leak stack traces, SQL, or internals**; always include a correlation/request ID; the same shape for every error.

### 5.7 Versioning and evolution

| Approach | Example | Notes |
|----------|---------|-------|
| URI | `/v1/users` | Most common, explicit, easy to route/cache |
| Header | `Accept: application/vnd.shop.v2+json` | Clean URLs, harder to test |
| Query | `?version=2` | Rare |

Preferred strategy: **evolve without breaking** (additive changes only) and bump major versions rarely. Non-breaking: adding optional fields, new endpoints, new enum values (if clients are told to tolerate unknown values). **Breaking**: removing/renaming fields, changing types/semantics, tightening validation, changing defaults. Follow **Postel's law** for clients ("be liberal in what you accept") and use `Deprecation`/`Sunset` headers with a published timeline.

### 5.8 Optimistic concurrency with ETags

```
 GET /v1/docs/7        -> 200, ETag: "v3"
 PUT /v1/docs/7        If-Match: "v3"   -> 200 (applied, new ETag "v4")
 PUT /v1/docs/7        If-Match: "v3"   -> 412 Precondition Failed (someone else changed it)
```

Prevents **lost updates** without locking. Same idea with a `version` column: `UPDATE ... SET ..., version=version+1 WHERE id=? AND version=?` and check affected rows = 1.

### 5.9 Long-running operations

Never hold an HTTP request open for minutes. Pattern:

```
 POST /v1/reports            -> 202 Accepted, Location: /v1/operations/abc
 GET  /v1/operations/abc     -> 200 {"status":"running","progress":40}
 GET  /v1/operations/abc     -> 200 {"status":"done","result":"/v1/reports/99"}   (or 303 See Other)
 (or the server notifies via webhook / SSE)
```

### 5.10 Bulk operations, rate-limit headers, HATEOAS

- **Bulk**: `POST /v1/orders:batch` with per-item results (`207 Multi-Status` style or an explicit results array); decide atomic vs partial semantics and document it.
- **Rate-limit headers**: `RateLimit-Limit`, `RateLimit-Remaining`, `RateLimit-Reset`, and `Retry-After` on 429.
- **HATEOAS**: responses contain links to valid next actions (`"links":{"cancel":"/v1/orders/42/cancellation"}`). It is "pure REST" but rarely fully used; pagination links are its most common real-world form.

### 5.11 Design checklist (use for every endpoint)

```
[ ] Right resource & method?         [ ] Idempotent where it must be?
[ ] Validated input (type,range,size)[ ] AuthN + AuthZ (object-level!) checked?
[ ] Pagination & max limits?         [ ] Consistent error format & status codes?
[ ] Timeouts & rate limits?          [ ] Safe to retry? (idempotency key)
[ ] Backward-compatible?             [ ] Logged, traced, measured?
[ ] Documented in OpenAPI?           [ ] No sensitive data in URL/logs?
```


---

## 6. Anatomy of a Backend Service

### 6.1 Inside one request: the middleware pipeline

```
 incoming bytes (HTTP parser in the server runtime)
        |
        v
 +------------------------------------------------------------+
 | 1. Recovery (catch panics/exceptions -> 500, never crash)  |
 | 2. Request ID / trace context (assign or propagate)        |
 | 3. Logging + metrics (start timer)                         |
 | 4. Timeout / deadline (context with cancel)                |
 | 5. Rate limiting / load shedding                           |
 | 6. CORS / security headers                                 |
 | 7. Body size limit + decompression                         |
 | 8. Authentication (who?) -> attach identity to context     |
 | 9. Routing (method+path -> handler, extract path params)   |
 | 10. Authorization (can this identity do this action?)      |
 +------------------------------------------------------------+
        |
        v
 HANDLER (controller): parse + VALIDATE input  -> call service layer
        |
        v
 SERVICE (business logic) -> uses REPOSITORIES / CLIENTS
        |
        v
 DB / cache / queue / other services
        |
        v
 serialize response -> status + headers + body -> unwind middlewares (log latency, status)
```

Middleware is an onion: each layer wraps the next, runs code before and after it.

### 6.2 Layered architecture (the default, and still the best starting point)

```
 +---------------------------------------------------------------+
 | Transport / Presentation   HTTP handlers, gRPC servers, DTOs  |  parse, validate, map errors to status
 +---------------------------------------------------------------+
 | Application / Service      use cases, orchestration, txns     |  "PlaceOrder", "RefundPayment"
 +---------------------------------------------------------------+
 | Domain                     entities, value objects, rules     |  pure logic, no I/O
 +---------------------------------------------------------------+
 | Infrastructure             repositories, DB, cache, queues,   |  adapters to the outside world
 |                            HTTP clients, email, payment SDKs  |
 +---------------------------------------------------------------+
   Dependencies point DOWNWARD / INWARD. Domain knows nothing of HTTP or SQL.
```

Responsibilities:

- **Handler/controller**: translate HTTP to a function call and back. No business rules.
- **Service/use case**: one business operation; owns the transaction boundary.
- **Domain model**: invariants ("an order total cannot be negative", "cannot ship a cancelled order").
- **Repository**: hides persistence behind an interface (`OrderRepo.Save(order)`), enabling tests with fakes.
- **DTO (Data Transfer Object)** vs **domain entity**: don't expose DB models directly in the API (leaks internals, couples the contract to the schema, risks mass-assignment).

### 6.3 Hexagonal / Clean / Onion architecture (same core idea)

```
                    +------------------------------+
   HTTP adapter --->|                              |---> Postgres adapter
   gRPC adapter --->|   APPLICATION + DOMAIN CORE  |---> Redis adapter
   CLI adapter  --->|      (ports = interfaces)    |---> Payment gateway adapter
   Queue consumer ->|                              |---> Email adapter
                    +------------------------------+
        driving (inbound) side                 driven (outbound) side
```

The core defines **ports** (interfaces). The outside world plugs in **adapters**. You can swap Postgres for DynamoDB or REST for gRPC without touching business rules, and test the core with no network or DB. Benefit scales with business complexity; for a tiny CRUD service it is over-engineering.

### 6.4 Domain-Driven Design essentials (when logic is complex)

- **Ubiquitous language**: code names match business terms.
- **Bounded context**: a boundary inside which a model/term has one meaning ("Customer" in Billing != "Customer" in Support). Bounded contexts are the natural seams for services.
- **Aggregate**: cluster of objects changed together as a unit with one **root**; transactions should not span aggregates (use events between them).
- **Entity** (has identity), **Value object** (immutable, equality by value), **Domain event** ("OrderPlaced").

### 6.5 Dependency injection and configuration

- **DI**: pass dependencies (DB, clients) into constructors instead of creating globals; enables testing and swapping. Manual wiring in `main()` is idiomatic in Go/Rust; frameworks (Spring, NestJS) automate it.
- **Config** follows the **12-factor** principle: environment variables / secret manager, never hardcoded or committed; validate config at startup and **fail fast**.

### 6.6 Monolith vs Modular monolith vs Microservices

```
 MONOLITH               MODULAR MONOLITH            MICROSERVICES
 +-------------+        +-------------+       +-----+ +-----+ +-----+
 | users       |        | [users]     |       |users| |order| |pay  |
 | orders      |        | [orders]    |       | DB  | | DB  | | DB  |
 | payments    |        | [payments]  |       +--+--+ +--+--+ +--+--+
 | one DB      |        | strict      |          \       |       /
 +-------------+        | boundaries, |           network (RPC/events)
  one deployable        | one deploy  |
                        +-------------+
```

| | Monolith | Microservices |
|---|---|---|
| Complexity | Low | High (distributed systems tax) |
| Deploy | One unit | Independent per service |
| Transactions | Local ACID | Sagas, eventual consistency |
| Latency | In-process calls | Network calls |
| Team scaling | Hard beyond ~20-50 devs | Teams own services |
| Debugging | Easy | Needs tracing, correlation |

**Practical rule:** start with a **well-structured modular monolith**; extract a service only when there's a concrete reason (independent scaling, different tech needs, team autonomy, blast-radius isolation). "Distributed monolith" (services that must deploy together and share a DB) is the worst of both.

### 6.7 Serverless (FaaS)

Functions run on demand (AWS Lambda, Cloud Functions). Pros: no server management, scale-to-zero, pay-per-use. Cons: **cold starts**, execution time limits, awkward connection pooling to DBs (use proxies like RDS Proxy), vendor coupling, harder local testing. Good for spiky/event-driven workloads; less ideal for steady high-throughput low-latency services (this is where compiled languages like Go/Rust with tiny cold starts shine).

---

## 7. Real Production Architecture (End to End)

### 7.1 The full picture

This is a representative architecture for a mid-to-large production API. Not every system has every box; the *order* and *purpose* of the layers is what to internalize.

```
                                   USERS (web, mobile, partners)
                                              |
                                              | 1. DNS (GeoDNS / latency-based / failover)
                                              v
         +--------------------------------------------------------------------+
         |  EDGE:  CDN (static + cacheable API)  |  WAF  |  DDoS protection   |
         |         TLS termination, bot filtering, HTTP/3, geo-routing         |
         +----------------------------------+---------------------------------+
                                              |
                                              v
         +--------------------------------------------------------------------+
         |  L4 / L7 LOAD BALANCER (multi-AZ, health-checked, TLS, HTTP/2)      |
         +----------------------------------+---------------------------------+
                                              |
                                              v
         +--------------------------------------------------------------------+
         |  API GATEWAY / INGRESS                                              |
         |  authN (JWT verify / API key), rate limit, quotas, routing,         |
         |  request transform, versioning, CORS, request logging               |
         +--------+----------------------+----------------------+-------------+
                  |                      |                      |
                  v                      v                      v
          +-------------+        +--------------+       +---------------+
          | Auth/Identity|        |  Orders API  |       |  Catalog API  |   ... stateless
          | service (IdP)|        | (N replicas) |       | (N replicas)  |   services, each
          +------+------+         +---+----+-----+       +---+------+----+   behind its own
                 |                    |    |                 |      |        service-discovery
                 |                    |    |                 |      |        name
                 |         sync RPC (gRPC/REST, deadlines, retries, circuit breakers)
                 |                    |    +---------------> |      |
                 |                    |                      |      |
        +--------v------+     +-------v-------+      +-------v--+  +v------------+
        | User DB       |     | Orders DB     |      | Redis    |  | Search      |
        | (Postgres)    |     | Primary ----> |      | (cache,  |  | (Elastic/   |
        +---------------+     |  Replica(s)   |      | sessions,|  |  OpenSearch)|
                              +-------+-------+      | rate lim)|  +-------------+
                                      |              +----------+
                                      | transactional OUTBOX / CDC
                                      v
                       +-------------------------------+
                       |  MESSAGE BROKER (Kafka/SQS/   |   async, durable, decoupled
                       |  RabbitMQ/NATS)               |
                       +---+----------+-----------+----+
                           |          |           |
                           v          v           v
                    +---------+ +-----------+ +-----------+
                    | Payment | | Email/SMS | | Analytics |   WORKERS / CONSUMERS
                    | worker  | | worker    | | pipeline  |   (idempotent, retry,
                    +----+----+ +-----+-----+ +-----+-----+    dead-letter queue)
                         |            |             |
                         v            v             v
                   3rd-party    3rd-party     Data warehouse /
                   gateways     providers     data lake (S3)

   +-----------------------------------------------------------------------------+
   | CROSS-CUTTING:  Observability (logs -> Loki/ELK, metrics -> Prometheus,     |
   | traces -> OpenTelemetry/Jaeger) | Secrets (Vault/KMS) | Config | CI/CD |      |
   | Container orchestration (Kubernetes) | Service mesh (mTLS, retries) | IaC   |
   +-----------------------------------------------------------------------------+
```

### 7.2 Walking one request through it: `POST /v1/orders`

```
 1. Client resolves api.shop.com (GeoDNS -> nearest region).
 2. Edge terminates TLS; WAF blocks obvious attacks; CDN passes through (POST is not cached).
 3. LB picks a healthy gateway instance.
 4. Gateway verifies the JWT signature + expiry (no network call; uses cached JWKS),
    applies per-user rate limit (counter in Redis), forwards with identity headers.
 5. Orders service: middleware (request-id, deadline=2s) -> router -> handler.
 6. Handler validates the JSON; checks Idempotency-Key in Redis/DB (duplicate? return stored response).
 7. Service layer opens a DB transaction:
      - SELECT inventory ... FOR UPDATE (or conditional UPDATE)
      - INSERT order + order_items
      - INSERT into outbox (event "OrderPlaced")
    COMMIT   <- atomic: order and event stored together.
 8. Respond 201 Created + Location. (Payment and email have NOT happened yet.)
 9. Outbox relay publishes "OrderPlaced" to Kafka (at-least-once).
10. Payment worker consumes, charges the card (with idempotency key to the gateway),
    emits "PaymentSucceeded"; Email worker sends confirmation; Analytics ingests.
11. Client learns final state via polling GET /v1/orders/42, webhook, or SSE/WebSocket push.
```

Why this shape? **The synchronous part is kept as short and reliable as possible**; everything slow, flaky, or optional is moved behind a queue.

### 7.3 Multi-region and high availability

```
              Global DNS / Anycast / Global LB
               |                          |
        +------v------+            +------v------+
        |  REGION A   |            |  REGION B   |
        |  AZ1  AZ2   |  <-async-> |  AZ1  AZ2   |
        |  app + DB   |  replicate |  app + DB   |
        +-------------+            +-------------+
```

- **AZ (availability zone)**: independent failure domain within a region. Spread replicas across at least 2-3 AZs.
- **Active-passive**: B is a warm standby; simpler; failover takes minutes (RTO) and may lose last writes (RPO).
- **Active-active**: both serve traffic; needs conflict resolution or partitioned ownership (e.g. users homed to a region); much harder.
- **RTO/RPO**: Recovery Time Objective (how long you can be down) / Recovery Point Objective (how much data you can lose). These numbers drive the cost of the architecture.

### 7.4 A minimal but honest architecture (what most products should start with)

```
 Client -> CDN/LB (TLS) -> [App x2-3 containers, stateless] -> Postgres (primary + 1 replica)
                                   |                                |
                                   +-> Redis (cache/sessions)       +-> automated backups + PITR
                                   +-> Queue + 1 worker type (emails, webhooks, reports)
                                   +-> Logs/metrics/traces + alerts
```

This handles a surprising amount of load. Complexity should be *earned* by measured bottlenecks.

---

## 8. Data Layer

### 8.1 Choosing a datastore

| Family | Examples | Model | Strong at | Watch out for |
|--------|----------|-------|-----------|---------------|
| Relational (SQL) | PostgreSQL, MySQL | Tables, joins, ACID | Correctness, complex queries, constraints | Horizontal write scaling is hard |
| Document | MongoDB, Firestore | JSON docs | Flexible schema, nested data | Cross-doc transactions/joins weaker |
| Key-value | Redis, DynamoDB, etcd | key -> value | Extreme speed/scale for lookups | Limited querying |
| Wide-column | Cassandra, ScyllaDB, Bigtable | Partitioned rows | Massive write throughput, multi-region | Query-first modeling, eventual consistency |
| Search | Elasticsearch/OpenSearch, Meilisearch | Inverted index | Full-text, faceting | Not a source of truth |
| Time-series | TimescaleDB, InfluxDB, Prometheus | Time-indexed | Metrics/IoT | Narrow use |
| Graph | Neo4j | Nodes/edges | Relationship traversal | Niche |
| Object storage | S3, GCS | Blobs | Files, backups, data lake | Not a database |
| Vector | pgvector, Pinecone, Qdrant | Embeddings | Similarity search / AI retrieval | Approximate results |

**Default: PostgreSQL.** It covers relational, JSON, full-text, geospatial, queues (`SKIP LOCKED`), and vectors well enough for most products; add specialized stores when measurements demand it.

### 8.2 ACID

- **Atomicity**: all-or-nothing transaction.
- **Consistency**: constraints (FK, unique, check) always hold after commit.
- **Isolation**: concurrent transactions don't see each other's partial work (degrees below).
- **Durability**: committed data survives crashes (write-ahead log fsynced to disk).

### 8.3 Isolation levels and anomalies

| Level | Dirty read | Non-repeatable read | Phantom | Lost update / write skew |
|-------|:---:|:---:|:---:|:---:|
| Read Uncommitted | possible | possible | possible | possible |
| **Read Committed** (Postgres default) | no | possible | possible | possible |
| Repeatable Read / Snapshot | no | no | mostly no (engine-specific) | write skew possible |
| **Serializable** | no | no | no | no (may abort -> must retry) |

- **Lost update**: two transactions read X, both write X+1 -> one increment lost. Fix: atomic update (`SET qty = qty - 1`), `SELECT ... FOR UPDATE`, optimistic version column, or Serializable.
- **Write skew**: two doctors each check "at least one other on call" then both go off call. Needs Serializable or explicit locking.
- Mechanisms: **MVCC** (readers don't block writers; each transaction sees a snapshot), **row/table locks**, **predicate locks**, **deadlocks** (detect + retry; acquire locks in consistent order).

### 8.4 Indexing (the #1 performance tool)

```
 B-tree index on (user_id, created_at):

            [  root  ]
           /    |     \
      [....]  [....]  [....]
      leaf pages hold sorted keys -> row pointers; range scans walk leaves in order
```

- Without an index: **sequential scan** O(n). With: O(log n).
- **Composite index order matters**: `(a,b)` helps `WHERE a=?` and `WHERE a=? AND b=?`, not `WHERE b=?` alone (leftmost-prefix rule).
- Types: B-tree (default), Hash, GIN (JSONB, arrays, full-text), GiST/SP-GiST (geo), BRIN (huge ordered tables), partial indexes (`WHERE active`), covering indexes (`INCLUDE`), unique indexes.
- Costs: every index slows writes and uses space; don't index everything.
- Use `EXPLAIN (ANALYZE, BUFFERS)` to read the real plan; look for seq scans on big tables, bad row estimates, sorts spilling to disk.
- Low-selectivity columns (booleans) rarely benefit from plain indexes.

### 8.5 Query pitfalls

- **N+1**: one query for a list + one per item. Fix with joins, `IN (...)` batch queries, `JOIN FETCH`/preload, DataLoader.
- `SELECT *` pulls unneeded columns; select only what you need.
- Functions on indexed columns (`WHERE lower(email)=...`) bypass the index unless you index the expression.
- Unbounded queries: always `LIMIT`.
- Long transactions hold locks and bloat MVCC; keep them short and never wait on the network inside one.
- **SQL injection**: always use **parameterized queries / prepared statements**; never string-concatenate user input.

### 8.6 ORMs vs query builders vs raw SQL

| Tool | Gives you | Costs |
|------|-----------|-------|
| ORM (Hibernate, SQLAlchemy, Prisma, GORM, Diesel/SeaORM) | Productivity, mapping, migrations | Hidden queries, N+1, leaky abstraction |
| Query builder (Knex, jOOQ, Squirrel) | Composable SQL, safe parameters | More code |
| Typed SQL (sqlc in Go, sqlx/SQLx in Rust, Kysely in TS) | Write real SQL, get compile-time/type checked code | Need SQL skill |

In Go and Rust, "write SQL, generate/check types" (sqlc, sqlx) is a popular, high-performance, explicit style.

### 8.7 Connection pooling

Each DB connection costs memory (Postgres: a process per connection) and the DB can only run so many queries concurrently. Opening connections is expensive (TCP+TLS+auth).

```
 100 app threads/tasks ──► [ pool: 20 connections ] ──► Postgres (max_connections ~100-200)
        wait in app queue if pool exhausted (with timeout!)
```

- Size pools small. A common starting point is `cores*2 + spindles` for the *database* side; total connections across all app instances must stay under DB limits.
- With many app instances or serverless: put **PgBouncer / RDS Proxy** in front (transaction pooling).
- **Pool exhaustion** is a classic outage: slow queries hold connections -> requests queue -> timeouts -> retries -> worse. Set acquire timeouts and query timeouts.

### 8.8 Schema migrations

- Version-controlled, forward-only scripts (Flyway, Liquibase, golang-migrate, Atlas, sqlx migrate, Alembic).
- **Zero-downtime pattern (expand/contract)**: (1) add new nullable column/table, (2) deploy code writing both, (3) backfill in batches, (4) switch reads, (5) stop writing old, (6) drop old. Never rename/drop in the same deploy that stops using it, because old and new app versions run simultaneously during rollout.
- Beware locks: `ALTER TABLE` on big tables can block writes; use `CREATE INDEX CONCURRENTLY`, add columns without volatile defaults, set lock timeouts.

### 8.9 Replication, read replicas, sharding

```
 REPLICATION                                   SHARDING (partitioning across nodes)
 writes --> [Primary] --WAL stream--> [Replica 1]   key -> hash -> shard
                     \--------------> [Replica 2]
 reads can go to replicas                    [Shard A: users 0-33%] [Shard B: 34-66%] [Shard C: 67-100%]
 (replication LAG => stale reads)
```

- **Read-your-writes problem**: write to primary, immediately read from a lagging replica -> user doesn't see their change. Solutions: read from primary after writes (sticky for N seconds), session-consistent routing, or LSN-aware reads.
- **Failover**: automatic promotion (Patroni, managed services); risk of **split brain** if two nodes think they're primary; use fencing/consensus.
- **Sharding**: choose a shard key with high cardinality and even distribution; avoid **hot shards/hot keys**; cross-shard joins/transactions are painful; resharding is hard (consistent hashing, virtual shards help). Delay sharding as long as possible (vertical scale, read replicas, caching, archiving old data, table partitioning first).
- **Table partitioning** (within one DB) by time or hash helps maintenance and pruning.

### 8.10 Advanced data patterns

**CQRS (Command Query Responsibility Segregation)**: separate write model from read model(s), e.g. normalized Postgres for writes, denormalized Elasticsearch/Redis views for reads, synced by events. Gains read performance and independent scaling; costs eventual consistency and complexity.

**Event sourcing**: store the *sequence of events* as the source of truth; current state = fold over events. Gains audit trail and time travel; costs schema evolution, projection complexity, harder queries. Use only where history is the business (ledgers, audit-heavy domains).

**Transactional outbox** (solves the dual-write problem):

```
 BEGIN;
   INSERT INTO orders ...;
   INSERT INTO outbox(event_type, payload) VALUES ('OrderPlaced', ...);   <- same transaction
 COMMIT;
 relay process (poller or CDC/Debezium) reads outbox -> publishes to broker -> marks sent
```

Without it, "write DB then publish message" can crash between the two and lose/contradict state. With it, publishing is at-least-once and consumers must be idempotent.

**Saga** (distributed transaction without 2PC): a sequence of local transactions with compensating actions.

```
 Create Order -> Reserve Stock -> Charge Payment -> Confirm Order
        ^              ^                |
        |              +-- release <----+  payment fails: run compensations in reverse
 (Orchestration: a coordinator drives steps | Choreography: services react to each other's events)
```

**Soft deletes, audit logs, multi-tenancy**: soft delete (`deleted_at`) trades storage and query complexity for recoverability; audit tables record who/what/when; multi-tenancy models: shared schema with `tenant_id` (+ Postgres Row Level Security), schema-per-tenant, DB-per-tenant (stronger isolation, higher cost).

---

## 9. Caching

### 9.1 Where caches live (closest to farthest from the database)

```
 Browser cache -> CDN -> Gateway cache -> App in-process cache -> Distributed cache (Redis) -> DB buffer pool -> Disk
   (HTTP semantics)                          (fastest, per-node,     (shared, ~sub-ms)         (automatic)
                                              inconsistent across nodes)
```

### 9.2 Strategies

| Strategy | Flow | Notes |
|----------|------|-------|
| **Cache-aside (lazy)** | Read: check cache -> miss -> read DB -> populate cache. Write: update DB, **invalidate** cache | Most common; app controls logic |
| **Read-through** | Cache layer loads from DB itself | Simpler app code |
| **Write-through** | Write to cache and DB synchronously | Always fresh; slower writes |
| **Write-behind (back)** | Write cache, flush to DB asynchronously | Fast; risk of data loss |
| **Refresh-ahead** | Proactively refresh hot keys before expiry | Avoids misses for hot data |

### 9.3 Invalidation (the hard part)

"There are only two hard things: cache invalidation and naming things."

- **TTL**: simplest, tolerates bounded staleness.
- **Explicit invalidation on write**: delete key after DB commit (delete rather than update to avoid races).
- **Versioned keys**: `user:42:v7`; bump version to invalidate instantly.
- **Event-driven**: CDC/pubsub notifies caches.
- Race to avoid: thread A reads old DB value, thread B updates DB + invalidates, A then writes stale value to cache. Mitigate with short TTL, versions, or lease tokens.

### 9.4 Failure modes

| Problem | Meaning | Mitigation |
|---------|---------|------------|
| **Cache stampede / thundering herd** | Hot key expires; thousands of requests hit the DB at once | Request coalescing (single-flight / lock), jittered TTLs, refresh-ahead, serve stale while revalidating |
| **Cache penetration** | Requests for nonexistent keys always miss | Cache negative results briefly, Bloom filter |
| **Cache avalanche** | Many keys expire simultaneously, or cache dies | Randomize TTL, replicate cache, protect DB with load shedding |
| **Hot key** | One key overloads one cache shard | Local replicas of hot keys, key splitting |
| **Stale/inconsistent data** | Cache disagrees with DB | Design for it; define acceptable staleness |

Eviction policies: LRU, LFU, TTL, random. Always **bound** memory (`maxmemory`), and never treat the cache as the only copy of data unless that is the deliberate design.

### 9.5 Redis uses beyond caching

Sessions, rate-limit counters (`INCR` + `EXPIRE`, or token bucket via Lua), distributed locks (with fencing tokens; Redlock is controversial, prefer DB locks or consensus when correctness matters), leaderboards (sorted sets), pub/sub, streams (lightweight queue), idempotency-key store, feature flags.

---

## 10. Authentication & Authorization

**Authentication (AuthN)** = *who are you?* **Authorization (AuthZ)** = *what may you do?* Mixing them up causes most security bugs.

### 10.1 Credential types

| Method | How it works | Use case | Notes |
|--------|--------------|----------|-------|
| Session cookie | Server stores session; client holds opaque ID | Traditional web apps | Easy revocation; needs shared session store when scaled |
| **JWT access token** | Self-contained signed claims | APIs, mobile, microservices | Stateless verify; hard to revoke early; keep short-lived (5-15 min) |
| Opaque bearer token | Random string, looked up server-side/introspected | High-security, revocable | Needs a lookup |
| API key | Static secret identifying an app/user | Server-to-server, developer APIs | Hash at rest, scope, rotate, never in URLs |
| OAuth 2.0 | Delegated authorization framework | "Login with Google", third-party access | See below |
| OIDC | Identity layer on top of OAuth 2.0 (ID token) | SSO, login | Standard for authentication |
| mTLS | Client certificate | Service-to-service, high-trust B2B | Cert lifecycle management |
| HMAC-signed requests | Signature over method+path+body+timestamp | AWS SigV4, webhooks | Prevents tampering/replay |
| Passkeys / WebAuthn | Public-key credentials | Phishing-resistant user login | Best-in-class UX + security |

### 10.2 Password handling

Never store plaintext or fast hashes (MD5/SHA-1/plain SHA-256). Use a slow, salted, memory-hard algorithm: **Argon2id** (preferred), **scrypt**, or **bcrypt**. Add rate limiting/lockout, breached-password checks, MFA, and secure reset flows (single-use, short-lived tokens, don't reveal whether an email exists).

### 10.3 Sessions vs JWT

```
 SESSION                                         JWT
 Client: cookie sid=abc                          Client: Authorization: Bearer <header.payload.signature>
 Server: lookup abc in Redis -> user             Server: verify signature + exp -> claims (no lookup)
 + instant revocation                            + no shared store; scales trivially across services
 - needs shared store / sticky sessions          - cannot revoke before expiry (unless denylist / short TTL + refresh)
                                                 - token bloat; payload is only base64, NOT encrypted
```

**JWT structure**: `base64url(header).base64url(payload).signature`. Claims: `iss` (issuer), `sub` (subject), `aud` (audience), `exp`, `iat`, `nbf`, `jti`, plus custom (roles, tenant).

JWT pitfalls to know: always verify **signature, `exp`, `iss`, `aud`**; pin accepted algorithms (reject `alg: none`; prevent RS256/HS256 confusion); prefer asymmetric signing (RS256/ES256/EdDSA) so services verify with a public key via **JWKS**; don't put secrets in the payload; rotate keys using `kid`.

**Access + refresh token pattern**: short-lived access token (minutes) + long-lived refresh token (stored securely, **rotated on every use**, with reuse-detection that revokes the family). Store in `HttpOnly; Secure; SameSite` cookies for browsers; secure storage (Keychain/Keystore) on mobile.

### 10.4 OAuth 2.0 / OIDC flows

Roles: **Resource Owner** (user), **Client** (app), **Authorization Server** (issues tokens), **Resource Server** (your API).

**Authorization Code + PKCE** (the standard for web, SPA, and mobile):

```
 User/Browser        Client App               Auth Server              Resource Server (API)
     |  click login      |                         |                          |
     |------------------>| generate code_verifier, |                          |
     |                   | code_challenge=SHA256(v)|                          |
     |<-- redirect to /authorize?client_id&redirect_uri&scope&state&code_challenge -
     |------------------------------------------->| user logs in + consents   |
     |<-- redirect to redirect_uri?code=XYZ&state ---------------------------|
     |------------------>| POST /token {code, code_verifier, client_id}      |
     |                   |------------------------>| verify challenge          |
     |                   |<-- access_token (+ refresh_token, + id_token OIDC)  |
     |                   | GET /orders  Authorization: Bearer access_token --->|
     |                   |<------------------------------- 200 data ----------|
```

- **Client Credentials**: machine-to-machine (no user).
- **Device Code**: TVs/CLIs without a browser.
- **Implicit** and **Resource Owner Password** flows are deprecated; don't use them.
- Always validate `state` (CSRF) and use PKCE for public clients. **Scopes** limit what a token can do (`orders:read`).

### 10.5 Authorization models

| Model | Idea | Example |
|-------|------|---------|
| **RBAC** | Roles -> permissions | `admin`, `editor`, `viewer` |
| **ABAC** | Policy over attributes of user/resource/environment | "managers can approve expenses < 10k in their department during work hours" |
| **ReBAC** | Based on relationships (Google Zanzibar; OpenFGA, SpiceDB) | "can edit doc if member of the owning team" |
| **ACL** | Per-object permission lists | File sharing |
| Policy engines | Externalize decisions (OPA/Rego, Cedar) | Centralized, auditable policy |

**Critical principle: enforce authorization on the server, at the object level, on every request.** The most common API vulnerability (OWASP API #1) is **BOLA/IDOR**: `GET /orders/1001` returns another user's order because the code checked "is logged in" but not "does this order belong to you". Always scope queries by the authenticated identity: `WHERE id=? AND owner_id=?`.

Other rules: least privilege; deny by default; separate **function-level** (can call this endpoint) from **object-level** (can touch this record) and **field-level** (can see/set this property) checks; never rely on hidden UI elements.

### 10.6 CSRF and XSS relevance for APIs

- **CSRF**: browser auto-sends cookies on cross-site requests. Defend with `SameSite` cookies, CSRF tokens (double-submit/synchronizer), and checking `Origin`. APIs using `Authorization` headers (not cookies) aren't CSRF-prone.
- **XSS**: injected script steals tokens/acts as user. Defend with output encoding, CSP, `HttpOnly` cookies. If tokens live in `localStorage`, XSS can read them.

---

## 11. API Security

### 11.1 OWASP API Security Top 10 (2023) mapped to defenses

| # | Risk | What it is | Defense |
|---|------|------------|---------|
| API1 | Broken Object Level Authorization | Access others' objects by changing an ID | Per-object ownership checks on every query |
| API2 | Broken Authentication | Weak login, token handling, no brute-force protection | Standards-based auth, MFA, rate limits, short-lived tokens |
| API3 | Broken Object *Property* Level Authorization | Excessive data exposure + mass assignment | Explicit response DTOs, allow-list writable fields |
| API4 | Unrestricted Resource Consumption | No limits on size, rate, cost | Rate limits, quotas, pagination caps, timeouts, payload limits |
| API5 | Broken Function Level Authorization | Normal user calls admin endpoints | Role checks on every function; deny by default |
| API6 | Unrestricted Access to Sensitive Business Flows | Bots abuse purchase/signup flows | Bot detection, per-flow limits, CAPTCHA, device fingerprinting |
| API7 | Server-Side Request Forgery (SSRF) | API fetches attacker-controlled URL (hits metadata service/internal network) | Allow-list destinations, block private/link-local IPs, no redirects, egress controls, IMDSv2 |
| API8 | Security Misconfiguration | Debug on, open CORS, default creds, verbose errors | Hardened baselines, IaC review, security headers |
| API9 | Improper Inventory Management | Forgotten old versions/shadow endpoints | API catalog, gateway as single entry, retire old versions |
| API10 | Unsafe Consumption of APIs | Blindly trusting 3rd-party data | Validate/limit responses from upstreams too |

### 11.2 Input validation and injection

- Validate at the boundary: **type, format, range, length, enum membership, size**; reject unknown fields where appropriate. Validation = syntax; business-rule checks happen in the domain layer.
- **Output encoding** per context (HTML, JSON, SQL, shell).
- Injection families: SQL/NoSQL, command, LDAP, template, header (CRLF), path traversal (`../`), XXE (disable external entities in XML parsers), deserialization attacks (don't deserialize untrusted native objects), ReDoS (catastrophic regex).
- **Mass assignment**: binding request JSON directly onto a DB model lets attackers set `is_admin: true`. Use dedicated input DTOs.
- File uploads: check size, validate content type by magic bytes, store outside web root / in object storage, randomize names, scan for malware, serve with `Content-Disposition` and a separate domain.

### 11.3 Rate limiting algorithms

| Algorithm | Behavior | Notes |
|-----------|----------|-------|
| Fixed window | N requests per calendar window | Simple; bursts at window edges (2N in short span) |
| Sliding window log | Track timestamps | Accurate; memory heavy |
| Sliding window counter | Weighted blend of two windows | Good approximation, cheap |
| **Token bucket** | Bucket refills at rate r, holds burst capacity b; each request consumes a token | Allows bursts; industry default |
| Leaky bucket | Queue drains at constant rate | Smooths traffic |
| Concurrency limit | Cap in-flight requests | Protects resources directly (often better than req/s) |

Apply limits **per identity** (user/API key), **per IP**, **per endpoint** (expensive endpoints stricter), and globally. Distributed enforcement needs a shared store (Redis + atomic Lua script) or approximate local limits. Respond `429` with `Retry-After`.

### 11.4 Transport and data protection

- HTTPS everywhere, HSTS, modern TLS only (1.2+; prefer 1.3).
- **Encrypt at rest** (disk/DB/object storage via KMS) and **in transit** (including internal traffic: zero-trust).
- **Field-level encryption** or tokenization for highly sensitive data (cards, government IDs); **PCI DSS** scope reduction by using hosted fields/tokenization so card numbers never touch your servers.
- **Secrets management**: Vault, AWS Secrets Manager, KMS; no secrets in Git, images, logs, or env dumps; rotate; use short-lived credentials (workload identity/IAM roles).
- **PII**: minimize collection, mask in logs, retention policies, support deletion (GDPR/DPDP-style requirements), audit access.
- **Security headers**: `Strict-Transport-Security`, `X-Content-Type-Options: nosniff`, `Content-Security-Policy`, `Referrer-Policy`, `Cache-Control: no-store` for sensitive responses.

### 11.5 Supply chain and operational security

Pin and scan dependencies (SCA: Dependabot, `govulncheck`, `cargo audit`/`cargo deny`, `npm audit`), minimal container base images (distroless/scratch), run as non-root, read-only filesystems, SBOMs, signed images, least-privilege IAM, network policies (default deny between pods), separate environments, audit logs, incident response runbooks, regular pen tests and threat modeling (STRIDE).

---

## 12. Concurrency Models & Server Internals

### 12.1 The core problem: waiting

A typical API handler spends most of its time **waiting on I/O** (DB, network), not computing. The central question: *what does the server do with a request while it waits?*

### 12.2 Models

```
 (A) PROCESS-PER-REQUEST / THREAD-PER-REQUEST (classic Apache prefork, Java servlets, Rails/Puma, Django)
     request -> own OS thread/process; blocking calls park that thread
     + simple mental model, true parallelism   - threads cost memory (~MBs stack), context switches, limits at ~thousands

 (B) EVENT LOOP, single-threaded, non-blocking I/O (Node.js, Nginx, Python asyncio, Redis)
     one thread multiplexes thousands of sockets via epoll/kqueue/io_uring
     + tiny memory per connection, great for I/O-bound   - one CPU-heavy task blocks everyone; callbacks/async coloring

 (C) M:N SCHEDULED LIGHTWEIGHT THREADS (Go goroutines, Java virtual threads, Erlang/Elixir processes)
     millions of cheap green threads multiplexed over few OS threads; code looks blocking, runs non-blocking
     + simple code AND high concurrency + multi-core   - runtime/scheduler complexity, GC (in Go/Java)

 (D) ASYNC/AWAIT ON A WORK-STEALING EXECUTOR (Rust tokio, C# .NET, modern JS/Python)
     futures compiled into state machines, polled by a thread pool
     + near-zero per-task overhead, multi-core, no GC (Rust)   - "function coloring", more complex mental model, must never block the executor
```

### 12.3 How the OS multiplexes sockets

```
 select/poll  : O(n) scan of all fds each call (doesn't scale)
 epoll (Linux): kernel keeps ready-list; O(ready) per call -> solved the C10K problem
 kqueue (BSD/macOS), IOCP (Windows)
 io_uring (Linux 5.1+): shared submission/completion ring buffers; batches syscalls, true async file+network I/O
```

An event loop does: `loop { events = epoll_wait(); for e in events { run callback/poll future } }`.

### 12.4 CPU-bound vs I/O-bound

- **I/O-bound** (most CRUD APIs): concurrency model matters most; event loops/goroutines/async shine.
- **CPU-bound** (image resize, crypto, JSON of huge bodies, ML): need real parallelism across cores and must not block the I/O loop; offload to worker pools/threads/processes/queues. In Node/Python (GIL) this is a first-class concern; in Go/Rust/Java parallelism is native.

### 12.5 Little's Law and capacity planning

> **L = λ × W** (average number in system = arrival rate × average time in system)

If your service handles **500 req/s** and each takes **200 ms** on average, you have `500 × 0.2 = 100` requests in flight on average. If each request holds a DB connection for 50 ms, you need `500 × 0.05 = 25` connections busy on average (plus headroom for variance). Utilization above ~70-80% makes queueing delay explode non-linearly, so **plan for headroom, not 100% utilization.** Use p95/p99, not averages: tail latency dominates user experience and gets worse with fan-out (if a request calls 10 services each with 1% slow chance, ~10% of requests are slow).

### 12.6 Backpressure

When producers are faster than consumers, something must give. Options: **bounded queues** (reject/slow producers when full), **load shedding** (return 503 early), **flow control** (TCP windows, HTTP/2 windows, reactive streams), **admission control**. Unbounded queues don't remove overload; they convert it into memory exhaustion and ever-growing latency.

### 12.7 Graceful shutdown (must-know operational detail)

```
 SIGTERM received
   1. Mark unhealthy in readiness probe -> LB/k8s stops sending NEW traffic
   2. Wait a few seconds for propagation (preStop sleep)
   3. Stop accepting; let IN-FLIGHT requests finish (with a deadline)
   4. Flush logs/metrics, close DB pools, finish/ack queue messages
   5. Exit 0 (before the orchestrator's SIGKILL grace period)
```

Skipping this causes dropped requests on every deploy.

### 12.8 Memory, GC, and resource limits

- **GC languages** (Java, Go, C#, Node, Python): pauses/CPU overhead and heap headroom needed; tune (`GOGC`, `GOMEMLIMIT`, JVM flags).
- **Manual/ownership** (Rust, C, C++): no GC pauses; predictable memory; correctness burden on compiler (Rust) or developer (C/C++).
- OS limits: **file descriptors** (`ulimit -n`; each socket/file = 1 fd), ephemeral ports, container CPU/memory cgroup limits (OOM-kill!), thread counts.
- Go/JVM inside containers must be told about CPU/memory limits (`GOMAXPROCS`, `-XX:MaxRAMPercentage`; newer Go versions and JVMs are increasingly container-aware).

---

## 13. Async Processing, Queues & Event-Driven Design

### 13.1 Why asynchronous?

Move anything **slow, flaky, bursty, or non-essential to the response** out of the request path: emails, PDFs, video encoding, webhooks, search indexing, analytics, third-party calls, fan-out notifications.

```
 SYNC:   Client -> API -> [do everything ~5s] -> response               (slow, fragile)
 ASYNC:  Client -> API -> enqueue job -> 202 Accepted (~20ms)
                              \-> Worker pool processes at its own pace, retries on failure
```

### 13.2 Core concepts

- **Producer**, **broker**, **consumer**, **topic/queue**, **partition**, **consumer group**, **offset**, **ack/nack**, **visibility timeout**, **dead-letter queue (DLQ)**, **retry with backoff**, **poison message**.
- **Queue (point-to-point)**: each message handled by one consumer (SQS, RabbitMQ queue). **Pub/Sub (fan-out)**: every subscriber gets a copy (SNS, Kafka topics w/ multiple groups, NATS).
- **Log-based broker (Kafka, Redpanda, Pulsar)**: append-only partitioned log; messages retained for a period; consumers track offsets; can **replay**. Ordering is guaranteed **only within a partition** -> choose partition key (e.g. `order_id`) to keep related events ordered.

```
 Kafka topic "orders" (3 partitions)                  Consumer group "payments" (3 consumers)
 P0: [m0][m3][m6]...  ---------------------------->   C1 reads P0
 P1: [m1][m4][m7]...  ---------------------------->   C2 reads P1
 P2: [m2][m5][m8]...  ---------------------------->   C3 reads P2
 (each partition consumed by exactly one consumer within a group; scale consumers up to #partitions)
```

### 13.3 Delivery guarantees

| Guarantee | Meaning | Reality |
|-----------|---------|---------|
| At-most-once | Might lose, never duplicates | Ack before processing |
| **At-least-once** | Never lost, may duplicate | Ack after processing; the practical default |
| Exactly-once | Processed once | Achievable only as *effectively once*: at-least-once delivery + **idempotent consumers** (or transactional producer/consumer within one system like Kafka transactions) |

> **Design every consumer to be idempotent.** Store processed event IDs (unique constraint), or make operations naturally idempotent (`SET status='paid'`, upserts).

### 13.4 Retries, DLQ, ordering, and poison messages

- Retry with **exponential backoff + jitter**; cap attempts; then move to a **DLQ** with the error for inspection/replay.
- Distinguish **transient** errors (timeouts, 503: retry) from **permanent** (validation, 4xx: don't retry).
- Strict ordering reduces parallelism; partition by entity key so unrelated entities proceed in parallel.
- A single poison message can block a partition if retried forever in place; use retry topics or park it.

### 13.5 Other async building blocks

- **Job queues/schedulers**: Sidekiq, Celery, BullMQ, Asynq (Go), Faktory, Temporal.
- **Workflow engines (Temporal, Cadence, Step Functions)**: durable execution, retries, timers, sagas as code; excellent for long multi-step business processes.
- **Cron / scheduled jobs**: ensure only one instance runs (leader election, DB advisory lock, or a managed scheduler).
- **Change Data Capture (CDC)**: stream DB changes (Debezium) to build caches, search indexes, and read models without dual writes.
- **Event types**: *event notification* (small, "something happened"), *event-carried state transfer* (full data included), *domain events*, *commands* (imperative; one receiver). Use a **schema registry** (Avro/Protobuf) and compatibility rules to evolve event schemas.

---

## 14. Reliability & Resilience Patterns

Core idea: **in a distributed system, partial failure is normal.** Your service's availability is bounded by its dependencies: three dependencies at 99.9% each give at most ~99.7% if all are on the critical path (0.999^3).

### 14.1 Timeouts and deadlines

- Set a timeout on **every** outbound call (connect, read, total).
- Use **deadline propagation**: the client's overall budget (e.g. 2 s) shrinks as it passes through hops; downstream services stop working when the deadline passes (Go `context.Context`, gRPC deadlines). Otherwise you do useful-looking work nobody is waiting for.
- Rule of thumb: downstream timeouts must be *shorter* than upstream timeouts.

### 14.2 Retries (and how they cause outages)

```
 Attempt 1 fails -> wait base*2^n + random jitter -> attempt 2 -> ... max N attempts
```

- Retry only **idempotent** operations (or with idempotency keys) and only **transient** failures.
- **Always use jitter**, otherwise clients synchronize into retry storms.
- **Retry amplification**: if each of 3 layers retries 3 times, one user action becomes up to 27 calls on the bottom service exactly when it is struggling. Fix: retry at **one layer** only, use **retry budgets** (e.g. retries <= 10% of requests), respect `Retry-After`.
- **Hedged requests**: send a duplicate after the p95 latency to cut tail latency (only for idempotent reads, with budgets).

### 14.3 Circuit breaker

```
            failures > threshold                 after cool-down
   CLOSED ------------------------> OPEN ------------------------> HALF-OPEN
 (calls flow)                    (fail fast, no calls)         (allow few trial calls)
      ^                                                              |
      +----------------------- success --------- fail -> back to OPEN
```

Protects a failing dependency from being hammered and protects *you* from wasting threads waiting. Pair with a **fallback** (cached data, default value, degraded feature).

### 14.4 Bulkheads, load shedding, graceful degradation

- **Bulkhead**: isolate resources (separate pools/queues per dependency or tenant) so one failing dependency can't exhaust everything (like ship compartments).
- **Load shedding**: when saturated, reject low-priority work early with 503/429 rather than letting latency grow for everyone. Prefer rejecting based on queue time/concurrency (e.g. adaptive concurrency limits).
- **Graceful degradation**: recommendations down -> show popular items; payments queue -> accept order as "pending".
- **Priority lanes**: health checks, auth, and paid tiers get capacity first.

### 14.5 Health checks

| Probe | Question | Fails when | Action |
|-------|----------|------------|--------|
| **Liveness** | Is the process stuck/dead? | Deadlock, fatal state | Restart it |
| **Readiness** | Can it serve traffic now? | Warming up, DB unreachable, shutting down | Remove from LB (don't restart) |
| **Startup** | Has initial boot finished? | Slow initialization | Delay other probes |

Don't make liveness depend on downstream dependencies (a DB blip would restart every pod and make it worse).

### 14.6 Idempotency keys (making POST safe to retry)

```
 Client: POST /v1/payments   Idempotency-Key: 7c9e...   {amount: 500}
 Server:
   1. SELECT key from idempotency table
   2. not found -> insert (key, status=IN_PROGRESS, request_hash) [unique constraint]
   3. perform the operation
   4. store response with the key (status=DONE)
 Retry with the same key:  -> return the STORED response, do not repeat the charge
 Same key + different body -> 422/409 (misuse)
```

Store with TTL (e.g. 24 h). Handle "in progress" races (lock or return 409). Stripe-style APIs work this way.

### 14.7 Consistency and failure semantics to be explicit about

- **At the boundary of every write**: what if we crash *before* commit? *after* commit but before responding? The second case is why idempotency is mandatory.
- **Dual-write problem**: never "write DB then call another system" in sequence without outbox/saga/idempotent retry.
- **Timeouts are not failures**: a timed-out call may have succeeded. Design for *unknown outcomes* (query status later, reconcile).
- **Reconciliation jobs** compare systems of record (e.g. your DB vs payment provider) and repair drift. Money systems always have them.

### 14.8 SLI, SLO, SLA, error budgets

- **SLI**: a measurement (e.g. % of requests < 300 ms and non-5xx).
- **SLO**: a target (99.9% over 30 days). **SLA**: a contractual promise with penalties (looser than the SLO).
- **Error budget** = 100% - SLO (99.9% -> ~43 min/month). If budget is spent, freeze risky releases and invest in reliability.

| Availability | Downtime per year | per month |
|---|---|---|
| 99% | 3.65 days | 7.3 h |
| 99.9% | 8.76 h | 43.8 min |
| 99.99% | 52.6 min | 4.4 min |
| 99.999% | 5.3 min | 26 s |

### 14.9 Chaos, game days, and failure injection

Practice failure on purpose: kill instances, add latency, drop dependencies (Chaos Monkey, Litmus, Toxiproxy), run **game days**, test restores from backup (an untested backup is not a backup), and write **blameless postmortems** with concrete follow-ups.

---

## 15. Scalability & Distributed-Systems Fundamentals

### 15.1 Vertical vs horizontal scaling

- **Vertical (scale up)**: bigger machine. Simple, has a ceiling and single point of failure.
- **Horizontal (scale out)**: more machines behind a load balancer. Requires **stateless** services: no local sessions, no local files that matter, no in-memory-only state; push state to DB/cache/object storage.

### 15.2 Load balancing

| Layer | Examples | Sees | Pros |
|-------|----------|------|------|
| **L4 (TCP/UDP)** | AWS NLB, HAProxy tcp, IPVS | IP + port | Very fast, protocol-agnostic |
| **L7 (HTTP)** | Nginx, Envoy, HAProxy http, ALB, Traefik | URL, headers, cookies | Path routing, TLS, retries, canary, gRPC-aware |

Algorithms: round-robin, weighted RR, **least connections**, **least response time**, IP-hash/sticky, **power of two choices** (pick 2 random backends, send to the less loaded; excellent in practice), consistent hashing (cache affinity), locality-aware. Health checks (active and passive/outlier detection) remove bad backends.

### 15.3 CAP and PACELC

When a **network partition (P)** happens, a system must pick **Consistency (C)** (refuse/err to stay correct) or **Availability (A)** (answer, possibly stale). Partitions are unavoidable, so the real choice is C vs A *during* partitions. **PACELC** adds: *Else*, when running normally, you trade **Latency vs Consistency** (synchronous replication is consistent but slower).

### 15.4 Consistency models (strongest -> weakest)

`Linearizable (strict)` > `Sequential` > `Causal` > `Read-your-writes / Monotonic reads (session guarantees)` > `Eventual`.
Eventual consistency is fine for feeds, counters, search; not fine for balances, inventory decrements, uniqueness (unless protected by a single authority or conditional writes).

### 15.5 Consensus and coordination

**Raft / Paxos** let a cluster agree on a value/leader despite failures (majority quorum: with 2f+1 nodes, tolerate f failures). Used by etcd, Consul, ZooKeeper (ZAB), CockroachDB, Kafka KRaft. You rarely implement it; you *use* it for leader election, locks, config, and metadata. Always protect distributed locks with **fencing tokens** (monotonic numbers checked by the resource) because a paused process can wake up believing it still holds the lock.

### 15.6 Partitioning and consistent hashing

```
 Hash ring: nodes A, B, C placed at hash positions; key K goes to the next node clockwise.
 Adding node D moves only ~1/N of keys instead of reshuffling everything (mod-N hashing).
 Virtual nodes smooth distribution.
```

### 15.7 Time, ordering, and IDs in distributed systems

- Clocks drift; wall-clock timestamps from different machines can't safely order events. Use **logical/vector clocks**, DB-assigned sequences, or hybrid logical clocks (HLC).
- Unique IDs without a central DB: **UUIDv4** (random; poor index locality), **UUIDv7/ULID** (time-ordered; better), **Snowflake-style** (timestamp + worker id + sequence; 64-bit sortable).
- Store timestamps in UTC; convert at the edge. Beware leap seconds, DST, and client clocks.

### 15.8 Fallacies of distributed computing (memorize)

The network is reliable; latency is zero; bandwidth is infinite; the network is secure; topology doesn't change; there is one administrator; transport cost is zero; the network is homogeneous.

### 15.9 Scaling playbook (in order of cost-effectiveness)

```
 1. Measure.   2. Fix queries/indexes.   3. Cache.   4. Scale app horizontally (stateless).
 5. Read replicas.   6. Move slow work to queues.   7. Archive/partition old data.
 8. CDN for static + cacheable responses.   9. Shard / split services / specialized stores.
```

Never jump to step 9 because it is exciting.

---

## 16. Observability

**Monitoring** tells you *that* something is wrong; **observability** lets you ask *why* about behavior you didn't predict. Three pillars + more:

### 16.1 Logs

- **Structured (JSON)**, one event per line, with fields: timestamp, level, service, `request_id`/`trace_id`, user/tenant ID, route, status, latency, error.
- Levels: DEBUG, INFO, WARN, ERROR. Log decisions and boundaries, not every line. **Never log secrets, tokens, full card numbers, or raw PII.**
- Ship to a central store (Loki, Elasticsearch/OpenSearch, CloudWatch, Datadog); sample high-volume logs; set retention.

### 16.2 Metrics

Time-series numbers, cheap to store and alert on. Types: **counter** (monotonic), **gauge** (up/down), **histogram** (latency distribution; compute p50/p95/p99), summary.

- **RED method** (for services): **R**ate, **E**rrors, **D**uration per endpoint.
- **USE method** (for resources): **U**tilization, **S**aturation, **E**rrors for CPU, memory, disk, network, pools.
- **Four Golden Signals** (Google SRE): latency, traffic, errors, saturation.
- **Cardinality warning**: labels like `user_id` or raw URL paths with IDs explode series count. Use route templates (`/users/{id}`).
- Prometheus (pull) + Grafana is the standard open stack; OpenTelemetry for instrumentation.

### 16.3 Distributed tracing

A **trace** is one request's journey; it consists of **spans** (timed operations) with parent-child links, propagated via headers (`traceparent` W3C Trace Context).

```
 trace_id=abc123
 [gateway ........................................ 180ms]
   [orders-api ................................. 160ms]
     [auth check .. 5ms]
     [db: insert order ....... 25ms]
     [call inventory-svc ............... 90ms]
        [inventory db query ......... 70ms]   <- the real bottleneck, found in seconds
     [publish event .. 8ms]
```

OpenTelemetry (OTel) is the vendor-neutral standard (SDKs + Collector); backends: Jaeger, Tempo, Zipkin, Honeycomb, Datadog. Use **tail-based sampling** to keep slow/error traces.

### 16.4 Alerting that doesn't burn people out

Alert on **symptoms users feel** (SLO burn rate, error rate, latency), not every cause (CPU 80%). Every alert must be actionable and link to a **runbook**. Page only for urgent issues; send the rest to tickets/dashboards. Use multi-window burn-rate alerts for SLOs.

### 16.5 Other signals

Profiling in production (continuous profilers: pprof for Go, `perf`/flamegraphs, Pyroscope/Parca), error trackers (Sentry), synthetic probes, real-user monitoring, audit logs, deployment markers on graphs, health dashboards per service.

### 16.6 Debugging workflow

```
 Alert -> check dashboard (which endpoint? since when? what changed?) -> correlate with deploys/feature flags
 -> pick a failing trace -> follow spans to the slow/failing hop -> read logs by trace_id
 -> reproduce/profile -> mitigate first (rollback, flag off, scale) -> fix root cause -> postmortem
```

---

## 17. Testing Strategy

```
              /\            E2E (few): full stack, slow, flaky-prone; critical user journeys
             /--\           Contract tests: provider/consumer agree on API shape (Pact, OpenAPI diff)
            /----\          Integration (some): real DB/Redis/broker via Testcontainers
           /------\         Unit (many): pure logic, fast, no I/O
          /--------\
```

- **Unit tests** for domain rules and edge cases; use table-driven tests (idiomatic Go) and property-based tests (QuickCheck-style: `proptest` in Rust, `rapid`/`testing/quick` in Go) for invariants.
- **Integration tests** against real dependencies (Testcontainers) because mocks lie about SQL, locking, and serialization.
- **Contract tests** prevent breaking consumers; run OpenAPI breaking-change detection in CI.
- **Load tests** (k6, Gatling, wrk, vegeta, Locust): find throughput limits, tail latency, and what breaks first. Test with realistic data volume and traffic mix; use **open-model** load (fixed arrival rate) to avoid coordinated omission.
- **Fuzzing** (Go native `go test -fuzz`, `cargo fuzz`) finds parser and validation bugs.
- **Security tests**: SAST, DAST, dependency scans, authz test matrices (user A must never read user B's data).
- **Resilience tests**: fault injection, kill dependencies, expired certs, slow DB.
- **Test environments**: ephemeral per-PR environments, staging with production-like data shapes (anonymized), canary in production.
- Make time, randomness, and I/O injectable to keep tests deterministic.

---

## 18. Deployment, Infrastructure & DevOps

### 18.1 Containers and orchestration

```
 Source -> CI (build, test, scan) -> Container image (immutable, tagged by git SHA) -> Registry
        -> CD updates Kubernetes Deployment -> rolling update -> pods behind a Service/Ingress
```

Kubernetes objects: **Pod**, **Deployment** (declarative replicas + rollout), **Service** (stable virtual IP + load balancing), **Ingress/Gateway API** (HTTP routing), **ConfigMap/Secret**, **HPA** (autoscaling on CPU/custom metrics/RPS), **PodDisruptionBudget**, **resource requests/limits**, **readiness/liveness probes**, **NetworkPolicy**, **StatefulSet** (stable identity for databases/brokers; prefer managed DBs).

Dockerfile best practices: multi-stage builds, minimal/distroless base, non-root user, pin versions, `.dockerignore`, no secrets in layers. Go and Rust can produce a single static binary in a `scratch`/distroless image (a few MB to tens of MB).

### 18.2 Release strategies

| Strategy | How | Rollback | Risk |
|----------|-----|----------|------|
| Rolling | Replace instances gradually | Roll back gradually | Mixed versions at once (needs backward-compatible DB/API) |
| **Blue/Green** | Two full environments, switch traffic | Instant switch back | Double capacity cost |
| **Canary** | Send 1% -> 10% -> 100% to the new version, watch SLOs | Cut canary traffic | Needs good metrics/automation |
| Feature flags | Ship dark code, enable per user/percent | Flip flag | Flag debt; combinatorial states |
| Shadow/mirror | Copy live traffic to new version, ignore responses | n/a | Side-effects must be disabled |

Database changes must be compatible with **both** old and new code during rollout (expand/contract, section 8.8).

### 18.3 CI/CD

Pipeline stages: lint/format -> unit tests -> build -> integration tests -> security scans (SAST, dependency, image) -> artifact publish -> deploy to staging -> smoke/E2E -> progressive production rollout -> automated verification -> auto-rollback on SLO breach. Trunk-based development with small, frequent merges reduces risk. **GitOps** (Argo CD/Flux): Git is the source of truth for cluster state.

### 18.4 Infrastructure as Code and environments

Terraform/OpenTofu/Pulumi/CloudFormation for repeatable infrastructure; separate dev/staging/prod accounts; least-privilege IAM; private subnets for DBs; NAT/egress controls; VPC peering/PrivateLink; secrets via a manager; tagging and cost monitoring (FinOps).

### 18.5 The Twelve-Factor App (condensed)

1. One codebase, many deploys. 2. Explicitly declare dependencies. 3. Config in the environment. 4. Backing services as attached resources. 5. Strictly separate build/release/run. 6. Stateless processes. 7. Port binding (self-contained). 8. Scale via the process model. 9. **Disposability**: fast startup, graceful shutdown. 10. Dev/prod parity. 11. Logs as event streams (stdout). 12. Admin tasks as one-off processes.

### 18.6 Backups and disaster recovery

Automated backups + **point-in-time recovery**, cross-region copies, immutable/offline copies against ransomware, **regularly tested restores**, documented RTO/RPO, runbooks, and rehearsed failover.

---

## 19. Gateways, Service Mesh, BFF

### 19.1 API gateway

Single entry point handling cross-cutting concerns *at the edge of your system*: routing, authN (JWT validation, API keys), rate limiting/quotas, request/response transformation, caching, CORS, observability, versioning, developer portal/monetization. Examples: Kong, Envoy-based (Ambassador/Emissary, Istio ingress, Envoy Gateway), Traefik, Nginx, AWS API Gateway, Apigee, KrakenD. Risk: becoming a bottleneck/single point of failure or a dumping ground for business logic; keep it thin and highly available.

### 19.2 Service mesh

Sidecar (or ambient/eBPF) proxies handle **service-to-service** concerns transparently: **mTLS identity and encryption**, retries/timeouts, circuit breaking, traffic splitting (canary), observability, policy.

```
 +------------------+            +------------------+
 | Service A        |            | Service B        |
 |  app <-> proxy   | ==mTLS===> |  proxy <-> app   |
 +------------------+            +------------------+
        ^                   control plane (Istio/Linkerd) pushes config/certs
```

Examples: Istio (Envoy data plane), Linkerd (a Rust micro-proxy `linkerd2-proxy`), Consul Connect, Cilium. Adds operational complexity and latency; justified at larger scale or for strict zero-trust needs.

### 19.3 Gateway vs mesh vs load balancer

| | North-south (external -> in) | East-west (service <-> service) |
|---|---|---|
| Typical tool | LB + API gateway | Mesh / client libraries |
| Concerns | Public auth, quotas, WAF | mTLS, retries, discovery, per-hop telemetry |

### 19.4 Backend-for-Frontend (BFF) and aggregation

A BFF is a thin API tailored to one client type (mobile vs web) that **aggregates** calls to many services, shaping data for that UI and reducing chattiness. Alternative: GraphQL federation. Keep business rules in domain services, not in BFFs.

### 19.5 Service discovery

How does service A find service B instances? Options: DNS (Kubernetes `service.namespace.svc.cluster.local`), registries (Consul, Eureka), client-side load balancing from a registry (gRPC xDS), or mesh. Health-aware and fast-updating beats static config.

---

## 20. Performance Engineering

### 20.1 Method: measure, don't guess

```
 Define target (e.g. p99 < 300ms @ 2k rps) -> load test -> profile -> find the dominant bottleneck
 -> fix ONE thing -> re-measure -> repeat.     (Amdahl's Law: speeding up a 5% portion yields <5% gain.)
```

Latency budget example for 300 ms: DNS/TLS/network 80 ms + gateway 5 ms + app compute 15 ms + DB 60 ms + downstream call 100 ms + serialization 10 ms + slack. Whichever line dominates is where to work.

### 20.2 Common wins (in typical order of payoff)

1. **Fewer round trips**: batch queries, `IN` lists, joins, parallelize independent calls, prefetch.
2. **Indexes and query fixes** (section 8).
3. **Caching** at the right layer (section 9).
4. **Connection reuse** (keep-alive, pools, HTTP/2).
5. **Move work off the critical path** (queues).
6. **Payload diet**: field selection, pagination, compression (br/gzip/zstd), efficient formats (Protobuf, MessagePack) for hot internal paths.
7. **Avoid per-request heavy work**: precompute, memoize, reuse parsers/regexes/clients, avoid reflection in hot paths.
8. **Data locality**: keep compute near data; same region/AZ for chatty services.
9. **Algorithmic/memory improvements**: fewer allocations, streaming instead of buffering whole bodies, bounded buffers.

### 20.3 Serialization costs

JSON is human-friendly but text-heavy and slow-ish to parse; Protobuf/FlatBuffers/Cap'n Proto/MessagePack are smaller/faster. In Rust, `serde` with `simd-json` or zero-copy deserialization is very fast; in Go, the standard `encoding/json` is reflection-based, so faster alternatives (sonic, jsoniter, easyjson) or code generation are used on hot paths; Go's experimental `encoding/json/v2` aims to improve this.

### 20.4 Tail latency

Causes: GC pauses, lock contention, noisy neighbors, cold caches/JIT, retries, queueing, slow replicas, TCP retransmits, DNS hiccups. Mitigations: timeouts, hedging, load shedding, avoiding unbounded fan-out, isolating slow workloads, keeping utilization moderate, measuring p99/p999 per endpoint.

### 20.5 Resource checklists

- **CPU**: profile flame graphs; look for JSON, regex, crypto, logging, GC.
- **Memory**: heap growth, leaks (unbounded maps/caches/goroutines), allocation rate.
- **I/O**: disk IOPS, network bandwidth, connection counts, fd limits.
- **Locks**: mutex profiles, DB lock waits (`pg_stat_activity`, `pg_locks`).

---

## 21. API Documentation, Contracts & Lifecycle

- **OpenAPI (Swagger)** describes REST APIs in YAML/JSON: paths, schemas, auth, examples. Use it for docs (Redoc, Swagger UI), client SDK generation, validation, mock servers, and breaking-change detection in CI. Either **design-first** (spec drives code) or **code-first** (spec generated from code); design-first improves collaboration.
- **AsyncAPI** for event-driven APIs; **Protobuf/gRPC** `.proto` is its own contract (buf for linting + breaking-change checks); **GraphQL SDL** schema.
- **SDKs** in major languages lower integration cost; generate them but hand-polish ergonomics.
- **Developer experience**: quickstart, copy-paste examples, sandbox environment, clear errors, changelog, status page, predictable rate limits, API keys self-service, webhooks tester.
- **Lifecycle**: design -> review -> implement -> test -> publish -> monitor -> evolve -> deprecate -> retire. Communicate deprecations early with `Deprecation`/`Sunset` headers, usage analytics per consumer, and migration guides.
- **API governance**: naming/error/pagination conventions, linters (Spectral), review board for public APIs, an API catalog to prevent shadow/zombie APIs.

---

## 22. The Significance of Rust and Go in Backend Engineering

### 22.1 Why language choice matters at all

For many CRUD APIs the database dominates latency, so *any* mainstream language works. The language starts to matter when:

1. **Concurrency scale**: tens of thousands to millions of simultaneous connections.
2. **Tail latency** must be tight and predictable (GC pauses, JIT warm-up matter).
3. **Cost at scale**: CPU/RAM per request multiplies across thousands of servers.
4. **Operations**: deployment size, startup time, memory safety, and ease of reasoning about concurrency.
5. **Correctness**: bugs like data races, null dereferences, and memory corruption become security incidents.

Go and Rust are the two modern *compiled, statically typed, native-binary* languages that address these points, with very different philosophies.

### 22.2 Where they sit relative to other backend languages

| Language | Runtime/Model | Concurrency | Memory | Typical strengths | Typical limits |
|----------|---------------|-------------|--------|-------------------|----------------|
| Python | Interpreted, GIL (free-threaded builds emerging) | asyncio / processes | GC | Productivity, data/ML, glue | CPU-bound speed, per-process memory |
| Node.js/TypeScript | V8 JIT, event loop | Single-thread loop + workers | GC | Full-stack JS, I/O-bound APIs, huge ecosystem | CPU-bound blocks loop |
| Java/Kotlin (JVM) | JIT, mature runtime | Threads, virtual threads (Java 21+), coroutines | GC (tunable, low-pause ZGC/Shenandoah) | Enterprise ecosystem, tooling, performance after warm-up | Memory footprint, startup (mitigated by GraalVM/CRaC) |
| C#/.NET | JIT/AOT | async/await, thread pool | GC | Strong ecosystem, great perf | Microsoft-centric history (now cross-platform) |
| Ruby | Interpreted | Threads/fibers | GC | Developer happiness (Rails) | Raw performance |
| **Go** | Compiled, small runtime | **Goroutines + channels, M:N scheduler** | **GC (low-pause, concurrent)** | Simplicity, fast builds, network services, cloud-native | Less expressive types, GC overhead, error verbosity |
| **Rust** | Compiled, **no runtime/GC** | async/await (tokio) + threads, **compile-time data-race freedom** | **Ownership & borrowing** | Max performance, predictable latency, memory safety, tiny footprint | Steep learning curve, slower compile, async complexity |
| C/C++ | Native | Manual | Manual | Ultimate control (proxies, databases, engines) | Memory-safety bugs |

### 22.3 Go in depth

**Design philosophy:** *simplicity, readability, fast compile, batteries included, concurrency as a first-class feature.* Created at Google to make large teams productive writing networked servers.

**Key features for backend work**

- **Goroutines**: very cheap (starts with ~2 KB growable stack); you can run hundreds of thousands. Write straightforward *blocking-style* code; the runtime parks the goroutine on I/O and schedules others. No callback/async-await split ("no function coloring").
- **Scheduler (G-M-P model)**: **G**oroutines are multiplexed onto **M** OS threads via **P** processors (logical CPUs = `GOMAXPROCS`), with **work stealing** and a **netpoller** (epoll/kqueue under the hood) so network waits don't tie up OS threads.

```
   goroutines (G):  G1 G2 G3 G4 G5 G6 G7 ... (100k+)
                        \  |  /      \  |  /
   processors (P):       P0            P1       <- run queues, work stealing between them
                          |             |
   OS threads (M):       M0            M1       <- block in syscalls? runtime hands P to another M
                          |             |
   kernel netpoller (epoll/kqueue) wakes goroutines when sockets are ready
```

- **Channels and `select`**: CSP-style communication ("share memory by communicating"). Plus `sync.Mutex`, `sync.WaitGroup`, `sync/atomic`, `errgroup`.
- **`context.Context`**: standard carrier for **deadlines, cancellation, and request-scoped values**, threaded through every function; it is the idiom that implements the deadline propagation of section 14.1.
- **Standard library is production-grade**: `net/http` (HTTP/1.1 + HTTP/2, TLS) is used directly in production; Go 1.22+ added method and wildcard routing (`mux.HandleFunc("GET /users/{id}", ...)`); also `encoding/json`, `database/sql`, `crypto/*`, `log/slog` (structured logging), `net/http/httptest`, `pprof`, `testing` with fuzzing and benchmarks.
- **Single static binary**, trivial cross-compilation (`GOOS=linux GOARCH=arm64 go build`), ~seconds-level compile times, small container images, millisecond startup (great for autoscaling, serverless, CLIs, sidecars).
- **Garbage collector**: concurrent, non-generational, tri-color mark-sweep tuned for **low pause times** (typically sub-millisecond stop-the-world phases). Trade-off: GC uses CPU and needs heap headroom; allocation-heavy code costs throughput. Tunable via `GOGC` and `GOMEMLIMIT`.
- **Tooling**: `go test -race` (race detector), `pprof` profiling, `go vet`, `govulncheck`, built-in formatter (`gofmt`) which ends style debates.
- **Interfaces** are implicit (structural), which makes dependency inversion/hexagonal architecture natural: define a small interface where you *use* it.
- **Errors are values** (`if err != nil`): explicit, verbose, but makes failure paths visible; wrap with `%w`, inspect with `errors.Is/As`.
- **Generics** (since 1.18) cover common container/utility needs without heavy type gymnastics.

**Go example: a production-shaped HTTP service**

```go
package main

import (
	"context"
	"encoding/json"
	"errors"
	"log/slog"
	"net/http"
	"os"
	"os/signal"
	"syscall"
	"time"
)

type User struct {
	ID   string `json:"id"`
	Name string `json:"name"`
}

type UserStore interface { // small interface defined by the consumer (hexagonal "port")
	Get(ctx context.Context, id string) (User, error)
}

var ErrNotFound = errors.New("not found")

type api struct {
	users UserStore
	log   *slog.Logger
}

func (a *api) getUser(w http.ResponseWriter, r *http.Request) {
	id := r.PathValue("id") // Go 1.22+ routing
	u, err := a.users.Get(r.Context(), id) // ctx carries cancellation + deadline
	switch {
	case errors.Is(err, ErrNotFound):
		http.Error(w, `{"error":"not_found"}`, http.StatusNotFound)
		return
	case err != nil:
		a.log.Error("get user", "err", err, "id", id)
		http.Error(w, `{"error":"internal"}`, http.StatusInternalServerError)
		return
	}
	w.Header().Set("Content-Type", "application/json")
	_ = json.NewEncoder(w).Encode(u)
}

// middleware: per-request timeout (deadline propagation)
func withTimeout(d time.Duration, next http.Handler) http.Handler {
	return http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		ctx, cancel := context.WithTimeout(r.Context(), d)
		defer cancel()
		next.ServeHTTP(w, r.WithContext(ctx))
	})
}

func main() {
	log := slog.New(slog.NewJSONHandler(os.Stdout, nil))
	a := &api{users: newPgStore(), log: log} // newPgStore: your DB-backed implementation

	mux := http.NewServeMux()
	mux.HandleFunc("GET /users/{id}", a.getUser)
	mux.HandleFunc("GET /healthz", func(w http.ResponseWriter, _ *http.Request) { w.WriteHeader(200) })

	srv := &http.Server{
		Addr:              ":8080",
		Handler:           withTimeout(2*time.Second, mux),
		ReadHeaderTimeout: 5 * time.Second, // slowloris protection
		IdleTimeout:       60 * time.Second,
	}

	go func() {
		if err := srv.ListenAndServe(); !errors.Is(err, http.ErrServerClosed) {
			log.Error("server failed", "err", err)
			os.Exit(1)
		}
	}()

	// graceful shutdown (section 12.7)
	stop := make(chan os.Signal, 1)
	signal.Notify(stop, syscall.SIGINT, syscall.SIGTERM)
	<-stop
	ctx, cancel := context.WithTimeout(context.Background(), 20*time.Second)
	defer cancel()
	_ = srv.Shutdown(ctx) // stops accepting, waits for in-flight requests
}
```

**Go ecosystem snapshot:** routers/frameworks (`net/http`, chi, gin, echo, fiber), gRPC (`google.golang.org/grpc`, Connect), DB (`pgx`, `database/sql`, `sqlc`, GORM, Ent), migrations (golang-migrate, Atlas, goose), queues (Asynq, Watermill, Sarama/franz-go for Kafka, NATS), config (envconfig, viper), observability (OpenTelemetry-go, Prometheus client), validation (go-playground/validator), Temporal SDK.

**Why Go is significant (the real reasons):**

1. **The cloud-native stack is written in Go**: Docker, Kubernetes, etcd, Prometheus, Terraform, Consul, Vault, containerd, Caddy, Traefik, CockroachDB, InfluxDB, Grafana components. Reading and extending infra means reading Go.
2. **Concurrency made accessible**: junior-to-senior teams can write correct-enough, highly concurrent network services without callback hell or async coloring.
3. **Operational simplicity**: one static binary, fast starts, low memory, easy cross-compilation, predictable deploys.
4. **Team scalability**: small language, one formatting style, fast compiles, explicit code; new engineers become productive in weeks.
5. **Great sweet spot** for API gateways, microservices, CLIs, workers, data pipelines, and control planes.

**Go limitations:** GC (small but real latency and CPU overhead), no sum types/enums-with-data (limited domain modeling), error-handling verbosity, nil pointer panics, data races still possible (the race detector helps but is runtime-only), lower raw peak performance than tuned Rust/C++, less expressive abstraction power.

### 22.4 Rust in depth

**Design philosophy:** *memory safety and thread safety without a garbage collector, with zero-cost abstractions.* Correctness and performance enforced by the compiler.

**The key idea: ownership and borrowing**

```
 Every value has exactly ONE owner. When the owner goes out of scope, the value is freed (deterministically, RAII).
 You may have EITHER many immutable borrows (&T)  OR  exactly one mutable borrow (&mut T), never both at once.
 Lifetimes let the compiler prove references never outlive the data they point to.
```

Consequences: **no use-after-free, no double free, no dangling pointers, no null pointer dereference (no null; `Option<T>` instead), no data races** (the type system, via `Send` and `Sync` traits, rejects unsynchronized shared mutation across threads). Roughly *70% of serious security bugs in large C/C++ codebases are memory-safety issues* (figures reported by Microsoft and Chromium teams), which is why Rust is promoted for security-sensitive infrastructure and endorsed by government cybersecurity agencies as a memory-safe language.

**Other significant features**

- **No GC, no runtime**: predictable latency (no GC pauses), minimal memory footprint, tiny containers, fast startup. Excellent **p99/p999**.
- **Zero-cost abstractions**: iterators, generics (monomorphized), traits compile down to code as fast as hand-written loops.
- **Algebraic data types and pattern matching**: `enum` with data (`Result<T,E>`, `Option<T>`, domain states like `enum Payment { Pending, Paid{at: DateTime}, Failed{reason: String} }`) makes illegal states unrepresentable, which is superb for domain modeling.
- **Error handling with `Result` + `?` operator**: explicit but ergonomic; crates `thiserror` (libraries) and `anyhow` (apps).
- **Async/await** over a **future-based, poll-driven state-machine model** with executors like **tokio** (multi-threaded, work-stealing) or smol/async-std. Futures are lazy and compile to state machines with no hidden allocations; rule: **never block inside async code** (use `spawn_blocking` for CPU/blocking work).
- **Fearless concurrency**: compile-time prevention of data races; `Arc<Mutex<T>>`, channels (`tokio::sync::mpsc`), atomics.
- **Traits and the type system** enable powerful, safe APIs (extractors in axum, type-state builders), compile-time-checked SQL (`sqlx` macros verify queries against a real DB schema at build time).
- **Cargo** (build/dependency/test/doc tool) is widely praised; strong supply-chain tooling (`cargo audit`, `cargo deny`, `cargo vet`).
- **FFI and WebAssembly**: embed Rust in other languages or run in Wasm edge runtimes (Cloudflare Workers, Fastly Compute, Wasmtime).

**Rust example: an axum service with shared state (axum 0.8 / tokio)**

```rust
use axum::{
    extract::{Path, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::get,
    Json, Router,
};
use serde::Serialize;
use sqlx::PgPool;
use std::time::Duration;
use tower_http::{timeout::TimeoutLayer, trace::TraceLayer};

#[derive(Serialize, sqlx::FromRow)]
struct User {
    id: i64,
    name: String,
}

#[derive(Clone)]
struct AppState {
    db: PgPool, // connection pool is cheap to clone (internally Arc)
}

// Domain-specific error type -> HTTP mapping in ONE place
enum ApiError {
    NotFound,
    Internal(sqlx::Error),
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        match self {
            ApiError::NotFound => (StatusCode::NOT_FOUND, "not found").into_response(),
            ApiError::Internal(e) => {
                tracing::error!(error = %e, "db error");
                (StatusCode::INTERNAL_SERVER_ERROR, "internal error").into_response()
            }
        }
    }
}

async fn get_user(
    State(state): State<AppState>,
    Path(id): Path<i64>, // typed extraction: invalid ints are rejected with 400 automatically
) -> Result<Json<User>, ApiError> {
    sqlx::query_as::<_, User>("SELECT id, name FROM users WHERE id = $1")
        .bind(id) // parameterized: no SQL injection
        .fetch_optional(&state.db)
        .await
        .map_err(ApiError::Internal)?
        .map(Json)
        .ok_or(ApiError::NotFound)
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    tracing_subscriber::fmt().json().init();
    let db = PgPool::connect(&std::env::var("DATABASE_URL")?).await?;
    let app = Router::new()
        .route("/users/{id}", get(get_user))
        .route("/healthz", get(|| async { StatusCode::OK }))
        .with_state(AppState { db })
        .layer(TimeoutLayer::new(Duration::from_secs(2)))
        .layer(TraceLayer::new_for_http());

    let listener = tokio::net::TcpListener::bind("0.0.0.0:8080").await?;
    axum::serve(listener, app)
        .with_graceful_shutdown(async {
            let _ = tokio::signal::ctrl_c().await;
        })
        .await?;
    Ok(())
}
```

Notice how the compiler enforces: `State` must be `Clone + Send + Sync`; handlers' error types must convert to responses; every `.await` point is a potential task switch; nothing can accidentally share mutable state unsafely.

**Rust ecosystem snapshot:** web (axum, actix-web, rocket, warp, poem), HTTP internals (hyper, h2, quinn for QUIC, rustls TLS), middleware (tower, tower-http), runtime (tokio), serialization (serde, prost for Protobuf), gRPC (tonic), DB (sqlx, diesel, sea-orm, tokio-postgres, deadpool/bb8 pools), messaging (rdkafka, lapin, async-nats), observability (tracing, tracing-opentelemetry, metrics, prometheus), validation (validator, garde), proxies (Cloudflare Pingora), caching (moka), auth (jsonwebtoken, oauth2, argon2).

**Why Rust is significant (the real reasons):**

1. **It is replacing C/C++ in the performance-critical, security-critical layers**: proxies, load balancers, databases, runtimes, networking stacks, and edge compute. Examples: Cloudflare's **Pingora** (proxy framework that replaced Nginx in their CDN path), AWS **Firecracker** microVMs (powering Lambda/Fargate) and Bottlerocket, **Linkerd's** data-plane proxy, databases/engines such as TiKV, SurrealDB, Materialize, Databend, and the Polars data engine; Rust components are also in the Linux kernel, Android, Windows, and Chromium.
2. **Predictable tail latency**: Discord famously rewrote a latency-sensitive Go service (Read States) in Rust after seeing periodic latency spikes tied to Go's GC, and reported better and more stable latency and lower resource usage; the point is not "Go is bad" but that *GC-free memory management matters at extreme scale*.
3. **Cost efficiency**: lower CPU and RAM per request means fewer machines at huge scale.
4. **Correctness by construction**: the type system eliminates entire bug classes and catches concurrency errors at compile time, which matters for financial, security, and infrastructure code.
5. **One language from embedded to cloud to browser (Wasm)**, with strong FFI so Rust can accelerate hot paths in Python/Node/Ruby services (e.g. via PyO3, napi-rs).

**Rust limitations:** steep learning curve (ownership/lifetimes, async pinning), slower compile times, smaller (though growing) hiring pool, more boilerplate for simple CRUD, async ecosystem complexity (runtime choice, `Send` bounds, cancellation safety), fewer batteries-included frameworks and less mature enterprise integrations than Java/.NET, and prototype speed is lower than Python/TypeScript/Go.

### 22.5 Go vs Rust: side by side

| Dimension | Go | Rust |
|-----------|----|------|
| Primary goal | Simplicity & productivity at scale | Safety + control + peak performance |
| Learning curve | Days to weeks | Weeks to months |
| Memory management | Concurrent GC | Ownership (no GC) |
| Tail latency | Very good; GC can add jitter | Excellent, most predictable |
| Throughput / CPU efficiency | High | Highest (near C/C++) |
| Memory footprint | Moderate | Small |
| Concurrency model | Goroutines + channels, blocking-style code | async/await + tokio, threads; data-race freedom at compile time |
| Data races | Possible (race detector at test time) | Prevented at compile time (safe Rust) |
| Null handling | `nil` panics possible | No null; `Option<T>` |
| Error handling | `error` values, `if err != nil` | `Result<T,E>` + `?` |
| Type system | Simple; generics (modest) | Rich: traits, enums with data, generics, lifetimes |
| Compile speed | Very fast | Slower |
| Binary/deploy | Static binary, easy | Static binary, easy (smaller memory) |
| Standard library for servers | Excellent (`net/http` built in) | Minimal; rely on crates (hyper/axum/tokio) |
| Best for | Microservices, APIs, gateways, DevOps tooling, workers, rapid team scaling | Proxies, data planes, latency-critical paths, databases, security-critical code, edge/Wasm, hot-path libraries |
| Typical pitfalls | GC tuning, goroutine leaks, shared-state races, nil panics | Fighting the borrow checker early, async complexity, long compiles |

**Rule of thumb**

```
 "I need a solid, maintainable API/service quickly, with a team of mixed experience"      -> Go
 "I need maximum efficiency, strict latency SLOs, or I'm building infrastructure/proxy"    -> Rust
 "CRUD + rich ecosystem + speed of iteration"                                              -> Python/TS/Java/C# are fine
 Many companies use BOTH: Go for the broad service fleet, Rust for the few hot/critical paths.
```

### 22.6 What Go/Rust teach you that transfers everywhere

Even if you ship in another language, using Go and Rust sharpens the mental model:

- **Go** teaches: context/cancellation/deadlines, explicit error flow, goroutine lifecycle (every goroutine needs a clear exit; leaked goroutines = leaked memory), small interfaces, structured concurrency with `errgroup`, back-pressure with bounded channels, profiling with pprof.
- **Rust** teaches: **ownership** (who is responsible for this resource's lifetime? applies equally to DB connections, file handles, locks), **making illegal states unrepresentable**, **no hidden allocation/blocking**, and the cost model of async (what actually runs between `.await` points).
- Both push you toward **static binaries, immutable deployables, structured logging, explicit config, graceful shutdown**, i.e. the operational habits of section 18.

### 22.7 Common concurrency bugs and how each language helps

| Bug | Description | Go | Rust |
|-----|-------------|----|------|
| Data race | Unsynchronized concurrent read/write | `go test -race`; use mutex/channels | Won't compile in safe Rust |
| Deadlock | Circular waits on locks/channels | Possible; timeouts, lock ordering | Possible (logic bug); avoid nested locks, use channels |
| Goroutine/task leak | Work never finishes, holds memory | Pass `ctx`, use `errgroup`, close channels | Tasks tied to `JoinHandle`/`JoinSet`; drop = cancel (for futures) |
| Blocking the scheduler | CPU or blocking call starves others | Preemptive scheduler mitigates (since 1.14) | Blocking in async hurts: use `spawn_blocking` |
| Unbounded queues | Memory growth under load | Use buffered channels with limits | Use bounded `mpsc::channel(n)` |
| Shared mutable state | Hard-to-reason mutations | Confine state to one goroutine (actor-like) | Ownership + `Arc<Mutex<_>>`/message passing |

---

## 23. Putting It Together

### 23.1 The "think like a backend engineer" checklist

When you read or design any API feature, walk this list:

```
CONTRACT      Who calls it? What are inputs/outputs/errors? Is it versioned & documented (OpenAPI)?
INPUT         Validated (type, size, range)? Unknown fields? Injection-safe? Mass-assignment safe?
IDENTITY      Authenticated? Authorized at function AND object AND field level? Tenant-scoped?
STATE         Where does data live? Which transaction? What isolation? Any lost-update/race risk?
FAILURE       What if it crashes before/after commit? Timeouts? Retries (safe)? Idempotency key? Outbox?
LOAD          Rate limits? Pagination caps? Bounded queues/pools? Backpressure? Load shedding?
LATENCY       Round trips count? Indexes? N+1? Cache? Anything slow that can be async?
CONSISTENCY   Stale reads OK? Read-your-writes needed? Cross-service data (saga/events)?
SECURITY      Secrets handling? PII in logs? TLS? SSRF/CORS/CSRF? Dependencies scanned?
OPERATIONS    Health probes? Graceful shutdown? Config? Migrations backward-compatible? Rollback plan?
OBSERVE       Request ID, logs, RED metrics, traces, alerts tied to SLOs, runbook?
EVOLUTION     Can this change without breaking clients? Deprecation path?
```

### 23.2 Worked design walkthrough: "URL shortener API" (small but complete)

**Requirements:** create short links, redirect fast, 100M links, 10k redirects/s peak, 99.9% availability.

**API**

```
POST /v1/links        {"url":"https://example.com/very/long"}   -> 201 {"code":"aZ3k9","short":"https://sho.rt/aZ3k9"}
GET  /{code}          -> 301/302 Location: original URL        (hot path)
GET  /v1/links/{code}/stats   (auth)    DELETE /v1/links/{code}  (auth, owner only)
```

**Key decisions**

```
 Reads >> writes (100:1) -> optimize the redirect path.
 Code generation: base62 of a unique ID (e.g. Snowflake/DB sequence or pre-generated ranges per node) -> no collisions;
                  avoid sequential-guessable codes if privacy matters (shuffle/encode).
 Storage: key-value access pattern (code -> url) => Postgres is fine to start; DynamoDB/Cassandra if massive.
 Cache: Redis / in-process LRU in front; hot links served from memory; CDN can cache 301s/302s with TTL.
 Redirect type: 301 cached by browsers (fast, but loses analytics & can't change); 302 each time (analytics, editable).
 Analytics: do NOT write synchronously on redirect -> emit click event to a queue/Kafka -> consumers aggregate.
 Abuse: validate URLs, block malicious domains, rate limit creation, SSRF-safe link preview fetching.
 Availability: stateless app x N across AZs, DB primary + replicas, cache with fallback to DB, graceful degradation
               (if analytics queue is down, still redirect).
 Language: either Go (simple, fast enough) or Rust (extreme efficiency); the architecture is identical.
```

**Request path (redirect)**

```
 Client -> CDN (cache hit? done) -> LB -> app: GET /aZ3k9
    -> in-memory LRU hit? -> redirect
    -> else Redis GET aZ3k9 -> hit? -> populate LRU -> redirect
    -> else DB SELECT -> populate caches (negative-cache misses briefly) -> redirect
    -> async: publish click event (fire-and-forget with bounded buffer; drop on overload rather than slow the redirect)
```

### 23.3 Learning roadmap (to build the mental model in order)

```
 Stage 1  Fundamentals     HTTP, REST, JSON, status codes, curl/Postman, SQL basics, Git, Linux CLI
 Stage 2  Build            One framework + one DB; CRUD API with auth (JWT/OAuth), validation, migrations, tests, Docker
 Stage 3  Data depth       Indexes, EXPLAIN, transactions/isolation, pooling, caching with Redis
 Stage 4  Production       CI/CD, logging/metrics/tracing, rate limiting, queues + workers, idempotency, graceful shutdown
 Stage 5  Distributed      Retries/timeouts/circuit breakers, sagas/outbox, Kafka, consistency/CAP, load balancing, k8s
 Stage 6  Performance      Profiling, load testing, concurrency internals (epoll, schedulers), tail latency
 Stage 7  Mastery          Design large systems end to end, security threat modeling, SLOs, capacity planning,
                           read source of real systems (nginx, redis, Postgres, Kubernetes, tokio/Go runtime)
 Language track:  Go -> learn concurrency + context + stdlib net/http; Rust -> ownership, traits, async/tokio, axum.
```

Practice projects, in increasing difficulty: todo API -> URL shortener -> chat with WebSockets -> e-commerce checkout with payments + outbox + webhooks -> rate limiter service -> mini job queue -> distributed key-value store (Raft) -> HTTP reverse proxy / load balancer (excellent in both Go and Rust).

Books and resources: *Designing Data-Intensive Applications* (Kleppmann), *Site Reliability Engineering* (Google), *Release It!* (Nygard), *System Design Interview* (Xu), *The Go Programming Language* (Donovan & Kernighan), *The Rust Programming Language* (the official "Book") and *Zero To Production In Rust* (Palmieri), RFC 9110 (HTTP semantics), OWASP API Security Top 10, the OpenAPI spec, the Raft paper and its visualization.

### 23.4 Glossary (quick reference)

| Term | Meaning |
|------|---------|
| ACID | Atomicity, Consistency, Isolation, Durability |
| AZ | Availability Zone, an isolated failure domain in a cloud region |
| Backpressure | Mechanism for slowing producers when consumers are saturated |
| BFF | Backend for Frontend |
| BOLA/IDOR | Accessing other users' objects by guessing IDs (authorization bug) |
| Bulkhead | Resource isolation so one failure can't sink everything |
| CDC | Change Data Capture |
| Circuit breaker | Fail-fast guard around a failing dependency |
| CQRS | Separate read and write models |
| CORS | Browser-enforced cross-origin policy, relaxed by server headers |
| CSRF | Cross-Site Request Forgery |
| DLQ | Dead-letter queue for messages that repeatedly fail |
| DTO | Data Transfer Object |
| Eventual consistency | Replicas converge given no new updates |
| Idempotency | Repeating an operation yields the same effect as doing it once |
| JWT / JWKS | Signed token format / public key set for verifying them |
| MVCC | Multi-Version Concurrency Control (snapshot reads) |
| mTLS | Mutual TLS (both sides authenticate) |
| OIDC | OpenID Connect (identity layer on OAuth 2.0) |
| Outbox | Pattern storing events in the same DB transaction as state changes |
| p99 | 99th percentile latency |
| PKCE | Proof Key for Code Exchange (secures OAuth code flow for public clients) |
| RED / USE | Service metrics method / resource metrics method |
| RPO / RTO | Max tolerable data loss / downtime |
| Saga | Sequence of local transactions with compensations |
| Sharding | Splitting data across nodes by key |
| SLI / SLO / SLA | Indicator / objective / agreement |
| SSRF | Server-Side Request Forgery |
| Stateless | No per-client memory kept between requests on the server |
| TTL | Time To Live |
| WAF | Web Application Firewall |

---

### Closing: the model in one picture

```
   CLIENT ──► EDGE (DNS, CDN, WAF, TLS) ──► LB ──► GATEWAY (auth, limits) ──► STATELESS SERVICES
                                                                              |        |        |
                                           validate -> authorize -> business logic -> transaction
                                                                              |        |        |
                                                           CACHE (speed)   DATABASE (truth)   QUEUE (decoupling)
                                                                                                   |
                                                                                              WORKERS (idempotent)
   Wrapped in:  timeouts · retries+jitter · circuit breakers · rate limits · idempotency · observability
   Run by:      containers · orchestration · CI/CD · IaC · SLOs        Built in:  Go for breadth, Rust for depth
```

If you can explain what happens, what can fail, and how it recovers at **every arrow** in this picture, you understand backend APIs.
