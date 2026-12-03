//! Pre-SDK HTTP admission policy for the opt-in read-only MCP adapter.
//! No listener, HTTP parser, entropy provider, or protocol implementation here.
use std::net::{Ipv4Addr, SocketAddr};

pub const MAX_HEADERS: usize = 64;
pub const MAX_HEADER_BYTES: usize = 8192;
pub const MAX_BODY: usize = 64 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Denial {
    Endpoint, Peer, Method, Path, Headers, Host, Origin, Unauthorized, Body,
}

/// Trusted application owner constructs a fresh policy from OS random bytes
/// after binding an exact IPv4 loopback endpoint. No client chooses the token.
/// The future listener must generate the bytes and keep this object private.
pub struct LocalEndpoint {
    address: SocketAddr,
    credential: [u8; 64],
}

impl LocalEndpoint {
    pub fn new(address: SocketAddr, random: [u8; 32]) -> Result<Self, Denial> {
        if address.ip() != std::net::IpAddr::V4(Ipv4Addr::LOCALHOST)
            || address.port() == 0 || random == [0; 32] {
            return Err(Denial::Endpoint);
        }
        let alphabet = b"0123456789abcdef";
        let mut credential = [0; 64];
        for (i, byte) in random.iter().enumerate() {
            credential[2*i] = alphabet[(byte >> 4) as usize];
            credential[2*i+1] = alphabet[(byte & 15) as usize];
        }
        Ok(Self { address, credential })
    }

    pub fn address(&self)->SocketAddr{self.address}

    /// Explicit local UI export only. Never log this value or return it as MCP data.
    pub fn bearer_token(&self) -> &str {
        std::str::from_utf8(&self.credential).expect("ASCII credential")
    }

    /// Receives raw, non-coalesced header occurrences from a trusted HTTP parser,
    /// before SDK dispatch. The listener must also enforce parser-level limits,
    /// read deadlines and concurrency bounds; this check alone is not a server.
    pub fn admit(&self, peer: SocketAddr, method: &str, path: &str,
                 headers: &[(&str, &[u8])]) -> Result<BodyBudget, Denial> {
        if peer.ip() != std::net::IpAddr::V4(Ipv4Addr::LOCALHOST) { return Err(Denial::Peer); }
        if !matches!(method, "POST" | "GET" | "DELETE") { return Err(Denial::Method); }
        if path != "/mcp" { return Err(Denial::Path); }
        if headers.len() > MAX_HEADERS { return Err(Denial::Headers); }
        let mut bytes = 0usize;
        let (mut host, mut auth, mut length) = (None, None, None);
        for &(name, value) in headers {
            bytes = bytes.saturating_add(name.len()).saturating_add(value.len()).saturating_add(4);
            if bytes > MAX_HEADER_BYTES || name.is_empty()
                || !name.bytes().all(|b| b.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&b))
                || value.iter().any(|b| !(0x20..=0x7e).contains(b)) {
                return Err(Denial::Headers);
            }
            let name = name.to_ascii_lowercase();
            match name.as_str() {
                "origin" => return Err(Denial::Origin),
                "forwarded" | "transfer-encoding" | "proxy-authorization" => return Err(Denial::Headers),
                n if n.starts_with("x-forwarded-") => return Err(Denial::Headers),
                "host" => {
                    if host.replace(value).is_some() { return Err(Denial::Host); }
                }
                "authorization" => {
                    if auth.replace(value).is_some() { return Err(Denial::Unauthorized); }
                }
                "content-length" => {
                    if length.is_some() || value.is_empty() || !value.iter().all(u8::is_ascii_digit) {
                        return Err(Denial::Body);
                    }
                    let n = std::str::from_utf8(value).ok().and_then(|v| v.parse::<usize>().ok())
                        .filter(|n| *n <= MAX_BODY).ok_or(Denial::Body)?;
                    length = Some(n);
                }
                _ => {}
            }
        }
        let expected_host = self.address.to_string();
        if host != Some(expected_host.as_bytes()) { return Err(Denial::Host); }
        let presented = auth.and_then(|a| a.strip_prefix(b"Bearer ")).ok_or(Denial::Unauthorized)?;
        if !fixed_length_equal(presented, &self.credential) { return Err(Denial::Unauthorized); }
        if method != "POST" && length.unwrap_or(0) != 0 { return Err(Denial::Body); }
        Ok(BodyBudget { remaining: if method == "POST" { length.unwrap_or(MAX_BODY) } else { 0 },
                        declared: if method == "POST" { length.is_some() } else { true },
                        failed: false })
    }
}

/// A body exceeding the declared size or limit stays denied.
#[derive(Debug)]
pub struct BodyBudget {
    remaining: usize,
    declared: bool,
    failed: bool,
}

impl BodyBudget {
    pub fn consume(&mut self, count: usize) -> Result<(), Denial> {
        if self.failed || count > self.remaining {
            self.failed = true;
            return Err(Denial::Body);
        }
        self.remaining -= count;
        Ok(())
    }

    pub fn finish(self) -> Result<(), Denial> {
        if self.failed || (self.declared && self.remaining != 0) { Err(Denial::Body) } else { Ok(()) }
    }
}

// Fixed-length comparison with no data-dependent early exit for equal-size
// credentials. Production transport still needs independent security review.
fn fixed_length_equal(a: &[u8], b: &[u8; 64]) -> bool {
    if a.len() != b.len() { return false; }
    a.iter().zip(b).fold(0u8, |diff, (x, y)| diff | (x ^ y)) == 0
}

