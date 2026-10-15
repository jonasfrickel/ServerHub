//! `tracing` setup: rolling daily log file in the app log dir (7 files kept)
//! plus stderr in debug builds. A redacting writer scrubs anything that looks
//! like a credential as a second line of defence – code must still never log
//! secrets in the first place.

use std::io::{self, Write};
use std::path::Path;
use std::sync::LazyLock;

use regex::Regex;
use tracing_appender::non_blocking::WorkerGuard;
use tracing_appender::rolling::{Builder, Rotation};
use tracing_subscriber::fmt::MakeWriter;
use tracing_subscriber::prelude::*;
use tracing_subscriber::{EnvFilter, fmt};

static SECRET_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)\b(password|passwd|passphrase|secret|token|private[_ -]?key|bw_session)(\s*[=:]\s*)(\S+)",
    )
    .unwrap()
});
static PEM_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"-----BEGIN [A-Z ]*PRIVATE KEY-----[\s\S]*?(-----END [A-Z ]*PRIVATE KEY-----|$)")
        .unwrap()
});

pub fn redact(input: &str) -> String {
    let s = PEM_RE.replace_all(input, "[REDACTED PRIVATE KEY]");
    SECRET_RE.replace_all(&s, "$1$2[REDACTED]").into_owned()
}

#[derive(Clone)]
struct Redacting<M>(M);

struct RedactingWriter<W: Write>(W);

impl<W: Write> Write for RedactingWriter<W> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let text = String::from_utf8_lossy(buf);
        self.0.write_all(redact(&text).as_bytes())?;
        Ok(buf.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        self.0.flush()
    }
}

impl<'a, M: MakeWriter<'a>> MakeWriter<'a> for Redacting<M> {
    type Writer = RedactingWriter<M::Writer>;
    fn make_writer(&'a self) -> Self::Writer {
        RedactingWriter(self.0.make_writer())
    }
}

/// Initialise logging. Returns a guard that must be kept alive for the app lifetime.
pub fn init(log_dir: &Path) -> Option<WorkerGuard> {
    let filter = EnvFilter::try_from_env("SERVERHUB_LOG")
        .unwrap_or_else(|_| EnvFilter::new("info,russh=warn,tao=warn,wry=warn"));

    let file = std::fs::create_dir_all(log_dir).ok().and_then(|_| {
        Builder::new()
            .rotation(Rotation::DAILY)
            .filename_prefix("serverhub")
            .filename_suffix("log")
            .max_log_files(7)
            .build(log_dir)
            .ok()
    });

    let (file_layer, guard) = match file {
        Some(appender) => {
            let (nb, guard) = tracing_appender::non_blocking(appender);
            (
                Some(
                    fmt::layer()
                        .with_ansi(false)
                        .with_target(true)
                        .with_writer(Redacting(nb)),
                ),
                Some(guard),
            )
        }
        None => (None, None),
    };
    let stderr_layer =
        cfg!(debug_assertions).then(|| fmt::layer().with_writer(Redacting(io::stderr)));

    let _ = tracing_subscriber::registry()
        .with(filter)
        .with(file_layer)
        .with(stderr_layer)
        .try_init();
    guard
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redacts_credentials() {
        assert_eq!(redact("password=hunter2 ok"), "password=[REDACTED] ok");
        assert_eq!(redact("Passphrase: abc"), "Passphrase: [REDACTED]");
        assert_eq!(redact("BW_SESSION=xyz"), "BW_SESSION=[REDACTED]");
        let pem =
            "x -----BEGIN OPENSSH PRIVATE KEY-----\nAAAA\n-----END OPENSSH PRIVATE KEY----- y";
        assert_eq!(redact(pem), "x [REDACTED PRIVATE KEY] y");
        assert_eq!(redact("cpu=12 temp=40"), "cpu=12 temp=40");
    }
}
