//! 方案持久化：按领域拆表，SeaORM + SQLite。

use std::collections::HashSet;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use sea_orm::{
    ActiveModelTrait, ConnectOptions, ConnectionTrait, Database as SeaDatabase, DatabaseConnection,
    DbErr, EntityTrait, PaginatorTrait, QueryFilter, QueryOrder, Set, SqlErr, TransactionTrait,
};
use thiserror::Error;

use crate::entity::{
    global_map_template, map_template, plan as plan_entity, plan_settings, route,
    runtime_checkpoint, stage, step,
};
use crate::plan::{
    InputEvent, MAX_PLANS, MapTemplate, Plan, PlanError, PlanId, PlanLibrary, Point,
    RecognitionItemConfig, RecognitionItemId, RotationStrategy, Route, RouteId, RoutePlan,
    RouteRotationMode, Stage, StageId, StageKind, Step, StepId, TemplateId, TimeOfDay, TimeWindow,
    WindowBinding, validate_plan_name,
};
use crate::runtime::{CheckpointKey, RuntimeCheckpoint};

/// 方案存储错误。
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum StoreError {
    /// 数据库读写失败。
    #[error("数据库错误：{0}")]
    Database(String),
    /// 方案 JSON 处理失败。
    #[error("方案 JSON 处理失败：{0}")]
    Json(String),
    /// 方案本身未通过校验。
    #[error(transparent)]
    Plan(#[from] PlanError),
    /// 方案数量已达上限。
    #[error("方案数量已达上限 {0} 个")]
    PlanLimit(usize),
    /// 方案名称重复。
    #[error("方案名称「{0}」已存在")]
    DuplicatePlanName(String),
    /// 方案 ID 已存在。
    #[error("方案已存在：{0}")]
    PlanAlreadyExists(String),
    /// 方案不存在。
    #[error("方案不存在：{0}")]
    MissingPlan(String),
    /// 方案设置行缺失。
    #[error("方案设置缺失：{0}")]
    MissingSettings(String),
    /// 路线不存在。
    #[error("路线不存在：{0}")]
    MissingRoute(String),
    /// 环节不存在。
    #[error("环节不存在：{0}")]
    MissingStage(String),
    /// 步骤不存在。
    #[error("步骤不存在：{0}")]
    MissingStep(String),
    /// 模板仍被环节引用。
    #[error("地图模板仍被环节引用，不能删除：{0}")]
    TemplateInUse(String),
    /// 存储中的字段无法还原。
    #[error("方案数据无效：{0}")]
    InvalidData(String),
}

impl From<DbErr> for StoreError {
    fn from(error: DbErr) -> Self {
        Self::Database(error.to_string())
    }
}

/// 方案库的 SQLite 存储。
#[derive(Clone)]
pub struct Database {
    db: DatabaseConnection,
}

async fn ensure_schema(db: &DatabaseConnection) -> Result<(), DbErr> {
    let _ = db
        .execute_unprepared(
            "ALTER TABLE global_map_templates ADD COLUMN inherit_default boolean NOT NULL DEFAULT 1",
        )
        .await;
    let _ = db
        .execute_unprepared("ALTER TABLE map_templates ADD COLUMN inherit_default boolean NOT NULL DEFAULT 1")
        .await;
    let _ = db
        .execute_unprepared("ALTER TABLE routes ADD COLUMN template_id text")
        .await;
    // 旧库升级：普通 ALTER 不会给既有行补充非空列，需要先以默认值建列。
    let _ = db
        .execute_unprepared(
            "ALTER TABLE steps ADD COLUMN is_ui_operation boolean NOT NULL DEFAULT 0",
        )
        .await;
    let _ = db
        .execute_unprepared("ALTER TABLE steps ADD COLUMN screen_x bigint")
        .await;
    let _ = db
        .execute_unprepared("ALTER TABLE steps ADD COLUMN screen_y bigint")
        .await;
    db.get_schema_builder()
        .register(plan_entity::Entity)
        .register(plan_settings::Entity)
        .register(global_map_template::Entity)
        .register(map_template::Entity)
        .register(route::Entity)
        .register(stage::Entity)
        .register(step::Entity)
        .register(runtime_checkpoint::Entity)
        .sync(db)
        .await?;
    remove_retired_schema(db).await?;
    migrate_legacy_templates(db).await?;
    flatten_legacy_template_inheritance(db).await?;
    Ok(())
}

/// 旧版本以默认模板隐式继承识别项；升级时固化到每个模板，之后全部平级。
async fn flatten_legacy_template_inheritance(db: &DatabaseConnection) -> Result<(), DbErr> {
    let transaction = db.begin().await?;
    let globals = global_map_template::Entity::find().all(&transaction).await?;
    let global_default = globals.iter().find(|row| row.is_default);
    let global_default_items = global_default
        .map(|row| serde_json::from_str::<Vec<RecognitionItemConfig>>(&row.recognition_items_json))
        .transpose()
        .map_err(|error| DbErr::Custom(error.to_string()))?
        .unwrap_or_default();
    for row in globals {
        if !row.is_default && !row.inherit_default {
            continue;
        }
        let mut items = serde_json::from_str::<Vec<RecognitionItemConfig>>(&row.recognition_items_json)
            .map_err(|error| DbErr::Custom(error.to_string()))?;
        let disabled = serde_json::from_str::<Vec<RecognitionItemId>>(&row.disabled_items_json)
            .map_err(|error| DbErr::Custom(error.to_string()))?;
        if row.inherit_default && !row.is_default {
            for inherited in &global_default_items {
                if !disabled.contains(&inherited.item)
                    && !items.iter().any(|item| item.item == inherited.item)
                {
                    items.push(inherited.clone());
                }
            }
        }
        let rename_seed = row.is_default && row.name == "默认模板";
        let mut active: global_map_template::ActiveModel = row.into();
        if rename_seed {
            active.name = Set("地图模板 01".to_owned());
        }
        active.is_default = Set(false);
        active.inherit_default = Set(false);
        active.recognition_items_json = Set(serde_json::to_string(&items)
            .map_err(|error| DbErr::Custom(error.to_string()))?);
        active.update(&transaction).await?;
    }

    let plan_templates = map_template::Entity::find().all(&transaction).await?;
    for row in &plan_templates {
        if !row.is_default && !row.inherit_default {
            continue;
        }
        let default = plan_templates.iter().find(|candidate|
            candidate.plan_id == row.plan_id && candidate.is_default);
        let default_items = default
            .map(|candidate| serde_json::from_str::<Vec<RecognitionItemConfig>>(&candidate.recognition_items_json))
            .transpose()
            .map_err(|error| DbErr::Custom(error.to_string()))?
            .unwrap_or_default();
        let mut items = serde_json::from_str::<Vec<RecognitionItemConfig>>(&row.recognition_items_json)
            .map_err(|error| DbErr::Custom(error.to_string()))?;
        let disabled = serde_json::from_str::<Vec<RecognitionItemId>>(&row.disabled_items_json)
            .map_err(|error| DbErr::Custom(error.to_string()))?;
        if row.inherit_default && !row.is_default {
            for inherited in default_items {
                if !disabled.contains(&inherited.item)
                    && !items.iter().any(|item| item.item == inherited.item)
                {
                    items.push(inherited);
                }
            }
        }
        let mut active: map_template::ActiveModel = row.clone().into();
        active.is_default = Set(false);
        active.inherit_default = Set(false);
        active.recognition_items_json = Set(serde_json::to_string(&items)
            .map_err(|error| DbErr::Custom(error.to_string()))?);
        active.update(&transaction).await?;
    }
    let routes = route::Entity::find()
        .filter(route::COLUMN.template_id.is_null())
        .all(&transaction)
        .await?;
    for row in routes {
        let selected = plan_templates.iter().find(|candidate|
            candidate.plan_id == row.plan_id && candidate.is_default)
            .or_else(|| plan_templates.iter().find(|candidate| candidate.plan_id == row.plan_id));
        if let Some(template) = selected {
            let mut active: route::ActiveModel = row.into();
            active.template_id = Set(Some(template.template_id.clone()));
            active.update(&transaction).await?;
        }
    }
    transaction.commit().await?;
    Ok(())
}

/// 旧库中的方案私有模板各自生成公共 ID，并同步环节引用。
async fn migrate_legacy_templates(db: &DatabaseConnection) -> Result<(), DbErr> {
    if global_map_template::Entity::find().one(db).await?.is_some() {
        return Ok(());
    }
    let transaction = db.begin().await?;
    let rows = map_template::Entity::find().all(&transaction).await?;
    for row in rows {
        let new_id = format!("legacy-template-{}", row.id);
        let plan_name = plan_entity::Entity::find_by_id(row.plan_id.clone())
            .one(&transaction)
            .await?
            .map(|plan| plan.name)
            .unwrap_or(row.plan_id.clone());
        let display_name = format!("{} · {}", plan_name, row.name);
        let first_default = global_map_template::Entity::find()
            .filter(global_map_template::COLUMN.is_default.eq(true))
            .one(&transaction)
            .await?
            .is_none();
        global_map_template::ActiveModel {
            template_id: Set(new_id.clone()),
            name: Set(display_name.clone()),
            is_default: Set(row.is_default && first_default),
            inherit_default: Set(row.inherit_default),
            position: Set(row.id),
            recognition_items_json: Set(row.recognition_items_json.clone()),
            disabled_items_json: Set(row.disabled_items_json.clone()),
            ..Default::default()
        }
        .insert(&transaction)
        .await?;
        let routes = route::Entity::find()
            .filter(route::COLUMN.plan_id.eq(&row.plan_id))
            .all(&transaction)
            .await?;
        for route_row in routes {
            let stages = stage::Entity::find()
                .filter(stage::COLUMN.route_ref.eq(route_row.id))
                .filter(stage::COLUMN.template_id.eq(row.template_id.clone()))
                .all(&transaction)
                .await?;
            for stage_row in stages {
                let mut active: stage::ActiveModel = stage_row.into();
                active.template_id = Set(Some(new_id.clone()));
                active.update(&transaction).await?;
            }
        }
        let mut active: map_template::ActiveModel = row.into();
        active.template_id = Set(new_id);
        active.name = Set(display_name);
        active.update(&transaction).await?;
    }
    transaction.commit().await?;
    Ok(())
}

/// 清理已移除的购买/设置数据模型：补货表与 `plan_settings` 中的旧列。
///
/// SeaORM 的 schema sync 只增不减，升级后的旧库需要显式删除；
/// 新库不存在这些对象时忽略对应错误。
async fn remove_retired_schema(db: &DatabaseConnection) -> Result<(), DbErr> {
    db.execute_unprepared("DROP TABLE IF EXISTS purchase_items")
        .await?;
    for column in [
        "purchase_auto",
        "purchase_refresh_interval_seconds",
        "restock_threshold",
        "return_stone",
        "random_teleport_stone",
        "red_name_cleaner",
        "no_monster_seconds",
        "stay_limit_minutes",
        "auto_return_on_stage_failure",
        "red_detect_and_clean",
        "red_wait_after_use_seconds",
        "run_minutes",
        "rest_minutes",
        "npc_approach_min",
        "npc_approach_max",
        "return_wait_min",
        "return_wait_max",
        "transfer_wait_min",
        "transfer_wait_max",
        "log_detailed_on_error",
        "log_resume_after_reconnect",
        "log_notify_on_restock_failure",
        "log_retention_days",
    ] {
        let _ = db
            .execute_unprepared(&format!("ALTER TABLE plan_settings DROP COLUMN {column}"))
            .await;
    }
    Ok(())
}

fn connect_options(url: impl Into<String>) -> ConnectOptions {
    let mut options = ConnectOptions::new(url);
    options.max_connections(1);
    options
}

fn file_connect_options(path: &Path) -> ConnectOptions {
    let mut options = connect_options("sqlite://shotspace.sqlite3?mode=rwc");
    let path = path.to_path_buf();
    options.map_sqlx_sqlite_opts(move |sqlite| {
        sqlite.filename(&path).create_if_missing(true)
    });
    options
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |duration| duration.as_millis() as i64)
}

fn json_error(error: serde_json::Error) -> StoreError {
    StoreError::Json(error.to_string())
}

fn to_json<T: serde::Serialize>(value: &T) -> Result<String, StoreError> {
    serde_json::to_string(value).map_err(json_error)
}

