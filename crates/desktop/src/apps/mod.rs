// SPDX-FileCopyrightText: 2026 Kurniawan Adi Prasetyo (dypras666)
// SPDX-License-Identifier: MIT

pub mod calc; mod about; mod editor; pub mod files; mod monitor; mod network; mod packages; mod program; pub mod remote; mod settings; pub mod terminal; pub mod update; pub mod users;
use crate::app::*;
use std::path::PathBuf;

pub fn default_size(k: AppKind) -> (i32, i32) {
    match k {
        AppKind::Files => (780, 460), AppKind::Terminal => (740, 440), AppKind::Editor => (720, 500), AppKind::Calc => (264, 372),
        AppKind::Monitor => (640, 460), AppKind::Network => (640, 440), AppKind::Settings => (680, 440), AppKind::Remote => (1024, 640), AppKind::About => (420, 330),
        AppKind::Packages => (520, 400), AppKind::Ext(i) => crate::programs::get(i).map_or((800, 540), |p| p.size),
    }
}

pub fn create(k: AppKind, path: Option<PathBuf>) -> Result<Box<dyn App>, String> {
    Ok(match k {
        AppKind::Files => Box::new(files::Files::new(path)),
        AppKind::Terminal => Box::new(terminal::Terminal::new().map_err(|e| trf("Terminal gagal dibuka: {}", e))?),
        AppKind::Editor => Box::new(editor::Editor::open(path)?),
        AppKind::Calc => Box::<calc::Calc>::default(),
        AppKind::Monitor => Box::new(monitor::Monitor::new()),
        AppKind::Network | AppKind::Remote => Box::new(network::Network::new()),
        AppKind::Settings => Box::new(settings::SettingsApp::default()),
        AppKind::About => Box::new(about::About),
        AppKind::Packages => Box::new(packages::Packages::new(path)),
        AppKind::Ext(i) => {
            let p = crate::programs::get(i).ok_or_else(crate::programs::missing)?;
            Box::new(program::Hosted::start(p, k.name(), path.as_deref()).map_err(|e| trf("Program gagal dibuka: {}", e))?)
        }
    })
}
