// Axum HTTP 服务：暴露与桌面端对称的 REST API，并分发编译期嵌入的前端静态资源。
#![allow(non_snake_case)]

use std::sync::Arc;

use axum::extract::{Query, State};
use axum::http::{header, StatusCode, Uri};
use axum::response::{IntoResponse, Json, Response};
use axum::routing::{get, post};
use axum::Router;

use crate::apiLayer::{
    AddLayerParams, ApiError, ApiLayer, AssemblyParams, AssemblyResult, BloodConfigPathParams,
    BrushParams, CompositeParams, CompositeResult, CopyLayerToPartParams, CopyPartParams, CoreApi,
    CreateOrientationPartParams, CreateOrientationPartResult, CreatePartFromTemplateParams,
    CreatePartParams, CreatePartResult, CreateSidePartParams, CreateSidePartResult,
    DeletePartParams, EraserParams, ExportSkinPackParams, ExportSkinPackResult, FillParams,
    GetBaseSizeParams, GetBaseSizeResult, GradientParams, ImportSkinPackParams, LayerOpacityParams,
    LayerVisibilityParams, LayersSnapshot, LoadPartParams, LoadPartResult, LoadZonesParams,
    LoadZonesResult, MergeLayersParams, MotionCaptureListParams, MotionCaptureMeta,
    MotionCompositeParams, MotionCompositeResult, MotionCaptureResult, PartIdParams, PartsParams,
    RemoveLayerParams, ReorderLayersParams, ResizeCanvasParams, ResizeCanvasResult,
    ResizePartParams, ResizePartResult, SaveAccessoryConfigParams, SaveBloodConfigParams,
    SavePartParams, SaveWingsConfigParams, SaveWorkspaceParams, SaveZonesParams,
    SetAccessoryEnabledParams, SetActiveLayerParams, SetAssemblyOverrideParams,
    SetLayerTransformParams, SkinsParams, SoftBrushParams, WingsConfig, WingsConfigPathParams,
    WorkspacePathParams, WorkspaceResult,
};
use crate::historyManager::PixelDiff;
use crate::skinLoader::Stage;
use crate::HttpConfig;

#[derive(rust_embed::Embed)]
#[folder = "../web/dist/"]
struct Frontend;

type SharedApi = Arc<CoreApi>;

pub async fn serve(config: HttpConfig, api: SharedApi) {
    let app = Router::new()
        .route("/api/skins", get(handleListSkins))
        .route("/api/parts", get(handleListParts))
        .route("/api/motionCaptures", get(handleListMotionCaptures))
        .route("/api/motionCapture", get(handleLoadMotionCapture))
        .route("/api/motionComposite", post(handleMotionComposite))
        .route("/api/loadPart", post(handleLoadPart))
        .route("/api/discardPart", post(handleDiscardPart))
        .route("/api/brush", post(handleBrush))
        .route("/api/eraser", post(handleEraser))
        .route("/api/gradient", post(handleGradient))
        .route("/api/fill", post(handleFill))
        .route("/api/softBrush", post(handleSoftBrush))
        .route("/api/undo", post(handleUndo))
        .route("/api/redo", post(handleRedo))
        .route("/api/strokeBegin", post(handleBeginStroke))
        .route("/api/strokeEnd", post(handleEndStroke))
        .route("/api/flatten", get(handleGetFlatten))
        .route("/api/assembly", get(handleAssembly))
        .route("/api/savePart", post(handleSavePart))
        .route("/api/resizePart", post(handleResizePart))
        .route("/api/resizeCanvas", post(handleResizeCanvas))
        .route("/api/baseSize", post(handleGetBaseSize))
        .route("/api/createSidePart", post(handleCreateSidePart))
        .route("/api/createOrientationPart", post(handleCreateOrientationPart))
        .route("/api/createPart", post(handleCreatePart))
        .route("/api/copyPart", post(handleCopyPart))
        .route("/api/createPartFromTemplate", post(handleCreatePartFromTemplate))
        .route("/api/deletePart", post(handleDeletePart))
        .route("/api/layer/copyToPart", post(handleCopyLayerToPart))
        .route("/api/layer/transform", post(handleSetLayerTransform))
        .route("/api/layer/transform/bake", post(handleBakeLayerTransform))
        .route("/api/layer/add", post(handleAddLayer))
        .route("/api/layer/remove", post(handleRemoveLayer))
        .route("/api/layer/visibility", post(handleSetLayerVisibility))
        .route("/api/layer/opacity", post(handleSetLayerOpacity))
        .route("/api/layer/reorder", post(handleReorderLayers))
        .route("/api/layer/active", post(handleSetActiveLayer))
        .route("/api/mergeLayers", post(handleMergeLayers))
        .route("/api/layers", get(handleGetLayers))
        .route("/api/composite", post(handleComposite))
        .route("/api/workspace", get(handleGetWorkspace).post(handleSaveWorkspace))
        .route("/api/workspace/reset", post(handleResetLayout))
        .route("/api/skinPack/export", post(handleExportSkinPack))
        .route("/api/skinPack/import", post(handleImportSkinPack))
        .route("/api/assembly/override", post(handleSetAssemblyOverride))
        .route("/api/wings", post(handleLoadWingsConfig))
        .route("/api/wings/save", post(handleSaveWingsConfig))
        .route("/api/accessories/setEnabled", post(handleSetAccessoryEnabled))
        .route("/api/accessories/save", post(handleSaveAccessoryConfig))
        .route("/api/blood/load", post(handleLoadBloodConfig))
        .route("/api/blood/save", post(handleSaveBloodConfig))
        .route("/api/zones/load", post(handleLoadZones))
        .route("/api/zones/save", post(handleSaveZones))
        .merge(crate::httpServerExt::routes())
        .with_state(api)
        .fallback(handleStatic);

    let addr = config.socketAddr();
    let listener = tokio::net::TcpListener::bind(addr)
        .await
        .unwrap_or_else(|e| {
            eprintln!("绑定 {} 失败: {}", addr, e);
            std::process::exit(1);
        });

    println!("Skin Preview Editor HTTP server listening on http://{}", addr);
    axum::serve(listener, app)
        .await
        .expect("HTTP server 异常退出");
}

