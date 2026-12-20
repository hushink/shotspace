//! 密钥生成工具的 SQLite 授权存储。

use std::collections::HashSet;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use chrono::{Local, NaiveDate, NaiveDateTime};
use sea_orm::{
    ActiveModelTrait, ConnectOptions, ConnectionTrait, Database as SeaDatabase, DatabaseConnection,
    DbErr, EntityTrait, QueryFilter, QueryOrder, Set, SqlErr, TransactionTrait,
};
use serde::{Deserialize, Serialize};

use crate::entity::{app_meta, customer, license};
use crate::models::{
    Customer, IssueLicenseInput, IssueLicenseResult, LicenseKey, SaveSnapshotInput, Snapshot, Stats,
};

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct StoreEnvelope {
    schema_version: u32,
    exported_at: String,
    snapshot: Snapshot,
}

pub struct Database {
    db: DatabaseConnection,
}

async fn ensure_schema(db: &DatabaseConnection) -> Result<(), DbErr> {
    db.get_schema_builder()
        .register(customer::Entity)
        .register(license::Entity)
        .register(app_meta::Entity)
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

fn db_error(error: DbErr) -> String {
    error.to_string()
}

fn customer_from_model(model: customer::Model) -> Customer {
    Customer {
        id: model.id,
        code: model.code,
        name: model.name,
        contact_type: model.contact_type,
        contact: model.contact,
        backup: model.backup,
        gender: model.gender,
        age: model.age,
        region: model.region,
        game_account: model.game_account,
        server: model.server,
        role: model.role,
        note: model.note,
        tags: serde_json::from_str(&model.tags).unwrap_or_default(),
        first_purchase: model.first_purchase,
        last_sold: model.last_sold,
        purchased_count: 0,
        active_count: 0,
        status: "未购".into(),
    }
}

fn license_from_model(model: license::Model, current: NaiveDateTime) -> LicenseKey {
    LicenseKey {
        id: model.id,
        serial: model.serial,
        plan: model.plan,
        days: model.days as u32,
        windows: model.windows as u32,
        machine: model.machine,
        customer_id: model.customer_id,
        sold_at: model.sold_at,
        status: status_for(&model.expires, current),
        expires: model.expires,
        note: model.note,
    }
}

fn now_string() -> String {
    Local::now()
        .format("%Y-%m-%d %H:%M:%S%.3f")
        .to_string()
}

fn parse_date(value: &str) -> Result<NaiveDate, String> {
    NaiveDate::parse_from_str(value.get(..10).unwrap_or(value), "%Y-%m-%d")
        .map_err(|_| format!("日期格式无效：{value}"))
}

fn parse_datetime(value: &str, is_end: bool) -> Result<NaiveDateTime, String> {
    for format in ["%Y-%m-%dT%H:%M:%S", "%Y-%m-%d %H:%M:%S"] {
        if let Ok(date_time) = NaiveDateTime::parse_from_str(value, format) {
            return Ok(date_time);
        }
    }
    let date = parse_date(value)?;
    if value.len() != 10 {
        return Err(format!("时间格式无效：{value}"));
    }
    Ok(if is_end {
        date.and_hms_opt(23, 59, 59).unwrap()
    } else {
        date.and_hms_opt(0, 0, 0).unwrap()
    })
}

fn status_for(expires: &str, current: NaiveDateTime) -> String {
    let expires_at = parse_datetime(expires, true).unwrap_or(NaiveDateTime::MIN);
    let remaining = (expires_at.date() - current.date()).num_days();
    if expires_at < current {
        "已过期".into()
    } else if remaining <= 7 {
        "即将到期".into()
    } else {
        "在售中".into()
    }
}

fn serial_shape_ok(serial: &str) -> bool {
    if serial.starts_with("SS2.") {
        return serial.len() <= 1024 && serial.split('.').count() == 3;
    }
    let compact: String = serial.chars().filter(|ch| *ch != '-').collect();
    compact.len() == license_core::SERIAL_HEX_LEN
        && compact.chars().all(|ch| ch.is_ascii_hexdigit())
}

fn nonce_for(customer_id: &str, attempt: u16) -> u16 {
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_nanos() as u64)
        .unwrap_or_default();
    let mut hash = 0xcbf29ce484222325u64;
    for byte in customer_id.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    (stamp ^ hash) as u16 ^ attempt
}

