//! HTTP GETs through WinHTTP, for the updater's feed (`update::fetch`) and Workshop item pictures (`pictures`).
//!
//! WinHTTP brings Windows' own TLS, certificate checks and proxy settings, so the core carries no TLS code. The game
//! does not load winhttp.dll, so the first thread to make a request loads it from System32; nothing loads it at the
//! game's start.
//!
//! Every request uses TLS 1.2 or 1.3 only, has its certificate checked the way Windows checks it, follows at most
//! three redirects (only when the caller allows them, never from HTTPS to HTTP, and none at all for the test build's
//! plain HTTP), sends no cookies and no credentials, has a timeout per step (`Session::open`) and a capped body. No
//! request or read starts past its deadline, and a step in progress ends within its own timeout, once per redirect,
//! so a slow server holds the calling thread for minutes at worst and never blocks the game.

pub mod url;

use std::ffi::{CStr, c_void};
use std::ptr;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::{ERROR_INVALID_PARAMETER, GetLastError};
use windows_sys::Win32::Networking::WinHttp::{
    ERROR_WINHTTP_CANNOT_CONNECT, ERROR_WINHTTP_NAME_NOT_RESOLVED, ERROR_WINHTTP_SECURE_FAILURE,
    ERROR_WINHTTP_TIMEOUT, WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, WINHTTP_DISABLE_AUTHENTICATION,
    WINHTTP_DISABLE_COOKIES, WINHTTP_FLAG_SECURE, WINHTTP_FLAG_SECURE_PROTOCOL_TLS1_2,
    WINHTTP_FLAG_SECURE_PROTOCOL_TLS1_3, WINHTTP_OPTION_DISABLE_FEATURE,
    WINHTTP_OPTION_MAX_HTTP_AUTOMATIC_REDIRECTS, WINHTTP_OPTION_RECEIVE_RESPONSE_TIMEOUT,
    WINHTTP_OPTION_REDIRECT_POLICY, WINHTTP_OPTION_REDIRECT_POLICY_DISALLOW_HTTPS_TO_HTTP,
    WINHTTP_OPTION_REDIRECT_POLICY_NEVER, WINHTTP_OPTION_SECURE_PROTOCOLS,
    WINHTTP_QUERY_FLAG_NUMBER, WINHTTP_QUERY_STATUS_CODE,
};
use windows_sys::core::{BOOL, PCWSTR};

use self::url::Url;
use crate::module;

/// GitHub's "latest release" download needs two, one to the tagged release and one to its storage; the third is spare.
const MOST_REDIRECTS: u32 = 3;
const CHUNK: usize = 64 << 10;
const HTTP_OK: u32 = 200;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FetchError {
    /// No answer, or not the file: the network or the host is down, or the host has no such file.
    Unreachable(String),
    /// The body exceeded the cap.
    TooLarge,
}

/// One GET request.
#[derive(Clone, Copy, Debug)]
pub struct Get<'a> {
    pub folder: &'a Url,
    /// Appended to the folder's path.
    pub name: &'a str,
    /// Maximum body size in bytes.
    pub most: u64,
    /// Whether to follow a redirect to another HTTPS address.
    pub redirects: bool,
    pub deadline: Instant,
}

type Handle = *mut c_void;

// winhttp.dll's functions, with the signatures from its documentation and windows-sys.
struct Api {
    open: unsafe extern "system" fn(PCWSTR, u32, PCWSTR, PCWSTR, u32) -> Handle,
    close: unsafe extern "system" fn(Handle) -> BOOL,
    set_option: unsafe extern "system" fn(*const c_void, u32, *const c_void, u32) -> BOOL,
    set_timeouts: unsafe extern "system" fn(Handle, i32, i32, i32, i32) -> BOOL,
    connect: unsafe extern "system" fn(Handle, PCWSTR, u16, u32) -> Handle,
    open_request: unsafe extern "system" fn(
        Handle,
        PCWSTR,
        PCWSTR,
        PCWSTR,
        PCWSTR,
        *const PCWSTR,
        u32,
    ) -> Handle,
    send_request:
        unsafe extern "system" fn(Handle, PCWSTR, u32, *const c_void, u32, u32, usize) -> BOOL,
    receive_response: unsafe extern "system" fn(Handle, *mut c_void) -> BOOL,
    query_headers:
        unsafe extern "system" fn(Handle, u32, PCWSTR, *mut c_void, *mut u32, *mut u32) -> BOOL,
    read_data: unsafe extern "system" fn(Handle, *mut c_void, u32, *mut u32) -> BOOL,
}

