//! A plugin whose code misbehaves: Opal must stop it.

use opal_plugin::Value;

struct Misbehaving;

impl opal_plugin::Plugin for Misbehaving {
    fn run_command(command: &str, _args: Value) -> Result<(), String> {
        match command.rsplit('.').next() {
            Some("fail") => Err("That didn’t work.".into()),
            Some("spin") => {
                let mut count: u64 = 0;
                loop {
                    count = std::hint::black_box(count.wrapping_add(1));
                }
            }
            Some("grow") => {
                let mut kept = Vec::new();
                loop {
                    kept.push(std::hint::black_box(vec![1_u8; 1024 * 1024]));
                }
            }
            Some("plugins") => opal_plugin::run("plugin.list", &opal_plugin::json!({})).map(drop),
            _ => Ok(()),
        }
    }
}

opal_plugin::plugin!(Misbehaving);