fn issue_serial(
    days: u32,
    windows: u32,
    expires: &str,
    machine: &str,
    nonce: u16,
    starts_at: Option<NaiveDateTime>,
) -> Result<String, String> {
    let expires_on = parse_date(expires)?;
    let plan_kind = if starts_at.is_some() {
        license_core::PlanKind::Pro
    } else {
        license_core::plan_for_days(days.min(u32::from(u16::MAX)) as u16)
    };
    let seed = issuer_seed()?;
    license_core::signed::issue(
        &seed,
        &license_core::signed::Claims {
            version: 2,
            plan: plan_kind,
            windows: windows as u8,
            starts_on: starts_at.map(|value| value.date()),
            starts_at,
            expires_on,
            expires_at: starts_at.map(|_| parse_datetime(expires, true)).transpose()?,
            nonce: u64::from(nonce),
            device: if machine.trim().is_empty() {
                "DEMO-UNBOUND".into()
            } else {
                machine.trim().to_ascii_uppercase()
            },
        },
    )
    .map_err(|error| error.to_string())
}

#[cfg(test)]
fn issuer_seed() -> Result<Vec<u8>, String> {
    Ok(vec![7; 32])
}

#[cfg(not(test))]
fn issuer_seed() -> Result<Vec<u8>, String> {
    let path = std::env::var_os("SHOTSPACE_LICENSE_PRIVATE_KEY")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| {
            if let Some(portable_seed) = std::env::current_exe()
                .ok()
                .and_then(|exe| exe.parent().map(|dir| dir.join("issuer/seed.hex")))
                .filter(|path| path.is_file())
            {
                return portable_seed;
            }
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../../tmp/license-issuer/seed.hex")
        });
    let seed = std::fs::read_to_string(&path)
        .map_err(|_| "签发私钥未配置：请设置 SHOTSPACE_LICENSE_PRIVATE_KEY".to_string())?;
    let bytes = hex::decode(seed.trim()).map_err(|_| "签发私钥格式无效".to_string())?;
    if bytes.len() != 32 {
        return Err("签发私钥长度无效".into());
    }
    if license_core::signed::public_key_from_seed(&bytes).map_err(|e| e.to_string())?
        != license_core::signed::public_key()
    {
        return Err("签发私钥与客户端公钥不匹配".into());
    }
    Ok(bytes)
}

