//! The HTTP transport that providers send their requests through.
//!
//! A provider never calls the HTTP crate itself: it asks a `Transport` for
//! one answer at a time. The applet uses `RealTransport`; the tests give the
//! provider a transport that serves recorded answers from `tests/data/`, so
//! that no test reaches the network.

use crate::schedule::{Clocks, suspended_between};
use crate::time::Time;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;
use ureq::config::{AutoHeaderValue, Config};
use ureq::tls::{TlsConfig, TlsProvider};

/// The headers of an answer that a provider or the cache may read. Every
/// other header is dropped when the answer arrives, so that nothing else
/// can change what is kept or written to disk.
pub const KEPT_HEADERS: [&str; 7] = [
    "content-type",
    "date",
    "last-modified",
    "cache-control",
    "expires",
    "retry-after",
    "location",
];

/// The User-Agent of every request of the applet, naming the application
/// and where to reach its authors, as the weather service asks every
/// client to do.
pub const USER_AGENT: &str = concat!(
    "sundog/",
    env!("CARGO_PKG_VERSION"),
    " (https://github.com/elalonde/sundog)"
);

/// A connection that is not made within this time fails the request.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);

/// The whole answer, body included, has to arrive within this time of the
/// request's start, so that a server that sends slowly cannot hold a round
/// open.
const ANSWER_TIMEOUT: Duration = Duration::from_secs(30);

/// An idle connection is closed after this time. A round reuses the
/// connection of the request before it, but a round minutes later opens a
/// new one, resolving the name again, so that a network that changed after
/// a resume is used at once.
const IDLE_TIMEOUT: Duration = Duration::from_secs(30);

/// The largest body that is read. The largest answer a provider asks for is
/// a few hundred kilobytes; a body above this is refused rather than read
/// into memory.
const BODY_LIMIT: u64 = 16 * 1024 * 1024;

/// One answer as it arrived: any status, including a redirect, which the
/// transport never follows.
#[derive(Clone, Debug, PartialEq)]
pub struct Response {
    pub status: u16,
    /// The headers of `KEPT_HEADERS` that the answer had, with lower-case
    /// names, in the order of that list.
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
    /// When the answer arrived.
    pub received_at: Time,
}

impl Response {
    /// The value of a header, by its lower-case name.
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, v)| v.as_str())
    }

    /// The wait that the answer asks for in its `Retry-After` header, in
    /// seconds: a number of seconds, or an HTTP date read against the
    /// answer's own `Date`, so that a wrong local clock does not change the
    /// wait. A date in the past gives 0; a header that does not read, or a
    /// date without a `Date` to read it against, gives no wait.
    ///
    /// Every wait is cut to the longest wait the applet keeps to, one day.
    /// A number of seconds too large for an integer is still a long wait,
    /// so it gives that day too: reading it as no wait, or cutting its
    /// digits to fit, would let the applet ask again at once.
    pub fn retry_after(&self) -> Option<i64> {
        const LONGEST: i64 = crate::schedule::MAX_ERROR_WAIT_SECONDS as i64;
        let value = self.header("retry-after")?.trim();
        if !value.is_empty() && value.bytes().all(|b| b.is_ascii_digit()) {
            return Some(value.parse::<i64>().map_or(LONGEST, |s| s.min(LONGEST)));
        }
        let until = crate::time::parse_http_date(value)?;
        let date = crate::time::parse_http_date(self.header("date")?)?;
        Some(until.seconds_since(date).clamp(0, LONGEST))
    }
}

/// Why a request gave no answer. The text of `Network` is the transport's
/// own words for the failure. The caller that sent the request writes them
/// to the log with `log_no_answer`, and passes on only that the network
/// failed, so that the words never reach the view.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TransportError {
    /// No answer arrived: no connection, no name resolution, a TLS failure,
    /// a timeout, or a connection that broke before the body was complete.
    Network(String),
    /// An answer arrived, but its body was larger than the transport reads.
    TooLarge,
    /// The request was never sent, because the job that asked for it was
    /// given up. The caller treats it as a network failure, but writes no
    /// line for it: no transport tried, so there are no words to log.
    NotSent,
}

/// The longest detail that a log line takes from a text from outside the
/// applet, in characters. It is the same length that the reason of a
/// refused forecast request is cut to, so that one length holds for every
/// such text in the log.
pub const DETAIL_LIMIT: usize = 200;

/// Writes the line of a request that got no answer: `<request> failed:
/// network: <detail>`, where `request` names the kind of the request and
/// the detail comes from the transport's `words` by `log_detail`. The URLs
/// of the request go in `urls`, so that none of them reaches the log.
pub fn log_no_answer(request: &str, words: &str, urls: &[&str]) {
    crate::log(&format!(
        "{request} failed: network: {}",
        log_detail(words, urls)
    ));
}

