//! 方案持久化：SeaORM 实体 + SQLite。

use std::path::Path;

use sea_orm::{
    ActiveModelTrait, ConnectOptions, Database as SeaDatabase, DatabaseConnection, DbErr,
    EntityTrait, PaginatorTrait, QueryOrder, Set, SqlErr,
};
use thiserror::Error;

use crate::entity::plan as plan_entity;
use crate::plan::{MAX_PLANS, Plan, PlanError, PlanLibrary};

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
}

impl From<DbErr> for StoreError {
    fn from(error: DbErr) -> Self {
        Self::Database(error.to_string())
    }
}

/// 方案库的 SQLite 存储。
pub struct Database {
    db: DatabaseConnection,
}

async fn ensure_schema(db: &DatabaseConnection) -> Result<(), DbErr> {
    db.get_schema_builder()
        .register(plan_entity::Entity)
        .sync(db)
        .await?;
    Ok(())
}

fn sqlite_url(path: &Path) -> String {
    format!(
        "sqlite://{}?mode=rwc",
        path.to_string_lossy().replace('\\', "/")
    )
}

fn connect_options(url: impl Into<String>) -> ConnectOptions {
    let mut options = ConnectOptions::new(url);
    options.max_connections(1);
    options
}

fn decode(row: plan_entity::Model) -> Result<Plan, StoreError> {
    serde_json::from_str(&row.plan_json).map_err(|error| StoreError::Json(error.to_string()))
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

impl Database {
    /// 打开（或创建）指定路径的方案库。
    pub async fn open(path: &Path) -> Result<Self, StoreError> {
        let db = SeaDatabase::connect(connect_options(sqlite_url(path))).await?;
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

    /// 按方案库顺序读取全部方案。
    pub async fn load_library(&self) -> Result<PlanLibrary, StoreError> {
        let rows = plan_entity::Entity::find()
            .order_by_asc(plan_entity::COLUMN.position)
            .all(&self.db)
            .await?;
        let plans = rows
            .into_iter()
            .map(decode)
            .collect::<Result<Vec<_>, _>>()?;
        Ok(PlanLibrary { plans })
    }

    /// 读取单个方案。
    pub async fn load_plan(&self, id: &str) -> Result<Option<Plan>, StoreError> {
        plan_entity::Entity::find_by_id(id.to_owned())
            .one(&self.db)
            .await?
            .map(decode)
            .transpose()
    }

    /// 新增或更新方案；新方案追加到方案库末尾。
    pub async fn save_plan(&self, plan: &Plan) -> Result<(), StoreError> {
        plan.validate()?;
        let json =
            serde_json::to_string(plan).map_err(|error| StoreError::Json(error.to_string()))?;

        if let Some(row) = plan_entity::Entity::find_by_id(plan.id.0.clone())
            .one(&self.db)
            .await?
        {
            let mut active: plan_entity::ActiveModel = row.into();
            active.name = Set(plan.name.clone());
            active.enabled = Set(plan.enabled);
            active.plan_json = Set(json);
            active.updated_at = Set(plan.updated_at);
            active
                .update(&self.db)
                .await
                .map_err(|error| map_write_error(plan, error))?;
            return Ok(());
        }

        let count = plan_entity::Entity::find().count(&self.db).await?;
        if count as usize >= MAX_PLANS {
            return Err(StoreError::PlanLimit(MAX_PLANS));
        }
        let position = plan_entity::Entity::find()
            .order_by_desc(plan_entity::COLUMN.position)
            .one(&self.db)
            .await?
            .map_or(0, |row| row.position + 1);

        plan_entity::ActiveModel {
            id: Set(plan.id.0.clone()),
            name: Set(plan.name.clone()),
            enabled: Set(plan.enabled),
            position: Set(position),
            plan_json: Set(json),
            created_at: Set(plan.created_at),
            updated_at: Set(plan.updated_at),
            ..Default::default()
        }
        .insert(&self.db)
        .await
        .map_err(|error| map_write_error(plan, error))?;
        Ok(())
    }

    /// 删除方案；返回是否真的删除了记录。
    pub async fn delete_plan(&self, id: &str) -> Result<bool, StoreError> {
        let result = plan_entity::Entity::delete_by_id(id.to_owned())
            .exec(&self.db)
            .await?;
        Ok(result.rows_affected > 0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn open() -> Database {
        Database::open_in_memory().await.unwrap()
    }

    fn sample_plan(id: &str, name: &str) -> Plan {
        let mut plan = Plan::new(id, name);
        plan.created_at = 1_000;
        plan.updated_at = 2_000;
        plan
    }

    #[tokio::test]
    async fn saves_and_reloads_a_plan() {
        let store = open().await;
        let plan = sample_plan("plan-1", "方案一");

        store.save_plan(&plan).await.unwrap();
        let loaded = store.load_plan("plan-1").await.unwrap();

        assert_eq!(loaded, Some(plan));
    }

    #[tokio::test]
    async fn updates_an_existing_plan_without_duplicating_it() {
        let store = open().await;
        let mut plan = sample_plan("plan-1", "方案一");
        store.save_plan(&plan).await.unwrap();

        plan.name = "方案改".into();
        plan.updated_at = 3_000;
        store.save_plan(&plan).await.unwrap();

        let library = store.load_library().await.unwrap();
        assert_eq!(library.plans.len(), 1);
        assert_eq!(library.plans[0].name, "方案改");
        assert_eq!(library.plans[0].updated_at, 3_000);
    }

    #[tokio::test]
    async fn lists_plans_in_creation_order() {
        let store = open().await;
        store
            .save_plan(&sample_plan("plan-1", "方案一"))
            .await
            .unwrap();
        store
            .save_plan(&sample_plan("plan-2", "方案二"))
            .await
            .unwrap();

        let library = store.load_library().await.unwrap();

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
    async fn deletes_a_plan() {
        let store = open().await;
        store
            .save_plan(&sample_plan("plan-1", "方案一"))
            .await
            .unwrap();

        assert!(store.delete_plan("plan-1").await.unwrap());
        assert_eq!(store.load_plan("plan-1").await.unwrap(), None);
        assert!(!store.delete_plan("plan-1").await.unwrap());
    }

    #[tokio::test]
    async fn rejects_duplicate_plan_names() {
        let store = open().await;
        store
            .save_plan(&sample_plan("plan-1", "方案一"))
            .await
            .unwrap();

        let error = store
            .save_plan(&sample_plan("plan-2", "方案一"))
            .await
            .unwrap_err();

        assert_eq!(error, StoreError::DuplicatePlanName("方案一".into()));
    }

    #[tokio::test]
    async fn enforces_the_twenty_plan_limit() {
        let store = open().await;
        for index in 0..MAX_PLANS {
            store
                .save_plan(&sample_plan(
                    &format!("plan-{index}"),
                    &format!("方案{index:02}"),
                ))
                .await
                .unwrap();
        }

        let error = store
            .save_plan(&sample_plan("plan-overflow", "溢出方案"))
            .await
            .unwrap_err();

        assert_eq!(error, StoreError::PlanLimit(MAX_PLANS));
    }

    #[tokio::test]
    async fn rejects_an_invalid_plan() {
        let store = open().await;

        let error = store
            .save_plan(&sample_plan("plan-short", "短"))
            .await
            .unwrap_err();

        assert_eq!(error, StoreError::Plan(PlanError::PlanNameLength));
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
}