#[cfg(test)]
mod tests {
    use super::*;
    fn addr(s: &str) -> SocketAddr { s.parse().unwrap() }
    fn policy() -> LocalEndpoint { LocalEndpoint::new(addr("127.0.0.1:32100"), [42; 32]).unwrap() }
    fn request(p: &LocalEndpoint, method: &str, path: &str, extra: &[(&str, &[u8])])
        -> Result<BodyBudget, Denial> {
        let auth = format!("Bearer {}", p.bearer_token());
        let mut headers = vec![("Host", b"127.0.0.1:32100".as_slice()), ("Authorization", auth.as_bytes())];
        headers.extend_from_slice(extra);
        p.admit(addr("127.0.0.1:4567"), method, path, &headers)
    }

    #[test]
    fn exact_loopback_and_fresh_credential_required() {
        for endpoint in ["0.0.0.0:32100", "127.0.0.2:32100", "[::1]:32100", "127.0.0.1:0"] {
            assert!(LocalEndpoint::new(addr(endpoint), [1;32]).is_err());
        }
        assert!(LocalEndpoint::new(addr("127.0.0.1:32100"), [0;32]).is_err());
        let p = policy();
        assert_eq!(p.bearer_token(), "2a".repeat(32));
        assert_eq!(p.admit(addr("192.0.2.1:4567"), "POST", "/mcp", &[]).unwrap_err(), Denial::Peer);
        assert!(request(&p,"POST","/mcp",&[]).is_ok());
        assert_eq!(request(&p,"OPTIONS","/mcp",&[]).unwrap_err(), Denial::Method);
        assert_eq!(request(&p,"POST","/mcp?x=1",&[]).unwrap_err(), Denial::Path);
    }

    #[test]
    fn unauthorized_and_rebound_host_never_admitted() {
        let p = policy();
        let host = ("Host", b"127.0.0.1:32100".as_slice());
        let peer = addr("127.0.0.1:4567");
        assert_eq!(p.admit(peer,"POST","/mcp",&[host]).unwrap_err(), Denial::Unauthorized);
        let wrong = format!("Bearer {}", "ff".repeat(32));
        assert_eq!(p.admit(peer,"POST","/mcp",&[host,("Authorization",wrong.as_bytes())]).unwrap_err(), Denial::Unauthorized);
        let auth = format!("Bearer {}", p.bearer_token());
        assert_eq!(p.admit(peer,"POST","/mcp",&[("Host",b"example.test"),("Authorization",auth.as_bytes())]).unwrap_err(), Denial::Host);
        assert_eq!(request(&p,"POST","/mcp",&[("aUtHoRiZaTiOn",auth.as_bytes())]).unwrap_err(), Denial::Unauthorized);
        assert_eq!(request(&p,"POST","/mcp",&[("HOST",b"127.0.0.1:32100")]).unwrap_err(), Denial::Host);
    }

    #[test]
    fn browser_proxy_and_bad_headers_denied() {
        let p = policy();
        for (name,value) in [("Origin",b"http://127.0.0.1:32100".as_slice()),("origin",b"null")] {
            assert_eq!(request(&p,"POST","/mcp",&[(name,value)]).unwrap_err(), Denial::Origin);
        }
        for (name,value) in [("Forwarded",b"for=127.0.0.1".as_slice()),("X-Forwarded-Host",b"localhost"),
            ("Transfer-Encoding",b"chunked"),("Bad Header",b"x"),("X-Test",b"x\r\ny")] {
            assert_eq!(request(&p,"POST","/mcp",&[(name,value)]).unwrap_err(), Denial::Headers);
        }
        let big = vec![b'x'; MAX_HEADER_BYTES];
        assert_eq!(request(&p,"POST","/mcp",&[("X-Test",&big)]).unwrap_err(), Denial::Headers);
        let many = vec![("X-Test", b"x".as_slice()); MAX_HEADERS];
        assert_eq!(request(&p,"POST","/mcp",&many).unwrap_err(), Denial::Headers);
    }

    #[test]
    fn cumulative_and_declared_body_limits_fail_closed() {
        let p = policy();
        for bad in [b"65537".as_slice(), b"-1", b"+1", b"1,1", b"99999999999999999999999999"] {
            assert_eq!(request(&p,"POST","/mcp",&[("Content-Length",bad)]).unwrap_err(), Denial::Body);
        }
        assert_eq!(request(&p,"POST","/mcp",&[("Content-Length",b"2"),("content-length",b"2")]).unwrap_err(), Denial::Body);
        let mut b = request(&p,"POST","/mcp",&[("Content-Length",b"4")]).unwrap();
        b.consume(2).unwrap(); b.consume(2).unwrap(); b.finish().unwrap();
        let mut b = request(&p,"POST","/mcp",&[]).unwrap();
        b.consume(MAX_BODY).unwrap(); assert_eq!(b.consume(1),Err(Denial::Body));
        assert_eq!(b.finish(),Err(Denial::Body));
        let b = request(&p,"POST","/mcp",&[("Content-Length",b"1")]).unwrap();
        assert_eq!(b.finish(),Err(Denial::Body));
        let mut b = request(&p,"GET","/mcp",&[]).unwrap();
        assert_eq!(b.consume(1),Err(Denial::Body));
        assert_eq!(request(&p,"DELETE","/mcp",&[("Content-Length",b"1")]).unwrap_err(),Denial::Body);
    }
}