/// Makes a text from outside the applet fit for one log line: an error of
/// the transport, or the reason that a reader refuses a body for. The
/// result is one line of at most `DETAIL_LIMIT` characters that holds no
/// URL and no password:
///
/// - each control character, a line break among them, becomes a space, so
///   that the text cannot start a line of its own in the log;
/// - each of `urls`, and its path with its query, becomes `<url>`, since
///   the URL of a request carries the coordinates of the place or the text
///   that a user searched for;
/// - then each run of characters without white space that holds `://` or
///   `@` becomes `<url>` whole. The transport may write a URL in its own
///   form, or the address of a proxy from the environment, which can carry
///   a user name and a password before `@`, with or without a scheme;
/// - the text is cut to its first `DETAIL_LIMIT` characters, since a reason
///   may quote a value of the body of any length;
/// - an empty text becomes `unknown`, so that the line never ends on a
///   bare colon.
pub fn log_detail(text: &str, urls: &[&str]) -> String {
    let mut line: String = text
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    for url in urls {
        line = line.replace(url, "<url>");
        // The path alone is replaced only when it is more than "/", which
        // would turn every slash of the text into a marker.
        if let Some(path) = path_and_query(url).filter(|path| path.len() > 1) {
            line = line.replace(path, "<url>");
        }
    }
    let mut detail = String::new();
    let mut run = String::new();
    for c in line.chars().chain([' ']) {
        if !c.is_whitespace() {
            run.push(c);
            continue;
        }
        if run.contains("://") || run.contains('@') {
            detail.push_str("<url>");
        } else {
            detail.push_str(&run);
        }
        run.clear();
        detail.push(c);
    }
    // The space added above ends the last run; it is not part of the text.
    detail.pop();
    let detail: String = detail.chars().take(DETAIL_LIMIT).collect();
    if detail.is_empty() {
        "unknown".to_owned()
    } else {
        detail
    }
}

/// The part of `url` after its host: the path with the query, such as
/// `/points/39.74,-104.99`, or nothing when the URL has no scheme.
fn path_and_query(url: &str) -> Option<&str> {
    let (_, rest) = url.split_once("://")?;
    rest.find('/').map(|start| &rest[start..])
}

/// Sends one `GET` request and gives its answer.
pub trait Transport: Send + Sync {
    /// Asks for `url` with exactly the given headers.
    fn get(&self, url: &str, headers: &[(&str, &str)]) -> Result<Response, TransportError>;
}

/// The settings of the HTTP client. Each one is set here rather than left to
/// the crate's default, because a later version of the crate may change a
/// default:
///
/// - redirects are never followed, so that the provider sees each one and
///   can refuse a redirect to another server;
/// - a status that is not a success is an answer, not an error, since the
///   provider reads the status itself;
/// - the client adds no `User-Agent`, `Accept` or `Accept-Encoding` of its
///   own: the provider sends the headers it means to send, and nothing else
///   identifies the user;
/// - the proxy comes from `HTTPS_PROXY`, `HTTP_PROXY`, `ALL_PROXY` and
///   `NO_PROXY` of the environment, in upper or lower case;
/// - certificates are checked against the root store of the TLS crate;
/// - TLS runs on ring's default crypto provider, set on this client rather
///   than for the whole process, so that every client built here has it
///   whatever else ran first, and no build pulls in another crypto library.
pub fn client_config() -> Config {
    let tls = TlsConfig::builder()
        .provider(TlsProvider::Rustls)
        .unversioned_rustls_crypto_provider(Arc::new(ring_provider()))
        .build();
    Config::builder()
        .tls_config(tls)
        .max_redirects(0)
        .max_redirects_will_error(false)
        .http_status_as_error(false)
        .timeout_connect(Some(CONNECT_TIMEOUT))
        .timeout_global(Some(ANSWER_TIMEOUT))
        .max_idle_age(IDLE_TIMEOUT)
        .proxy(ureq::Proxy::try_from_env())
        .user_agent(AutoHeaderValue::None)
        .accept(AutoHeaderValue::None)
        .accept_encoding(AutoHeaderValue::None)
        .build()
}

/// The crypto provider of every secure connection: ring with its default
/// cipher suites and key exchanges.
///
/// rustls marks this provider deprecated because ring offers no
/// post-quantum key exchange. The applet keeps it anyway, with the same
/// suites it has always used, because the other provider that rustls offers
/// compiles a large C library during the build, which the bundle's build
/// has never done.
#[expect(deprecated)]
fn ring_provider() -> rustls::crypto::CryptoProvider {
    rustls::crypto::ring::default_provider()
}

