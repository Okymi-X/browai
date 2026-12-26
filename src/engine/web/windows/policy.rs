//! Where a page may go, decided by the browser before the engine goes there.

use super::loading;
use super::traffic::URIRequest;
use super::view::WebView;
use gtk::glib;
use std::cell::Cell;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PolicyDecisionType {
    NavigationAction,
    Response,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NavigationType {
    LinkClicked,
    Other,
}

/// The part of an address that says whose it is.
pub fn origin(address: &str) -> String {
    let parts: Vec<&str> = address.splitn(4, '/').take(3).collect();
    parts.join("/")
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AutoplayPolicy {
    Allow,
    AllowWithoutSound,
    Deny,
}

/// What the browser has said.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Outcome {
    #[default]
    Go,
    Stay,
    GoWith(AutoplayPolicy),
}

pub struct PolicyDecision {
    about: About,
    outcome: Cell<Outcome>,
}

enum About {
    Navigation(NavigationPolicyDecision),
    Response(ResponsePolicyDecision),
}

pub struct NavigationPolicyDecision(NavigationAction);

/// The address a page is about to be shown for.
pub struct ResponsePolicyDecision(String);

#[derive(Clone)]
pub struct NavigationAction {
    pub address: String,
    pub kind: NavigationType,
    pub button: u32,
    pub modifiers: u32,
}

/// The two kinds a decision can be of.
pub trait Kind {
    fn of(decision: &PolicyDecision) -> Option<&Self>;
}

impl Kind for NavigationPolicyDecision {
    fn of(decision: &PolicyDecision) -> Option<&Self> {
        match &decision.about {
            About::Navigation(action) => Some(action),
            About::Response(_) => None,
        }
    }
}

impl Kind for ResponsePolicyDecision {
    fn of(decision: &PolicyDecision) -> Option<&Self> {
        match &decision.about {
            About::Response(response) => Some(response),
            About::Navigation(_) => None,
        }
    }
}

impl PolicyDecision {
    pub(super) fn going(action: NavigationAction) -> Self {
        Self {
            about: About::Navigation(NavigationPolicyDecision(action)),
            outcome: Cell::default(),
        }
    }

    pub(super) fn arriving(address: &str) -> Self {
        Self {
            about: About::Response(ResponsePolicyDecision(address.to_owned())),
            outcome: Cell::default(),
        }
    }

    pub(super) fn outcome(&self) -> Outcome {
        self.outcome.get()
    }

    pub fn downcast_ref<T: Kind>(&self) -> Option<&T> {
        T::of(self)
    }

    pub fn ignore(&self) {
        self.outcome.set(Outcome::Stay);
    }

    pub fn use_with_policies(&self, policies: &WebsitePolicies) {
        self.outcome.set(Outcome::GoWith(policies.0));
    }

    /// The engine saves what it cannot show without being told to.
    pub fn download(&self) {}
}

impl NavigationPolicyDecision {
    pub fn navigation_action(&self) -> Option<NavigationAction> {
        Some(self.0.clone())
    }
}

impl NavigationAction {
    pub fn modifiers(&self) -> u32 {
        self.modifiers
    }

    pub fn mouse_button(&self) -> u32 {
        self.button
    }

    pub fn navigation_type(&self) -> NavigationType {
        self.kind
    }

    pub fn request(&self) -> Option<URIRequest> {
        Some(URIRequest::to(&self.address))
    }
}

impl ResponsePolicyDecision {
    pub fn is_main_frame_main_resource(&self) -> bool {
        true
    }

    pub fn is_mime_type_supported(&self) -> bool {
        true
    }

    pub fn request(&self) -> Option<URIRequest> {
        Some(URIRequest::to(&self.0))
    }
}

pub struct WebsitePolicies(AutoplayPolicy);

pub struct PoliciesBuilder(AutoplayPolicy);

impl WebsitePolicies {
    pub fn builder() -> PoliciesBuilder {
        PoliciesBuilder(AutoplayPolicy::AllowWithoutSound)
    }
}

impl PoliciesBuilder {
    pub fn autoplay(self, policy: AutoplayPolicy) -> Self {
        Self(policy)
    }

    pub fn build(self) -> WebsitePolicies {
        WebsitePolicies(self.0)
    }
}

impl URIRequest {
    pub(super) fn to(address: &str) -> Self {
        Self {
            method: "GET".into(),
            address: glib::GString::from(address),
        }
    }
}

/// A link was clicked with the middle button or with Ctrl. The page has not followed it.
pub fn behind(view: &WebView, address: &str) {
    const MIDDLE: u32 = 2;
    let decision = PolicyDecision::going(NavigationAction {
        address: address.to_owned(),
        kind: NavigationType::LinkClicked,
        button: MIDDLE,
        modifiers: 0,
    });
    loading::decide(view, &decision, PolicyDecisionType::NavigationAction);
}
