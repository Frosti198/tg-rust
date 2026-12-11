mod config;
mod demo;
mod icons;
mod session;
mod tg;
mod theme;
mod ui;

use std::env;
use std::thread;

use eframe::egui;
use tokio::runtime;
use tokio::sync::mpsc;

use crate::config::Config;
use crate::demo::run_demo_worker;
use crate::tg::run_tg_worker;
use crate::ui::TgGuiApp;

fn main() {
    let args: Vec<String> = env::args().collect();
    if args.iter().any(|a| a == "-h" || a == "--help") {
        println!(
            "tg-gui {} — Material You (M3 Expressive) Telegram client in pure Rust\n\n\
             USAGE:\n  \
               tg-gui          Launch Telegram client\n  \
               tg-gui --demo   Launch full interactive offline demo (no login required)\n  \
               tg-gui --help   Show this help",
            env!("CARGO_PKG_VERSION")
        );
        return;
    }

    let is_demo = args.iter().any(|a| a == "--demo");
    let cfg = if is_demo {
        None
    } else {
        match Config::load() {
            Ok(c) => Some(c),
            Err(e) => {
                eprintln!("tg-gui: {e}\nTip: run `tg-gui --demo` to preview the UI without logging in.");
                std::process::exit(1);
            }
        }
    };

    let title = if is_demo {
        "Telegram (Material You · Demo)"
    } else {
        "Telegram (Material You)"
    };

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(title)
            .with_app_id("tg-gui")
            .with_inner_size([1140.0, 760.0])
            .with_min_inner_size([680.0, 440.0]),
        ..Default::default()
    };

    let res = eframe::run_native(
        title,
        options,
        Box::new(move |cc| {
            let (cmd_tx, cmd_rx) = mpsc::unbounded_channel();
            let (evt_tx, evt_rx) = mpsc::unbounded_channel();
            let ctx = cc.egui_ctx.clone();

            thread::Builder::new()
                .name(if is_demo { "tg-demo" } else { "tg-mtproto" }.to_string())
                .spawn(move || {
                    let rt = runtime::Builder::new_current_thread()
                        .enable_all()
                        .build()
                        .expect("failed to build tokio runtime");
                    if let Some(cfg) = cfg {
                        rt.block_on(run_tg_worker(cfg, ctx, cmd_rx, evt_tx));
                    } else {
                        rt.block_on(run_demo_worker(ctx, cmd_rx, evt_tx));
                    }
                })
                .expect("failed to spawn tg worker thread");

            Ok(Box::new(TgGuiApp::new(cc, cmd_tx, evt_rx, is_demo)))
        }),
    );

    if let Err(e) = res {
        eprintln!("tg-gui error: {e}");
        std::process::exit(1);
    }
}