fn seed_customers() -> Vec<Customer> {
    let customer = |id: &str,
                    code: &str,
                    name: &str,
                    contact_type: &str,
                    contact: &str,
                    backup: &str,
                    gender: &str,
                    age: &str,
                    region: &str,
                    game_account: &str,
                    server: &str,
                    role: &str,
                    note: &str,
                    tags: &[&str],
                    first_purchase: &str,
                    last_sold: &str| Customer {
        id: id.into(),
        code: code.into(),
        name: name.into(),
        contact_type: contact_type.into(),
        contact: contact.into(),
        backup: backup.into(),
        gender: gender.into(),
        age: age.into(),
        region: region.into(),
        game_account: game_account.into(),
        server: server.into(),
        role: role.into(),
        note: note.into(),
        tags: tags.iter().map(|tag| (*tag).to_string()).collect(),
        first_purchase: first_purchase.into(),
        last_sold: last_sold.into(),
        purchased_count: 0,
        active_count: 0,
        status: "未购".into(),
    };

    vec![
        customer(
            "c1",
            "C-0047",
            "老张",
            "微信",
            "wx_laozhang",
            "QQ 8845-1123",
            "男",
            "32",
            "浙江 · 杭州 · GMT+8",
            "zhang_1988",
            "43 区 · 怀旧",
            "战天",
            "客诉补发，走微信；交付前先确认机器码。",
            &["售后", "渠道 A", "老客户"],
            "2025-09-18 20:10",
            "2025-11-20 21:04",
        ),
        customer(
            "c2",
            "C-0052",
            "阿凯",
            "QQ",
            "8845-1123",
            "微信 akai_88",
            "男",
            "28",
            "广东 · 深圳 · GMT+8",
            "akai_777",
            "45 区 · 烈焰",
            "阿凯",
            "老客户，走 QQ，回复较慢，交付后记得提醒验签。",
            &["渠道 B", "老客户"],
            "2025-10-02 14:10",
            "2025-11-21 09:30",
        ),
        customer(
            "c3",
            "C-0061",
            "夜风",
            "微信",
            "yefeng_88",
            "电话 139****4421",
            "男",
            "26",
            "江苏 · 南京 · GMT+8",
            "yefeng",
            "38 区 · 怀旧",
            "夜风",
            "偏好 PRO 365，续费前一周提醒。",
            &["渠道 A"],
            "2025-11-01 19:20",
            "2025-11-22 09:40",
        ),
        customer(
            "c4",
            "C-0038",
            "小七",
            "淘宝",
            "小七工作室",
            "QQ 7712-9034",
            "女",
            "30",
            "浙江 · 杭州 · GMT+8",
            "xiaoqi",
            "42 区 · 怀旧",
            "小七",
            "淘宝店渠道，批量采购，需统一交付 CSV。",
            &["渠道 A", "老客户"],
            "2025-08-08 11:00",
            "2025-10-28 18:03",
        ),
        customer(
            "c5",
            "C-0021",
            "老李",
            "微信",
            "lilaoban",
            "电话 137****8890",
            "男",
            "41",
            "湖南 · 长沙 · GMT+8",
            "lilaoban",
            "36 区 · 经典",
            "老李",
            "老客户，已过期未续费，可回访。",
            &["老客户"],
            "2025-09-18 20:10",
            "2025-11-01 10:20",
        ),
        customer(
            "c6",
            "C-0058",
            "半城",
            "QQ",
            "2237-8890",
            "微信 bancheng_6",
            "男",
            "29",
            "四川 · 成都 · GMT+8",
            "bancheng",
            "41 区 · 烈焰",
            "半城",
            "渠道 B，偏好 5 窗口。",
            &["渠道 B"],
            "2025-10-12 16:40",
            "2025-11-22 10:02",
        ),
        customer(
            "c7",
            "C-0044",
            "云中",
            "微信",
            "yunzhong",
            "QQ 5127-8801",
            "男",
            "34",
            "福建 · 厦门 · GMT+8",
            "yunzhong",
            "40 区 · 怀旧",
            "云中",
            "微信联系，偏好夜间交付。",
            &["渠道 A"],
            "2025-10-30 21:20",
            "2025-11-15 16:20",
        ),
        customer(
            "c8",
            "C-0012",
            "无名",
            "电话",
            "138****2077",
            "",
            "保密",
            "",
            "未知",
            "wuming",
            "37 区 · 经典",
            "无名",
            "早期客户，仅留电话。",
            &[],
            "2025-08-02 11:00",
            "2025-08-02 11:00",
        ),
    ]
    .into_iter()
    .take(2)
    .collect()
}

fn seed_keys() -> Result<Vec<LicenseKey>, String> {
    if issuer_seed().is_err() {
        return Ok(Vec::new());
    }
    let specs: [(&str, u32, u32, &str, &str, &str, &str, &str); 8] = [
        (
            "日期授权",
            365,
            5,
            "4F2A-91C7-BD30-8E55",
            "c1",
            "2025-11-20 21:04",
            "2026-11-20",
            "客诉补发",
        ),
        (
            "PRO 365",
            365,
            5,
            "C2B7-41F0-9A3D-4E10",
            "c3",
            "2025-11-22 09:40",
            "2026-11-22",
            "",
        ),
        (
            "日期授权",
            30,
            1,
            "9C71-77B4-2C09-21D0",
            "c2",
            "2025-11-19 09:12",
            "2025-12-20",
            "",
        ),
        (
            "渠道A 365",
            365,
            5,
            "8B31-2D6C-88B1-04FA",
            "c1",
            "2024-11-18 15:40",
            "2025-11-18",
            "",
        ),
        (
            "BASIC 30",
            30,
            1,
            "",
            "c5",
            "2025-11-01 10:20",
            "2025-11-30",
            "",
        ),
        (
            "PRO 365",
            365,
            5,
            "2B6E-19AA-3B82-77A1",
            "c1",
            "2025-10-28 18:03",
            "2026-11-15",
            "",
        ),
        (
            "试用 7",
            7,
            1,
            "9C71-5D31-9E44-21D0",
            "c2",
            "2025-11-21 09:30",
            "2025-11-28",
            "",
        ),
        (
            "PRO 365",
            365,
            5,
            "5D31-80C1-4D77-9E44",
            "c6",
            "2025-11-20 09:40",
            "2026-11-20",
            "",
        ),
    ];

    specs
        .iter()
        .enumerate()
        .filter(|(index, _)| *index == 0 || *index == 2)
        .map(
            |(index, (plan, days, windows, machine, customer, sold_at, expires, note))| {
                let serial =
                    issue_serial(*days, *windows, expires, machine, (index as u16 + 1) * 7919, None)?;
                Ok(LicenseKey {
                    id: serial.clone(),
                    serial,
                    plan: (*plan).into(),
                    days: *days,
                    windows: *windows,
                    machine: (*machine).into(),
                    customer_id: (*customer).into(),
                    sold_at: (*sold_at).into(),
                    expires: (*expires).into(),
                    status: String::new(),
                    note: (*note).into(),
                })
            },
        )
        .collect()
}

