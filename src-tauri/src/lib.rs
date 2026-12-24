mod args;
mod commands;
mod deps;
mod media;
mod proc;
mod progress;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    deps::refresh_path();
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .manage(proc::Jobs::default())
        .invoke_handler(tauri::generate_handler![
            commands::check_deps,
            commands::install_deps,
            commands::update_ytdlp,
            commands::fetch_info,
            commands::default_dir,
            commands::reveal,
            commands::cancel_job,
            commands::start_download,
            commands::convert_file,
        ])
        .run(tauri::generate_context!())
        .expect("error while running Clipdeck");
}
