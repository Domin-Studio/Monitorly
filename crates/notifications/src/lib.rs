//! Notification channels: what they need, how an alert looks on each platform, and delivery.
//!
//! Everything here is stateless. Queueing, retries, escalation and deduplication belong to the
//! server, which acts on [`SendError::retryable`] and [`SendError::retry_after`].

pub mod email_templates;
mod http;
mod kinds;
mod mail;
mod platforms;
pub mod template;
mod text;

pub use http::Notifier;
pub use kinds::{ChannelKind, Field, channel_kinds, sensitive_fields, validate};
pub use mail::{Encryption, Mailer, SmtpConfig};

use std::time::Duration;

use monitorly_core::event::Event;

/// One alert, possibly combining several events.
#[derive(Debug, Clone)]
pub struct Message {
    pub event: Event,
    /// Further events combined into this alert.
    pub grouped: Vec<Event>,
    /// The problem was reported before and still persists.
    pub reminder: bool,
    pub instance_name: String,
}

/// Why an alert was not delivered. The message is safe to store and show: it never contains tokens
/// or webhook addresses.
#[derive(Debug, Clone, thiserror::Error)]
#[error("{message}")]
pub struct SendError {
    pub message: String,
    /// Trying again later may help.
    pub retryable: bool,
    /// The platform asked for this pause.
    pub retry_after: Option<Duration>,
}

impl SendError {
    pub(crate) fn permanent(message: impl Into<String>) -> Self {
        Self { message: message.into(), retryable: false, retry_after: None }
    }

    pub(crate) fn temporary(message: impl Into<String>) -> Self {
        Self { message: message.into(), retryable: true, retry_after: None }
    }
}

#[cfg(test)]
mod tests;
