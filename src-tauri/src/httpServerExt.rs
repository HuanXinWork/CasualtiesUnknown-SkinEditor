// Axum 扩展路由：与 `tauriCommandsExt` 100% 对称暴露 23 个医疗面板/立绘/台词/一键生成 REST 接口。
#![allow(non_snake_case)]

use std::sync::Arc;

use axum::extract::State;
use axum::response::{Json, Response};
use axum::routing::post;
use axum::Router;

use crate::apiLayer::CoreApi;
use crate::httpServer::intoResponse;
use crate::tauriCommandsExt::{
    execGenerateMenuPortraits, execGenerateWoundViewAssets, execLoadMenuPortraitConfig,
    execLoadMenuSlotPreview, execLoadWoundComposite, execLoadWoundViewConfig, execProbeMenuSlots,
    execQueryDialogueSummary, execResetWoundViewToExp, execSaveDialogueEntry,
    execSaveDialogueHeader, execSaveMenuPortraitConfig, execSaveWoundViewConfig,
    execSuggestWoundPanelColors, execWoundCompositeBeginStroke, execWoundCompositeDiscard,
    execWoundCompositeEndStroke, execWoundCompositeExpandPart, execWoundCompositeGenerateOutline,
    execWoundCompositePaint, execWoundCompositeRedo, execWoundCompositeSave,
    execWoundCompositeUndo, GenerateMenuPortraitsParams, GenerateWoundViewAssetsParams,
    LoadMenuSlotPreviewParams, QueryDialogueSummaryParams, SaveDialogueEntryParams,
    SaveDialogueHeaderParams, SaveMenuPortraitConfigParams, SaveWoundViewConfigParams,
    SkinTargetParams, WoundCompositeExpandPartParams, WoundCompositeGenerateOutlineParams,
    WoundCompositePaintParams, WoundCompositeTargetParams,
};

type SharedApi = Arc<CoreApi>;

pub fn routes() -> Router<SharedApi> {
    Router::new()
        .route("/api/woundView/config/load", post(handleLoadWoundViewConfig))
        .route("/api/woundView/config/save", post(handleSaveWoundViewConfig))
        .route("/api/woundView/composite/load", post(handleLoadWoundComposite))
        .route(
            "/api/woundView/composite/beginStroke",
            post(handleWoundCompositeBeginStroke),
        )
        .route("/api/woundView/composite/paint", post(handleWoundCompositePaint))
        .route(
            "/api/woundView/composite/endStroke",
            post(handleWoundCompositeEndStroke),
        )
        .route(
            "/api/woundView/composite/expandPart",
            post(handleWoundCompositeExpandPart),
        )
        .route(
            "/api/woundView/composite/generateOutline",
            post(handleWoundCompositeGenerateOutline),
        )
        .route("/api/woundView/composite/undo", post(handleWoundCompositeUndo))
        .route("/api/woundView/composite/redo", post(handleWoundCompositeRedo))
        .route("/api/woundView/composite/save", post(handleWoundCompositeSave))
        .route("/api/woundView/composite/discard", post(handleWoundCompositeDiscard))
        .route(
            "/api/menuPortrait/config/load",
            post(handleLoadMenuPortraitConfig),
        )
        .route(
            "/api/menuPortrait/config/save",
            post(handleSaveMenuPortraitConfig),
        )
        .route("/api/menuPortrait/slots", post(handleProbeMenuSlots))
        .route("/api/menuPortrait/slotPreview", post(handleLoadMenuSlotPreview))
        .route("/api/dialogue/summary", post(handleQueryDialogueSummary))
        .route("/api/dialogue/header/save", post(handleSaveDialogueHeader))
        .route("/api/dialogue/entry/save", post(handleSaveDialogueEntry))
        .route("/api/autoGen/woundColors", post(handleSuggestWoundPanelColors))
        .route("/api/autoGen/woundView", post(handleGenerateWoundViewAssets))
        .route("/api/autoGen/woundViewReset", post(handleResetWoundViewToExp))
        .route("/api/autoGen/menuPortraits", post(handleGenerateMenuPortraits))
}

async fn handleLoadWoundViewConfig(Json(params): Json<SkinTargetParams>) -> Response {
    intoResponse(execLoadWoundViewConfig(params))
}

async fn handleSaveWoundViewConfig(Json(params): Json<SaveWoundViewConfigParams>) -> Response {
    intoResponse(execSaveWoundViewConfig(params))
}