/// The transport of the applet: one HTTP client, shared by every request so
/// that a round reuses its connection, and replaced by a new one after a
/// suspend.
///
/// A connection kept open across a suspend is mostly dead on the far side,
/// and the idle limit does not end it, since that limit runs on a clock that
/// stops while the system sleeps. A request on it would fail and make the
/// round wait out a backoff. Dropping the old client closes its idle
/// connections quietly, so the first round after a resume connects anew.
pub struct RealTransport {
    client: Mutex<Client>,
    clocks: Box<dyn Fn() -> Clocks + Send + Sync>,
}

/// The current HTTP client, with the reading of the clocks at the request
/// before.
struct Client {
    agent: ureq::Agent,
    last: Clocks,
    /// How many clients the transport has built so far. Only the tests read
    /// it, to see that a resume gives the next request a new client, so the
    /// applet itself does not count.
    #[cfg(test)]
    built: u32,
}

impl RealTransport {
    pub fn new() -> RealTransport {
        RealTransport::with_clocks(Box::new(Clocks::read))
    }

    /// A transport that reads the clocks through `clocks`, so that a test
    /// can show it a suspend.
    fn with_clocks(clocks: Box<dyn Fn() -> Clocks + Send + Sync>) -> RealTransport {
        let client = Client {
            agent: client_config().new_agent(),
            last: clocks(),
            #[cfg(test)]
            built: 1,
        };
        RealTransport {
            client: Mutex::new(client),
            clocks,
        }
    }

    /// The client for the next request: a new one when the clocks show a
    /// suspend since the request before, by the same rule that the applet
    /// uses to see a resume, else the one the last request used.
    fn agent(&self) -> ureq::Agent {
        let now = (self.clocks)();
        let mut client = self.client.lock().unwrap_or_else(PoisonError::into_inner);
        if suspended_between(client.last, now) {
            client.agent = client_config().new_agent();
            #[cfg(test)]
            {
                client.built += 1;
            }
        }
        client.last = now;
        client.agent.clone()
    }
}

impl Transport for RealTransport {
    fn get(&self, url: &str, headers: &[(&str, &str)]) -> Result<Response, TransportError> {
        let mut request = self.agent().get(url);
        for (name, value) in headers {
            request = request.header(*name, *value);
        }
        let mut answer = request.call().map_err(network)?;
        let status = answer.status().as_u16();
        let kept = KEPT_HEADERS
            .iter()
            .filter_map(|name| {
                let value = answer.headers().get(*name)?.to_str().ok()?;
                Some((name.to_string(), value.to_owned()))
            })
            .collect();
        let body = read_body(answer.body_mut())?;
        Ok(Response {
            status,
            headers: kept,
            body,
            received_at: Time::now(),
        })
    }
}

/// Reads a whole body, up to `BODY_LIMIT` bytes. A larger body is refused
/// as soon as the limit is passed, without reading the rest into memory.
fn read_body(body: &mut ureq::Body) -> Result<Vec<u8>, TransportError> {
    body.with_config()
        .limit(BODY_LIMIT)
        .read_to_vec()
        .map_err(|e| match e {
            ureq::Error::BodyExceedsLimit(_) => TransportError::TooLarge,
            other => network(other),
        })
}

