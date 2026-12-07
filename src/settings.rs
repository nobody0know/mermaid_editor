use std::{
    env, fs, io,
    path::{Path, PathBuf},
};

use eframe::egui::{self, Color32, RichText};

use crate::{document::write_file, locale::Language};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Settings {
    pub language: Language,
    pub style: Style,
    pub density: Density,
    pub routing: Routing,
    pub separate_layout: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Style {
    #[default]
    Light,
    Dark,
    Blueprint,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Density {
    Compact,
    #[default]
    Comfortable,
    Spacious,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Routing {
    #[default]
    Smooth,
    Orthogonal,
    Direct,
}

impl Routing {
    pub const ALL: [Self; 3] = [Self::Smooth, Self::Orthogonal, Self::Direct];

    pub fn label(self) -> &'static str {
        match self {
            Self::Smooth => "Smooth curves",
            Self::Orthogonal => "Right-angle routes",
            Self::Direct => "Straight lines",
        }
    }

    fn key(self) -> &'static str {
        match self {
            Self::Smooth => "smooth",
            Self::Orthogonal => "orthogonal",
            Self::Direct => "direct",
        }
    }
}

#[derive(Clone, Copy)]
pub struct Palette {
    pub accent: Color32,
    pub muted: Color32,
    pub border: Color32,
    pub panel: Color32,
    pub canvas: Color32,
    pub text: Color32,
    pub selection: Color32,
    pub error: Color32,
    pub node_fill: Color32,
    pub node_border: Color32,
    pub node_decision: Color32,
    pub node_terminal: Color32,
    pub edge: Color32,
    pub edge_label: Color32,
    pub grid: Color32,
    pub button: Color32,
    pub hovered: Color32,
}

impl Style {
    const ALL: [Self; 3] = [Self::Light, Self::Dark, Self::Blueprint];

    pub fn palette(self) -> Palette {
        let rgb = Color32::from_rgb;
        match self {
            Self::Light => Palette {
                accent: rgb(4, 116, 92),
                muted: rgb(82, 102, 96),
                border: rgb(222, 230, 224),
                panel: rgb(250, 251, 249),
                canvas: rgb(246, 248, 246),
                text: rgb(22, 47, 40),
                selection: rgb(208, 235, 223),
                error: rgb(158, 43, 57),
                node_fill: Color32::WHITE,
                node_border: rgb(101, 137, 124),
                node_decision: rgb(245, 237, 211),
                node_terminal: rgb(228, 240, 231),
                edge: rgb(83, 119, 107),
                edge_label: rgb(250, 251, 249),
                grid: rgb(201, 211, 205),
                button: rgb(235, 241, 237),
                hovered: rgb(223, 239, 230),
            },
            Self::Dark => Palette {
                accent: rgb(116, 222, 186),
                muted: rgb(162, 182, 174),
                border: rgb(55, 72, 67),
                panel: rgb(27, 36, 34),
                canvas: rgb(19, 28, 26),
                text: rgb(231, 242, 237),
                selection: rgb(42, 80, 69),
                error: rgb(255, 150, 156),
                node_fill: rgb(36, 51, 47),
                node_border: rgb(116, 152, 141),
                node_decision: rgb(65, 59, 42),
                node_terminal: rgb(36, 66, 58),
                edge: rgb(145, 176, 163),
                edge_label: rgb(34, 46, 42),
                grid: rgb(51, 70, 64),
                button: rgb(42, 56, 51),
                hovered: rgb(48, 70, 62),
            },
            Self::Blueprint => Palette {
                accent: rgb(29, 84, 165),
                muted: rgb(75, 98, 133),
                border: rgb(205, 220, 240),
                panel: rgb(246, 249, 255),
                canvas: rgb(235, 243, 255),
                text: rgb(28, 52, 88),
                selection: rgb(202, 222, 252),
                error: rgb(162, 49, 62),
                node_fill: rgb(249, 252, 255),
                node_border: rgb(96, 127, 179),
                node_decision: rgb(249, 238, 209),
                node_terminal: rgb(217, 232, 252),
                edge: rgb(78, 109, 159),
                edge_label: rgb(246, 250, 255),
                grid: rgb(178, 202, 235),
                button: rgb(228, 237, 251),
                hovered: rgb(217, 231, 250),
            },
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Light => "Light",
            Self::Dark => "Dark",
            Self::Blueprint => "Blueprint",
        }
    }

    fn key(self) -> &'static str {
        match self {
            Self::Light => "light",
            Self::Dark => "dark",
            Self::Blueprint => "blueprint",
        }
    }
}

