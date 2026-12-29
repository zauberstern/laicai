//! Just enough HTTP/1.1 to carry MCP.
//!
//! MCP's streamable HTTP transport is a POST of one JSON-RPC message and
//! a JSON reply. That needs a request line, a handful of headers and a
//! body with a declared length, and this module reads exactly that and
//! refuses everything else: chunked bodies, a second `Content-Length`,
//! header blocks or bodies past their limits. What a parser accepts in
//! two ways, two parsers will sooner or later accept differently, and
//! that difference is where request smuggling lives.
//!
//! No sockets here. Bytes in, a verdict out, so the parser can be tested
//! and fuzzed like any other function.

use std::io::Write as _;

/// The most header bytes a request may have.
pub const MAX_HEAD: usize = 16 << 10;
/// The largest body accepted: one JSON-RPC line's worth.
pub const MAX_BODY: usize = crate::rpc::MAX_LINE;

/// One request, borrowed from the bytes it was read from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Request<'a> {
    /// `GET`, `POST`, and so on, as sent.
    pub method: &'a str,
    /// The request target, as sent.
    pub path: &'a str,
    /// The bearer token, if the request carried one.
    pub bearer: Option<&'a str>,
    /// Whether a browser sent this. Agents do not run in browsers, and a
    /// page that can reach a local port is the DNS-rebinding attack.
    pub from_a_browser: bool,
    /// The body.
    pub body: &'a [u8],
    /// How long the body is, or is going to be.
    pub length: usize,
    /// Whether the client asked for the connection to end after this.
    pub close: bool,
}

/// What the bytes read so far amount to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Parsed<'a> {
    /// Not a whole request yet; read more.
    Partial,
    /// All of a request but its body, of which some is still to come. The
    /// `body` here is empty. Whether the rest is worth waiting for can be
    /// told from what there is.
    Headed(Request<'a>),
    /// Not a request this server takes. Answer with the status and close.
    Bad(u16),
    /// A whole request, and how many bytes it used.
    Whole(Request<'a>, usize),
}

/// Reads one request from the front of `bytes`.
pub fn parse(bytes: &[u8]) -> Parsed<'_> {
    let Some(head_len) = memchr::memmem::find(bytes, b"\r\n\r\n") else {
        return if bytes.len() > MAX_HEAD {
            Parsed::Bad(431)
        } else {
            Parsed::Partial
        };
    };
    if head_len > MAX_HEAD {
        return Parsed::Bad(431);
    }
    let Ok(head) = core::str::from_utf8(&bytes[..head_len]) else {
        return Parsed::Bad(400);
    };
    let mut lines = head.split("\r\n");
    let mut start = lines.next().unwrap_or_default().split(' ');
    let (Some(method), Some(path), Some("HTTP/1.1"), None) =
        (start.next(), start.next(), start.next(), start.next())
    else {
        return Parsed::Bad(400);
    };
    if method.is_empty() || !path.starts_with('/') {
        return Parsed::Bad(400);
    }

    let (mut length, mut bearer, mut close, mut from_a_browser) = (None, None, false, false);
    for line in lines {
        let Some((name, value)) = line.split_once(':') else {
            return Parsed::Bad(400);
        };
        // A space before the colon, or a line folded onto the next, is
        // how two parsers come to disagree about where a header ends.
        if name.is_empty() || name.contains([' ', '\t']) {
            return Parsed::Bad(400);
        }
        let value = value.trim_matches([' ', '\t']);
        match name.to_ascii_lowercase().as_str() {
            "content-length" => {
                let digits = !value.is_empty() && value.bytes().all(|b| b.is_ascii_digit());
                match (length, value.parse::<usize>()) {
                    (None, Ok(n)) if digits => length = Some(n),
                    _ => return Parsed::Bad(400),
                }
            }
            "transfer-encoding" => return Parsed::Bad(501),
            "authorization" => {
                let token = value
                    .split_once(' ')
                    .filter(|(scheme, _)| scheme.eq_ignore_ascii_case("bearer"))
                    .map(|(_, token)| token.trim_start_matches(' '));
                match (bearer, token) {
                    (None, Some(token)) if !token.is_empty() => bearer = Some(token),
                    _ => return Parsed::Bad(400),
                }
            }
            "connection" => close = value.eq_ignore_ascii_case("close"),
            "origin" => from_a_browser = true,
            _ => {}
        }
    }
    let length = length.unwrap_or(0);
    if length > MAX_BODY {
        return Parsed::Bad(413);
    }
    let mut request = Request {
        method,
        path,
        bearer,
        from_a_browser,
        body: &[],
        length,
        close,
    };
    let body_from = head_len + 4;
    let Some(body) = bytes.get(body_from..body_from + length) else {
        return Parsed::Headed(request);
    };
    request.body = body;
    Parsed::Whole(request, body_from + length)
}

/// Appends a response to `out`.
pub fn respond(out: &mut Vec<u8>, status: u16, content_type: &str, body: &[u8], close: bool) {
    let challenge = (status == 401).then_some("Bearer");
    respond_with(out, status, content_type, body, close, challenge);
}

/// [`respond`], telling the client what token would open the door.
/// `challenge` is the server's own text, with no line break in it.
pub fn respond_with(
    out: &mut Vec<u8>,
    status: u16,
    content_type: &str,
    body: &[u8],
    close: bool,
    challenge: Option<&str>,
) {
    let reason = match status {
        200 => "OK",
        202 => "Accepted",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        413 => "Content Too Large",
        429 => "Too Many Requests",
        431 => "Request Header Fields Too Large",
        501 => "Not Implemented",
        503 => "Service Unavailable",
        _ => "Error",
    };
    let _ = write!(
        out,
        "HTTP/1.1 {status} {reason}\r\ncontent-type: {content_type}\r\ncontent-length: {}\r\n",
        body.len()
    );
    if let Some(challenge) = challenge {
        let _ = write!(out, "www-authenticate: {challenge}\r\n");
    }
    if status == 429 {
        out.extend_from_slice(b"retry-after: 1\r\n");
    }
    if close {
        out.extend_from_slice(b"connection: close\r\n");
    }
    out.extend_from_slice(b"\r\n");
    out.extend_from_slice(body);
}