async fn insert_customer<C>(db: &C, customer: &Customer, position: i64) -> Result<(), DbErr>
where
    C: ConnectionTrait,
{
    let timestamp = now_string();
    let tags = serde_json::to_string(&customer.tags)
        .map_err(|error| DbErr::Custom(format!("客户标签序列化失败：{error}")))?;
    customer::ActiveModel {
        id: Set(customer.id.clone()),
        code: Set(customer.code.clone()),
        name: Set(customer.name.clone()),
        contact_type: Set(customer.contact_type.clone()),
        contact: Set(customer.contact.clone()),
        backup: Set(customer.backup.clone()),
        gender: Set(customer.gender.clone()),
        age: Set(customer.age.clone()),
        region: Set(customer.region.clone()),
        game_account: Set(customer.game_account.clone()),
        server: Set(customer.server.clone()),
        role: Set(customer.role.clone()),
        note: Set(customer.note.clone()),
        tags: Set(tags),
        first_purchase: Set(customer.first_purchase.clone()),
        last_sold: Set(customer.last_sold.clone()),
        position: Set(position),
        created_at: Set(timestamp.clone()),
        updated_at: Set(timestamp),
        ..Default::default()
    }
    .insert(db)
    .await?;
    Ok(())
}

async fn insert_license<C>(db: &C, key: &LicenseKey) -> Result<(), DbErr>
where
    C: ConnectionTrait,
{
    license::ActiveModel {
        id: Set(key.id.clone()),
        serial: Set(key.serial.clone()),
        plan: Set(key.plan.clone()),
        days: Set(i64::from(key.days)),
        windows: Set(i64::from(key.windows)),
        machine: Set(key.machine.clone()),
        customer_id: Set(key.customer_id.clone()),
        sold_at: Set(key.sold_at.clone()),
        expires: Set(key.expires.clone()),
        note: Set(key.note.clone()),
        created_at: Set(now_string()),
        ..Default::default()
    }
    .insert(db)
    .await?;
    Ok(())
}

impl Database {
    pub async fn open(path: &Path) -> Result<Self, String> {
        let db = SeaDatabase::connect(connect_options(sqlite_url(path)))
            .await
            .map_err(db_error)?;
        Self::from_connection(db).await
    }

    #[cfg(test)]
    pub async fn open_in_memory() -> Result<Self, String> {
        let db = SeaDatabase::connect(connect_options("sqlite::memory:"))
            .await
            .map_err(db_error)?;
        Self::from_connection(db).await
    }

    async fn from_connection(db: DatabaseConnection) -> Result<Self, String> {
        ensure_schema(&db).await.map_err(db_error)?;
        let database = Self { db };
        database.seed_if_empty().await?;
        Ok(database)
    }

    async fn seed_if_empty(&self) -> Result<(), String> {
        if app_meta::Entity::find_by_id("seeded")
            .one(&self.db)
            .await
            .map_err(db_error)?
            .is_some()
        {
            return Ok(());
        }

        let customers = seed_customers();
        let keys = seed_keys()?;
        let transaction = self.db.begin().await.map_err(db_error)?;
        for (index, customer) in customers.iter().enumerate() {
            insert_customer(&transaction, customer, index as i64)
                .await
                .map_err(db_error)?;
        }
        for key in &keys {
            insert_license(&transaction, key).await.map_err(db_error)?;
        }
        app_meta::ActiveModel {
            key: Set("seeded".into()),
            value: Set("1".into()),
            ..Default::default()
        }
        .insert(&transaction)
        .await
        .map_err(db_error)?;
        transaction.commit().await.map_err(db_error)?;
        Ok(())
    }