impl Density {
    const ALL: [Self; 3] = [Self::Compact, Self::Comfortable, Self::Spacious];

    pub fn scale(self) -> f32 {
        match self {
            Self::Compact => 0.75,
            Self::Comfortable => 1.0,
            Self::Spacious => 1.35,
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Compact => "Compact",
            Self::Comfortable => "Comfortable",
            Self::Spacious => "Spacious",
        }
    }

    fn key(self) -> &'static str {
        match self {
            Self::Compact => "compact",
            Self::Comfortable => "comfortable",
            Self::Spacious => "spacious",
        }
    }
}

impl Settings {
    pub fn load() -> Self {
        match config_path().and_then(|path| Self::read(&path)) {
            Ok(settings) => settings,
            Err(error) if error.kind() == io::ErrorKind::NotFound => legacy_config_path()
                .and_then(|path| Self::read(&path).ok())
                .unwrap_or_default(),
            Err(_) => Self::default(),
        }
    }

    pub fn save(self) -> io::Result<()> {
        let path = config_path()?;
        self.write(&path)
            .map_err(|error| io::Error::new(error.kind(), format!("{}: {error}", path.display())))
    }

    fn read(path: &Path) -> io::Result<Self> {
        let mut settings = Self::default();
        let content = fs::read_to_string(path)?;
        for line in content.lines() {
            let Some((key, value)) = line.trim().split_once('=') else {
                continue;
            };
            let value = value.trim();
            match key.trim() {
                "language" if value == "en" => settings.language = Language::English,
                "language" if value == "zh-CN" => settings.language = Language::Chinese,
                "style" => {
                    if let Some(style) = Style::ALL.into_iter().find(|style| style.key() == value) {
                        settings.style = style;
                    }
                }
                "density" => {
                    if let Some(density) = Density::ALL
                        .into_iter()
                        .find(|density| density.key() == value)
                    {
                        settings.density = density;
                    }
                }
                "routing" => {
                    if let Some(routing) = Routing::ALL
                        .into_iter()
                        .find(|routing| routing.key() == value)
                    {
                        settings.routing = routing;
                    }
                }
                "separate_layout" if value == "true" => settings.separate_layout = true,
                "separate_layout" if value == "false" => settings.separate_layout = false,
                _ => {}
            }
        }
        Ok(settings)
    }

