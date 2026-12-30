mod agent;
mod latex_commands;
mod paper_commands;
mod paper_store;
mod research;
mod settings_commands;
mod translation;
use research::artifacts::*;
use research::*;

pub fn run_research_mcp(path: &std::path::Path, session: &str) {
    if let Err(error) = serve(path, session) {
        eprintln!("{error}");
    }
}

use std::sync::Arc;

use agent::{
    AgentRouter, BridgeError, RunTurnRequest, TurnOutcome, agent_runtimes, codex::CodexBridge,
    set_agent_runtime,
};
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
use settings_commands::{
    get_diagnostics, read_config_package, save_codex_runtime_config, start_chatgpt_login,
    write_config_package,
};
use tauri::Manager;

#[tauri::command]
async fn stop_agent_turn(
    running: tauri::State<'_, agent::RunningTurns>,
    operation_id: String,
) -> Result<(), BridgeError> {
    running.stop(&operation_id).await
}

#[tauri::command]
async fn run_agent_turn(
    running: tauri::State<'_, agent::RunningTurns>,
    operation_id: Option<String>,
    approval_policy: Option<agent::ApprovalPolicy>,
    bridge: tauri::State<'_, Arc<AgentRouter>>,
    library: tauri::State<'_, Arc<Library>>,
    mut request: RunTurnRequest,
    reuse: Option<String>,
    revise: Option<bool>,
    project: Option<String>,
    isolated: Option<bool>,
    program: Option<String>,
    page: Option<serde_json::Value>,
    app: tauri::AppHandle,
    assets: Option<Vec<String>>,
    approved: Option<Vec<String>>,
) -> Result<TurnOutcome, BridgeError> {
    let bridge = bridge.inner().clone();
    let (mode, policy) = approval_policy
        .unwrap_or(agent::ApprovalPolicy::OnRequest)
        .resolve(request.permission_mode);
    request.permission_mode = mode;
    let (_registration, control) = running.register(
        operation_id.unwrap_or_else(|| uuid::Uuid::new_v4().to_string()),
        policy,
    )?;
    request.control = Some(control);
    let lib = library.inner().clone();
    let (request, task) = tauri::async_runtime::spawn_blocking(move || {
        let project = project.unwrap_or_default();
        let prompt = request.prompt.clone();
        let copies = prepare_scoped(
            &lib,
            &mut request,
            &project,
            isolated.unwrap_or(project.is_empty()),
            &assets.unwrap_or_default(),
            &approved.unwrap_or_default(),
            program.as_deref(),
            page.as_ref(),
        )
        .map_err(|e| BridgeError::new("resource_error", e.to_string()))?;
        let task = begin(
            &lib,
            &mut request,
            &project,
            &prompt,
            copies,
            reuse,
            revise.unwrap_or(false),
        )
        .map_err(|e| BridgeError::new("snapshot_error", e.to_string()))?;
        Ok::<_, BridgeError>((request, task))
    })
    .await
    .map_err(|e| BridgeError::new("resource_error", e.to_string()))??;
    let response = bridge.run_turn(request).await;
    use tauri::Emitter;
    let _ = app.emit("research:rescan", ());
    let mut outcome = match response {
        Ok(o) => o,
        Err(e) => {
            failed(&library, &task.id, &e.message);
            return Err(e);
        }
    };
    let lib = library.inner().clone();
    let status = outcome.status.clone();
    let steps = outcome
        .completed
        .get("researchSteps")
        .cloned()
        .unwrap_or_else(|| serde_json::json!([]));
    outcome.completed["researchRun"] = serde_json::json!(task.id);
    let (count, warning) =
        tauri::async_runtime::spawn_blocking(move || match finish(&lib, &task, &status, &steps) {
            Ok(count) => (count, None),
            Err(e) => {
                failed(&lib, &task.id, &e.to_string());
                (0, Some(e.to_string()))
            }
        })
        .await
        .map_err(|e| BridgeError::new("snapshot_error", e.to_string()))?;
    outcome.completed["artifactCount"] = serde_json::json!(count);
    outcome.completed["researchWarning"] = serde_json::json!(warning);
    Ok(outcome)
}

#[tauri::command]
async fn respond_approval(
    bridge: tauri::State<'_, Arc<AgentRouter>>,
    request_id: String,
    approved: bool,
) -> Result<(), BridgeError> {
    let bridge = bridge.inner().clone();
    bridge.respond_approval(&request_id, approved).await
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let context = tauri::generate_context!();
    #[cfg(target_os = "macos")]
    let context = {
        let mut context = context;
        let main = &mut context.config_mut().app.windows[0];
        main.decorations = true;
        main.title_bar_style = tauri::TitleBarStyle::Overlay;
        main.hidden_title = true;
        main.traffic_light_position =
            Some(tauri::utils::config::LogicalPosition { x: 14.0, y: 11.0 });
        context
    };

    let app = tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_shell::init())
        .setup(|app| {
            let app_data_dir = app.path().app_data_dir()?;
            let paper_store = PaperStore::open(&app_data_dir)?;
            app.manage(Arc::new(paper_store));
            let latex_manager = LatexManager::new(&app_data_dir)?;
            app.manage(Arc::new(latex_manager));
            let codex = Arc::new(CodexBridge::new(app.handle().clone())?);
            let router = AgentRouter::new(&app_data_dir, codex.clone());
            let library = Arc::new(
                Library::open(&app_data_dir).map_err(|e| std::io::Error::other(e.to_string()))?,
            );
            app.manage(library.clone());
            library.watch(app.handle().clone());
            app.manage(agent::RunningTurns::default());
            app.manage(codex);
            app.manage(Arc::new(router));
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            artifact_history,
            archive_artifact,
            artifact_preview,
            export_artifact,
            chat_history,
            research_catalog,
            organize_project,
            save_research_project,
            update_resource,
            resource_bytes,
            index_pdf_text,
            open_resource,
            import_resource,
            import_drop,
            show_research_output,
            agent_runtimes,
            set_agent_runtime,
            run_agent_turn,
            stop_agent_turn,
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
            latex_commands::writing::writing_catalog,
            latex_commands::writing::chapter_versions,
            latex_commands::writing::save_chapter_version,
            latex_commands::writing::read_chapter_version,
            create_latex_project,
            latex_commands::manuscripts::manuscript_catalog,
            latex_commands::manuscripts::open_manuscript,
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
        ])
        .build(context)
        .expect("error while building SciBento");

    app.run(|app_handle, event| {
        if matches!(event, tauri::RunEvent::Exit) {
            if let Some(bridge) = app_handle.try_state::<Arc<AgentRouter>>() {
                bridge.inner().cleanup_blocking();
            }
            if let Some(latex) = app_handle.try_state::<Arc<LatexManager>>() {
                latex.inner().cleanup_blocking();
            }
        }
    });
}
