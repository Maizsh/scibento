mod codex_bridge;
mod latex_commands;
mod paper_commands;
mod paper_store;
mod presentation_commands;
mod settings_commands;
mod translation;

use std::sync::Arc;

use codex_bridge::{BridgeError, CodexBridge, RunTurnRequest, TurnOutcome};
use latex_commands::{
    LatexManager, apply_latex_compile_fix, cancel_latex_build, check_latex_path_available,
    compile_latex_project, copy_latex_entries, create_latex_entry, create_latex_project,
    delete_latex_entries, delete_latex_entry, export_latex_project, forward_sync_latex,
    get_latex_asset_usage, get_latex_completion_context, import_latex_asset, import_latex_project,
    list_latex_projects, move_latex_entries, open_latex_folder, open_latex_project,
    open_latex_project_folder, propose_latex_compile_fix, propose_latex_edit, read_latex_asset,
    read_latex_file, read_latex_preview, rename_latex_entry, reverse_sync_latex, run_latex_chat,
    save_latex_asset_bytes, save_latex_project_file_bytes, write_latex_file,
};
use paper_commands::{
    get_paper, get_paper_context, import_paper, list_paper_annotations, register_paper_content,
    run_paper_question, save_paper_annotation, search_paper, translate_selection,
};
use paper_store::PaperStore;
use presentation_commands::{
    PresentationManager, apply_pptx_edits, create_presentation_project,
    export_presentation_pptx_copy, import_presentation_pptx, list_presentation_projects,
    open_presentation_project, propose_pptx_edit, propose_presentation_edit,
    save_presentation_export, save_presentation_markdown,
};
use settings_commands::{
    get_diagnostics, read_config_package, save_codex_runtime_config, start_chatgpt_login,
    write_config_package,
};
use tauri::Manager;

#[tauri::command]
async fn run_codex_turn(
    bridge: tauri::State<'_, Arc<CodexBridge>>,
    request: RunTurnRequest,
) -> Result<TurnOutcome, BridgeError> {
    let bridge = bridge.inner().clone();
    bridge.run_turn(request).await
}

#[tauri::command]
async fn respond_approval(
    bridge: tauri::State<'_, Arc<CodexBridge>>,
    request_id: String,
    approved: bool,
) -> Result<(), BridgeError> {
    let bridge = bridge.inner().clone();
    bridge.respond_approval(&request_id, approved).await
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let app = tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_shell::init())
        .setup(|app| {
            let app_data_dir = app.path().app_data_dir()?;
            let paper_store = PaperStore::open(&app_data_dir)?;
            app.manage(Arc::new(paper_store));
            let latex_manager = LatexManager::new(&app_data_dir)?;
            app.manage(Arc::new(latex_manager));
            let presentation_manager = PresentationManager::new(&app_data_dir)?;
            app.manage(Arc::new(presentation_manager));
            let bridge = CodexBridge::new(app.handle().clone())?;
            app.manage(Arc::new(bridge));
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            run_codex_turn,
            respond_approval,
            import_paper,
            register_paper_content,
            get_paper,
            search_paper,
            get_paper_context,
            save_paper_annotation,
            list_paper_annotations,
            run_paper_question,
            translate_selection,
            start_chatgpt_login,
            get_diagnostics,
            save_codex_runtime_config,
            write_config_package,
            read_config_package,
            list_latex_projects,
            create_latex_project,
            open_latex_folder,
            open_latex_project_folder,
            import_latex_project,
            export_latex_project,
            open_latex_project,
            read_latex_file,
            read_latex_asset,
            get_latex_asset_usage,
            read_latex_preview,
            get_latex_completion_context,
            forward_sync_latex,
            reverse_sync_latex,
            propose_latex_edit,
            propose_latex_compile_fix,
            apply_latex_compile_fix,
            run_latex_chat,
            write_latex_file,
            create_latex_entry,
            check_latex_path_available,
            rename_latex_entry,
            delete_latex_entry,
            delete_latex_entries,
            move_latex_entries,
            copy_latex_entries,
            import_latex_asset,
            save_latex_asset_bytes,
            save_latex_project_file_bytes,
            compile_latex_project,
            cancel_latex_build,
            list_presentation_projects,
            create_presentation_project,
            import_presentation_pptx,
            open_presentation_project,
            save_presentation_markdown,
            propose_presentation_edit,
            propose_pptx_edit,
            apply_pptx_edits,
            save_presentation_export,
            export_presentation_pptx_copy
        ])
        .build(tauri::generate_context!())
        .expect("error while building SciBento");

    app.run(|app_handle, event| {
        if matches!(event, tauri::RunEvent::Exit) {
            if let Some(bridge) = app_handle.try_state::<Arc<CodexBridge>>() {
                bridge.inner().cleanup_blocking();
            }
            if let Some(latex) = app_handle.try_state::<Arc<LatexManager>>() {
                latex.inner().cleanup_blocking();
            }
        }
    });
}