fn network(error: ureq::Error) -> TransportError {
    TransportError::Network(error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    // The client that the applet's transport builds is read back without a
    // connection: each setting has the value that the comment of
    // client_config gives, and none is left at the crate's default.
    #[test]
    fn the_real_client_follows_no_redirect_and_has_the_timeouts_proxy_and_checks() {
        let transport = RealTransport::new();
        assert_client_settings(transport.agent().config());
    }

    // The client of the real transport carries its own crypto provider, with
    // the cipher suites and key exchanges of ring's default provider, while
    // no provider is installed for the whole process. So a secure request
    // never depends on which code ran first, and nothing falls back to
    // another crypto library.
    #[test]
    fn the_real_client_carries_rings_provider_and_the_process_has_none() {
        let transport = RealTransport::new();
        let agent = transport.agent();
        let provider = agent
            .config()
            .tls_config()
            .unversioned_rustls_crypto_provider()
            .as_ref()
            .expect("the client sets no crypto provider");
        let ring = ring_provider();
        let suites = |provider: &rustls::crypto::CryptoProvider| {
            let suites = provider.cipher_suites.iter().map(|suite| suite.suite());
            suites.collect::<Vec<_>>()
        };
        let groups = |provider: &rustls::crypto::CryptoProvider| {
            let groups = provider.kx_groups.iter().map(|group| group.name());
            groups.collect::<Vec<_>>()
        };
        assert!(!suites(provider).is_empty());
        assert_eq!(suites(provider), suites(&ring));
        assert_eq!(groups(provider), groups(&ring));
        assert!(
            rustls::crypto::CryptoProvider::get_default().is_none(),
            "a crypto provider is installed for the process"
        );
    }

    /// Fails unless a client has each setting that `client_config` gives.
    fn assert_client_settings(config: &Config) {
        assert_eq!(config.max_redirects(), 0);
        assert!(!config.http_status_as_error());

        let timeouts = config.timeouts();
        assert_eq!(timeouts.connect, Some(Duration::from_secs(10)));
        assert_eq!(timeouts.global, Some(Duration::from_secs(30)));
        assert_eq!(config.max_idle_age(), Duration::from_secs(30));

        assert!(matches!(config.user_agent(), AutoHeaderValue::None));
        assert!(matches!(config.accept(), AutoHeaderValue::None));
        assert!(matches!(config.accept_encoding(), AutoHeaderValue::None));

        // The proxy is the one that the environment names; make check runs
        // the tests with every proxy variable set, so this compares a real
        // proxy there.
        let proxy =
            |p: Option<&ureq::Proxy>| p.map(|p| (p.protocol(), p.host().to_owned(), p.port()));
        assert_eq!(
            proxy(config.proxy()),
            proxy(ureq::Proxy::try_from_env().as_ref())
        );

        assert!(!config.tls_config().disable_verification());
    }

    impl RealTransport {
        /// How many clients the transport has built, the first included.
        fn built(&self) -> u32 {
            self.client.lock().unwrap().built
        }
    }

    // A transport whose clocks the test moves, with no connection. While
    // both clocks move together, and while the boot clock gains only 19 s
    // on the monotonic one, every request keeps the first client. After a
    // suspend of an hour, the next request gets a second client with the
    // same settings, before it is sent: a request for a URL that cannot be
    // parsed fails without a connection, after the client is chosen. The
    // request after that, with no new suspend, keeps the second client.
    #[test]
    fn a_resume_gives_the_next_request_a_new_client_and_none_without_one() {
        let clocks = std::sync::Arc::new(Mutex::new(Clocks {
            boot: Duration::from_secs(100),
            monotonic: Duration::from_secs(100),
        }));
        let reader = clocks.clone();
        let transport = RealTransport::with_clocks(Box::new(move || *reader.lock().unwrap()));
        let advance = |boot: u64, monotonic: u64| {
            let mut now = clocks.lock().unwrap();
            now.boot += Duration::from_secs(boot);
            now.monotonic += Duration::from_secs(monotonic);
        };
        assert_eq!(transport.built(), 1);

        advance(600, 600);
        transport.agent();
        advance(619, 600);
        transport.agent();
        assert_eq!(transport.built(), 1);

        advance(3600 + 30, 30);
        assert!(transport.get("not a url", &[]).is_err());
        assert_eq!(transport.built(), 2);
        assert_client_settings(transport.agent().config());

        advance(300, 300);
        transport.agent();
        assert_eq!(transport.built(), 2);
    }

    // The body reader of the applet's transport, fed bytes made in memory
    // with no connection, reads a body of exactly 16 MiB whole, and
    // refuses one byte more as too large rather than as a network failure.
    #[test]
    fn the_real_body_reader_reads_16_mib_and_refuses_one_byte_more() {
        let limit = 16 * 1024 * 1024;
        let mut fits = ureq::Body::builder().data(vec![b' '; limit]);
        assert_eq!(read_body(&mut fits).map(|b| b.len()), Ok(limit));

        let mut over = ureq::Body::builder().data(vec![b' '; limit + 1]);
        assert_eq!(read_body(&mut over), Err(TransportError::TooLarge));
    }

    // The words of a failed point request name its URL, its path alone, a
    // proxy URL with a user name and a password, and a proxy address with
    // a password and no scheme. The detail has a marker in place of each,
    // and keeps neither the coordinates of the URL nor the password.
    #[test]
    fn the_detail_of_a_failure_hides_every_url_and_password() {
        let url = "https://forecast.example/points/39.74,-104.99";
        let words = format!(
            "GET {url} (/points/39.74,-104.99): proxy \
             http://user:pass@proxy.example:8080/ refused; retried \
             user:pass@host:3128 refused"
        );
        let detail = log_detail(&words, &[url]);
        assert_eq!(
            detail,
            "GET <url> (<url>): proxy <url> refused; retried <url> refused"
        );
        assert!(!detail.contains("39.74") && !detail.contains("pass"));
    }

    // A text of 300 characters with a line break in it gives one line of
    // exactly its first 200 characters, the break turned into a space; an
    // empty text gives the word `unknown`.
    #[test]
    fn a_long_detail_with_a_line_break_is_one_line_of_200_characters() {
        let text = format!("{}\n{}", "a".repeat(150), "b".repeat(149));
        assert_eq!(text.chars().count(), 300);
        let detail = log_detail(&text, &[]);
        assert_eq!(detail.chars().count(), 200);
        assert_eq!(detail, format!("{} {}", "a".repeat(150), "b".repeat(49)));
        assert_eq!(log_detail("", &[]), "unknown");
    }
}