fn from_json<T: serde::de::DeserializeOwned>(value: &str) -> Result<T, StoreError> {
    serde_json::from_str(value).map_err(json_error)
}

fn to_u32(value: i64, field: &'static str) -> Result<u32, StoreError> {
    u32::try_from(value).map_err(|_| StoreError::InvalidData(format!("{field} 超出范围")))
}

fn to_u8(value: i64, field: &'static str) -> Result<u8, StoreError> {
    u8::try_from(value).map_err(|_| StoreError::InvalidData(format!("{field} 超出范围")))
}

fn to_u64(value: i64, field: &'static str) -> Result<u64, StoreError> {
    u64::try_from(value).map_err(|_| StoreError::InvalidData(format!("{field} 超出范围")))
}

fn delay_to_i64(value: u64) -> Result<i64, StoreError> {
    i64::try_from(value).map_err(|_| StoreError::InvalidData("步骤延迟超出范围".into()))
}

fn rotation_mode_to_str(mode: RouteRotationMode) -> &'static str {
    match mode {
        RouteRotationMode::Sequential => "sequential",
        RouteRotationMode::Random => "random",
        RouteRotationMode::Ai => "ai",
    }
}

fn rotation_mode_from_str(value: &str) -> Result<RouteRotationMode, StoreError> {
    match value {
        "sequential" => Ok(RouteRotationMode::Sequential),
        "random" => Ok(RouteRotationMode::Random),
        "ai" => Ok(RouteRotationMode::Ai),
        _ => Err(StoreError::InvalidData(format!("未知轮转模式：{value}"))),
    }
}

fn stage_kind_to_str(kind: StageKind) -> &'static str {
    match kind {
        StageKind::Transfer => "transfer",
        StageKind::Grind => "grind",
        StageKind::Purchase => "purchase",
        StageKind::Loot => "loot",
        StageKind::Return => "return",
        StageKind::Other => "other",
    }
}

fn stage_kind_from_str(value: &str) -> Result<StageKind, StoreError> {
    match value {
        "transfer" => Ok(StageKind::Transfer),
        "grind" => Ok(StageKind::Grind),
        "purchase" => Ok(StageKind::Purchase),
        "loot" => Ok(StageKind::Loot),
        "return" => Ok(StageKind::Return),
        "other" => Ok(StageKind::Other),
        _ => Err(StoreError::InvalidData(format!("未知环节类型：{value}"))),
    }
}

fn time_window_minutes(window: Option<&TimeWindow>) -> (Option<i64>, Option<i64>) {
    match window {
        Some(window) => (
            Some(i64::from(window.start.hour) * 60 + i64::from(window.start.minute)),
            Some(i64::from(window.end.hour) * 60 + i64::from(window.end.minute)),
        ),
        None => (None, None),
    }
}

fn minute_to_time(value: i64) -> Result<TimeOfDay, StoreError> {
    if !(0..24 * 60).contains(&value) {
        return Err(StoreError::InvalidData(format!("时段分钟数越界：{value}")));
    }
    Ok(TimeOfDay {
        hour: (value / 60) as u8,
        minute: (value % 60) as u8,
    })
}

fn time_window_from_row(
    start: Option<i64>,
    end: Option<i64>,
) -> Result<Option<TimeWindow>, StoreError> {
    match (start, end) {
        (None, None) => Ok(None),
        (Some(start), Some(end)) => Ok(Some(TimeWindow {
            start: minute_to_time(start)?,
            end: minute_to_time(end)?,
        })),
        _ => Err(StoreError::InvalidData("路线时段不完整".into())),
    }
}

fn is_unique_violation(error: &DbErr) -> bool {
    error
        .sql_err()
        .is_some_and(|sql| matches!(sql, SqlErr::UniqueConstraintViolation(_)))
}

fn map_write_error(plan: &Plan, error: DbErr) -> StoreError {
    if is_unique_violation(&error) {
        StoreError::DuplicatePlanName(plan.name.clone())
    } else {
        StoreError::Database(error.to_string())
    }
}

async fn ensure_plan<C: ConnectionTrait>(db: &C, plan_id: &str) -> Result<(), StoreError> {
    plan_entity::Entity::find_by_id(plan_id.to_owned())
        .one(db)
        .await?
        .ok_or_else(|| StoreError::MissingPlan(plan_id.to_owned()))?;
    Ok(())
}

async fn touch_plan<C: ConnectionTrait>(db: &C, plan_id: &str) -> Result<(), StoreError> {
    let row = plan_entity::Entity::find_by_id(plan_id.to_owned())
        .one(db)
        .await?
        .ok_or_else(|| StoreError::MissingPlan(plan_id.to_owned()))?;
    let mut active: plan_entity::ActiveModel = row.into();
    active.updated_at = Set(now_ms());
    active.update(db).await?;
    Ok(())
}

async fn stage_ref_for<C: ConnectionTrait>(
    db: &C,
    plan_id: &str,
    route_id: &str,
    stage_id: &str,
) -> Result<i64, StoreError> {
    let route_row = route::Entity::find()
        .filter(route::COLUMN.plan_id.eq(plan_id))
        .filter(route::COLUMN.route_id.eq(route_id))
        .one(db)
        .await?
        .ok_or_else(|| StoreError::MissingRoute(route_id.to_owned()))?;
    stage::Entity::find()
        .filter(stage::COLUMN.route_ref.eq(route_row.id))
        .filter(stage::COLUMN.stage_id.eq(stage_id))
        .one(db)
        .await?
        .map(|row| row.id)
        .ok_or_else(|| StoreError::MissingStage(stage_id.to_owned()))
}

async fn settings_row<C: ConnectionTrait>(
    db: &C,
    plan_id: &str,
) -> Result<plan_settings::Model, StoreError> {
    plan_settings::Entity::find_by_id(plan_id.to_owned())
        .one(db)
        .await?
        .ok_or_else(|| StoreError::MissingSettings(plan_id.to_owned()))
}

async fn template_ids<C: ConnectionTrait>(
    db: &C,
    plan_id: &str,
) -> Result<HashSet<TemplateId>, StoreError> {
    let rows = map_template::Entity::find()
        .filter(map_template::COLUMN.plan_id.eq(plan_id))
        .all(db)
        .await?;
    Ok(rows
        .into_iter()
        .map(|row| TemplateId::from(row.template_id))
        .collect())
}

/// 路线环节选择公共模板时，自动把引用加入当前方案。
async fn ensure_template_selected<C: ConnectionTrait>(
    db: &C,
    plan_id: &str,
    template_id: &TemplateId,
) -> Result<(), StoreError> {
    let selected = map_template::Entity::find()
        .filter(map_template::COLUMN.plan_id.eq(plan_id))
        .filter(map_template::COLUMN.template_id.eq(&template_id.0))
        .one(db).await?;
    if selected.is_some() {
        return Ok(());
    }
    let global = global_map_template::Entity::find_by_id(template_id.0.clone())
        .one(db).await?
        .ok_or_else(|| PlanError::TemplateNotFound(template_id.0.clone()))?;
    let last = map_template::Entity::find()
        .filter(map_template::COLUMN.plan_id.eq(plan_id))
        .order_by_desc(map_template::COLUMN.position)
        .one(db).await?;
    let position = last.as_ref().map_or(0, |row| row.position + 1);
    map_template::ActiveModel {
        plan_id: Set(plan_id.to_owned()),
        template_id: Set(global.template_id),
        name: Set(global.name),
        is_default: Set(last.is_none()),
        inherit_default: Set(global.inherit_default),
        position: Set(position),
        recognition_items_json: Set(global.recognition_items_json),
        disabled_items_json: Set(global.disabled_items_json),
        ..Default::default()
    }.insert(db).await?;
    Ok(())
}

fn settings_active_model(plan: &Plan) -> Result<plan_settings::ActiveModel, StoreError> {
    Ok(plan_settings::ActiveModel {
        plan_id: Set(plan.id.0.clone()),
        scan_interval_seconds: Set(i64::from(plan.window_binding.scan_interval_seconds)),
        game_root: Set(plan.window_binding.game_root.clone()),
        match_rules_json: Set(to_json(&plan.window_binding.match_rules)?),
        excluded_fingerprints_json: Set(to_json(
            &plan.window_binding.excluded_window_fingerprints,
        )?),
        rotation_mode: Set(rotation_mode_to_str(plan.route_plan.rotation.mode).into()),
        loop_forever: Set(plan.route_plan.rotation.loop_forever),
        route_retries: Set(i64::from(plan.route_plan.rotation.retries)),
        allow_slot_override: Set(plan.route_plan.rotation.allow_slot_override),
        ..Default::default()
    })
}

async fn insert_steps<C: ConnectionTrait>(
    db: &C,
    stage_ref: i64,
    steps: &[Step],
) -> Result<(), StoreError> {
    for (position, step) in steps.iter().enumerate() {
        let (coordinate_x, coordinate_y) = match &step.coordinate {
            Some(point) => (Some(i64::from(point.x)), Some(i64::from(point.y))),
            None => (None, None),
        };
        let (screen_x, screen_y) = match &step.screen_point {
            Some(point) => (Some(i64::from(point.x)), Some(i64::from(point.y))),
            None => (None, None),
        };
        let input_json = step.input.as_ref().map(to_json).transpose()?;
        let delay_ms = step.delay_ms.map(delay_to_i64).transpose()?;
        step::ActiveModel {
            stage_ref: Set(stage_ref),
            step_id: Set(step.id.0.clone()),
            name: Set(step.name.clone()),
            is_ui_operation: Set(step.is_ui_operation),
            position: Set(position as i64),
            coordinate_x: Set(coordinate_x),
            coordinate_y: Set(coordinate_y),
            screen_x: Set(screen_x),
            screen_y: Set(screen_y),
            delay_ms: Set(delay_ms),
            input_json: Set(input_json),
            ..Default::default()
        }
        .insert(db)
        .await?;
    }
    Ok(())
}

async fn insert_stages<C: ConnectionTrait>(
    db: &C,
    route_ref: i64,
    stages: &[Stage],
) -> Result<(), StoreError> {
    for (position, stage) in stages.iter().enumerate() {
        let row = stage::ActiveModel {
            route_ref: Set(route_ref),
            stage_id: Set(stage.id.0.clone()),
            name: Set(stage.name.clone()),
            kind: Set(stage_kind_to_str(stage.kind).into()),
            map_name: Set(stage.map_name.clone()),
            template_id: Set(stage.template_id.as_ref().map(|id| id.0.clone())),
            position: Set(position as i64),
            ..Default::default()
        }
        .insert(db)
        .await?;
        insert_steps(db, row.id, &stage.steps).await?;
    }
    Ok(())
}

async fn delete_plan_children<C: ConnectionTrait>(db: &C, plan_id: &str) -> Result<(), StoreError> {
    let routes = route::Entity::find()
        .filter(route::COLUMN.plan_id.eq(plan_id))
        .all(db)
        .await?;
    for route_row in routes {
        let stages = stage::Entity::find()
            .filter(stage::COLUMN.route_ref.eq(route_row.id))
            .all(db)
            .await?;
        for stage_row in stages {
            step::Entity::delete_many()
                .filter(step::COLUMN.stage_ref.eq(stage_row.id))
                .exec(db)
                .await?;
        }
        stage::Entity::delete_many()
            .filter(stage::COLUMN.route_ref.eq(route_row.id))
            .exec(db)
            .await?;
    }
    route::Entity::delete_many()
        .filter(route::COLUMN.plan_id.eq(plan_id))
        .exec(db)
        .await?;
    map_template::Entity::delete_many()
        .filter(map_template::COLUMN.plan_id.eq(plan_id))
        .exec(db)
        .await?;
    Ok(())
}

fn stage_from_row(row: stage::Model, steps: Vec<step::Model>) -> Result<Stage, StoreError> {
    Ok(Stage {
        id: StageId::from(row.stage_id),
        name: row.name,
        kind: stage_kind_from_str(&row.kind)?,
        map_name: row.map_name,
        template_id: row.template_id.map(TemplateId::from),
        steps: steps
            .into_iter()
            .map(step_from_row)
            .collect::<Result<_, _>>()?,
    })
}

