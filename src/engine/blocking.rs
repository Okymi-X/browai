//! Hosts that pages may not load anything from, turned into rules the engine applies
//! before a request is sent.

use crate::engine::raw::Filter;
use crate::settings::options::ADS;
use anyhow::{Context as _, Result};
use gtk::glib;
use serde_json::{Value, json};
use std::cell::RefCell;
use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};
use std::rc::Rc;

/// Well known hosts that only serve advertising or follow people across sites. They are
/// blocked on the pages of others, so that they still open when visited themselves.
const AD_HOSTS: &str = "2mdn.net 33across.com adcolony.com adform.net adnxs.com adroll.com ads-twitter.com \
adservice.google.com adsrvr.org adsterra.com agkn.com amazon-adsystem.com analytics.tiktok.com appsflyer.com \
bat.bing.com bidswitch.net bluekai.com casalemedia.com chartbeat.com chartbeat.net clarity.ms contextweb.com \
criteo.com criteo.net crwdcntrl.net demdex.net doubleclick.net everesttech.net exoclick.com fullstory.com \
google-analytics.com googleadservices.com googlesyndication.com googletagmanager.com gumgum.com hotjar.com \
id5-sync.com indexww.com liadm.com lijit.com mathtag.com media.net mgid.com mixpanel.com moatads.com mouseflow.com \
openx.net outbrain.com popads.net propellerads.com pubmatic.com pubmine.com quantserve.com revcontent.com \
rlcdn.com rubiconproject.com scorecardresearch.com serving-sys.com sharethrough.com smartadserver.com sovrn.com \
spotxchange.com springserve.com taboola.com tapad.com teads.tv turn.com yieldmo.com zedo.com";

/// Compiles lists of hosts and keeps the results.
pub struct Blocker {
    folder: PathBuf,
    is_temporary: bool,
    filters: RefCell<HashMap<Vec<String>, Rc<Filter>>>,
}

impl Blocker {
    pub fn new(profile: Option<&Path>) -> Self {
        let folder = profile.map_or_else(
            || glib::user_runtime_dir().join(format!("browai-{}", std::process::id())),
            |profile| profile.join("filters"),
        );
        Self {
            folder,
            is_temporary: profile.is_none(),
            filters: RefCell::default(),
        }
    }

    /// The rules for these hosts, when they were compiled before.
    pub fn ready(&self, hosts: &[String]) -> Option<Rc<Filter>> {
        self.filters.borrow().get(hosts).cloned()
    }

    pub async fn prepare(&self, hosts: &[String]) -> Result<Rc<Filter>> {
        if let Some(filter) = self.ready(hosts) {
            return Ok(filter);
        }
        let mut hasher = DefaultHasher::new();
        let rules = rules(hosts).to_string();
        rules.hash(&mut hasher);
        let name = format!("{:016x}", hasher.finish());
        let filter = Filter::compile(&self.folder, &name, &rules).await;
        let filter = Rc::new(filter.context("the list of blocked hosts does not work")?);
        self.filters
            .borrow_mut()
            .insert(hosts.to_vec(), filter.clone());
        Ok(filter)
    }
}

impl Drop for Blocker {
    fn drop(&mut self) {
        if self.is_temporary {
            // Without any blocking the folder was never made.
            let _ = std::fs::remove_dir_all(&self.folder);
        }
    }
}

fn rules(hosts: &[String]) -> Value {
    let rule = |host: &str, is_ad: bool| {
        let address = format!("^https?://([^/]*\\.)?{}[/:]", host.replace('.', "\\."));
        let mut trigger = json!({ "url-filter": address });
        if is_ad {
            trigger["load-type"] = json!(["third-party"]);
        }
        json!({ "trigger": trigger, "action": { "type": "block" } })
    };
    let mut rules = Vec::new();
    for host in hosts {
        if host == ADS {
            rules.extend(AD_HOSTS.split_whitespace().map(|host| rule(host, true)));
        } else {
            rules.push(rule(host, false));
        }
    }
    // Going to such a host oneself always works.
    rules.push(json!({
        "trigger": { "url-filter": ".*", "resource-type": ["document"], "load-context": ["top-frame"] },
        "action": { "type": "ignore-previous-rules" },
    }));
    Value::Array(rules)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn named_hosts_are_blocked_everywhere_and_ads_on_other_sites() {
        let rules = rules(&["cdn.a.test".into(), ADS.into()]);
        assert_eq!(
            rules[0]["trigger"],
            json!({ "url-filter": r"^https?://([^/]*\.)?cdn\.a\.test[/:]" })
        );
        assert!(rules.as_array().unwrap().len() > 60);
        assert_eq!(rules[1]["trigger"]["load-type"][0], "third-party");
        let last = rules.as_array().unwrap().last().unwrap();
        assert_eq!(last["action"]["type"], "ignore-previous-rules");
    }
}