    fn write(self, path: &Path) -> io::Result<()> {
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            fs::create_dir_all(parent)?;
        }
        let language = match self.language {
            Language::English => "en",
            Language::Chinese => "zh-CN",
        };
        let content = format!(
            "language={language}\nstyle={}\ndensity={}\nrouting={}\nseparate_layout={}\n",
            self.style.key(),
            self.density.key(),
            self.routing.key(),
            self.separate_layout,
        );
        write_file(path, content.as_bytes())
    }

    pub fn show(&mut self, ui: &mut egui::Ui) {
        ui.label(RichText::new(self.language.text("Language")).strong());
        let name = |language| match language {
            Language::English => "English",
            Language::Chinese => "简体中文",
        };
        egui::ComboBox::from_id_salt("settings-language")
            .selected_text(name(self.language))
            .width(ui.available_width())
            .truncate()
            .show_ui(ui, |ui| {
                for language in [Language::English, Language::Chinese] {
                    ui.selectable_value(&mut self.language, language, name(language));
                }
            });

        ui.add_space(8.0);
        ui.label(RichText::new(self.language.text("Theme")).strong());
        ui.horizontal_wrapped(|ui| {
            for style in Style::ALL {
                let palette = style.palette();
                let selected = style == self.style;
                let label = RichText::new(self.language.text(style.label())).color(palette.text);
                let stroke = if selected {
                    egui::Stroke::new(2.0, palette.accent)
                } else {
                    egui::Stroke::new(1.0, palette.node_border)
                };
                if ui
                    .add(
                        egui::Button::new(label)
                            .selected(selected)
                            .fill(palette.canvas)
                            .stroke(stroke),
                    )
                    .clicked()
                {
                    self.style = style;
                }
            }
        });
        ui.add_space(8.0);
        ui.label(RichText::new(self.language.text("Flowchart routing")).strong());
        egui::ComboBox::from_id_salt("settings-routing")
            .selected_text(self.language.text(self.routing.label()))
            .width(ui.available_width())
            .show_ui(ui, |ui| {
                for routing in Routing::ALL {
                    ui.selectable_value(
                        &mut self.routing,
                        routing,
                        self.language.text(routing.label()),
                    );
                }
            });

        ui.add_space(8.0);
        ui.label(RichText::new(self.language.text("Element spacing")).strong());
        ui.horizontal_wrapped(|ui| {
            for density in Density::ALL {
                ui.selectable_value(
                    &mut self.density,
                    density,
                    self.language.text(density.label()),
                );
            }
        });
        ui.add_space(8.0);
        ui.checkbox(
            &mut self.separate_layout,
            self.language.text("Save positions in a companion file"),
        );
    }
}

fn config_path() -> io::Result<PathBuf> {
    env::current_exe().map(|path| path.with_file_name("mermaid-editor.conf"))
}

fn legacy_config_path() -> Option<PathBuf> {
    let absolute = |name| {
        env::var_os(name)
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
    };
    #[cfg(target_os = "windows")]
    let base = absolute("APPDATA")
        .or_else(|| absolute("USERPROFILE").map(|home| home.join("AppData/Roaming")));
    #[cfg(target_os = "macos")]
    let base = absolute("HOME").map(|home| home.join("Library/Application Support"));
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    let base =
        absolute("XDG_CONFIG_HOME").or_else(|| absolute("HOME").map(|home| home.join(".config")));
    base.map(|dir| dir.join("mermaid-editor/settings.conf"))
}

#[cfg(test)]
mod tests {
    use super::{Density, Language, Routing, Settings, Style};

    #[test]
    fn settings_persist_between_loads() {
        let temp = tempfile::tempdir().unwrap();
        let file = temp.path().join("mermaid-editor/settings.conf");
        assert_eq!(
            Settings::read(&file).unwrap_err().kind(),
            std::io::ErrorKind::NotFound
        );
        let settings = Settings {
            language: Language::Chinese,
            style: Style::Dark,
            density: Density::Spacious,
            routing: Routing::Orthogonal,
            separate_layout: true,
        };
        settings.write(&file).unwrap();
        assert_eq!(Settings::read(&file).unwrap(), settings);
        Settings::default().write(&file).unwrap();
        assert_eq!(Settings::read(&file).unwrap(), Settings::default());
    }

    #[test]
    fn unknown_preferences_preserve_other_settings() {
        let temp = tempfile::tempdir().unwrap();
        let file = temp.path().join("settings.conf");
        std::fs::write(
            &file,
            " language = zh-CN\r\nstyle=future\r\ndensity=compact\r\nunknown=value\r\n",
        )
        .unwrap();
        let settings = Settings::read(&file).unwrap();
        assert_eq!(settings.language, Language::Chinese);
        assert_eq!(settings.style, Style::Light);
        assert_eq!(settings.density, Density::Compact);
        assert_eq!(settings.routing, Routing::Smooth);
        assert!(!settings.separate_layout);
    }
}
