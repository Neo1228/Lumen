//! Hermetic fake Telegram, Slack, Discord and Lark servers speaking the services' documented wire
//! formats over real loopback TCP (HTTP and RFC 6455 websockets). Used by this crate's tests and,
//! through the `test-support` feature, by the app's end-to-end tests. Nothing here touches the
//! network beyond `127.0.0.1`.

mod discord;
mod http;
mod lark;
mod slack;
mod telegram;
mod ws;

pub use discord::FakeDiscord;
pub use http::{FakeHttp, HttpRequest, HttpResponse};
pub use lark::{FakeLark, LarkSent};
pub use slack::FakeSlack;
pub use telegram::FakeTelegram;
pub use ws::FakeWs;

use std::time::{Duration, Instant};

/// Poll `cond` every 10 ms for up to `limit`; true when it became true.
pub fn eventually(limit: Duration, mut cond: impl FnMut() -> bool) -> bool {
    let end = Instant::now() + limit;
    while Instant::now() < end {
        if cond() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    cond()
}
