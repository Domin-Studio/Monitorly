//! TLS certificate checks.

use monitorly_core::check::{CheckOutcome, CheckStatus, FailureKind, TlsCheck};

use crate::{
    Run,
    net::{self, Fail, Result, Verify, connect, days, secure},
};

pub(crate) async fn check(run: &Run<'_>, c: &TlsCheck) -> Result<CheckOutcome> {
    let conn = connect(run, &c.host, c.port).await?;
    let mut details = conn.timings();
    let name = c.server_name.as_deref().map(str::trim).filter(|n| !n.is_empty()).unwrap_or(&c.host);
    let verify = if c.verify_chain { Verify::Full } else { Verify::None };
    let tls = secure(run, conn.stream, name, verify, &[]).await.map_err(|f| {
        match f.details.get("cert_days_left").cloned() {
            Some(left) => f.with("days_left", left),
            None => f,
        }
    })?;
    let session = tls.stream.get_ref().1;
    if let Some(v) = session.protocol_version() {
        details.insert("tls_version".into(), format!("{v:?}").replace("TLSv1_", "TLS 1.").into());
    }
    details.insert("tls_ms".into(), net::ms(tls.handshake).into());
    let Some(cert) = tls.certificate else {
        return Err(Fail::new(FailureKind::Tls, "The certificate could not be read").with_all(details));
    };
    details.extend(cert.details());
    let left = cert.days_left();
    details.insert("days_left".into(), left.into());
    let (status, kind, message) = if left < 0 {
        let when = net::date(cert.expires_at);
        (CheckStatus::Down, Some(FailureKind::Expiry), format!("The certificate expired on {when}"))
    } else if left < i64::from(c.critical_days) {
        (CheckStatus::Down, Some(FailureKind::Expiry), format!("The certificate expires in {}", days(left)))
    } else if left < i64::from(c.warn_days) {
        (
            CheckStatus::Degraded,
            Some(FailureKind::Expiry),
            format!("The certificate expires in {}", days(left)),
        )
    } else {
        (CheckStatus::Up, None, format!("The certificate is valid for {}", days(left)))
    };
    Ok(net::outcome(status, kind, Some(conn.dns + conn.connect + tls.handshake), message, details))
}