async fn handleStatic(uri: Uri) -> Response {
    let path = uri.path().trim_start_matches('/');
    let key = if path.is_empty() { "index.html" } else { path };
    if let Some(file) = Frontend::get(key) {
        return ([(header::CONTENT_TYPE, mimeOf(key))], file.data.into_owned()).into_response();
    }
    match Frontend::get("index.html") {
        Some(file) => (
            [(header::CONTENT_TYPE, "text/html; charset=utf-8")],
            file.data.into_owned(),
        )
            .into_response(),
        None => (StatusCode::NOT_FOUND, "frontend bundle missing").into_response(),
    }
}

fn mimeOf(path: &str) -> &'static str {
    match path.rsplit('.').next().unwrap_or("") {
        "html" => "text/html; charset=utf-8",
        "js" | "mjs" => "application/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "json" => "application/json; charset=utf-8",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "ico" => "image/x-icon",
        "woff" => "font/woff",
        "woff2" => "font/woff2",
        "wasm" => "application/wasm",
        _ => "application/octet-stream",
    }
}

pub(crate) fn intoResponse<T: serde::Serialize>(result: Result<T, ApiError>) -> Response {
    match result {
        Ok(value) => Json(value).into_response(),
        Err(err) => (statusFor(&err.code), Json(err)).into_response(),
    }
}

fn statusFor(code: &str) -> StatusCode {
    match code {
        "not_loaded"
        | "skin_not_found"
        | "layer_not_found"
        | "capture_not_found"
        | "accessory_not_found"
        | "template_not_found"
        | "template_missing" => StatusCode::NOT_FOUND,
        "nothing_to_undo" | "nothing_to_redo" => StatusCode::CONFLICT,
        c if c.ends_with("_failed") || c == "lock_poisoned" => StatusCode::INTERNAL_SERVER_ERROR,
        _ => StatusCode::BAD_REQUEST,
    }
}

async fn handleListSkins(
    State(api): State<SharedApi>,
    Query(params): Query<SkinsParams>,
) -> Response {
    let result: Result<Vec<String>, ApiError> = api.listSkins(params);
    intoResponse(result)
}

async fn handleListParts(
    State(api): State<SharedApi>,
    Query(params): Query<PartsParams>,
) -> Response {
    let result: Result<Stage, ApiError> = api.listParts(params);
    intoResponse(result)
}