fn step_from_row(row: step::Model) -> Result<Step, StoreError> {
    let coordinate = match (row.coordinate_x, row.coordinate_y) {
        (Some(x), Some(y)) => Some(Point {
            x: to_u32(x, "步骤坐标 X")?,
            y: to_u32(y, "步骤坐标 Y")?,
        }),
        (None, None) => None,
        _ => return Err(StoreError::InvalidData("步骤坐标不完整".into())),
    };
    let screen_point = match (row.screen_x, row.screen_y) {
        (Some(x), Some(y)) => Some(Point {
            x: to_u32(x, "步骤屏幕 X")?,
            y: to_u32(y, "步骤屏幕 Y")?,
        }),
        (None, None) => None,
        _ => return Err(StoreError::InvalidData("步骤屏幕坐标不完整".into())),
    };
    let input = row
        .input_json
        .map(|json| from_json::<Vec<InputEvent>>(&json))
        .transpose()?;
    let delay_ms = row
        .delay_ms
        .map(|value| to_u64(value, "步骤延迟"))
        .transpose()?
        .filter(|milliseconds| *milliseconds > 0);
    Ok(Step {
        id: StepId::from(row.step_id),
        name: row.name,
        is_ui_operation: row.is_ui_operation,
        coordinate,
        screen_point,
        delay_ms,
        input,
    })
}

impl Database {
    /// 打开（或创建）指定路径的方案库。
    pub async fn open(path: &Path) -> Result<Self, StoreError> {
        let db = SeaDatabase::connect(file_connect_options(path)).await?;
        Self::from_connection(db).await
    }

    /// 测试用的内存方案库。
    #[cfg(test)]
    pub async fn open_in_memory() -> Result<Self, StoreError> {
        let db = SeaDatabase::connect(connect_options("sqlite::memory:")).await?;
        Self::from_connection(db).await
    }

    async fn from_connection(db: DatabaseConnection) -> Result<Self, StoreError> {
        ensure_schema(&db).await?;
        Ok(Self { db })
    }

    /// 返回所有方案可复用的公共地图模板。
    pub async fn load_global_templates(&self) -> Result<Vec<MapTemplate>, StoreError> {
        let rows = global_map_template::Entity::find()
            .order_by_asc(global_map_template::COLUMN.position)
            .all(&self.db)
            .await?;
        rows.into_iter()
            .map(|row| {
                Ok(MapTemplate {
                    id: TemplateId::from(row.template_id),
                    name: row.name,
                    is_default: row.is_default,
                    inherit_default: row.inherit_default,
                    recognition_items: from_json(&row.recognition_items_json)?,
                    disabled_items: from_json(&row.disabled_items_json)?,
                })
            })
            .collect()
    }

    /// 修改公共模板后，所有引用它的方案读取同一份配置。
    pub async fn save_global_template(&self, template: &MapTemplate) -> Result<(), StoreError> {
        template.validate()?;
        let transaction = self.db.begin().await?;
        let existing = global_map_template::Entity::find_by_id(template.id.0.clone())
            .one(&transaction)
            .await?;
        let position = if let Some(row) = &existing {
            row.position
        } else {
            global_map_template::Entity::find()
                .order_by_desc(global_map_template::COLUMN.position)
                .one(&transaction)
                .await?
                .map_or(0, |row| row.position + 1)
        };
        let active = global_map_template::ActiveModel {
            template_id: Set(template.id.0.clone()),
            name: Set(template.name.clone()),
            is_default: Set(false),
            inherit_default: Set(false),
            position: Set(position),
            recognition_items_json: Set(to_json(&template.recognition_items)?),
            disabled_items_json: Set(to_json(&template.disabled_items)?),
            ..Default::default()
        };
        if existing.is_some() {
            active.update(&transaction).await?;
        } else {
            active.insert(&transaction).await?;
        }
        transaction.commit().await?;
        Ok(())
    }

    pub async fn delete_global_template(&self, template_id: &str) -> Result<(), StoreError> {
        let transaction = self.db.begin().await?;
        global_map_template::Entity::find_by_id(template_id.to_owned())
            .one(&transaction)
            .await?
            .ok_or_else(|| PlanError::TemplateNotFound(template_id.to_owned()))?;
        if map_template::Entity::find()
            .filter(map_template::COLUMN.template_id.eq(template_id))
            .one(&transaction)
            .await?
            .is_some()
            || route::Entity::find()
                .filter(route::COLUMN.template_id.eq(template_id))
                .one(&transaction)
                .await?
                .is_some()
        {
            return Err(StoreError::TemplateInUse(template_id.to_owned()));
        }
        global_map_template::Entity::delete_by_id(template_id.to_owned())
            .exec(&transaction)
            .await?;
        transaction.commit().await?;
        Ok(())
    }

    /// 更新方案使用的公共模板；所有模板平级。
    pub async fn set_plan_templates(&self, plan_id: &str, template_ids: &[String]) -> Result<(), StoreError> {
        let mut seen = HashSet::new();
        for id in template_ids {
            if !seen.insert(id) {
                return Err(StoreError::InvalidData(format!("重复的地图模板：{id}")));
            }
        }
        let plan = self.load_plan(plan_id).await?
            .ok_or_else(|| StoreError::MissingPlan(plan_id.to_owned()))?;
        let catalog = self.load_global_templates().await?;
        let selected = template_ids.iter().map(|id| {
            let mut template = catalog.iter().find(|item| item.id.0 == *id)
                .cloned().ok_or_else(|| PlanError::TemplateNotFound(id.clone()))?;
            template.is_default = false;
            template.inherit_default = false;
            Ok(template)
        }).collect::<Result<Vec<_>, PlanError>>()?;
        let mut next = plan;
        next.map_templates = selected;
        next.validate()?;
        let transaction = self.db.begin().await?;
        map_template::Entity::delete_many()
            .filter(map_template::COLUMN.plan_id.eq(plan_id))
            .exec(&transaction).await?;
        for (index, template) in next.map_templates.iter().enumerate() {
            map_template::ActiveModel {
                plan_id: Set(plan_id.to_owned()),
                template_id: Set(template.id.0.clone()),
                name: Set(template.name.clone()),
                is_default: Set(false),
                inherit_default: Set(false),
                position: Set(index as i64),
                recognition_items_json: Set(to_json(&template.recognition_items)?),
                disabled_items_json: Set(to_json(&template.disabled_items)?),
                ..Default::default()
            }.insert(&transaction).await?;
        }
        touch_plan(&transaction, plan_id).await?;
        transaction.commit().await?;
        Ok(())
    }

    /// 按方案库顺序读取全部方案。
    pub async fn load_library(&self) -> Result<PlanLibrary, StoreError> {
        let rows = plan_entity::Entity::find()
            .order_by_asc(plan_entity::COLUMN.position)
            .all(&self.db)
            .await?;
        let mut plans = Vec::with_capacity(rows.len());
        for row in rows {
            plans.push(self.load_plan_from_row(row).await?);
        }
        Ok(PlanLibrary { plans })
    }

    /// 读取单个方案。
    pub async fn load_plan(&self, id: &str) -> Result<Option<Plan>, StoreError> {
        match plan_entity::Entity::find_by_id(id.to_owned())
            .one(&self.db)
            .await?
        {
            Some(row) => Ok(Some(self.load_plan_from_row(row).await?)),
            None => Ok(None),
        }
    }

    async fn load_plan_from_row(&self, row: plan_entity::Model) -> Result<Plan, StoreError> {
        let settings = settings_row(&self.db, &row.id).await?;
        let templates = map_template::Entity::find()
            .filter(map_template::COLUMN.plan_id.eq(&row.id))
            .order_by_asc(map_template::COLUMN.position)
            .all(&self.db)
            .await?;
        let routes = route::Entity::find()
            .filter(route::COLUMN.plan_id.eq(&row.id))
            .order_by_asc(route::COLUMN.position)
            .all(&self.db)
            .await?;

        let mut map_templates = Vec::with_capacity(templates.len());
        for template in templates {
            let global = global_map_template::Entity::find_by_id(template.template_id.clone())
                .one(&self.db)
                .await?;
            let (name, inherit_default, recognition_items_json, disabled_items_json) = match global {
                Some(row) => (row.name, row.inherit_default, row.recognition_items_json, row.disabled_items_json),
                None => (
                    template.name,
                    template.inherit_default,
                    template.recognition_items_json,
                    template.disabled_items_json,
                ),
            };
            map_templates.push(MapTemplate {
                id: TemplateId::from(template.template_id),
                name,
                is_default: template.is_default,
                inherit_default,
                recognition_items: from_json::<Vec<RecognitionItemConfig>>(&recognition_items_json)?,
                disabled_items: from_json::<Vec<RecognitionItemId>>(&disabled_items_json)?,
            });
        }

        let mut plan_routes = Vec::with_capacity(routes.len());
        for route_row in routes {
            let stages = stage::Entity::find()
                .filter(stage::COLUMN.route_ref.eq(route_row.id))
                .order_by_asc(stage::COLUMN.position)
                .all(&self.db)
                .await?;
            let mut plan_stages = Vec::with_capacity(stages.len());
            for stage_row in stages {
                let steps = step::Entity::find()
                    .filter(step::COLUMN.stage_ref.eq(stage_row.id))
                    .order_by_asc(step::COLUMN.position)
                    .all(&self.db)
                    .await?;
                plan_stages.push(stage_from_row(stage_row, steps)?);
            }
            plan_routes.push(Route {
                id: RouteId::from(route_row.route_id),
                name: route_row.name,
                enabled: route_row.enabled,
                template_id: route_row
                    .template_id
                    .map(TemplateId::from)
                    .or_else(|| plan_stages.iter().find_map(|stage| stage.template_id.clone())),
                time_window: time_window_from_row(
                    route_row.time_start_minute,
                    route_row.time_end_minute,
                )?,
                stages: plan_stages,
            });
        }

        Ok(Plan {
            id: PlanId::from(row.id),
            name: row.name,
            enabled: row.enabled,
            created_at: row.created_at,
            updated_at: row.updated_at,
            window_binding: WindowBinding {
                match_rules: from_json(&settings.match_rules_json)?,
                excluded_window_fingerprints: from_json(&settings.excluded_fingerprints_json)?,
                scan_interval_seconds: to_u32(settings.scan_interval_seconds, "扫描周期")?,
                game_root: settings.game_root,
            },
            map_templates,
            route_plan: RoutePlan {
                rotation: RotationStrategy {
                    mode: rotation_mode_from_str(&settings.rotation_mode)?,
                    loop_forever: settings.loop_forever,
                    retries: to_u8(settings.route_retries, "失败重试次数")?,
                    allow_slot_override: settings.allow_slot_override,
                },
                routes: plan_routes,
            },
        })
    }

    /// 创建方案壳并选择已有公共模板；路线保持空状态。
    pub async fn create_plan(&self, id: &str, name: &str) -> Result<Plan, StoreError> {
        self.create_plan_with_templates(id, name, &[]).await
    }

    pub async fn create_plan_with_templates(&self, id: &str, name: &str, template_ids: &[String]) -> Result<Plan, StoreError> {
        if plan_entity::Entity::find_by_id(id.to_owned())
            .one(&self.db)
            .await?
            .is_some()
        {
            return Err(StoreError::PlanAlreadyExists(id.to_owned()));
        }

        let mut plan = Plan::new(id, name);
        plan.route_plan.routes.clear();
        let catalog = self.load_global_templates().await?;
        let selected = if template_ids.is_empty() {
            Vec::new()
        } else {
            template_ids.iter().map(|id| {
                catalog.iter().find(|item| item.id.0 == *id)
                    .ok_or_else(|| PlanError::TemplateNotFound(id.clone()))
            }).collect::<Result<Vec<_>, _>>()?
        };
        plan.map_templates = selected.into_iter().map(|item| {
            let mut template = (*item).clone();
            template.is_default = false;
            template.inherit_default = false;
            template
        }).collect();
        let now = now_ms();
        plan.created_at = now;
        plan.updated_at = now;
        self.save_plan(&plan).await?;
        self.load_plan(id)
            .await?
            .ok_or_else(|| StoreError::MissingPlan(id.to_owned()))
    }

