//! Remote access (Settings › Remote access…): the MCP tokens assistants and
//! remotes connect with (`mcp.access`), making one (`mcp.create_token`,
//! shown once as text and a QR code; the secret comes from the core
//! handle, never the API), revoking one
//! (`mcp.revoke_token`), and letting other computers on the network
//! connect (`mcp.set_network`).

use opal_api::{
    CreateMcpToken, Event, GetMcpAccess, McpAccess, RevokeMcpToken, Scope, SetMcpNetwork,
};
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};

use super::{Operator, spawn, strings};
use crate::{AccessModel, AccessToken};

/// The scopes a new token can have, in the order the list shows them.
const SCOPES: [Scope; 3] = [Scope::Read, Scope::Control, Scope::Edit];

impl Operator {
    pub(super) fn set_access_texts(&self) {
        let t = |id: &str| SharedString::from(self.text.text(id));
        let model = self.window.global::<AccessModel<'_>>();
        model.set_heading(t("access-heading"));
        model.set_intro(t("access-intro"));
        model.set_network_text(t("access-network"));
        model.set_enabled_text(t("access-remote-control"));
        model.set_enabled_detail(t("access-remote-control-detail"));
        model.set_caution(t("access-caution"));
        model.set_copy_text(t("access-copy"));
        model.set_tokens_heading(t("access-tokens"));
        model.set_revoke_text(t("access-revoke"));
        model.set_new_token_text(t("access-new-token"));
        model.set_empty_text(t("access-empty"));
        model.set_new_heading(t("access-new"));
        model.set_name_label(t("access-name"));
        model.set_access_label(t("access-column-access"));
        model.set_create_text(t("access-create"));
        model.set_cancel_text(t("access-cancel"));
        model.set_new_intro(t("access-new-intro"));
        model.set_ok_text(t("service-properties-ok"));
        model.set_address_label(t("access-address"));
        model.set_token_label(t("access-token"));
        model.set_scopes(strings(
            SCOPES
                .iter()
                .map(|scope| {
                    self.text
                        .text(&format!("access-scope-{}", scope_name(*scope)))
                })
                .collect(),
        ));
    }

    pub(super) fn connect_access(&self) {
        let weak = self.this.clone();
        let with = move |f: &dyn Fn(&Operator)| {
            if let Some(operator) = weak.upgrade() {
                f(&operator);
            }
        };
        let model = self.window.global::<AccessModel<'_>>();
        {
            let with = with.clone();
            model.on_done(move || {
                opal_crash::guard(|| {
                    with(&|o| {
                        let model = o.window.global::<AccessModel<'_>>();
                        model.set_stage(0);
                        // The secret goes from the screen and from memory here.
                        model.set_new_token(SharedString::new());
                        model.set_qr(slint::Image::default());
                    });
                });
            });
        }
        {
            let with = with.clone();
            model.on_start_new(move || {
                opal_crash::guard(|| {
                    with(&|o| {
                        let model = o.window.global::<AccessModel<'_>>();
                        model.set_new_label(SharedString::new());
                        model.set_new_scope(1);
                        model.set_stage(1);
                    });
                });
            });
        }
        {
            let with = with.clone();
            model.on_copy(move |text| {
                opal_crash::guard(|| {
                    with(&|o| {
                        let copied = arboard::Clipboard::new()
                            .and_then(|mut clipboard| clipboard.set_text(text.to_string()))
                            .is_ok();
                        if copied {
                            o.show_message(&o.text.text("access-copied"), false);
                        }
                    });
                });
            });
        }
        {
            let with = with.clone();
            model.on_set_network(move |on| {
                opal_crash::guard(|| {
                    with(&|o| o.access_change(SetMcpNetwork { enabled: on }.into()));
                });
            });
        }
        {
            let with = with.clone();
            model.on_set_enabled(move |on| {
                opal_crash::guard(|| {
                    with(&|o| {
                        o.dispatch(opal_api::SetRemoteControl { enabled: on }.into());
                    });
                });
            });
        }
        {
            let with = with.clone();
            model.on_revoke(move |row| opal_crash::guard(|| with(&|o| o.ask_revoke_access(row))));
        }
        {
            let with = with.clone();
            model.on_create(move || opal_crash::guard(|| with(&Operator::create_access)));
        }
    }

    /// Opens Settings › Integrations › Remote access.
    pub(super) fn open_access(&self) {
        let model = self.window.global::<AccessModel<'_>>();
        model.set_stage(0);
        model.set_new_label(SharedString::new());
        model.set_new_scope(1);
        self.open_settings();
        self.window
            .global::<crate::SettingsModel<'_>>()
            .set_page(super::integrations::REMOTE_PAGE);
    }

    /// Fills the Remote access page.
    pub(super) fn load_access(&self) {
        let operator = self.rc();
        spawn(async move {
            match operator.core.ask(GetMcpAccess {}).await {
                Ok(access) => operator.show_access(&access),
                Err(error) => operator.show_error(&error),
            }
        });
    }