    pub async fn snapshot(&self) -> Result<Snapshot, String> {
        let current = Local::now().naive_local();
        let month_prefix = current.format("%Y-%m").to_string();

        let customer_rows = customer::Entity::find()
            .order_by_asc(customer::COLUMN.position)
            .order_by_asc(customer::COLUMN.id)
            .all(&self.db)
            .await
            .map_err(db_error)?;
        let key_rows = license::Entity::find()
            .order_by_desc(license::COLUMN.sold_at)
            .order_by_desc(license::COLUMN.id)
            .all(&self.db)
            .await
            .map_err(db_error)?;

        let mut customers = customer_rows
            .into_iter()
            .map(customer_from_model)
            .collect::<Vec<_>>();
        let keys = key_rows
            .into_iter()
            .map(|row| license_from_model(row, current))
            .collect::<Vec<_>>();

        for customer in &mut customers {
            let owned: Vec<&LicenseKey> = keys
                .iter()
                .filter(|key| key.customer_id == customer.id)
                .collect();
            customer.purchased_count = owned.len() as u32;
            customer.active_count =
                owned.iter().filter(|key| key.status != "已过期").count() as u32;
            customer.status = if owned.is_empty() {
                "未购".into()
            } else if owned.iter().any(|key| key.status == "在售中") {
                "在售中".into()
            } else if owned.iter().any(|key| key.status == "即将到期") {
                "即将到期".into()
            } else {
                "已过期".into()
            };
            if let Some(last) = owned.iter().map(|key| key.sold_at.as_str()).max() {
                customer.last_sold = last.to_string();
            }
        }

        let expiring_customers = customers
            .iter()
            .filter(|customer| {
                keys.iter()
                    .any(|key| key.customer_id == customer.id && key.status == "即将到期")
            })
            .count() as u32;

        let stats = Stats {
            total_keys: keys.len() as u32,
            active_keys: keys.iter().filter(|key| key.status != "已过期").count() as u32,
            expiring_keys: keys.iter().filter(|key| key.status == "即将到期").count() as u32,
            expired_keys: keys.iter().filter(|key| key.status == "已过期").count() as u32,
            total_customers: customers.len() as u32,
            new_customers: customers
                .iter()
                .filter(|customer| customer.first_purchase.starts_with(&month_prefix))
                .count() as u32,
            repeat_customers: customers
                .iter()
                .filter(|customer| customer.purchased_count >= 2)
                .count() as u32,
            expiring_customers,
        };

        Ok(Snapshot {
            customers,
            keys,
            stats,
        })
    }

    pub async fn save_snapshot(&self, input: &SaveSnapshotInput) -> Result<Snapshot, String> {
        let mut customer_ids = HashSet::new();
        for customer in &input.customers {
            if customer.id.trim().is_empty() || !customer_ids.insert(customer.id.clone()) {
                return Err("客户编号重复或为空".into());
            }
        }

        let mut serials = HashSet::new();
        for key in &input.keys {
            if key.id.trim().is_empty() || key.serial.trim().is_empty() {
                return Err("密钥编号不能为空".into());
            }
            if !serial_shape_ok(&key.serial) {
                return Err(format!("密钥格式无效：{}", key.serial));
            }
            if !serials.insert(key.serial.clone()) {
                return Err(format!("密钥序列号重复：{}", key.serial));
            }
            if !customer_ids.contains(&key.customer_id) {
                return Err(format!("密钥引用了不存在的客户：{}", key.customer_id));
            }
        }

        let transaction = self.db.begin().await.map_err(db_error)?;
        license::Entity::delete_many()
            .exec(&transaction)
            .await
            .map_err(db_error)?;
        customer::Entity::delete_many()
            .exec(&transaction)
            .await
            .map_err(db_error)?;
        for (index, customer) in input.customers.iter().enumerate() {
            insert_customer(&transaction, customer, index as i64)
                .await
                .map_err(db_error)?;
        }
        for key in &input.keys {
            insert_license(&transaction, key).await.map_err(db_error)?;
        }
        transaction.commit().await.map_err(db_error)?;
        self.snapshot().await
    }