fn api() -> Result<&'static Api, String> {
    static API: OnceLock<Result<Api, String>> = OnceLock::new();
    API.get_or_init(load).as_ref().map_err(Clone::clone)
}

fn load() -> Result<Api, String> {
    let dll = module::system_dll("winhttp.dll")?;
    let missing = |name: &CStr| format!("winhttp.dll has no {}", name.to_string_lossy());
    // SAFETY: each name below is a winhttp.dll export whose signature is the field's type.
    unsafe {
        Ok(Api {
            open: module::export(dll, c"WinHttpOpen").map_err(missing)?,
            close: module::export(dll, c"WinHttpCloseHandle").map_err(missing)?,
            set_option: module::export(dll, c"WinHttpSetOption").map_err(missing)?,
            set_timeouts: module::export(dll, c"WinHttpSetTimeouts").map_err(missing)?,
            connect: module::export(dll, c"WinHttpConnect").map_err(missing)?,
            open_request: module::export(dll, c"WinHttpOpenRequest").map_err(missing)?,
            send_request: module::export(dll, c"WinHttpSendRequest").map_err(missing)?,
            receive_response: module::export(dll, c"WinHttpReceiveResponse").map_err(missing)?,
            query_headers: module::export(dll, c"WinHttpQueryHeaders").map_err(missing)?,
            read_data: module::export(dll, c"WinHttpReadData").map_err(missing)?,
        })
    }
}

// A WinHTTP handle, closed when dropped.
struct Owned {
    api: &'static Api,
    raw: Handle,
}

impl Owned {
    fn new(api: &'static Api, raw: Handle, what: &str) -> Result<Self, FetchError> {
        if raw.is_null() {
            Err(failed(what))
        } else {
            Ok(Self { api, raw })
        }
    }

    fn set_option(&self, option: u32, value: u32) -> Result<(), FetchError> {
        self.try_option(option, value)
            .map_err(|code| failed_with("WinHttpSetOption", code))
    }

    // On failure, returns WinHTTP's error code.
    fn try_option(&self, option: u32, value: u32) -> Result<(), u32> {
        // SAFETY: a live handle and a u32 option value with its size, which WinHTTP copies.
        let done = unsafe {
            (self.api.set_option)(
                self.raw,
                option,
                (&raw const value).cast(),
                size_of::<u32>() as u32,
            )
        };
        if done == 0 {
            // SAFETY: reads this thread's last error, set by the call that just failed.
            return Err(unsafe { GetLastError() });
        }
        Ok(())
    }
}

impl Drop for Owned {
    fn drop(&mut self) {
        // SAFETY: a handle WinHTTP returned, which nothing else closes.
        unsafe { (self.api.close)(self.raw) };
    }
}

/// A WinHTTP session, which keeps its connections open between requests.
pub struct Session {
    handle: Owned,
    step_ms: i32,
}