async fn handleListMotionCaptures(
    State(api): State<SharedApi>,
    Query(params): Query<MotionCaptureListParams>,
) -> Response {
    let result: Result<Vec<MotionCaptureMeta>, ApiError> = api.listMotionCaptures(params);
    intoResponse(result)
}

#[derive(serde::Deserialize)]
struct MotionCapturePathQuery {
    path: String,
}

async fn handleLoadMotionCapture(
    State(api): State<SharedApi>,
    Query(params): Query<MotionCapturePathQuery>,
) -> Response {
    let result: Result<MotionCaptureResult, ApiError> = api.loadMotionCapture(params.path);
    intoResponse(result)
}

async fn handleMotionComposite(
    State(api): State<SharedApi>,
    Json(params): Json<MotionCompositeParams>,
) -> Response {
    let result: Result<MotionCompositeResult, ApiError> = api.getMotionCompositeImage(params);
    intoResponse(result)
}

async fn handleLoadPart(
    State(api): State<SharedApi>,
    Json(params): Json<LoadPartParams>,
) -> Response {
    let result: Result<LoadPartResult, ApiError> = api.loadPartImage(params);
    intoResponse(result)
}

async fn handleDiscardPart(
    State(api): State<SharedApi>,
    Json(params): Json<PartIdParams>,
) -> Response {
    let result: Result<(), ApiError> = api.discardPart(params);
    intoResponse(result)
}

async fn handleBrush(State(api): State<SharedApi>, Json(params): Json<BrushParams>) -> Response {
    let result: Result<PixelDiff, ApiError> = api.applyBrush(params);
    intoResponse(result)
}

async fn handleEraser(State(api): State<SharedApi>, Json(params): Json<EraserParams>) -> Response {
    let result: Result<PixelDiff, ApiError> = api.applyEraser(params);
    intoResponse(result)
}

async fn handleGradient(
    State(api): State<SharedApi>,
    Json(params): Json<GradientParams>,
) -> Response {
    let result: Result<PixelDiff, ApiError> = api.applyGradient(params);
    intoResponse(result)
}

async fn handleFill(State(api): State<SharedApi>, Json(params): Json<FillParams>) -> Response {
    let result: Result<PixelDiff, ApiError> = api.applyFill(params);
    intoResponse(result)
}

async fn handleSoftBrush(
    State(api): State<SharedApi>,
    Json(params): Json<SoftBrushParams>,
) -> Response {
    let result: Result<PixelDiff, ApiError> = api.applySoftBrush(params);
    intoResponse(result)
}

async fn handleUndo(State(api): State<SharedApi>, Json(params): Json<PartIdParams>) -> Response {
    let result: Result<PixelDiff, ApiError> = api.undo(params);
    intoResponse(result)
}

async fn handleRedo(State(api): State<SharedApi>, Json(params): Json<PartIdParams>) -> Response {
    let result: Result<PixelDiff, ApiError> = api.redo(params);
    intoResponse(result)
}

async fn handleBeginStroke(
    State(api): State<SharedApi>,
    Json(params): Json<PartIdParams>,
) -> Response {
    let result: Result<(), ApiError> = api.beginStroke(params);
    intoResponse(result)
}

async fn handleEndStroke(
    State(api): State<SharedApi>,
    Json(params): Json<PartIdParams>,
) -> Response {
    let result: Result<PixelDiff, ApiError> = api.endStroke(params);
    intoResponse(result)
}

async fn handleGetFlatten(
    State(api): State<SharedApi>,
    Query(params): Query<PartIdParams>,
) -> Response {
    let result: Result<LoadPartResult, ApiError> = api.getFlatten(params);
    intoResponse(result)
}

async fn handleAssembly(
    State(api): State<SharedApi>,
    Query(params): Query<AssemblyParams>,
) -> Response {
    let result: Result<AssemblyResult, ApiError> = api.getAssemblyTable(params);
    intoResponse(result)
}

async fn handleSavePart(
    State(api): State<SharedApi>,
    Json(params): Json<SavePartParams>,
) -> Response {
    let result: Result<(), ApiError> = api.savePart(params);
    intoResponse(result)
}

async fn handleResizePart(
    State(api): State<SharedApi>,
    Json(params): Json<ResizePartParams>,
) -> Response {
    let result: Result<ResizePartResult, ApiError> = api.resizePart(params);
    intoResponse(result)
}

