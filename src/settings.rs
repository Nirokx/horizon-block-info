//! The mod's page in Options > Mods. The config file holds the settings; the page's rows mirror
//! the ones that fit it, under the file's own key names.
use crate::runtime::{Background, Config, FLAGS, Mode, Position};
use mod_api::{Registrar, SettingSpec};

const LOOK: &str = "block_info.category.look";
const LINES: &str = "block_info.category.lines";

/// Every row, in order, with the heading it is under.
pub fn specs() -> Vec<(SettingSpec, &'static str)> {
    let d = Config::default();
    let label = |key: &str| format!("block_info.setting.{key}");
    let choice = |key: &str, options: Vec<&str>| {
        let options = options.into_iter().map(|o| format!("block_info.{key}.{o}"));
        SettingSpec::choice(key, label(key), options, 0)
    };
    let mut specs = vec![
        (SettingSpec::toggle("shown", label("shown"), d.shown), LOOK),
        (choice("mode", Mode::ALL.map(Mode::key).to_vec()), LOOK),
        (choice("position", Position::ALL.map(Position::key).to_vec()), LOOK),
        (
            SettingSpec::range("scale", label("scale"), 0.25, 4.0, 0.25, f64::from(d.scale)),
            LOOK,
        ),
        (choice("background", Background::ALL.map(Background::key).to_vec()), LOOK),
    ];
    for (key, _) in FLAGS {
        specs.push((SettingSpec::toggle(key, label(key), d.flag_value(key)), LINES));
    }
    specs
}

pub fn register(r: &mut dyn Registrar) {
    for (spec, category) in specs() {
        let key = spec.key.clone();
        // Refused only for a spec the test below would catch.
        if r.register_setting(spec).is_ok() {
            let _ = r.categorize_setting(&key, category);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::runtime::setting_keys;
    use mod_api::SettingKind;

    #[test]
    fn rows_are_valid_and_default_as_the_config_does() {
        let d = Config::default();
        let specs = specs();
        assert!(specs.iter().map(|(s, _)| s.key.as_str()).eq(setting_keys()));
        for (spec, _) in specs {
            assert_eq!(spec.check(), Ok(()), "{}", spec.key);
            let default = spec.store(spec.default_value());
            assert_eq!(default, d.setting(&spec.key), "{}", spec.key);
        }
    }

    #[test]
    fn every_row_and_key_has_its_english_text() {
        let lang = include_str!("../assets/block_info/lang/en_us.json");
        let mut keys = vec![
            LOOK.to_owned(),
            LINES.to_owned(),
            "block_info.key.toggle".to_owned(),
            "block_info.key.menu".to_owned(),
        ];
        for (spec, _) in specs() {
            if let SettingKind::Choice { options, .. } = spec.kind {
                keys.extend(options);
            }
            keys.push(spec.label);
        }
        for key in keys {
            assert!(lang.contains(&format!("\"{key}\": \"")), "{key}");
        }
    }
}