impl Session {
    /// Opens a session whose requests allow `step` for each step: name resolution, connecting, sending and every
    /// wait for a response.
    pub fn open(step: Duration) -> Result<Self, String> {
        let api = api()?;
        let agent = wide(&format!("Retrofit/{}", env!("CARGO_PKG_VERSION")));
        // SAFETY: a NUL-terminated user agent; no proxy names (the system's settings decide), synchronous mode.
        let raw = unsafe {
            (api.open)(
                agent.as_ptr(),
                WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
                ptr::null(),
                ptr::null(),
                0,
            )
        };
        let session = Owned::new(api, raw, "WinHttpOpen").map_err(describe)?;
        // A WinHTTP without TLS 1.3 is expected to reject that flag as an invalid parameter, so that error, and only
        // that one, falls back to TLS 1.2 alone.
        session
            .try_option(
                WINHTTP_OPTION_SECURE_PROTOCOLS,
                WINHTTP_FLAG_SECURE_PROTOCOL_TLS1_2 | WINHTTP_FLAG_SECURE_PROTOCOL_TLS1_3,
            )
            .or_else(|code| match code {
                ERROR_INVALID_PARAMETER => session.try_option(
                    WINHTTP_OPTION_SECURE_PROTOCOLS,
                    WINHTTP_FLAG_SECURE_PROTOCOL_TLS1_2,
                ),
                _ => Err(code),
            })
            .map_err(|code| describe(failed_with("WinHttpSetOption", code)))?;
        let timeout = i32::try_from(step.as_millis()).unwrap_or(i32::MAX);
        // SAFETY: a live session handle; the requests made from it take these timeouts.
        if unsafe { (api.set_timeouts)(session.raw, timeout, timeout, timeout, timeout) } == 0 {
            return Err(describe(failed("WinHttpSetTimeouts")));
        }
        Ok(Self {
            handle: session,
            step_ms: timeout,
        })
    }

    fn request(&self, get: &Get<'_>) -> Result<(Owned, Owned), FetchError> {
        let api = self.handle.api;
        let folder = get.folder;
        let host = wide(&folder.host);
        // SAFETY: a live session and a NUL-terminated host name.
        let raw = unsafe { (api.connect)(self.handle.raw, host.as_ptr(), folder.port, 0) };
        let connection = Owned::new(api, raw, "WinHttpConnect")?;
        let object = wide(&format!("{}{}", folder.path, get.name));
        let verb = wide("GET");
        let flags = if folder.secure {
            WINHTTP_FLAG_SECURE
        } else {
            0
        };
        // SAFETY: a live connection, NUL-terminated verb and path; HTTP/1.1, no referrer, any type accepted.
        let raw = unsafe {
            (api.open_request)(
                connection.raw,
                verb.as_ptr(),
                object.as_ptr(),
                ptr::null(),
                ptr::null(),
                ptr::null(),
                flags,
            )
        };
        let request = Owned::new(api, raw, "WinHttpOpenRequest")?;
        request.set_option(
            WINHTTP_OPTION_DISABLE_FEATURE,
            WINHTTP_DISABLE_COOKIES | WINHTTP_DISABLE_AUTHENTICATION,
        )?;
        // Plain HTTP is the test build's loopback feed, which has no reason to send the request anywhere else.
        let redirects = if folder.secure && get.redirects {
            WINHTTP_OPTION_REDIRECT_POLICY_DISALLOW_HTTPS_TO_HTTP
        } else {
            WINHTTP_OPTION_REDIRECT_POLICY_NEVER
        };
        request.set_option(WINHTTP_OPTION_REDIRECT_POLICY, redirects)?;
        request.set_option(WINHTTP_OPTION_MAX_HTTP_AUTOMATIC_REDIRECTS, MOST_REDIRECTS)?;
        // WinHttpSetTimeouts leaves the wait for response headers at WinHTTP's default of 90 s.
        request.set_option(WINHTTP_OPTION_RECEIVE_RESPONSE_TIMEOUT, self.step_ms as u32)?;
        Ok((connection, request))
    }

    fn status(request: &Owned) -> Result<u32, FetchError> {
        let mut status = 0u32;
        let mut len = size_of::<u32>() as u32;
        // SAFETY: a request whose response has arrived; the status is written as a number into a u32 of the given
        // length; no header name and no index.
        let done = unsafe {
            (request.api.query_headers)(
                request.raw,
                WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
                ptr::null(),
                (&raw mut status).cast(),
                &raw mut len,
                ptr::null_mut(),
            )
        };
        if done == 0 {
            return Err(failed("WinHttpQueryHeaders"));
        }
        Ok(status)
    }