async fn handleResizeCanvas(
    State(api): State<SharedApi>,
    Json(params): Json<ResizeCanvasParams>,
) -> Response {
    let result: Result<ResizeCanvasResult, ApiError> = api.resizeCanvas(params);
    intoResponse(result)
}

async fn handleGetBaseSize(
    State(api): State<SharedApi>,
    Json(params): Json<GetBaseSizeParams>,
) -> Response {
    let result: Result<GetBaseSizeResult, ApiError> = api.getBaseSize(params);
    intoResponse(result)
}

async fn handleCreateSidePart(
    State(api): State<SharedApi>,
    Json(params): Json<CreateSidePartParams>,
) -> Response {
    let result: Result<CreateSidePartResult, ApiError> = api.createSidePart(params);
    intoResponse(result)
}

async fn handleCreateOrientationPart(
    State(api): State<SharedApi>,
    Json(params): Json<CreateOrientationPartParams>,
) -> Response {
    let result: Result<CreateOrientationPartResult, ApiError> = api.createOrientationPart(params);
    intoResponse(result)
}

async fn handleCreatePart(
    State(api): State<SharedApi>,
    Json(params): Json<CreatePartParams>,
) -> Response {
    let result: Result<CreatePartResult, ApiError> = api.createPart(params);
    intoResponse(result)
}

async fn handleCopyPart(
    State(api): State<SharedApi>,
    Json(params): Json<CopyPartParams>,
) -> Response {
    let result: Result<CreatePartResult, ApiError> = api.copyPart(params);
    intoResponse(result)
}

async fn handleCreatePartFromTemplate(
    State(api): State<SharedApi>,
    Json(params): Json<CreatePartFromTemplateParams>,
) -> Response {
    let result: Result<CreatePartResult, ApiError> = api.createPartFromTemplate(params);
    intoResponse(result)
}

async fn handleDeletePart(
    State(api): State<SharedApi>,
    Json(params): Json<DeletePartParams>,
) -> Response {
    let result: Result<(), ApiError> = api.deletePart(params);
    intoResponse(result)
}

async fn handleCopyLayerToPart(
    State(api): State<SharedApi>,
    Json(params): Json<CopyLayerToPartParams>,
) -> Response {
    let result: Result<LayersSnapshot, ApiError> = api.copyLayerToPart(params);
    intoResponse(result)
}

async fn handleSetLayerTransform(
    State(api): State<SharedApi>,
    Json(params): Json<SetLayerTransformParams>,
) -> Response {
    let result: Result<(), ApiError> = api.setLayerTransform(params);
    intoResponse(result)
}

async fn handleBakeLayerTransform(
    State(api): State<SharedApi>,
    Json(params): Json<RemoveLayerParams>,
) -> Response {
    let result: Result<PixelDiff, ApiError> = api.bakeLayerTransform(params);
    intoResponse(result)
}

async fn handleAddLayer(
    State(api): State<SharedApi>,
    Json(params): Json<AddLayerParams>,
) -> Response {
    let result: Result<LayersSnapshot, ApiError> = api.addLayer(params);
    intoResponse(result)
}

async fn handleRemoveLayer(
    State(api): State<SharedApi>,
    Json(params): Json<RemoveLayerParams>,
) -> Response {
    let result: Result<LayersSnapshot, ApiError> = api.removeLayer(params);
    intoResponse(result)
}

async fn handleSetLayerVisibility(
    State(api): State<SharedApi>,
    Json(params): Json<LayerVisibilityParams>,
) -> Response {
    let result: Result<LayersSnapshot, ApiError> = api.setLayerVisibility(params);
    intoResponse(result)
}

async fn handleSetLayerOpacity(
    State(api): State<SharedApi>,
    Json(params): Json<LayerOpacityParams>,
) -> Response {
    let result: Result<LayersSnapshot, ApiError> = api.setLayerOpacity(params);
    intoResponse(result)
}

async fn handleReorderLayers(
    State(api): State<SharedApi>,
    Json(params): Json<ReorderLayersParams>,
) -> Response {
    let result: Result<LayersSnapshot, ApiError> = api.reorderLayers(params);
    intoResponse(result)
}

async fn handleSetActiveLayer(
    State(api): State<SharedApi>,
    Json(params): Json<SetActiveLayerParams>,
) -> Response {
    let result: Result<LayersSnapshot, ApiError> = api.setActiveLayer(params);
    intoResponse(result)
}

