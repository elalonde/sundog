//! Opening a web address in the user's browser from the popup.
//!
//! The applet ships as a Flatpak, where the desktop portal is the way out
//! of the sandbox, so the portal's OpenURI call is the one opener: no
//! other program is tried when it fails.

use std::future::Future;
use std::pin::Pin;
use std::time::Duration;

/// What an opener gives: nothing when the address was handed on, else
/// what went wrong, for the log.
pub type Opening = Pin<Box<dyn Future<Output = Result<(), String>> + Send>>;

/// A way to open an address. The applet keeps one, so that the tests hand
/// it an opener of their own and never open a real link.
pub type Opener = fn(String) -> Opening;

/// How long the portal has to answer. A portal that hangs would otherwise
/// keep the task waiting for ever, with nothing in the log.
const PORTAL_WAIT: Duration = Duration::from_secs(10);

/// What the portal's `call` gives, or an error once `wait` has passed with
/// no answer. The wait ends only the applet's task: the request stays with
/// the portal, which may still open the address later, so the error says
/// so, and the log line never reads as if the link was refused.
async fn within_wait(
    wait: Duration,
    call: impl Future<Output = Result<(), String>>,
) -> Result<(), String> {
    match tokio::time::timeout(wait, call).await {
        Ok(result) => result,
        Err(_) => Err(format!(
            "no answer from the portal within {} s; the portal may still open it",
            wait.as_secs()
        )),
    }
}

/// Asks the desktop portal to open `address` in the browser.
// The tests never reach the real portal, so in a test build nothing calls
// this.
#[cfg_attr(test, allow(dead_code))]
pub fn through_portal(address: String) -> Opening {
    Box::pin(async move {
        let call = async {
            let uri = ashpd::Uri::parse(&address).map_err(|e| e.to_string())?;
            let request = ashpd::desktop::open_uri::OpenFileRequest::default()
                .send_uri(&uri)
                .await
                .map_err(|e| e.to_string())?;
            request.response().map_err(|e| e.to_string())
        };
        within_wait(PORTAL_WAIT, call).await
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The result of `call` within the portal's wait, on a paused clock that
    /// reaches the end of the wait at once, with the time that passed.
    fn waited(call: impl Future<Output = Result<(), String>>) -> (Result<(), String>, Duration) {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .start_paused(true)
            .build()
            .unwrap();
        runtime.block_on(async {
            let start = tokio::time::Instant::now();
            let result = within_wait(PORTAL_WAIT, call).await;
            (result, start.elapsed())
        })
    }

    // A portal that never answers: after the wait of 10 s the opening ends
    // with an error that names the wait and says that the portal may still
    // open the address, since the request stays with it.
    #[test]
    fn a_portal_that_does_not_answer_ends_the_wait_and_may_still_open_the_link() {
        let (result, passed) = waited(std::future::pending());
        assert_eq!(
            result,
            Err("no answer from the portal within 10 s; the portal may still open it".to_owned())
        );
        assert_eq!(passed, PORTAL_WAIT);
    }

    // A portal that answers before the end of the wait: its own outcome,
    // success or error, comes back as it is, with no wait.
    #[test]
    fn a_portal_that_answers_in_time_gives_its_own_outcome() {
        assert_eq!(waited(async { Ok(()) }), (Ok(()), Duration::ZERO));
        let refused = waited(async { Err("refused".to_owned()) });
        assert_eq!(refused, (Err("refused".to_owned()), Duration::ZERO));
    }
}