    /// Downloads the file `get` names and returns its body.
    pub fn get(&self, get: &Get<'_>) -> Result<Vec<u8>, FetchError> {
        in_time(get)?;
        let (_connection, request) = self.request(get)?;
        let api = request.api;
        // SAFETY: a live request; no extra headers and no body.
        if unsafe { (api.send_request)(request.raw, ptr::null(), 0, ptr::null(), 0, 0, 0) } == 0 {
            return Err(failed("WinHttpSendRequest"));
        }
        // SAFETY: a request that was sent.
        if unsafe { (api.receive_response)(request.raw, ptr::null_mut()) } == 0 {
            return Err(failed("WinHttpReceiveResponse"));
        }
        let status = Self::status(&request)?;
        if status != HTTP_OK {
            return Err(FetchError::Unreachable(format!(
                "{}: HTTP {status}",
                get.name
            )));
        }
        let mut body = Vec::new();
        let mut chunk = vec![0u8; CHUNK];
        loop {
            in_time(get)?;
            let mut read = 0u32;
            // SAFETY: a request whose response has arrived; `chunk` holds CHUNK bytes and WinHTTP writes at most that.
            let done = unsafe {
                (api.read_data)(
                    request.raw,
                    chunk.as_mut_ptr().cast(),
                    CHUNK as u32,
                    &raw mut read,
                )
            };
            if done == 0 {
                return Err(failed("WinHttpReadData"));
            }
            if read == 0 {
                return Ok(body);
            }
            if (body.len() + read as usize) as u64 > get.most {
                return Err(FetchError::TooLarge);
            }
            body.extend_from_slice(&chunk[..read as usize]);
        }
    }
}

fn in_time(get: &Get<'_>) -> Result<(), FetchError> {
    if Instant::now() >= get.deadline {
        return Err(FetchError::Unreachable(format!(
            "{}: out of time",
            get.name
        )));
    }
    Ok(())
}

// Describes the failed WinHTTP call `what` by this thread's last error.
fn failed(what: &str) -> FetchError {
    // SAFETY: reads this thread's last error, set by the WinHTTP call that just failed.
    failed_with(what, unsafe { GetLastError() })
}

fn failed_with(what: &str, code: u32) -> FetchError {
    let why = match code {
        ERROR_WINHTTP_TIMEOUT => "timed out, ",
        ERROR_WINHTTP_NAME_NOT_RESOLVED => "the name did not resolve, ",
        ERROR_WINHTTP_CANNOT_CONNECT => "no connection, ",
        ERROR_WINHTTP_SECURE_FAILURE => "the TLS connection or the certificate was refused, ",
        _ => "",
    };
    FetchError::Unreachable(format!("{what} failed ({why}error {code})"))
}