async fn handleMergeLayers(
    State(api): State<SharedApi>,
    Json(params): Json<MergeLayersParams>,
) -> Response {
    let result: Result<LayersSnapshot, ApiError> = api.mergeLayers(params);
    intoResponse(result)
}

async fn handleGetLayers(
    State(api): State<SharedApi>,
    Query(params): Query<PartIdParams>,
) -> Response {
    let result: Result<LayersSnapshot, ApiError> = api.getLayers(params);
    intoResponse(result)
}

async fn handleComposite(
    State(api): State<SharedApi>,
    Json(params): Json<CompositeParams>,
) -> Response {
    let result: Result<CompositeResult, ApiError> = api.getCompositeImage(params);
    intoResponse(result)
}

async fn handleGetWorkspace(
    State(api): State<SharedApi>,
    Query(params): Query<WorkspacePathParams>,
) -> Response {
    let result: Result<WorkspaceResult, ApiError> = api.getWorkspace(params);
    intoResponse(result)
}

async fn handleSaveWorkspace(
    State(api): State<SharedApi>,
    Json(params): Json<SaveWorkspaceParams>,
) -> Response {
    let result: Result<(), ApiError> = api.saveWorkspace(params);
    intoResponse(result)
}

async fn handleResetLayout(State(api): State<SharedApi>) -> Response {
    let result: Result<WorkspaceResult, ApiError> = api.resetLayout();
    intoResponse(result)
}

async fn handleExportSkinPack(
    State(api): State<SharedApi>,
    Json(params): Json<ExportSkinPackParams>,
) -> Response {
    let result: Result<ExportSkinPackResult, ApiError> = api.exportSkinPack(params);
    intoResponse(result)
}

async fn handleImportSkinPack(
    State(api): State<SharedApi>,
    Json(params): Json<ImportSkinPackParams>,
) -> Response {
    let result: Result<crate::skinLoader::ImportResult, ApiError> = api.importSkinPack(params);
    intoResponse(result)
}

async fn handleSetAssemblyOverride(
    State(api): State<SharedApi>,
    Json(params): Json<SetAssemblyOverrideParams>,
) -> Response {
    let result: Result<(), ApiError> = api.setAssemblyOverride(params);
    intoResponse(result)
}

async fn handleLoadWingsConfig(
    State(api): State<SharedApi>,
    Json(params): Json<WingsConfigPathParams>,
) -> Response {
    let result: Result<WingsConfig, ApiError> = api.loadWingsConfig(params);
    intoResponse(result)
}

async fn handleSaveWingsConfig(
    State(api): State<SharedApi>,
    Json(params): Json<SaveWingsConfigParams>,
) -> Response {
    let result: Result<(), ApiError> = api.saveWingsConfig(params);
    intoResponse(result)
}

async fn handleSetAccessoryEnabled(
    State(api): State<SharedApi>,
    Json(params): Json<SetAccessoryEnabledParams>,
) -> Response {
    let result: Result<(), ApiError> = api.setAccessoryEnabled(params);
    intoResponse(result)
}

async fn handleSaveAccessoryConfig(
    State(api): State<SharedApi>,
    Json(params): Json<SaveAccessoryConfigParams>,
) -> Response {
    let result: Result<(), ApiError> = api.saveAccessoryConfig(params);
    intoResponse(result)
}

async fn handleLoadBloodConfig(
    State(api): State<SharedApi>,
    Json(params): Json<BloodConfigPathParams>,
) -> Response {
    intoResponse(api.loadBloodConfig(params))
}

async fn handleSaveBloodConfig(
    State(api): State<SharedApi>,
    Json(params): Json<SaveBloodConfigParams>,
) -> Response {
    intoResponse(api.saveBloodConfig(params))
}

async fn handleLoadZones(
    State(api): State<SharedApi>,
    Json(params): Json<LoadZonesParams>,
) -> Response {
    let result: Result<LoadZonesResult, ApiError> = api.loadZones(params);
    intoResponse(result)
}

async fn handleSaveZones(
    State(api): State<SharedApi>,
    Json(params): Json<SaveZonesParams>,
) -> Response {
    let result: Result<(), ApiError> = api.saveZones(params);
    intoResponse(result)
}