    fn show_access(&self, access: &McpAccess) {
        let text = &self.text;
        let model = self.window.global::<AccessModel<'_>>();
        model.set_network(access.network);
        let address = access
            .addresses
            .first()
            .filter(|_| access.network)
            .cloned()
            .unwrap_or_default();
        model.set_address(address.as_str().into());
        model.set_network_detail(
            if !access.network {
                String::new()
            } else if address.is_empty() {
                text.text("access-network-no-address")
            } else {
                text.text_with("access-network-on", &[("address", &address)])
            }
            .into(),
        );
        self.access_tokens.borrow_mut().clone_from(&access.tokens);
        let tokens: Vec<AccessToken> = access
            .tokens
            .iter()
            .map(|token| {
                let scope = text.text(&format!("access-scope-{}", scope_name(token.scope)));
                let detail = if token.this_computer_only {
                    text.text_with("access-this-computer", &[("scope", &scope)])
                } else {
                    scope
                };
                AccessToken {
                    name: token.label.as_str().into(),
                    detail: detail.into(),
                    this_computer: token.this_computer_only,
                }
            })
            .collect();
        model.set_tokens(ModelRc::new(VecModel::from(tokens)));
    }

    /// Runs an access command, then shows the access again.
    fn access_change(&self, command: opal_api::Command) {
        let operator = self.rc();
        spawn(async move {
            if let Err(error) = operator.core.dispatch(command).await {
                operator.show_error(&error);
            }
            operator.load_access();
        });
    }

    /// Revoke…: asks first, as whatever uses the token stops working.
    pub(super) fn ask_revoke_access(&self, row: i32) {
        let token = usize::try_from(row)
            .ok()
            .and_then(|row| self.access_tokens.borrow().get(row).cloned());
        let Some(token) = token else { return };
        let text = &self.text;
        self.ask_question(
            super::app::Question::RevokeToken(token.id),
            &text.text_with("access-revoke-heading", &[("name", &token.label)]),
            &text.text("access-revoke-body"),
            &text.text("access-revoke-confirm"),
            &text.text("access-cancel"),
        );
    }

    /// Revoke… was confirmed.
    pub(super) fn revoke_access_now(&self, id: String) {
        self.access_change(RevokeMcpToken { token: id }.into());
    }

    /// Makes the token the form describes (for the dev screenshot hook).
    pub(super) fn create_access_now(&self) {
        self.create_access();
    }

    fn create_access(&self) {
        let model = self.window.global::<AccessModel<'_>>();
        let label = model.get_new_label().trim().to_owned();
        if label.is_empty() {
            return;
        }
        let scope = usize::try_from(model.get_new_scope())
            .ok()
            .and_then(|i| SCOPES.get(i).copied())
            .unwrap_or(Scope::Control);
        let scope_text = self
            .text
            .text(&format!("access-scope-{}", scope_name(scope)));
        let operator = self.rc();
        spawn(async move {
            let made = operator
                .core
                .dispatch(CreateMcpToken {
                    label: label.clone(),
                    scope,
                })
                .await;
            let id = match made {
                Ok(receipt) => receipt.events.into_iter().find_map(|event| match event {
                    Event::McpTokenCreated { id, .. } => Some(id),
                    _ => None,
                }),
                Err(error) => {
                    operator.show_error(&error);
                    return;
                }
            };
            operator.load_access();
            let Some(id) = id else { return };
            match operator.core.mcp_pairing(&id).await {
                Ok(pairing) => {
                    let model = operator.window.global::<AccessModel<'_>>();
                    model.set_new_label(SharedString::new());
                    model.set_made_name(label.as_str().into());
                    model.set_made_scope(scope_text.as_str().into());
                    model.set_new_url(pairing.url.clone().into());
                    model.set_new_token(pairing.token.clone().into());
                    let payload = serde_json::json!({
                        "url": pairing.url,
                        "token": pairing.token,
                    })
                    .to_string();
                    model.set_qr(qr_image(&payload).unwrap_or_default());
                    model.set_stage(2);
                }
                Err(error) => operator.show_error(&error),
            }
        });
    }
}

const fn scope_name(scope: Scope) -> &'static str {
    match scope {
        Scope::Read => "read",
        Scope::Control => "control",
        Scope::Edit => "edit",
    }
}

/// `payload` as a QR code: one pixel per module, with a four-module quiet
/// zone, dark on white. Scaled up without smoothing where it is shown.
fn qr_image(payload: &str) -> Option<slint::Image> {
    let code = qrcode::QrCode::new(payload.as_bytes()).ok()?;
    let modules = code.width();
    let colours = code.to_colors();
    let quiet = 4;
    let size = modules + 2 * quiet;
    let pixels_across = u32::try_from(size).ok()?;
    let mut pixels =
        slint::SharedPixelBuffer::<slint::Rgba8Pixel>::new(pixels_across, pixels_across);
    let white = slint::Rgba8Pixel::new(255, 255, 255, 255);
    let black = slint::Rgba8Pixel::new(0, 0, 0, 255);
    for (i, pixel) in pixels.make_mut_slice().iter_mut().enumerate() {
        let (x, y) = (i % size, i / size);
        let dark = x >= quiet
            && y >= quiet
            && x < quiet + modules
            && y < quiet + modules
            && colours[(y - quiet) * modules + (x - quiet)] == qrcode::Color::Dark;
        *pixel = if dark { black } else { white };
    }
    Some(slint::Image::from_rgba8(pixels))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn makes_qr_codes_with_a_quiet_zone() {
        let image = qr_image(r#"{"url":"http://192.168.1.20:7311/mcp","token":"abc"}"#).unwrap();
        let size = image.size();
        assert_eq!(size.width, size.height);
        assert!(size.width >= 21 + 8);
    }
}