fn describe(error: FetchError) -> String {
    match error {
        FetchError::Unreachable(why) => why,
        FetchError::TooLarge => "too large".to_owned(),
    }
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

#[cfg(all(test, feature = "local-feed"))]
mod tests {
    use std::io::{BufRead, BufReader, Write};
    use std::net::TcpListener;
    use std::thread;

    use super::*;

    // A tiny HTTP server on loopback: answers each connection with the next response and returns the request lines
    // it saw.
    fn serve(responses: Vec<Vec<u8>>) -> (Url, thread::JoinHandle<Vec<String>>) {
        let listener = TcpListener::bind("127.0.0.1:0").expect("a loopback port");
        let port = listener.local_addr().expect("its address").port();
        let server = thread::spawn(move || {
            let mut seen = Vec::new();
            for response in responses {
                let (mut stream, _) = listener.accept().expect("a connection");
                let mut reader = BufReader::new(stream.try_clone().expect("a second handle"));
                loop {
                    let mut line = String::new();
                    reader.read_line(&mut line).expect("a request line");
                    if line.trim().is_empty() {
                        break;
                    }
                    seen.push(line.trim().to_owned());
                }
                stream.write_all(&response).expect("the response sent");
            }
            seen
        });
        let url = Url::parse(&format!("http://127.0.0.1:{port}/feed/")).expect("a local feed");
        (url, server)
    }

    fn ok(body: &[u8]) -> Vec<u8> {
        let mut response = format!(
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            body.len()
        )
        .into_bytes();
        response.extend_from_slice(body);
        response
    }

    fn get(folder: &Url, name: &str, most: u64) -> Result<Vec<u8>, FetchError> {
        get_by(folder, name, most, Instant::now() + Duration::from_secs(30))
    }

    fn get_by(
        folder: &Url,
        name: &str,
        most: u64,
        deadline: Instant,
    ) -> Result<Vec<u8>, FetchError> {
        Session::open(Duration::from_secs(15))
            .expect("a session")
            .get(&Get {
                folder,
                name,
                most,
                redirects: true,
                deadline,
            })
    }

    #[test]
    fn a_get_returns_the_body_and_sends_only_the_agent_and_the_host() {
        let body = vec![7u8; 3 * CHUNK + 5];
        let (url, server) = serve(vec![ok(&body)]);
        assert_eq!(get(&url, "retrofit-update.txt", 1 << 20), Ok(body));
        let seen = server.join().expect("the server ran");
        assert_eq!(seen[0], "GET /feed/retrofit-update.txt HTTP/1.1");
        let headers: Vec<&str> = seen[1..]
            .iter()
            .map(|line| line.split(':').next().unwrap_or_default())
            .collect();
        for header in &headers {
            assert!(
                ["User-Agent", "Host", "Connection"].contains(header),
                "an unexpected header: {seen:?}"
            );
        }
        assert!(
            seen.contains(&format!(
                "User-Agent: Retrofit/{}",
                env!("CARGO_PKG_VERSION")
            )),
            "{seen:?}"
        );
    }

    #[test]
    fn a_body_past_the_cap_is_too_large() {
        let (url, server) = serve(vec![ok(&[1u8; 101])]);
        assert_eq!(get(&url, "core.dll", 100), Err(FetchError::TooLarge));
        server.join().expect("the server ran");
    }

    #[test]
    fn a_status_other_than_200_is_unreachable_with_the_status() {
        let (url, server) = serve(vec![
            b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_vec(),
        ]);
        assert_eq!(
            get(&url, "retrofit-update.txt", 100),
            Err(FetchError::Unreachable(
                "retrofit-update.txt: HTTP 404".to_owned()
            ))
        );
        server.join().expect("the server ran");
    }

    #[test]
    fn plain_http_follows_no_redirect() {
        // Had the redirect been followed, it would fail to connect instead of returning the 302.
        let moved = format!(
            "HTTP/1.1 302 Found\r\nLocation: http://127.0.0.1:{}/elsewhere\r\nContent-Length: 0\r\nConnection: \
             close\r\n\r\n",
            free_port()
        );
        let (url, server) = serve(vec![moved.into_bytes()]);
        assert_eq!(
            get(&url, "retrofit-update.txt", 100),
            Err(FetchError::Unreachable(
                "retrofit-update.txt: HTTP 302".to_owned()
            ))
        );
        server.join().expect("the server ran");
    }

    // A port that was free a moment ago and has no listener now.
    fn free_port() -> u16 {
        TcpListener::bind("127.0.0.1:0")
            .and_then(|listener| listener.local_addr())
            .expect("a free port")
            .port()
    }

    #[test]
    fn a_feed_that_is_down_is_unreachable() {
        let url = Url::parse(&format!("http://127.0.0.1:{}/", free_port())).expect("a local feed");
        let Err(FetchError::Unreachable(why)) = get(&url, "retrofit-update.txt", 100) else {
            panic!("a closed port answered");
        };
        assert!(why.starts_with("WinHttpSendRequest failed"), "{why}");
    }

    #[test]
    fn nothing_starts_past_the_deadline() {
        let url = Url::parse("http://127.0.0.1:9/").expect("a local feed");
        assert_eq!(
            get_by(&url, "retrofit-update.txt", 100, Instant::now()),
            Err(FetchError::Unreachable(
                "retrofit-update.txt: out of time".to_owned()
            ))
        );
    }
}