    /// 新增或完整覆盖一个方案。
    pub async fn save_plan(&self, plan: &Plan) -> Result<(), StoreError> {
        plan.validate()?;
        let settings = settings_active_model(plan)?;
        let templates = plan
            .map_templates
            .iter()
            .map(|template| {
                Ok((
                    to_json(&template.recognition_items)?,
                    to_json(&template.disabled_items)?,
                ))
            })
            .collect::<Result<Vec<_>, StoreError>>()?;

        for template in &plan.map_templates {
            if global_map_template::Entity::find_by_id(template.id.0.clone())
                .one(&self.db)
                .await?
                .is_none()
            {
                self.save_global_template(template).await?;
            }
        }

        let transaction = self
            .db
            .begin()
            .await
            .map_err(|error| StoreError::Database(error.to_string()))?;
        let existing = plan_entity::Entity::find_by_id(plan.id.0.clone())
            .one(&transaction)
            .await?;
        let position = match &existing {
            Some(row) => row.position,
            None => {
                let count = plan_entity::Entity::find().count(&transaction).await?;
                if count as usize >= MAX_PLANS {
                    return Err(StoreError::PlanLimit(MAX_PLANS));
                }
                plan_entity::Entity::find()
                    .order_by_desc(plan_entity::COLUMN.position)
                    .one(&transaction)
                    .await?
                    .map_or(0, |row| row.position + 1)
            }
        };

        let active = plan_entity::ActiveModel {
            id: Set(plan.id.0.clone()),
            name: Set(plan.name.clone()),
            enabled: Set(plan.enabled),
            position: Set(position),
            created_at: Set(plan.created_at),
            updated_at: Set(plan.updated_at),
            ..Default::default()
        };
        if existing.is_some() {
            active
                .update(&transaction)
                .await
                .map_err(|error| map_write_error(plan, error))?;
        } else {
            active
                .insert(&transaction)
                .await
                .map_err(|error| map_write_error(plan, error))?;
        }

        plan_settings::Entity::delete_by_id(plan.id.0.clone())
            .exec(&transaction)
            .await?;
        settings.insert(&transaction).await?;
        delete_plan_children(&transaction, &plan.id.0).await?;

        for (index, (template, (recognition_items, disabled_items))) in
            plan.map_templates.iter().zip(templates).enumerate()
        {
            map_template::ActiveModel {
                plan_id: Set(plan.id.0.clone()),
                template_id: Set(template.id.0.clone()),
                name: Set(template.name.clone()),
                is_default: Set(false),
                inherit_default: Set(false),
                position: Set(index as i64),
                recognition_items_json: Set(recognition_items),
                disabled_items_json: Set(disabled_items),
                ..Default::default()
            }
            .insert(&transaction)
            .await?;
        }

        for (position, route_domain) in plan.route_plan.routes.iter().enumerate() {
            let (time_start_minute, time_end_minute) =
                time_window_minutes(route_domain.time_window.as_ref());
            let route_row = route::ActiveModel {
                plan_id: Set(plan.id.0.clone()),
                route_id: Set(route_domain.id.0.clone()),
                name: Set(route_domain.name.clone()),
                enabled: Set(route_domain.enabled),
                template_id: Set(route_domain.template_id.as_ref().map(|id| id.0.clone())),
                position: Set(position as i64),
                time_start_minute: Set(time_start_minute),
                time_end_minute: Set(time_end_minute),
                ..Default::default()
            }
            .insert(&transaction)
            .await?;
            let stages = route_domain.stages.iter().map(|stage| {
                let mut stage = stage.clone();
                if let Some(template_id) = &route_domain.template_id {
                    stage.template_id = Some(template_id.clone());
                }
                stage
            }).collect::<Vec<_>>();
            insert_stages(&transaction, route_row.id, &stages).await?;
        }

        transaction.commit().await?;
        Ok(())
    }

    /// 只更新方案名称与启用状态。
    pub async fn update_plan_meta(
        &self,
        id: &str,
        name: &str,
        enabled: bool,
    ) -> Result<(), StoreError> {
        validate_plan_name(name)?;
        let row = plan_entity::Entity::find_by_id(id.to_owned())
            .one(&self.db)
            .await?
            .ok_or_else(|| StoreError::MissingPlan(id.to_owned()))?;
        let mut active: plan_entity::ActiveModel = row.into();
        active.name = Set(name.to_owned());
        active.enabled = Set(enabled);
        active.updated_at = Set(now_ms());
        active.update(&self.db).await.map_err(|error| {
            if is_unique_violation(&error) {
                StoreError::DuplicatePlanName(name.to_owned())
            } else {
                StoreError::Database(error.to_string())
            }
        })?;
        Ok(())
    }

    /// 只更新窗口绑定。
    pub async fn save_window_binding(
        &self,
        plan_id: &str,
        binding: &WindowBinding,
    ) -> Result<(), StoreError> {
        binding.validate()?;
        let transaction = self
            .db
            .begin()
            .await
            .map_err(|error| StoreError::Database(error.to_string()))?;
        let row = settings_row(&transaction, plan_id).await?;
        let mut active: plan_settings::ActiveModel = row.into();
        active.scan_interval_seconds = Set(i64::from(binding.scan_interval_seconds));
        active.game_root = Set(binding.game_root.clone());
        active.match_rules_json = Set(to_json(&binding.match_rules)?);
        active.excluded_fingerprints_json = Set(to_json(&binding.excluded_window_fingerprints)?);
        active.update(&transaction).await?;
        touch_plan(&transaction, plan_id).await?;
        transaction.commit().await?;
        Ok(())
    }

    /// 只更新轮转策略。
    pub async fn save_rotation(
        &self,
        plan_id: &str,
        rotation: &RotationStrategy,
    ) -> Result<(), StoreError> {
        let transaction = self
            .db
            .begin()
            .await
            .map_err(|error| StoreError::Database(error.to_string()))?;
        let row = settings_row(&transaction, plan_id).await?;
        let mut active: plan_settings::ActiveModel = row.into();
        active.rotation_mode = Set(rotation_mode_to_str(rotation.mode).into());
        active.loop_forever = Set(rotation.loop_forever);
        active.route_retries = Set(i64::from(rotation.retries));
        active.allow_slot_override = Set(rotation.allow_slot_override);
        active.update(&transaction).await?;
        touch_plan(&transaction, plan_id).await?;
        transaction.commit().await?;
        Ok(())
    }

    /// 新增或更新单个地图模板。
    pub async fn save_template(
        &self,
        plan_id: &str,
        template: &MapTemplate,
    ) -> Result<(), StoreError> {
        template.validate()?;
        self.save_global_template(template).await?;
        let transaction = self
            .db
            .begin()
            .await
            .map_err(|error| StoreError::Database(error.to_string()))?;
        ensure_plan(&transaction, plan_id).await?;
        let templates = map_template::Entity::find()
            .filter(map_template::COLUMN.plan_id.eq(plan_id))
            .order_by_asc(map_template::COLUMN.position)
            .all(&transaction)
            .await?;

        for row in &templates {
            if row.template_id != template.id.0 && row.name == template.name {
                return Err(StoreError::Plan(PlanError::DuplicateTemplateName(
                    template.name.clone(),
                )));
            }
        }

        let recognition_items_json = to_json(&template.recognition_items)?;
        let disabled_items_json = to_json(&template.disabled_items)?;
        if let Some(row) = templates
            .iter()
            .find(|row| row.template_id == template.id.0)
        {
            let mut active: map_template::ActiveModel = row.clone().into();
            active.name = Set(template.name.clone());
            active.is_default = Set(false);
            active.inherit_default = Set(false);
            active.recognition_items_json = Set(recognition_items_json);
            active.disabled_items_json = Set(disabled_items_json);
            active.update(&transaction).await?;
        } else {
            let position = templates
                .iter()
                .map(|row| row.position)
                .max()
                .map_or(0, |position| position + 1);
            map_template::ActiveModel {
                plan_id: Set(plan_id.to_owned()),
                template_id: Set(template.id.0.clone()),
                name: Set(template.name.clone()),
                is_default: Set(false),
                inherit_default: Set(false),
                position: Set(position),
                recognition_items_json: Set(recognition_items_json),
                disabled_items_json: Set(disabled_items_json),
                ..Default::default()
            }
            .insert(&transaction)
            .await?;
        }

        touch_plan(&transaction, plan_id).await?;
        transaction.commit().await?;
        Ok(())
    }

    /// 删除地图模板；仍被环节引用时拒绝。
    pub async fn delete_template(
        &self,
        plan_id: &str,
        template_id: &str,
    ) -> Result<(), StoreError> {
        let transaction = self
            .db
            .begin()
            .await
            .map_err(|error| StoreError::Database(error.to_string()))?;
        ensure_plan(&transaction, plan_id).await?;
        let template = map_template::Entity::find()
            .filter(map_template::COLUMN.plan_id.eq(plan_id))
            .filter(map_template::COLUMN.template_id.eq(template_id))
            .one(&transaction)
            .await?
            .ok_or_else(|| PlanError::TemplateNotFound(template_id.to_owned()))?;

        let routes = route::Entity::find()
            .filter(route::COLUMN.plan_id.eq(plan_id))
            .all(&transaction)
            .await?;
        for route_row in routes {
            let in_use = stage::Entity::find()
                .filter(stage::COLUMN.route_ref.eq(route_row.id))
                .filter(stage::COLUMN.template_id.eq(template_id))
                .one(&transaction)
                .await?
                .is_some();
            if in_use {
                return Err(StoreError::TemplateInUse(template_id.to_owned()));
            }
        }

        map_template::Entity::delete_by_id(template.id)
            .exec(&transaction)
            .await?;
        touch_plan(&transaction, plan_id).await?;
        transaction.commit().await?;
        Ok(())
    }

    /// 新增或更新单条路线，并整体替换其环节与步骤。
    pub async fn save_route(&self, plan_id: &str, route: &Route) -> Result<(), StoreError> {
        let transaction = self
            .db
            .begin()
            .await
            .map_err(|error| StoreError::Database(error.to_string()))?;
        ensure_plan(&transaction, plan_id).await?;
        if let Some(template_id) = &route.template_id {
            ensure_template_selected(&transaction, plan_id, template_id).await?;
        }
        for stage in &route.stages {
            if let Some(template_id) = &stage.template_id {
                ensure_template_selected(&transaction, plan_id, template_id).await?;
            }
        }
        let known_templates = template_ids(&transaction, plan_id).await?;
        route.validate_draft(&known_templates)?;

        let routes = route::Entity::find()
            .filter(route::COLUMN.plan_id.eq(plan_id))
            .order_by_asc(route::COLUMN.position)
            .all(&transaction)
            .await?;
        let (time_start_minute, time_end_minute) = time_window_minutes(route.time_window.as_ref());
        let route_ref = if let Some(row) = routes.iter().find(|row| row.route_id == route.id.0) {
            let mut active: route::ActiveModel = row.clone().into();
            active.name = Set(route.name.clone());
            active.enabled = Set(route.enabled);
            active.template_id = Set(route.template_id.as_ref().map(|id| id.0.clone()));
            active.time_start_minute = Set(time_start_minute);
            active.time_end_minute = Set(time_end_minute);
            active.update(&transaction).await?;
            row.id
        } else {
            let position = routes
                .iter()
                .map(|row| row.position)
                .max()
                .map_or(0, |position| position + 1);
            route::ActiveModel {
                plan_id: Set(plan_id.to_owned()),
                route_id: Set(route.id.0.clone()),
                name: Set(route.name.clone()),
                enabled: Set(route.enabled),
                template_id: Set(route.template_id.as_ref().map(|id| id.0.clone())),
                position: Set(position),
                time_start_minute: Set(time_start_minute),
                time_end_minute: Set(time_end_minute),
                ..Default::default()
            }
            .insert(&transaction)
            .await?
            .id
        };

        let stages = stage::Entity::find()
            .filter(stage::COLUMN.route_ref.eq(route_ref))
            .all(&transaction)
            .await?;
        for stage_row in stages {
            step::Entity::delete_many()
                .filter(step::COLUMN.stage_ref.eq(stage_row.id))
                .exec(&transaction)
                .await?;
        }
        stage::Entity::delete_many()
            .filter(stage::COLUMN.route_ref.eq(route_ref))
            .exec(&transaction)
            .await?;
        let stages = route
            .stages
            .iter()
            .map(|stage| {
                let mut stage = stage.clone();
                if let Some(template_id) = &route.template_id {
                    stage.template_id = Some(template_id.clone());
                }
                stage
            })
            .collect::<Vec<_>>();
        insert_stages(&transaction, route_ref, &stages).await?;

        touch_plan(&transaction, plan_id).await?;
        transaction.commit().await?;
        Ok(())
    }

