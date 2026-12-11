//! Service notes: an example Opal plugin with code.
//!
//! - **Count items** reads the open service and says how many items it has.
//! - **Check the feed** fetches the address in its settings, from a host
//!   its manifest lists.
//! - It counts the slides shown live (the `live_slide_changed` event) and
//!   keeps the count between runs.

use opal_plugin::{Level, Value, json};

struct ServiceNotes;

const COUNT: &str = "org.opalpresenter.service-notes.count";
const FEED: &str = "org.opalpresenter.service-notes.check-feed";

impl opal_plugin::Plugin for ServiceNotes {
    fn init() -> Result<(), String> {
        opal_plugin::log(Level::Info, "started");
        Ok(())
    }

    fn run_command(command: &str, _args: Value) -> Result<(), String> {
        match command {
            COUNT => {
                let state = opal_plugin::run("service.state", &json!({}))?;
                let items = state["service"]["entries"].as_array().map_or(0, Vec::len);
                let shown = opal_plugin::state("slides-shown")
                    .and_then(|count| count.as_u64())
                    .unwrap_or(0);
                opal_plugin::set_state("last-count", Some(&json!(items)));
                opal_plugin::notify(&format!(
                    "{items} items in the service; {shown} slides shown so far."
                ));
                Ok(())
            }
            FEED => {
                let settings = opal_plugin::settings();
                let url = settings["feed"].as_str().unwrap_or_default();
                let response = opal_plugin::fetch("GET", url, &[], &[])?;
                opal_plugin::notify(&format!("The feed answered {}.", response.status));
                Ok(())
            }
            other => Err(format!("Service notes has no command {other}.")),
        }
    }

    fn on_event(name: &str, _event: Value) {
        if name == "live_slide_changed" {
            let shown = opal_plugin::state("slides-shown")
                .and_then(|count| count.as_u64())
                .unwrap_or(0);
            opal_plugin::set_state("slides-shown", Some(&json!(shown + 1)));
        }
    }
}

opal_plugin::plugin!(ServiceNotes);
