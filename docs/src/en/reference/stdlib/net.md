---
title: 'std.net'
description: 'HTTP requests and URL percent encoding/decoding'
---

# std.net

The network module.

```yaoxiang
use std.net
```

> This module relies on operating system networking capabilities and is **not exported** on the
> `wasm32` target.

HTTP functions use a synchronous blocking client (rustls TLS). Redirects are followed by default (up
to 5 times). Blocking affects only the execution thread where the call occurs, which is consistent
with the explicit concurrency model of [`spawn`](../language-spec/concurrency).

## Function Overview

<!-- stdlib:table:net start -->

| Function     | Signature                                                                                                 |
| ------------ | --------------------------------------------------------------------------------------------------------- |
| `http_get`   | `(url: &String, ?headers: &Dict(String, String), ?timeout_secs: Int) -> Dict(String, Any)`                |
| `http_post`  | `(url: &String, body: &String, ?headers: &Dict(String, String), ?timeout_secs: Int) -> Dict(String, Any)` |
| `url_encode` | `(s: &String) -> String`                                                                                  |
| `url_decode` | `(s: &String) -> String`                                                                                  |

<!-- stdlib:table:net end -->

## Functions

### http_get

<!-- stdlib:sig:net.http_get start -->

```yaoxiang
http_get: (url: &String, ?headers: &Dict(String, String), ?timeout_secs: Int) -> Dict(String, Any)
```

<!-- stdlib:sig:net.http_get end -->

Sends an HTTP GET request and returns a structured response dictionary:

| Key       | Type                   | Description                                                                                      |
| --------- | ---------------------- | ------------------------------------------------------------------------------------------------ |
| `status`  | `Int`                  | HTTP status code (such as `200` or `404`)                                                        |
| `headers` | `Dict(String, String)` | Response headers; keys are lowercased; multiple values with the same name are joined with `", "` |
| `body`    | `String`               | Response body (decoded as UTF-8)                                                                 |

- `url` — Request URL (read-only borrow)
- `headers` — Optional request headers dictionary; `{}` is sent when omitted
- `timeout_secs` — Optional overall timeout in seconds; defaults to `30`

**4xx/5xx responses are normal** (the status code is carried by the `status` field), not errors;
only transport-layer failures (DNS resolution failure, connection refused, timeout, etc.) throw
`E6007`.

```yaoxiang
use std.net

// Example response shape (requires network; not a runnable example):
// resp = net.http_get("https://httpbin.org/get")
// status = resp["status"]        // 200
// body   = resp["body"]          // Response body text
// ctype  = resp["headers"]["content-type"]
```

With request headers and a custom timeout:

```yaoxiang
use std.net

// net.http_get(
//     "https://api.example.com/v1/data",
//     { "Authorization": "Bearer token123" },
//     10,
// )
```

### http_post

<!-- stdlib:sig:net.http_post start -->

```yaoxiang
http_post: (url: &String, body: &String, ?headers: &Dict(String, String), ?timeout_secs: Int) -> Dict(String, Any)
```

<!-- stdlib:sig:net.http_post end -->

Sends an HTTP POST request. The request body is sent UTF-8 encoded, and `Content-Length` is set
automatically. The response dictionary has the same structure as [`http_get`](#http_get).

- `url` — Request URL (read-only borrow)
- `body` — Request body (read-only borrow)
- `headers` — Optional request headers dictionary; `{}` is sent when omitted
- `timeout_secs` — Optional overall timeout in seconds; defaults to `30`

```yaoxiang
use std.net

// net.http_post(
//     "https://httpbin.org/post",
//     "payload=1&name=yx",
//     { "Content-Type": "application/x-www-form-urlencoded" },
// )
```

### url_encode

<!-- stdlib:sig:net.url_encode start -->

```yaoxiang
url_encode: (s: &String) -> String
```

<!-- stdlib:sig:net.url_encode end -->

Percent encoding.

- `s` — The string to encode (read-only borrow)

Returns: The encoded string. Spaces are encoded as `%20` (not `+`); reserved characters are escaped
according to RFC 3986; unreserved characters remain unchanged.

Errors: Throws `E6007` when the argument is missing; throws a type error when the argument is not a
`String`.

```yaoxiang
use std.assert
use std.net

main: () -> Void = {
    assert(net.url_encode("a b") == "a%20b")
    assert(net.url_encode("a&b=c?d") == "a%26b%3Dc%3Fd")
}
```

### url_decode

<!-- stdlib:sig:net.url_decode start -->

```yaoxiang
url_decode: (s: &String) -> String
```

<!-- stdlib:sig:net.url_decode end -->

Percent decoding, the inverse of `url_encode`.

- `s` — The encoded string (read-only borrow)

Returns: The decoded string. Invalid escape sequences are preserved as-is.

Errors: Throws `E6007` when the argument is missing; throws a type error when the argument is not a
`String`.

```yaoxiang
use std.assert
use std.net

main: () -> Void = {
    assert(net.url_decode("a%20b") == "a b")

    // Round-trip consistency
    orig = "hello world & friends"
    assert(net.url_decode(net.url_encode(orig)) == orig)
}
```

## Related

- [Error code reference](../error-code/) — `E6007` generic runtime error