    /// 删除路线及其环节与步骤。
    pub async fn delete_route(&self, plan_id: &str, route_id: &str) -> Result<(), StoreError> {
        let transaction = self
            .db
            .begin()
            .await
            .map_err(|error| StoreError::Database(error.to_string()))?;
        ensure_plan(&transaction, plan_id).await?;
        let route = route::Entity::find()
            .filter(route::COLUMN.plan_id.eq(plan_id))
            .filter(route::COLUMN.route_id.eq(route_id))
            .one(&transaction)
            .await?
            .ok_or_else(|| StoreError::MissingRoute(route_id.to_owned()))?;

        let stages = stage::Entity::find()
            .filter(stage::COLUMN.route_ref.eq(route.id))
            .all(&transaction)
            .await?;
        for stage_row in stages {
            step::Entity::delete_many()
                .filter(step::COLUMN.stage_ref.eq(stage_row.id))
                .exec(&transaction)
                .await?;
        }
        stage::Entity::delete_many()
            .filter(stage::COLUMN.route_ref.eq(route.id))
            .exec(&transaction)
            .await?;
        route::Entity::delete_by_id(route.id)
            .exec(&transaction)
            .await?;

        touch_plan(&transaction, plan_id).await?;
        transaction.commit().await?;
        Ok(())
    }

    /// 新增或更新单个环节，并整体替换其步骤。
    pub async fn save_stage(
        &self,
        plan_id: &str,
        route_id: &str,
        stage: &Stage,
    ) -> Result<(), StoreError> {
        let transaction = self
            .db
            .begin()
            .await
            .map_err(|error| StoreError::Database(error.to_string()))?;
        ensure_plan(&transaction, plan_id).await?;
        if let Some(template_id) = &stage.template_id {
            ensure_template_selected(&transaction, plan_id, template_id).await?;
        }
        let known_templates = template_ids(&transaction, plan_id).await?;
        stage.validate_draft(&known_templates)?;
        let route_row = route::Entity::find()
            .filter(route::COLUMN.plan_id.eq(plan_id))
            .filter(route::COLUMN.route_id.eq(route_id))
            .one(&transaction)
            .await?
            .ok_or_else(|| StoreError::MissingRoute(route_id.to_owned()))?;

        let stages = stage::Entity::find()
            .filter(stage::COLUMN.route_ref.eq(route_row.id))
            .order_by_asc(stage::COLUMN.position)
            .all(&transaction)
            .await?;
        let stage_ref = if let Some(row) = stages.iter().find(|row| row.stage_id == stage.id.0) {
            let mut active: stage::ActiveModel = row.clone().into();
            active.name = Set(stage.name.clone());
            active.kind = Set(stage_kind_to_str(stage.kind).into());
            active.map_name = Set(stage.map_name.clone());
            active.template_id = Set(route_row.template_id.clone().or_else(|| stage.template_id.as_ref().map(|id| id.0.clone())));
            active.update(&transaction).await?;
            row.id
        } else {
            let position = stages
                .iter()
                .map(|row| row.position)
                .max()
                .map_or(0, |position| position + 1);
            stage::ActiveModel {
                route_ref: Set(route_row.id),
                stage_id: Set(stage.id.0.clone()),
                name: Set(stage.name.clone()),
                kind: Set(stage_kind_to_str(stage.kind).into()),
                map_name: Set(stage.map_name.clone()),
                template_id: Set(route_row.template_id.clone().or_else(|| stage.template_id.as_ref().map(|id| id.0.clone()))),
                position: Set(position),
                ..Default::default()
            }
            .insert(&transaction)
            .await?
            .id
        };

        step::Entity::delete_many()
            .filter(step::COLUMN.stage_ref.eq(stage_ref))
            .exec(&transaction)
            .await?;
        insert_steps(&transaction, stage_ref, &stage.steps).await?;

        touch_plan(&transaction, plan_id).await?;
        transaction.commit().await?;
        Ok(())
    }

    /// 新增或更新单个步骤；支持逐步录制。
    pub async fn save_step(
        &self,
        plan_id: &str,
        route_id: &str,
        stage_id: &str,
        step: &Step,
    ) -> Result<(), StoreError> {
        if step.id.0.trim().is_empty() {
            return Err(PlanError::EmptyId("步骤").into());
        }
        step.validate_action()?;

        let transaction = self
            .db
            .begin()
            .await
            .map_err(|error| StoreError::Database(error.to_string()))?;
        ensure_plan(&transaction, plan_id).await?;
        let stage_ref = stage_ref_for(&transaction, plan_id, route_id, stage_id).await?;
        let (coordinate_x, coordinate_y) = match &step.coordinate {
            Some(point) => (Some(i64::from(point.x)), Some(i64::from(point.y))),
            None => (None, None),
        };
        let (screen_x, screen_y) = match &step.screen_point {
            Some(point) => (Some(i64::from(point.x)), Some(i64::from(point.y))),
            None => (None, None),
        };
        let input_json = step.input.as_ref().map(to_json).transpose()?;
        let delay_ms = step.delay_ms.map(delay_to_i64).transpose()?;

        if let Some(row) = step::Entity::find()
            .filter(step::COLUMN.stage_ref.eq(stage_ref))
            .filter(step::COLUMN.step_id.eq(step.id.0.clone()))
            .one(&transaction)
            .await?
        {
            let mut active: step::ActiveModel = row.into();
            active.name = Set(step.name.clone());
            active.is_ui_operation = Set(step.is_ui_operation);
            active.coordinate_x = Set(coordinate_x);
            active.coordinate_y = Set(coordinate_y);
            active.screen_x = Set(screen_x);
            active.screen_y = Set(screen_y);
            active.delay_ms = Set(delay_ms);
            active.input_json = Set(input_json);
            active.update(&transaction).await?;
        } else {
            let position = step::Entity::find()
                .filter(step::COLUMN.stage_ref.eq(stage_ref))
                .order_by_desc(step::COLUMN.position)
                .one(&transaction)
                .await?
                .map_or(0, |row| row.position + 1);
            step::ActiveModel {
                stage_ref: Set(stage_ref),
                step_id: Set(step.id.0.clone()),
                name: Set(step.name.clone()),
                is_ui_operation: Set(step.is_ui_operation),
                position: Set(position),
                coordinate_x: Set(coordinate_x),
                coordinate_y: Set(coordinate_y),
                screen_x: Set(screen_x),
                screen_y: Set(screen_y),
                delay_ms: Set(delay_ms),
                input_json: Set(input_json),
                ..Default::default()
            }
            .insert(&transaction)
            .await?;
        }

        touch_plan(&transaction, plan_id).await?;
        transaction.commit().await?;
        Ok(())
    }

    /// 删除单个步骤。
    pub async fn delete_step(
        &self,
        plan_id: &str,
        route_id: &str,
        stage_id: &str,
        step_id: &str,
    ) -> Result<(), StoreError> {
        let transaction = self
            .db
            .begin()
            .await
            .map_err(|error| StoreError::Database(error.to_string()))?;
        ensure_plan(&transaction, plan_id).await?;
        let stage_ref = stage_ref_for(&transaction, plan_id, route_id, stage_id).await?;
        let step_row = step::Entity::find()
            .filter(step::COLUMN.stage_ref.eq(stage_ref))
            .filter(step::COLUMN.step_id.eq(step_id))
            .one(&transaction)
            .await?
            .ok_or_else(|| StoreError::MissingStep(step_id.to_owned()))?;
        step::Entity::delete_by_id(step_row.id)
            .exec(&transaction)
            .await?;
        touch_plan(&transaction, plan_id).await?;
        transaction.commit().await?;
        Ok(())
    }

    /// 删除环节及其步骤。
    pub async fn delete_stage(
        &self,
        plan_id: &str,
        route_id: &str,
        stage_id: &str,
    ) -> Result<(), StoreError> {
        let transaction = self
            .db
            .begin()
            .await
            .map_err(|error| StoreError::Database(error.to_string()))?;
        ensure_plan(&transaction, plan_id).await?;
        let route_row = route::Entity::find()
            .filter(route::COLUMN.plan_id.eq(plan_id))
            .filter(route::COLUMN.route_id.eq(route_id))
            .one(&transaction)
            .await?
            .ok_or_else(|| StoreError::MissingRoute(route_id.to_owned()))?;
        let stage_row = stage::Entity::find()
            .filter(stage::COLUMN.route_ref.eq(route_row.id))
            .filter(stage::COLUMN.stage_id.eq(stage_id))
            .one(&transaction)
            .await?
            .ok_or_else(|| StoreError::MissingStage(stage_id.to_owned()))?;

        step::Entity::delete_many()
            .filter(step::COLUMN.stage_ref.eq(stage_row.id))
            .exec(&transaction)
            .await?;
        stage::Entity::delete_by_id(stage_row.id)
            .exec(&transaction)
            .await?;
        touch_plan(&transaction, plan_id).await?;
        transaction.commit().await?;
        Ok(())
    }

    /// 删除方案及其全部子表。
    pub async fn delete_plan(&self, id: &str) -> Result<bool, StoreError> {
        let transaction = self
            .db
            .begin()
            .await
            .map_err(|error| StoreError::Database(error.to_string()))?;
        let Some(row) = plan_entity::Entity::find_by_id(id.to_owned())
            .one(&transaction)
            .await?
        else {
            return Ok(false);
        };
        delete_plan_children(&transaction, &row.id).await?;
        runtime_checkpoint::Entity::delete_many()
            .filter(runtime_checkpoint::COLUMN.plan_id.eq(row.id.clone()))
            .exec(&transaction)
            .await?;
        plan_settings::Entity::delete_by_id(row.id.clone())
            .exec(&transaction)
            .await?;
        plan_entity::Entity::delete_by_id(row.id)
            .exec(&transaction)
            .await?;
        transaction.commit().await?;
        Ok(true)
    }

    /// 保存（覆盖）指定窗口指纹 + 方案的运行时检查点。
    pub async fn save_checkpoint(
        &self,
        key: &CheckpointKey,
        checkpoint: &RuntimeCheckpoint,
    ) -> Result<(), StoreError> {
        if key.plan_id != checkpoint.plan_id {
            return Err(StoreError::InvalidData("检查点方案 ID 与键不一致".into()));
        }
        let existing = runtime_checkpoint::Entity::find()
            .filter(
                runtime_checkpoint::COLUMN
                    .fingerprint
                    .eq(key.fingerprint.clone()),
            )
            .filter(runtime_checkpoint::COLUMN.plan_id.eq(key.plan_id.0.clone()))
            .one(&self.db)
            .await?;
        match existing {
            Some(row) => {
                let mut active: runtime_checkpoint::ActiveModel = row.into();
                active.route_id = Set(checkpoint.route_id.0.clone());
                active.stage_id = Set(checkpoint.stage_id.0.clone());
                active.step_index = Set(i64::from(checkpoint.step_index));
                active.round = Set(i64::from(checkpoint.round));
                active.saved_at = Set(checkpoint.saved_at);
                active.update(&self.db).await?;
            }
            None => {
                runtime_checkpoint::ActiveModel {
                    fingerprint: Set(key.fingerprint.clone()),
                    plan_id: Set(key.plan_id.0.clone()),
                    route_id: Set(checkpoint.route_id.0.clone()),
                    stage_id: Set(checkpoint.stage_id.0.clone()),
                    step_index: Set(i64::from(checkpoint.step_index)),
                    round: Set(i64::from(checkpoint.round)),
                    saved_at: Set(checkpoint.saved_at),
                }
                .insert(&self.db)
                .await?;
            }
        }
        Ok(())
    }

    /// 读取指定窗口指纹 + 方案的检查点。
    pub async fn load_checkpoint(
        &self,
        key: &CheckpointKey,
    ) -> Result<Option<RuntimeCheckpoint>, StoreError> {
        let row = runtime_checkpoint::Entity::find()
            .filter(
                runtime_checkpoint::COLUMN
                    .fingerprint
                    .eq(key.fingerprint.clone()),
            )
            .filter(runtime_checkpoint::COLUMN.plan_id.eq(key.plan_id.0.clone()))
            .one(&self.db)
            .await?;
        row.map(checkpoint_from_row).transpose()
    }