async fn handleLoadWoundComposite(
    State(api): State<SharedApi>,
    Json(params): Json<WoundCompositeTargetParams>,
) -> Response {
    intoResponse(execLoadWoundComposite(&api, params))
}

async fn handleWoundCompositeBeginStroke(
    State(api): State<SharedApi>,
    Json(params): Json<WoundCompositeTargetParams>,
) -> Response {
    intoResponse(execWoundCompositeBeginStroke(&api, params))
}

async fn handleWoundCompositePaint(
    State(api): State<SharedApi>,
    Json(params): Json<WoundCompositePaintParams>,
) -> Response {
    intoResponse(execWoundCompositePaint(&api, params))
}

async fn handleWoundCompositeEndStroke(
    State(api): State<SharedApi>,
    Json(params): Json<WoundCompositeTargetParams>,
) -> Response {
    intoResponse(execWoundCompositeEndStroke(&api, params))
}

async fn handleWoundCompositeExpandPart(
    State(api): State<SharedApi>,
    Json(params): Json<WoundCompositeExpandPartParams>,
) -> Response {
    intoResponse(execWoundCompositeExpandPart(&api, params))
}

async fn handleWoundCompositeGenerateOutline(
    State(api): State<SharedApi>,
    Json(params): Json<WoundCompositeGenerateOutlineParams>,
) -> Response {
    intoResponse(execWoundCompositeGenerateOutline(&api, params))
}

async fn handleWoundCompositeUndo(
    State(api): State<SharedApi>,
    Json(params): Json<WoundCompositeTargetParams>,
) -> Response {
    intoResponse(execWoundCompositeUndo(&api, params))
}

async fn handleWoundCompositeRedo(
    State(api): State<SharedApi>,
    Json(params): Json<WoundCompositeTargetParams>,
) -> Response {
    intoResponse(execWoundCompositeRedo(&api, params))
}

async fn handleWoundCompositeSave(
    State(api): State<SharedApi>,
    Json(params): Json<WoundCompositeTargetParams>,
) -> Response {
    intoResponse(execWoundCompositeSave(&api, params))
}

async fn handleWoundCompositeDiscard(
    State(api): State<SharedApi>,
    Json(params): Json<WoundCompositeTargetParams>,
) -> Response {
    intoResponse(execWoundCompositeDiscard(&api, params))
}

async fn handleLoadMenuPortraitConfig(Json(params): Json<SkinTargetParams>) -> Response {
    intoResponse(execLoadMenuPortraitConfig(params))
}

async fn handleSaveMenuPortraitConfig(Json(params): Json<SaveMenuPortraitConfigParams>) -> Response {
    intoResponse(execSaveMenuPortraitConfig(params))
}

async fn handleProbeMenuSlots(
    State(api): State<SharedApi>,
    Json(params): Json<WoundCompositeTargetParams>,
) -> Response {
    intoResponse(execProbeMenuSlots(&api, params))
}

async fn handleLoadMenuSlotPreview(
    State(api): State<SharedApi>,
    Json(params): Json<LoadMenuSlotPreviewParams>,
) -> Response {
    intoResponse(execLoadMenuSlotPreview(&api, params))
}

async fn handleQueryDialogueSummary(Json(params): Json<QueryDialogueSummaryParams>) -> Response {
    intoResponse(execQueryDialogueSummary(params))
}

async fn handleSaveDialogueHeader(Json(params): Json<SaveDialogueHeaderParams>) -> Response {
    intoResponse(execSaveDialogueHeader(params))
}

async fn handleSaveDialogueEntry(Json(params): Json<SaveDialogueEntryParams>) -> Response {
    intoResponse(execSaveDialogueEntry(params))
}

async fn handleSuggestWoundPanelColors(Json(params): Json<WoundCompositeTargetParams>) -> Response {
    intoResponse(execSuggestWoundPanelColors(params))
}

async fn handleGenerateWoundViewAssets(
    State(api): State<SharedApi>,
    Json(params): Json<GenerateWoundViewAssetsParams>,
) -> Response {
    intoResponse(execGenerateWoundViewAssets(&api, params))
}

async fn handleResetWoundViewToExp(
    State(api): State<SharedApi>,
    Json(params): Json<WoundCompositeTargetParams>,
) -> Response {
    intoResponse(execResetWoundViewToExp(&api, params))
}

async fn handleGenerateMenuPortraits(
    State(api): State<SharedApi>,
    Json(params): Json<GenerateMenuPortraitsParams>,
) -> Response {
    intoResponse(execGenerateMenuPortraits(&api, params))
}