    pub async fn issue_license(
        &self,
        input: &IssueLicenseInput,
    ) -> Result<IssueLicenseResult, String> {
        let customer_id = input.customer_id.trim();
        let machine = input.machine.trim();
        if customer_id.is_empty() {
            return Err("请选择客户".into());
        }
        if machine.is_empty() {
            return Err("请填写机器码".into());
        }
        if !license_core::signed::valid_device_code(machine) {
            return Err("机器码格式无效，请从客户端授权页复制".into());
        }
        let start = parse_datetime(input.start.trim(), false)?;
        let expires_at = parse_datetime(input.end.trim(), true)?;
        let days = expires_at.date().signed_duration_since(start.date()).num_days() + 1;
        if expires_at < start || !(1..=3650).contains(&days) {
            return Err("结束时间不得早于开始时间，且有效期需在 1 到 3650 天之间".into());
        }
        if expires_at < Local::now().naive_local() {
            return Err("结束时间不能早于当前时间".into());
        }
        let days = days as u32;
        let expires = expires_at.format("%Y-%m-%d %H:%M:%S").to_string();
        let sold_at = now_string();
        let plan = "日期授权".to_string();
        let note = input.note.trim().to_string();

        let customer_exists = customer::Entity::find_by_id(customer_id.to_owned())
            .one(&self.db)
            .await
            .map_err(db_error)?
            .is_some();
        if !customer_exists {
            return Err("客户不存在".into());
        }

        let mut key = None;
        for attempt in 0..16u16 {
            let serial = issue_serial(
                days,
                5,
                &expires,
                machine,
                nonce_for(customer_id, attempt),
                Some(start),
            )?;
            let candidate = LicenseKey {
                id: serial.clone(),
                serial,
                plan: plan.clone(),
                days,
                windows: 5,
                machine: machine.to_string(),
                customer_id: customer_id.to_string(),
                sold_at: sold_at.clone(),
                expires: expires.clone(),
                status: String::new(),
                note: note.clone(),
            };
            match insert_license(&self.db, &candidate).await {
                Ok(()) => {
                    key = Some(candidate);
                    break;
                }
                Err(error)
                    if error
                        .sql_err()
                        .is_some_and(|sql| matches!(sql, SqlErr::UniqueConstraintViolation(_))) =>
                {
                    continue;
                }
                Err(error) => return Err(error.to_string()),
            }
        }
        let key = key.ok_or_else(|| "无法生成唯一的序列号，请重试".to_string())?;

        let snapshot = self.snapshot().await?;
        let key = snapshot
            .keys
            .iter()
            .find(|item| item.serial == key.serial)
            .cloned()
            .ok_or_else(|| "密钥写入失败".to_string())?;
        Ok(IssueLicenseResult { snapshot, key })
    }

    pub async fn delete_license(&self, id: &str) -> Result<Snapshot, String> {
        license::Entity::delete_by_id(id.to_owned())
            .exec(&self.db)
            .await
            .map_err(db_error)?;
        self.snapshot().await
    }

    pub async fn delete_customer(&self, id: &str) -> Result<Snapshot, String> {
        let transaction = self.db.begin().await.map_err(db_error)?;
        license::Entity::delete_many()
            .filter(license::COLUMN.customer_id.eq(id))
            .exec(&transaction)
            .await
            .map_err(db_error)?;
        customer::Entity::delete_by_id(id.to_owned())
            .exec(&transaction)
            .await
            .map_err(db_error)?;
        transaction.commit().await.map_err(db_error)?;
        self.snapshot().await
    }

    pub async fn export_store(&self) -> Result<String, String> {
        let snapshot = self.snapshot().await?;
        let envelope = StoreEnvelope {
            schema_version: 1,
            exported_at: now_string(),
            snapshot,
        };
        serde_json::to_string_pretty(&envelope).map_err(|error| error.to_string())
    }

    pub async fn import_store(&self, json: &str) -> Result<Snapshot, String> {
        let value: serde_json::Value =
            serde_json::from_str(json).map_err(|error| format!("密钥库 JSON 无效：{error}"))?;
        let snapshot_value = value.get("snapshot").cloned().unwrap_or(value);
        let snapshot: Snapshot = serde_json::from_value(snapshot_value)
            .map_err(|error| format!("密钥库内容无效：{error}"))?;
        self.save_snapshot(&SaveSnapshotInput {
            customers: snapshot.customers,
            keys: snapshot.keys,
        })
        .await
    }