    /// 删除指定窗口指纹 + 方案的检查点；返回是否真的删除了。
    pub async fn delete_checkpoint(&self, key: &CheckpointKey) -> Result<bool, StoreError> {
        let result = runtime_checkpoint::Entity::delete_many()
            .filter(
                runtime_checkpoint::COLUMN
                    .fingerprint
                    .eq(key.fingerprint.clone()),
            )
            .filter(runtime_checkpoint::COLUMN.plan_id.eq(key.plan_id.0.clone()))
            .exec(&self.db)
            .await?;
        Ok(result.rows_affected > 0)
    }

    /// 读取全部检查点（启动时装载到运行时存储）。
    pub async fn load_checkpoints(
        &self,
    ) -> Result<Vec<(CheckpointKey, RuntimeCheckpoint)>, StoreError> {
        let rows = runtime_checkpoint::Entity::find().all(&self.db).await?;
        rows.into_iter()
            .map(|row| {
                let key = CheckpointKey {
                    fingerprint: row.fingerprint.clone(),
                    plan_id: row.plan_id.clone().into(),
                };
                Ok((key, checkpoint_from_row(row)?))
            })
            .collect()
    }
}

fn checkpoint_from_row(row: runtime_checkpoint::Model) -> Result<RuntimeCheckpoint, StoreError> {
    Ok(RuntimeCheckpoint {
        plan_id: PlanId::from(row.plan_id),
        route_id: RouteId::from(row.route_id),
        stage_id: StageId::from(row.stage_id),
        step_index: to_u32(row.step_index, "步骤下标")?,
        round: to_u32(row.round, "轮次")?,
        saved_at: row.saved_at,
    })
}

#[cfg(test)]
mod tests {
    use sea_orm::{DatabaseBackend, Statement};

    use super::*;
    use crate::plan::{
        InputEvent, MatchCondition, MatchField, MatchOperator, Point, RuleGroup, RuleGroupId,
        RuleLogic, Stage, StageKind, Step, StepId,
    };

    async fn open() -> Database {
        Database::open_in_memory().await.unwrap()
    }

    #[tokio::test]
    async fn public_template_edits_are_visible_to_every_selected_plan() {
        let db = open().await;
        let template = MapTemplate {
            id: TemplateId::from("shared-map"),
            name: "公共大陆".into(),
            is_default: false,
            inherit_default: true,
            recognition_items: Vec::new(),
            disabled_items: Vec::new(),
        };
        db.save_global_template(&template).await.unwrap();
        let selected = vec![template.id.0.clone()];
        db.create_plan_with_templates("one", "方案一", &selected).await.unwrap();
        db.create_plan_with_templates("two", "方案二", &selected).await.unwrap();

        let mut renamed = template.clone();
        renamed.name = "公共大陆新名称".into();
        db.save_global_template(&renamed).await.unwrap();
        for id in ["one", "two"] {
            let plan = db.load_plan(id).await.unwrap().unwrap();
            assert_eq!(plan.map_templates[0].name, "公共大陆新名称");
            assert!(!plan.map_templates[0].is_default);
        }
        assert!(matches!(
            db.delete_global_template("shared-map").await,
            Err(StoreError::TemplateInUse(_))
        ));
    }

    #[tokio::test]
    async fn blank_global_template_keeps_inheritance_disabled_after_reload() {
        let db = open().await;
        let template = MapTemplate {
            id: TemplateId::from("blank-map"),
            name: "空白模板".into(),
            is_default: false,
            inherit_default: false,
            recognition_items: Vec::new(),
            disabled_items: Vec::new(),
        };
        db.save_global_template(&template).await.unwrap();
        db.create_plan_with_templates("blank-plan", "空白方案", &["blank-map".into()])
            .await
            .unwrap();

        let catalog = db.load_global_templates().await.unwrap();
        assert_eq!(catalog.iter().find(|item| item.id == template.id), Some(&template));
        let plan = db.load_plan("blank-plan").await.unwrap().unwrap();
        assert!(!plan.map_templates[0].inherit_default);
    }

    #[tokio::test]
    async fn changing_plan_template_selection_keeps_other_plans_unchanged() {
        let db = open().await;
        db.save_global_template(&MapTemplate {
            id: TemplateId::from("extra"),
            name: "额外模板".into(),
            is_default: false,
            inherit_default: true,
            recognition_items: Vec::new(),
            disabled_items: Vec::new(),
        }).await.unwrap();
        db.create_plan("one", "方案一").await.unwrap();
        db.create_plan("two", "方案二").await.unwrap();
        db.set_plan_templates("one", &["extra".into()]).await.unwrap();
        assert_eq!(db.load_plan("one").await.unwrap().unwrap().map_templates[0].id.0, "extra");
        assert!(db.load_plan("two").await.unwrap().unwrap().map_templates.is_empty());
    }

