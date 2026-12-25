//! Certificates the engine does not trust. It names one only once per site and later just says
//! that loading was cancelled, so what to ask about is kept here.

use super::Browser;
use crate::page::Page;
use crate::page::prompt::Prompt;
use gtk::gio::{TlsCertificate, TlsCertificateFlags};
use std::cell::RefCell;
use std::collections::HashMap;
use crate::engine::web::WebContextExt;

/// By host and port.
#[derive(Default)]
pub struct Doubts(RefCell<HashMap<String, (TlsCertificate, TlsCertificateFlags)>>);

fn site(address: &str) -> &str {
    address.split('/').nth(2).unwrap_or_default()
}

impl Browser {
    pub(crate) fn doubt(
        &self,
        address: &str,
        certificate: &TlsCertificate,
        flaws: TlsCertificateFlags,
    ) -> Prompt {
        let known = (certificate.clone(), flaws);
        let mut doubts = self.doubts.0.borrow_mut();
        doubts.insert(site(address).to_owned(), known);
        Prompt::certificate(address, certificate, flaws)
    }

    /// The question to ask again when loading was cancelled for a certificate named before.
    pub(crate) fn doubted(&self, address: &str) -> Option<Prompt> {
        let doubts = self.doubts.0.borrow();
        let (certificate, flaws) = doubts.get(site(address))?;
        Some(Prompt::certificate(address, certificate, *flaws))
    }

    /// Opens the address in spite of its certificate, and only of this one.
    pub(super) fn trust(
        &self,
        page: &Page,
        address: &str,
        host: &str,
        certificate: &TlsCertificate,
    ) {
        self.doubts.0.borrow_mut().remove(site(address));
        self.context
            .allow_tls_certificate_for_host(certificate, host);
        page.visit(address);
    }
}