    pub fn verify_serial(
        &self,
        serial: &str,
        machine_id: &str,
    ) -> Result<license_core::signed::Claims, String> {
        #[cfg(test)]
        let result = license_core::signed::verify_with_key_at(
            serial,
            &license_core::signed::public_key_from_seed(&issuer_seed()?)
                .map_err(|e| e.to_string())?,
            Local::now().naive_local(),
        )
        .and_then(|claims| {
            if license_core::signed::device_matches(&claims.device, machine_id) {
                Ok(claims)
            } else {
                Err(license_core::LicenseError::MachineMismatch)
            }
        });
        #[cfg(not(test))]
        let result = license_core::signed::verify_for_device_at(
            serial, machine_id, Local::now().naive_local()
        );
        result.map_err(|error| error.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn open() -> Database {
        Database::open_in_memory().await.unwrap()
    }

    #[tokio::test]
    async fn seeds_a_demo_store() {
        let snapshot = open().await.snapshot().await.unwrap();
        assert_eq!(snapshot.customers.len(), 2);
        assert_eq!(snapshot.keys.len(), 2);
        assert_eq!(snapshot.stats.total_customers, 2);
        assert_eq!(snapshot.stats.total_keys, 2);
        assert!(
            snapshot
                .keys
                .iter()
                .all(|key| key.serial.starts_with("SS2."))
        );
    }

    #[tokio::test]
    async fn issues_a_signed_license_and_persists_it() {
        let db = open().await;
        let before = db.snapshot().await.unwrap();
        let result = db
            .issue_license(&IssueLicenseInput {
                customer_id: "c1".into(),
                start: "2026-12-01".into(),
                end: "2027-11-30".into(),
                machine: "SS-AAAA-BBBB-CCCC-DDDD-1111-2222-3333-4444".into(),
                note: "unit test".into(),
            })
            .await
            .unwrap();

        assert_eq!(result.key.days, 365);
        assert_eq!(
            result.snapshot.stats.total_keys,
            before.stats.total_keys + 1
        );
        assert!(result.key.serial.starts_with("SS2."));

        let claims = db
            .verify_serial(
                &result.key.serial,
                "SS-AAAA-BBBB-CCCC-DDDD-1111-2222-3333-4444",
            )
            .unwrap();
        assert_eq!(claims.windows, 5);
        assert_eq!(claims.starts_on, NaiveDate::from_ymd_opt(2026, 12, 1));
        assert_eq!(
            claims.expires_on,
            NaiveDate::from_ymd_opt(2027, 11, 30).unwrap()
        );

        let reloaded = db.snapshot().await.unwrap();
        assert!(
            reloaded
                .keys
                .iter()
                .any(|key| key.serial == result.key.serial)
        );
    }

    #[tokio::test]
    async fn signs_exact_start_and_end_times() {
        let db = open().await;
        let result = db.issue_license(&IssueLicenseInput {
            customer_id: "c1".into(),
            start: "2030-02-03T04:05:06".into(),
            end: "2030-02-04T23:59:59".into(),
            machine: "SS-AAAA-BBBB-CCCC-DDDD-1111-2222-3333-4444".into(),
            note: String::new(),
        }).await.unwrap();
        assert_eq!(result.key.days, 2);
        assert_eq!(result.key.expires, "2030-02-04 23:59:59");
        let key = license_core::signed::public_key_from_seed(&issuer_seed().unwrap()).unwrap();
        let claims = license_core::signed::verify_with_key_at(
            &result.key.serial,
            &key,
            NaiveDate::from_ymd_opt(2030, 2, 3).unwrap().and_hms_opt(4, 5, 6).unwrap(),
        ).unwrap();
        assert_eq!(claims.starts_at.unwrap().format("%Y-%m-%d %H:%M:%S").to_string(), "2030-02-03 04:05:06");
        assert_eq!(claims.expires_at.unwrap().format("%Y-%m-%d %H:%M:%S").to_string(), "2030-02-04 23:59:59");
    }

    #[tokio::test]
    async fn rejects_invalid_issue_inputs() {
        let db = open().await;
        let base = IssueLicenseInput {
            customer_id: "missing".into(),
            start: "2026-12-01".into(),
            end: "2027-11-30".into(),
            machine: "SS-AAAA-BBBB-CCCC-DDDD-1111-2222-3333-4444".into(),
            note: String::new(),
        };
        assert!(db.issue_license(&base).await.is_err());

        assert!(
            db.issue_license(&IssueLicenseInput {
                customer_id: "c1".into(),
                machine: String::new(),
                ..base.clone()
            })
            .await
            .is_err()
        );
        assert!(
            db.issue_license(&IssueLicenseInput {
                customer_id: "c1".into(),
                end: "2026-11-30".into(),
                ..base
            })
            .await
            .is_err()
        );
    }

    #[tokio::test]
    async fn saves_a_full_snapshot() {
        let db = open().await;
        let mut snapshot = db.snapshot().await.unwrap();
        snapshot.customers[0].name = "老张头".into();
        let removed = snapshot.keys[0].id.clone();
        snapshot.keys.retain(|key| key.id != removed);
        let saved = db
            .save_snapshot(&SaveSnapshotInput {
                customers: snapshot.customers.clone(),
                keys: snapshot.keys.clone(),
            })
            .await
            .unwrap();
        assert_eq!(saved.customers[0].name, "老张头");
        assert_eq!(saved.keys.len(), 1);
        assert!(!saved.keys.iter().any(|key| key.id == removed));
    }

    #[tokio::test]
    async fn rejects_a_snapshot_with_unknown_customer() {
        let db = open().await;
        let mut snapshot = db.snapshot().await.unwrap();
        snapshot.keys[0].customer_id = "missing".into();
        assert!(
            db.save_snapshot(&SaveSnapshotInput {
                customers: snapshot.customers,
                keys: snapshot.keys,
            })
            .await
            .is_err()
        );
    }

    #[tokio::test]
    async fn deletes_licenses_and_customers() {
        let db = open().await;
        let snapshot = db.snapshot().await.unwrap();
        let key_id = snapshot.keys[0].id.clone();
        let after_key = db.delete_license(&key_id).await.unwrap();
        assert_eq!(after_key.keys.len(), 1);
        assert!(!after_key.keys.iter().any(|key| key.id == key_id));

        let after_customer = db.delete_customer("c2").await.unwrap();
        assert_eq!(after_customer.customers.len(), 1);
        assert!(
            !after_customer
                .customers
                .iter()
                .any(|customer| customer.id == "c2")
        );
        assert!(
            !after_customer
                .keys
                .iter()
                .any(|key| key.customer_id == "c2")
        );
    }

    #[tokio::test]
    async fn exports_and_imports_the_store() {
        let db = open().await;
        let json = db.export_store().await.unwrap();
        let target = Database::open_in_memory().await.unwrap();
        let imported = target.import_store(&json).await.unwrap();
        assert_eq!(imported.customers.len(), 2);
        assert_eq!(imported.keys.len(), 2);
        assert!(json.contains("\"schemaVersion\""));
    }

    #[tokio::test]
    async fn rejects_duplicate_license_serials() {
        let db = open().await;
        let mut duplicate = db.snapshot().await.unwrap().keys[0].clone();
        duplicate.id = "duplicate-id".into();

        let error = insert_license(&db.db, &duplicate).await.unwrap_err();

        assert!(matches!(
            error.sql_err(),
            Some(SqlErr::UniqueConstraintViolation(_))
        ));
    }

    #[tokio::test]
    async fn rejects_a_license_for_an_unknown_customer() {
        let db = open().await;
        let mut orphan = db.snapshot().await.unwrap().keys[0].clone();
        orphan.id = "orphan-id".into();
        orphan.serial = "0000-0000-0000-0000".into();
        orphan.customer_id = "missing".into();

        let error = insert_license(&db.db, &orphan).await.unwrap_err();

        assert!(matches!(
            error.sql_err(),
            Some(SqlErr::ForeignKeyConstraintViolation(_))
        ));
    }

    #[tokio::test]
    async fn verifies_a_serial_with_device_binding() {
        let db = open().await;
        let result = db
            .issue_license(&IssueLicenseInput {
                customer_id: "c1".into(),
                start: "2026-12-01".into(),
                end: "2026-12-30".into(),
                machine: "SS-AAAA-BBBB-CCCC-DDDD-1111-2222-3333-4444".into(),
                note: String::new(),
            })
            .await
            .unwrap();
        let claims = db
            .verify_serial(
                &result.key.serial,
                "SS-AAAA-BBBB-CCCC-DDDD-1111-2222-3333-4444",
            )
            .unwrap();
        assert_eq!(claims.windows, 5);
        assert!(
            db.verify_serial(&result.key.serial, "OTHER-MACHINE")
                .is_err()
        );
    }

    #[tokio::test]
    async fn short_date_licenses_can_be_reissued() {
        let db = open().await;
        let input = IssueLicenseInput {
            customer_id: "c1".into(),
            start: "2026-12-19".into(),
            end: "2026-12-25".into(),
            machine: "SS-0000-1111-2222-3333-4444-5555-6666-7777".into(),
            note: String::new(),
        };
        db.issue_license(&input).await.unwrap();
        assert!(db.issue_license(&input).await.is_ok());
    }
}