    #[tokio::test]
    async fn upgrades_a_legacy_database_without_purchase_and_settings_columns() {
        let legacy = SeaDatabase::connect(connect_options("sqlite::memory:"))
            .await
            .unwrap();
        legacy
            .execute_unprepared(
                "CREATE TABLE plan_settings (
                    plan_id varchar(255) PRIMARY KEY NOT NULL,
                    scan_interval_seconds bigint NOT NULL,
                    game_root varchar(255),
                    match_rules_json text NOT NULL,
                    excluded_fingerprints_json text NOT NULL,
                    rotation_mode varchar(255) NOT NULL,
                    loop_forever boolean NOT NULL,
                    route_retries bigint NOT NULL,
                    allow_slot_override boolean NOT NULL,
                    purchase_auto boolean NOT NULL,
                    purchase_refresh_interval_seconds bigint NOT NULL,
                    restock_threshold bigint NOT NULL,
                    return_stone varchar(255) NOT NULL,
                    random_teleport_stone varchar(255) NOT NULL,
                    red_name_cleaner varchar(255) NOT NULL,
                    no_monster_seconds bigint NOT NULL,
                    stay_limit_minutes bigint NOT NULL,
                    auto_return_on_stage_failure boolean NOT NULL,
                    red_detect_and_clean boolean NOT NULL,
                    red_wait_after_use_seconds bigint NOT NULL,
                    run_minutes bigint NOT NULL,
                    rest_minutes bigint NOT NULL,
                    npc_approach_min bigint NOT NULL,
                    npc_approach_max bigint NOT NULL,
                    return_wait_min bigint NOT NULL,
                    return_wait_max bigint NOT NULL,
                    transfer_wait_min bigint NOT NULL,
                    transfer_wait_max bigint NOT NULL,
                    log_detailed_on_error boolean NOT NULL,
                    log_resume_after_reconnect boolean NOT NULL,
                    log_notify_on_restock_failure boolean NOT NULL,
                    log_retention_days bigint NOT NULL
                )",
            )
            .await
            .unwrap();
        legacy
            .execute_unprepared(
                "CREATE TABLE purchase_items (
                    id integer PRIMARY KEY AUTOINCREMENT,
                    plan_id varchar(255) NOT NULL,
                    item_id varchar(255) NOT NULL,
                    name varchar(255) NOT NULL,
                    rule varchar(255) NOT NULL,
                    trigger_below bigint NOT NULL,
                    target bigint NOT NULL,
                    enabled boolean NOT NULL,
                    position bigint NOT NULL
                )",
            )
            .await
            .unwrap();

        let db = Database::from_connection(legacy).await.unwrap();

        let retired = db
            .db
            .query_one_raw(Statement::from_string(
                DatabaseBackend::Sqlite,
                "SELECT name FROM sqlite_master WHERE type = 'table' AND name = 'purchase_items'",
            ))
            .await
            .unwrap();
        assert!(retired.is_none());

        let rows = db
            .db
            .query_all_raw(Statement::from_string(
                DatabaseBackend::Sqlite,
                "PRAGMA table_info(plan_settings)",
            ))
            .await
            .unwrap();
        let columns: Vec<String> = rows
            .iter()
            .map(|row| row.try_get::<String>("", "name").unwrap())
            .collect();
        assert!(!columns.iter().any(|name| name == "purchase_auto"));
        assert!(!columns.iter().any(|name| name == "log_retention_days"));
        assert!(columns.iter().any(|name| name == "scan_interval_seconds"));
        assert!(columns.iter().any(|name| name == "allow_slot_override"));

        db.create_plan("plan-1", "方案一").await.unwrap();
    }

    fn sample_plan(id: &str, name: &str) -> Plan {
        let mut plan = Plan::new(id, name);
        for template in &mut plan.map_templates {
            template.is_default = false;
            template.inherit_default = false;
        }
        plan.route_plan.routes[0].template_id = Some("default".into());
        plan.created_at = 1_000;
        plan.updated_at = 2_000;
        plan.window_binding.scan_interval_seconds = 75;
        plan.window_binding.game_root = Some("D:/Games/Mir2".into());
        plan.window_binding.excluded_window_fingerprints = vec!["fp-excluded".into()];
        plan.window_binding.match_rules.groups.push(RuleGroup {
            id: RuleGroupId::from("group-1"),
            name: "主窗口".into(),
            logic: RuleLogic::And,
            conditions: vec![MatchCondition {
                field: MatchField::ProcessName,
                operator: MatchOperator::Prefix,
                value: "Mir2".into(),
            }],
        });
        plan.route_plan.rotation = RotationStrategy {
            mode: RouteRotationMode::Random,
            loop_forever: false,
            retries: 3,
            allow_slot_override: false,
        };
        plan.route_plan.routes[0].stages.push(Stage {
            id: StageId::from("stage-1"),
            name: "地图循环".into(),
            kind: StageKind::Grind,
            map_name: "元素王座".into(),
            template_id: Some(TemplateId::from("default")),
            steps: vec![
                Step {
                    id: StepId::from("step-1"),
                    name: "点击".into(),
                    is_ui_operation: false,
                    screen_point: None,
                    coordinate: Some(Point { x: 10, y: 20 }),
                    delay_ms: Some(500),
                    input: None,
                },
                Step {
                    id: StepId::from("step-2"),
                    name: "按键".into(),
                    is_ui_operation: false,
                    screen_point: None,
                    coordinate: None,
                    delay_ms: None,
                    input: Some(vec![InputEvent::Key {
                        key: "F2".into(),
                        pressed: true,
                    }]),
                },
            ],
        });
        plan
    }

    #[tokio::test]
    async fn creates_a_plan_shell_for_incremental_editing() {
        let db = open().await;

        let plan = db.create_plan("plan-1", "方案一").await.unwrap();

        assert!(plan.map_templates.is_empty());
        assert!(plan.route_plan.routes.is_empty());
        assert_eq!(db.load_plan("plan-1").await.unwrap(), Some(plan));
    }

    #[tokio::test]
    async fn create_plan_rejects_an_existing_id() {
        let db = open().await;
        db.create_plan("plan-1", "方案一").await.unwrap();

        let error = db.create_plan("plan-1", "方案二").await.unwrap_err();

        assert_eq!(error, StoreError::PlanAlreadyExists("plan-1".into()));
    }

    #[tokio::test]
    async fn allows_a_stage_without_steps_during_incremental_creation() {
        let db = open().await;
        db.create_plan("plan-1", "方案一").await.unwrap();
        let route = Route {
            template_id: None,
            id: RouteId::from("route-1"),
            name: "路线一".into(),
            enabled: true,
            time_window: None,
            stages: Vec::new(),
        };
        db.save_route("plan-1", &route).await.unwrap();
        let stage = Stage {
            id: StageId::from("stage-1"),
            name: "待录制".into(),
            kind: StageKind::Grind,
            map_name: "元素王座".into(),
            template_id: None,
            steps: Vec::new(),
        };

        db.save_stage("plan-1", "route-1", &stage).await.unwrap();

        let loaded = db.load_plan("plan-1").await.unwrap().unwrap();
        assert_eq!(loaded.route_plan.routes[0].stages, vec![stage]);
        assert!(loaded.validate().is_err());
    }

    #[tokio::test]
    async fn draft_save_still_rejects_invalid_step_ids() {
        let db = open().await;
        db.create_plan("plan-1", "方案一").await.unwrap();
        let route = Route {
            template_id: None,
            id: RouteId::from("route-1"),
            name: "路线一".into(),
            enabled: true,
            time_window: None,
            stages: Vec::new(),
        };
        db.save_route("plan-1", &route).await.unwrap();
        let stage = Stage {
            id: StageId::from("stage-1"),
            name: "重复步骤".into(),
            kind: StageKind::Grind,
            map_name: "元素王座".into(),
            template_id: None,
            steps: vec![
                Step {
                    id: StepId::from("step-1"),
                    name: "一".into(),
                    is_ui_operation: false,
                    screen_point: None,
                    coordinate: Some(Point { x: 1, y: 2 }),
                    delay_ms: None,
                    input: None,
                },
                Step {
                    id: StepId::from("step-1"),
                    name: "二".into(),
                    is_ui_operation: false,
                    screen_point: None,
                    coordinate: Some(Point { x: 3, y: 4 }),
                    delay_ms: None,
                    input: None,
                },
            ],
        };

        let error = db
            .save_stage("plan-1", "route-1", &stage)
            .await
            .unwrap_err();

        assert_eq!(
            error,
            StoreError::Plan(PlanError::DuplicateStepId("step-1".into()))
        );
    }

    #[tokio::test]
    async fn adds_and_removes_steps_one_at_a_time() {
        let db = open().await;
        db.create_plan("plan-1", "方案一").await.unwrap();
        let route = Route {
            template_id: None,
            id: RouteId::from("route-1"),
            name: "路线一".into(),
            enabled: true,
            time_window: None,
            stages: Vec::new(),
        };
        db.save_route("plan-1", &route).await.unwrap();
        let stage = Stage {
            id: StageId::from("stage-1"),
            name: "待录制".into(),
            kind: StageKind::Grind,
            map_name: "元素王座".into(),
            template_id: None,
            steps: Vec::new(),
        };
        db.save_stage("plan-1", "route-1", &stage).await.unwrap();

        let first = Step {
            id: StepId::from("step-1"),
            name: "点击".into(),
            is_ui_operation: false,
            screen_point: None,
            coordinate: Some(Point { x: 1, y: 2 }),
            delay_ms: Some(300),
            input: None,
        };
        let second = Step {
            id: StepId::from("step-2"),
            name: "按键".into(),
            is_ui_operation: false,
            screen_point: None,
            coordinate: None,
            delay_ms: None,
            input: Some(vec![InputEvent::Key {
                key: "F2".into(),
                pressed: true,
            }]),
        };
        db.save_step("plan-1", "route-1", "stage-1", &first)
            .await
            .unwrap();
        db.save_step("plan-1", "route-1", "stage-1", &second)
            .await
            .unwrap();

        let loaded = db.load_plan("plan-1").await.unwrap().unwrap();
        assert_eq!(
            loaded.route_plan.routes[0].stages[0].steps,
            vec![first.clone(), second.clone()]
        );

        let mut moved = first.clone();
        moved.coordinate = Some(Point { x: 9, y: 9 });
        db.save_step("plan-1", "route-1", "stage-1", &moved)
            .await
            .unwrap();
        let loaded = db.load_plan("plan-1").await.unwrap().unwrap();
        assert_eq!(loaded.route_plan.routes[0].stages[0].steps[0], moved);
        assert_eq!(loaded.route_plan.routes[0].stages[0].steps.len(), 2);

        db.delete_step("plan-1", "route-1", "stage-1", "step-1")
            .await
            .unwrap();
        let loaded = db.load_plan("plan-1").await.unwrap().unwrap();
        assert_eq!(loaded.route_plan.routes[0].stages[0].steps, vec![second]);
    }

    #[tokio::test]
    async fn upgrades_legacy_steps_table_with_default_false_ui_operation() {
        let path = std::env::temp_dir().join(format!(
            "shotspace-legacy-steps-{}.sqlite3",
            std::process::id()
        ));
        let _ = std::fs::remove_file(&path);
        let mut plan = sample_plan("plan-1", "方案一");
        plan.route_plan.routes[0].stages[0].steps[0].is_ui_operation = true;
        {
            let db = Database::open(&path).await.unwrap();
            db.save_plan(&plan).await.unwrap();
        }

        let raw = SeaDatabase::connect(file_connect_options(&path))
            .await
            .unwrap();
        raw.execute_unprepared("ALTER TABLE steps DROP COLUMN is_ui_operation")
            .await
            .unwrap();
        drop(raw);

        let db = Database::open(&path).await.unwrap();
        let loaded = db.load_plan("plan-1").await.unwrap().unwrap();
        assert!(
            !loaded.route_plan.routes[0].stages[0].steps[0].is_ui_operation,
            "旧库升级后既有步骤默认按非 UI 操作处理"
        );
        drop(db);
        let _ = std::fs::remove_file(&path);
    }

    #[tokio::test]
    async fn save_step_persists_ui_operation_flag() {
        let db = open().await;
        db.create_plan("plan-1", "方案一").await.unwrap();
        let route = Route {
            template_id: None,
            id: RouteId::from("route-1"),
            name: "路线一".into(),
            enabled: true,
            time_window: None,
            stages: Vec::new(),
        };
        db.save_route("plan-1", &route).await.unwrap();
        let stage = Stage {
            id: StageId::from("stage-1"),
            name: "待录制".into(),
            kind: StageKind::Grind,
            map_name: "元素王座".into(),
            template_id: None,
            steps: Vec::new(),
        };
        db.save_stage("plan-1", "route-1", &stage).await.unwrap();

        let mut step = Step {
            id: StepId::from("step-ui"),
            name: "UI 点击".into(),
            is_ui_operation: true,
            screen_point: None,
            coordinate: Some(Point { x: 10, y: 20 }),
            delay_ms: None,
            input: None,
        };
        db.save_step("plan-1", "route-1", "stage-1", &step)
            .await
            .unwrap();
        let loaded = db.load_plan("plan-1").await.unwrap().unwrap();
        assert_eq!(
            loaded.route_plan.routes[0].stages[0].steps,
            vec![step.clone()]
        );

        step.is_ui_operation = false;
        db.save_step("plan-1", "route-1", "stage-1", &step)
            .await
            .unwrap();
        let loaded = db.load_plan("plan-1").await.unwrap().unwrap();
        assert_eq!(
            loaded.route_plan.routes[0].stages[0].steps[0],
            step
        );
    }

    #[tokio::test]
    async fn save_step_persists_recorded_screen_point() {
        let db = open().await;
        db.create_plan("plan-1", "方案一").await.unwrap();
        let route = Route {
            template_id: None,
            id: RouteId::from("route-1"),
            name: "路线一".into(),
            enabled: true,
            time_window: None,
            stages: Vec::new(),
        };
        db.save_route("plan-1", &route).await.unwrap();
        let stage = Stage {
            id: StageId::from("stage-1"),
            name: "待录制".into(),
            kind: StageKind::Transfer,
            map_name: "盟重省".into(),
            template_id: None,
            steps: Vec::new(),
        };
        db.save_stage("plan-1", "route-1", &stage).await.unwrap();

        let step = Step {
            id: StepId::from("step-ui"),
            name: "弹窗按钮".into(),
            is_ui_operation: true,
            screen_point: Some(Point { x: 800, y: 300 }),
            coordinate: Some(Point { x: 132, y: 152 }),
            delay_ms: None,
            input: None,
        };
        db.save_step("plan-1", "route-1", "stage-1", &step)
            .await
            .unwrap();
        let loaded = db.load_plan("plan-1").await.unwrap().unwrap();
        assert_eq!(
            loaded.route_plan.routes[0].stages[0].steps,
            vec![step]
        );
    }

    #[tokio::test]
    async fn save_step_rejects_invalid_steps() {
        let db = open().await;
        db.create_plan("plan-1", "方案一").await.unwrap();
        let route = Route {
            template_id: None,
            id: RouteId::from("route-1"),
            name: "路线一".into(),
            enabled: true,
            time_window: None,
            stages: Vec::new(),
        };
        db.save_route("plan-1", &route).await.unwrap();
        let stage = Stage {
            id: StageId::from("stage-1"),
            name: "待录制".into(),
            kind: StageKind::Grind,
            map_name: "元素王座".into(),
            template_id: None,
            steps: Vec::new(),
        };
        db.save_stage("plan-1", "route-1", &stage).await.unwrap();

        let empty_id = Step {
            id: StepId::from(""),
            name: "空 ID".into(),
            is_ui_operation: false,
            screen_point: None,
            coordinate: Some(Point { x: 1, y: 2 }),
            delay_ms: None,
            input: None,
        };
        assert_eq!(
            db.save_step("plan-1", "route-1", "stage-1", &empty_id)
                .await
                .unwrap_err(),
            StoreError::Plan(PlanError::EmptyId("步骤"))
        );

        let no_action = Step {
            id: StepId::from("step-1"),
            name: "无动作".into(),
            is_ui_operation: false,
            screen_point: None,
            coordinate: None,
            delay_ms: None,
            input: Some(Vec::new()),
        };
        assert_eq!(
            db.save_step("plan-1", "route-1", "stage-1", &no_action)
                .await
                .unwrap_err(),
            StoreError::Plan(PlanError::StepWithoutAction("step-1".into()))
        );
    }

    #[tokio::test]
    async fn saves_and_reloads_every_section() {
        let db = open().await;
        let plan = sample_plan("plan-1", "方案一");

        db.save_plan(&plan).await.unwrap();

        assert_eq!(db.load_plan("plan-1").await.unwrap(), Some(plan));
    }

    #[tokio::test]
    async fn updates_an_existing_plan_without_duplicating_it() {
        let db = open().await;
        let mut plan = sample_plan("plan-1", "方案一");
        db.save_plan(&plan).await.unwrap();

        plan.name = "方案改".into();
        plan.updated_at = 3_000;
        db.save_plan(&plan).await.unwrap();

        let library = db.load_library().await.unwrap();
        assert_eq!(library.plans.len(), 1);
        assert_eq!(library.plans[0].name, "方案改");
        assert_eq!(library.plans[0].updated_at, 3_000);
    }

    #[tokio::test]
    async fn lists_plans_in_creation_order() {
        let db = open().await;
        db.save_plan(&sample_plan("plan-1", "方案一"))
            .await
            .unwrap();
        db.save_plan(&sample_plan("plan-2", "方案二"))
            .await
            .unwrap();

        let library = db.load_library().await.unwrap();

        assert_eq!(
            library
                .plans
                .iter()
                .map(|plan| plan.id.as_str())
                .collect::<Vec<_>>(),
            vec!["plan-1", "plan-2"]
        );
    }

    #[tokio::test]
    async fn deletes_a_plan_and_all_of_its_rows() {
        let db = open().await;
        db.save_plan(&sample_plan("plan-1", "方案一"))
            .await
            .unwrap();

        assert!(db.delete_plan("plan-1").await.unwrap());
        assert_eq!(db.load_plan("plan-1").await.unwrap(), None);
        assert!(!db.delete_plan("plan-1").await.unwrap());
    }

    #[tokio::test]
    async fn rejects_duplicate_plan_names() {
        let db = open().await;
        db.save_plan(&sample_plan("plan-1", "方案一"))
            .await
            .unwrap();

        let error = db
            .save_plan(&sample_plan("plan-2", "方案一"))
            .await
            .unwrap_err();

        assert_eq!(error, StoreError::DuplicatePlanName("方案一".into()));
    }

    #[tokio::test]
    async fn enforces_the_twenty_plan_limit() {
        let db = open().await;
        for index in 0..MAX_PLANS {
            db.save_plan(&sample_plan(
                &format!("plan-{index}"),
                &format!("方案{index:02}"),
            ))
            .await
            .unwrap();
        }

        let error = db
            .save_plan(&sample_plan("plan-overflow", "溢出方案"))
            .await
            .unwrap_err();

        assert_eq!(error, StoreError::PlanLimit(MAX_PLANS));
    }

    #[tokio::test]
    async fn rejects_an_invalid_plan_before_writing() {
        let db = open().await;
        let mut plan = sample_plan("plan-1", "方案一");
        plan.route_plan
            .routes
            .push(plan.route_plan.routes[0].clone());

        let error = db.save_plan(&plan).await.unwrap_err();

        assert_eq!(
            error,
            StoreError::Plan(PlanError::DuplicateRouteId("route-1".into()))
        );
        assert!(db.load_library().await.unwrap().plans.is_empty());
    }

    #[tokio::test]
    async fn updates_plan_meta_without_touching_sections() {
        let db = open().await;
        let plan = sample_plan("plan-1", "方案一");
        db.save_plan(&plan).await.unwrap();

        db.update_plan_meta("plan-1", "方案二", false)
            .await
            .unwrap();
        let loaded = db.load_plan("plan-1").await.unwrap().unwrap();

        assert_eq!(loaded.name, "方案二");
        assert!(!loaded.enabled);
        assert_eq!(loaded.map_templates, plan.map_templates);
        assert_eq!(loaded.route_plan, plan.route_plan);
        assert_eq!(loaded.window_binding, plan.window_binding);
        assert!(loaded.updated_at >= plan.updated_at);
    }

    #[tokio::test]
    async fn saves_only_the_window_binding() {
        let db = open().await;
        let plan = sample_plan("plan-1", "方案一");
        db.save_plan(&plan).await.unwrap();

        let mut binding = plan.window_binding.clone();
        binding.scan_interval_seconds = 99;
        binding.game_root = None;
        db.save_window_binding("plan-1", &binding).await.unwrap();

        let loaded = db.load_plan("plan-1").await.unwrap().unwrap();
        assert_eq!(loaded.window_binding, binding);
        assert_eq!(loaded.route_plan, plan.route_plan);
        assert_eq!(loaded.map_templates, plan.map_templates);
    }

    #[tokio::test]
    async fn saves_a_template_without_assigning_a_default() {
        let db = open().await;
        let plan = sample_plan("plan-1", "方案一");
        db.save_plan(&plan).await.unwrap();

        let template = MapTemplate {
            id: TemplateId::from("tpl-backup"),
            name: "备用".into(),
            is_default: true,
            inherit_default: true,
            recognition_items: Vec::new(),
            disabled_items: Vec::new(),
        };
        db.save_template("plan-1", &template).await.unwrap();

        let loaded = db.load_plan("plan-1").await.unwrap().unwrap();
        assert_eq!(loaded.map_templates.len(), 2);
        assert!(
            !loaded
                .map_templates
                .iter()
                .find(|item| item.id.as_str() == "tpl-backup")
                .unwrap()
                .is_default
        );
        assert!(
            !loaded
                .map_templates
                .iter()
                .find(|item| item.id.as_str() == "default")
                .unwrap()
                .is_default
        );
    }

    #[tokio::test]
    async fn saves_a_route_and_then_a_stage_without_touching_siblings() {
        let db = open().await;
        let plan = sample_plan("plan-1", "方案一");
        db.save_plan(&plan).await.unwrap();

        let mut route = plan.route_plan.routes[0].clone();
        route.name = "夜间路线".into();
        route.stages[0].steps.pop();
        db.save_route("plan-1", &route).await.unwrap();

        let loaded = db.load_plan("plan-1").await.unwrap().unwrap();
        assert_eq!(loaded.route_plan.routes[0].name, "夜间路线");
        assert_eq!(loaded.route_plan.routes[0].stages[0].steps.len(), 1);

        let mut stage = route.stages[0].clone();
        stage.name = "新环节".into();
        stage.steps[0].coordinate = Some(Point { x: 99, y: 88 });
        db.save_stage("plan-1", "route-1", &stage).await.unwrap();

        let loaded = db.load_plan("plan-1").await.unwrap().unwrap();
        assert_eq!(loaded.route_plan.routes[0].stages[0].name, "新环节");
        assert_eq!(
            loaded.route_plan.routes[0].stages[0].steps[0].coordinate,
            Some(Point { x: 99, y: 88 })
        );
    }

    #[tokio::test]
    async fn deletes_a_stage_route_and_template() {
        let db = open().await;
        let plan = sample_plan("plan-1", "方案一");
        db.save_plan(&plan).await.unwrap();

        let template = MapTemplate {
            id: TemplateId::from("tpl-backup"),
            name: "备用".into(),
            is_default: false,
            inherit_default: true,
            recognition_items: Vec::new(),
            disabled_items: Vec::new(),
        };
        db.save_template("plan-1", &template).await.unwrap();

        db.delete_stage("plan-1", "route-1", "stage-1")
            .await
            .unwrap();
        let loaded = db.load_plan("plan-1").await.unwrap().unwrap();
        assert!(loaded.route_plan.routes[0].stages.is_empty());

        db.delete_route("plan-1", "route-1").await.unwrap();
        let loaded = db.load_plan("plan-1").await.unwrap().unwrap();
        assert!(loaded.route_plan.routes.is_empty());

        db.delete_template("plan-1", "tpl-backup").await.unwrap();
        let loaded = db.load_plan("plan-1").await.unwrap().unwrap();
        assert_eq!(loaded.map_templates.len(), 1);
    }

    #[tokio::test]
    async fn persists_to_a_file_database_with_a_unicode_path() {
        let directory = std::env::temp_dir().join(format!("shotspace-db-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&directory);
        std::fs::create_dir_all(&directory).unwrap();
        let path = directory.join("方案库.sqlite3");

        let database = Database::open(&path).await.unwrap();
        database
            .save_plan(&sample_plan("plan-1", "方案一"))
            .await
            .unwrap();
        drop(database);

        let reopened = Database::open(&path).await.unwrap();
        assert_eq!(
            reopened.load_plan("plan-1").await.unwrap(),
            Some(sample_plan("plan-1", "方案一"))
        );

        let _ = std::fs::remove_dir_all(&directory);
    }

    #[tokio::test]
    async fn saves_loads_overwrites_and_deletes_checkpoints_by_key() {
        let db = open().await;
        let key = CheckpointKey {
            fingerprint: "fp-1".into(),
            plan_id: "plan-1".into(),
        };
        let first = RuntimeCheckpoint {
            plan_id: "plan-1".into(),
            route_id: "route-1".into(),
            stage_id: "stage-1".into(),
            step_index: 0,
            round: 1,
            saved_at: 1_000,
        };
        db.save_checkpoint(&key, &first).await.unwrap();
        assert_eq!(db.load_checkpoint(&key).await.unwrap(), Some(first.clone()));

        let updated = RuntimeCheckpoint {
            plan_id: "plan-1".into(),
            route_id: "route-1".into(),
            stage_id: "stage-2".into(),
            step_index: 2,
            round: 3,
            saved_at: 2_000,
        };
        db.save_checkpoint(&key, &updated).await.unwrap();
        assert_eq!(db.load_checkpoint(&key).await.unwrap(), Some(updated));

        let other_fingerprint = CheckpointKey {
            fingerprint: "fp-2".into(),
            plan_id: "plan-1".into(),
        };
        let other = RuntimeCheckpoint {
            plan_id: "plan-1".into(),
            route_id: "route-2".into(),
            stage_id: "stage-9".into(),
            step_index: 1,
            round: 2,
            saved_at: 3_000,
        };
        db.save_checkpoint(&other_fingerprint, &other)
            .await
            .unwrap();
        assert_eq!(
            db.load_checkpoint(&other_fingerprint).await.unwrap(),
            Some(other.clone())
        );

        let other_plan = CheckpointKey {
            fingerprint: "fp-1".into(),
            plan_id: "plan-2".into(),
        };
        let second_plan = RuntimeCheckpoint {
            plan_id: "plan-2".into(),
            route_id: "route-3".into(),
            stage_id: "stage-5".into(),
            step_index: 0,
            round: 1,
            saved_at: 4_000,
        };
        db.save_checkpoint(&other_plan, &second_plan).await.unwrap();

        assert!(db.delete_checkpoint(&key).await.unwrap());
        assert!(!db.delete_checkpoint(&key).await.unwrap());
        assert_eq!(db.load_checkpoint(&key).await.unwrap(), None);
        assert_eq!(
            db.load_checkpoint(&other_fingerprint).await.unwrap(),
            Some(other)
        );
        assert_eq!(
            db.load_checkpoint(&other_plan).await.unwrap(),
            Some(second_plan)
        );
    }

    #[tokio::test]
    async fn rejects_a_checkpoint_key_that_disagrees_with_the_plan() {
        let db = open().await;
        let key = CheckpointKey {
            fingerprint: "fp-1".into(),
            plan_id: "plan-1".into(),
        };
        let checkpoint = RuntimeCheckpoint {
            plan_id: "plan-2".into(),
            route_id: "route-1".into(),
            stage_id: "stage-1".into(),
            step_index: 0,
            round: 1,
            saved_at: 0,
        };

        assert!(matches!(
            db.save_checkpoint(&key, &checkpoint).await,
            Err(StoreError::InvalidData(_))
        ));
    }

    #[tokio::test]
    async fn deleting_a_plan_deletes_its_checkpoints_only() {
        let db = open().await;
        db.save_plan(&sample_plan("plan-1", "方案一"))
            .await
            .unwrap();
        db.save_plan(&sample_plan("plan-2", "方案二"))
            .await
            .unwrap();
        let key_1 = CheckpointKey {
            fingerprint: "fp-1".into(),
            plan_id: "plan-1".into(),
        };
        let key_2 = CheckpointKey {
            fingerprint: "fp-1".into(),
            plan_id: "plan-2".into(),
        };
        let checkpoint = RuntimeCheckpoint {
            plan_id: "plan-1".into(),
            route_id: "route-1".into(),
            stage_id: "stage-1".into(),
            step_index: 0,
            round: 1,
            saved_at: 0,
        };
        let checkpoint_2 = RuntimeCheckpoint {
            plan_id: "plan-2".into(),
            ..checkpoint.clone()
        };
        db.save_checkpoint(&key_1, &checkpoint).await.unwrap();
        db.save_checkpoint(&key_2, &checkpoint_2).await.unwrap();

        assert!(db.delete_plan("plan-1").await.unwrap());

        assert_eq!(db.load_checkpoint(&key_1).await.unwrap(), None);
        assert_eq!(
            db.load_checkpoint(&key_2).await.unwrap(),
            Some(checkpoint_2)
        );
    }

    #[tokio::test]
    async fn checkpoints_persist_across_database_reopen() {
        let directory =
            std::env::temp_dir().join(format!("shotspace-checkpoint-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&directory);
        std::fs::create_dir_all(&directory).unwrap();
        let path = directory.join("checkpoints.sqlite3");
        let key = CheckpointKey {
            fingerprint: "fp-1".into(),
            plan_id: "plan-1".into(),
        };
        let checkpoint = RuntimeCheckpoint {
            plan_id: "plan-1".into(),
            route_id: "route-1".into(),
            stage_id: "stage-2".into(),
            step_index: 1,
            round: 4,
            saved_at: 9_000,
        };

        let database = Database::open(&path).await.unwrap();
        database.save_checkpoint(&key, &checkpoint).await.unwrap();
        drop(database);

        let reopened = Database::open(&path).await.unwrap();
        assert_eq!(
            reopened.load_checkpoint(&key).await.unwrap(),
            Some(checkpoint)
        );
        let _ = std::fs::remove_dir_all(&directory);
    }

    #[tokio::test]
    async fn loads_all_checkpoints_for_runtime_startup() {
        let db = open().await;
        assert!(db.load_checkpoints().await.unwrap().is_empty());

        let key_1 = CheckpointKey {
            fingerprint: "fp-1".into(),
            plan_id: "plan-1".into(),
        };
        let key_2 = CheckpointKey {
            fingerprint: "fp-2".into(),
            plan_id: "plan-2".into(),
        };
        let checkpoint_1 = RuntimeCheckpoint {
            plan_id: "plan-1".into(),
            route_id: "route-1".into(),
            stage_id: "stage-1".into(),
            step_index: 0,
            round: 1,
            saved_at: 10,
        };
        let checkpoint_2 = RuntimeCheckpoint {
            plan_id: "plan-2".into(),
            route_id: "route-2".into(),
            stage_id: "stage-2".into(),
            step_index: 1,
            round: 2,
            saved_at: 20,
        };
        db.save_checkpoint(&key_1, &checkpoint_1).await.unwrap();
        db.save_checkpoint(&key_2, &checkpoint_2).await.unwrap();

        let mut loaded = db.load_checkpoints().await.unwrap();
        loaded.sort_by(|left, right| left.0.fingerprint.cmp(&right.0.fingerprint));
        assert_eq!(loaded, vec![(key_1, checkpoint_1), (key_2, checkpoint_2)]);
    }
}
