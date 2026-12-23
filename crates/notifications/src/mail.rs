//! SMTP delivery. The mail server is chosen by whoever runs the instance, so it may be on a private
//! network and is not subject to the outbound policy for user-supplied targets.

use std::time::Duration;

use lettre::{
    Address, AsyncSmtpTransport, AsyncTransport, Tokio1Executor,
    message::{
        Mailbox, MultiPart,
        header::{HeaderName, HeaderValue},
    },
    transport::smtp::{
        authentication::Credentials,
        client::{Tls, TlsParameters},
    },
};
use monitorly_core::{Error, Result, new_id};
use monitorly_security::Redactor;
use serde::{Deserialize, Serialize};

use crate::{
    SendError,
    text::{one_line, truncate},
};

const TIMEOUT: Duration = Duration::from_secs(30);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Encryption {
    /// TLS from the first byte, usually port 465.
    Tls,
    /// Upgrade before anything is sent, usually port 587. Never falls back to plain text.
    #[default]
    Starttls,
    /// No encryption. Only for a server on the same machine or a trusted network.
    None,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct SmtpConfig {
    pub host: String,
    pub port: u16,
    #[serde(default)]
    pub encryption: Encryption,
    /// Empty when the server needs no sign-in.
    #[serde(default)]
    pub username: String,
    #[serde(default)]
    pub password: String,
    /// `alerts@example.com` or `Monitorly <alerts@example.com>`.
    pub from: String,
}

impl std::fmt::Debug for SmtpConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "SmtpConfig({:?} {}:{} as {:?})", self.encryption, self.host, self.port, self.username)
    }
}

pub struct Mailer {
    transport: AsyncSmtpTransport<Tokio1Executor>,
    from: Mailbox,
    redactor: Redactor,
    timeout: Duration,
}

/// Separates problems with one recipient or message from those that affect every message.
pub(crate) enum Failure {
    Refused(SendError),
    Unreachable(SendError),
}

impl From<Failure> for SendError {
    fn from(f: Failure) -> Self {
        match f {
            Failure::Refused(e) | Failure::Unreachable(e) => e,
        }
    }
}

impl Mailer {
    pub fn new(c: &SmtpConfig) -> Result<Self> {
        Self::with_timeout(c, TIMEOUT)
    }

    pub(crate) fn with_timeout(c: &SmtpConfig, timeout: Duration) -> Result<Self> {
        let host = c.host.trim();
        if host.is_empty() || host.contains(|c: char| c.is_whitespace() || c.is_control() || c == '/') {
            return Err(Error::field(
                "host",
                "Enter the name of the mail server, for example smtp.example.com",
            ));
        }
        if c.port == 0 {
            return Err(Error::field("port", "Enter a port between 1 and 65535"));
        }
        let from: Mailbox = c.from.trim().parse().map_err(|_| {
            Error::field(
                "from",
                "Enter an address such as alerts@example.com or Monitorly <alerts@example.com>",
            )
        })?;
        monitorly_security::install_crypto_provider();
        let tls = || {
            TlsParameters::new(host.to_owned())
                .map_err(|e| Error::field("host", format!("TLS cannot be used with this server name: {e}")))
        };
        let tls = match c.encryption {
            Encryption::Tls => Tls::Wrapper(tls()?),
            Encryption::Starttls => Tls::Required(tls()?),
            Encryption::None => Tls::None,
        };
        let mut builder = AsyncSmtpTransport::<Tokio1Executor>::builder_dangerous(host)
            .port(c.port)
            .timeout(Some(timeout))
            .tls(tls);
        if !c.username.is_empty() {
            builder = builder.credentials(Credentials::new(c.username.clone(), c.password.clone()));
        }
        let mut redactor = Redactor::default();
        redactor.add(&c.password);
        Ok(Self { transport: builder.build(), from, redactor, timeout })
    }

    /// Sends one message with a plain-text and an HTML version. `headers` adds headers such as
    /// `List-Unsubscribe`; line breaks in them are removed.
    pub async fn send(
        &self,
        to: &str,
        subject: &str,
        text: &str,
        html: &str,
        headers: &[(&str, &str)],
    ) -> Result<(), SendError> {
        self.deliver(to, subject, text, html, headers).await.map_err(SendError::from)
    }

    pub(crate) async fn deliver(
        &self,
        to: &str,
        subject: &str,
        text: &str,
        html: &str,
        headers: &[(&str, &str)],
    ) -> Result<(), Failure> {
        let refused = |m: String| Failure::Refused(SendError::permanent(m));
        let to: Address = to.trim().parse().map_err(|_| refused("This is not an email address".into()))?;
        let id = format!("<{}@{}>", new_id("msg"), self.from.email.domain());
        let mut builder = lettre::Message::builder()
            .from(self.from.clone())
            .to(Mailbox::new(None, to))
            .subject(truncate(&one_line(subject), 250))
            .message_id(Some(id))
            // Keeps out-of-office replies away (RFC 3834).
            .raw_header(HeaderValue::new(
                HeaderName::new_from_ascii_str("Auto-Submitted"),
                "auto-generated".into(),
            ));
        for (name, value) in headers {
            let name = HeaderName::new_from_ascii((*name).to_owned()).map_err(|_| {
                refused(format!("{} is not a valid header name", truncate(&one_line(name), 60)))
            })?;
            builder = builder.raw_header(HeaderValue::new(name, one_line(value)));
        }
        let message = builder
            .multipart(MultiPart::alternative_plain_html(text.to_owned(), html.to_owned()))
            .map_err(|e| refused(format!("The message could not be built: {e}")))?;
        // The transport applies its own timeout to connecting only, not to a server that falls silent.
        match tokio::time::timeout(self.timeout, self.transport.send(message)).await {
            Ok(result) => result.map(|_| ()).map_err(|e| self.explain(&e)),
            Err(_) => {
                Err(Failure::Unreachable(SendError::temporary("The mail server did not answer in time")))
            }
        }
    }

    fn explain(&self, e: &lettre::transport::smtp::Error) -> Failure {
        use std::error::Error as _;
        // The server's own words are in the source; lettre's text only names the category.
        let mut detail = e.to_string();
        if let Some(cause) = e.source() {
            let cause = cause.to_string();
            if !detail.contains(&cause) {
                detail = cause;
            }
        }
        let detail = truncate(&one_line(&self.redactor.text(&detail)), 300);
        match e.status() {
            Some(code) if e.is_permanent() => {
                // 530 to 538 concern signing in, not this message.
                let sign_in = (530..=538).contains(&u16::from(code));
                let what = if sign_in {
                    "The mail server refused the sign-in"
                } else {
                    "The mail server refused the message"
                };
                Failure::Refused(SendError::permanent(format!("{what}: {detail}")))
            }
            Some(_) => Failure::Refused(SendError::temporary(format!(
                "The mail server asks to try again later: {detail}"
            ))),
            None if e.is_timeout() => {
                Failure::Unreachable(SendError::temporary("The mail server did not answer in time"))
            }
            None if e.is_tls() => Failure::Unreachable(SendError::temporary(format!(
                "A secure connection to the mail server failed: {detail}"
            ))),
            None => Failure::Unreachable(SendError::temporary(format!(
                "The mail server could not be used: {detail}"
            ))),
        }
    }
}
