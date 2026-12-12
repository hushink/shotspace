//! 密钥生成工具的 SQLite 授权存储。

use std::collections::HashSet;
use std::path::Path;
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

use chrono::{Duration, Local, NaiveDate};
use rusqlite::{Connection, params};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Customer {
    pub id: String,
    pub code: String,
    pub name: String,
    pub contact_type: String,
    pub contact: String,
    pub backup: String,
    pub gender: String,
    pub age: String,
    pub region: String,
    pub game_account: String,
    pub server: String,
    pub role: String,
    pub note: String,
    pub tags: Vec<String>,
    pub first_purchase: String,
    pub last_sold: String,
    pub purchased_count: u32,
    pub active_count: u32,
    pub status: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct LicenseKey {
    pub id: String,
    pub serial: String,
    pub plan: String,
    pub days: u32,
    pub windows: u32,
    pub machine: String,
    pub customer_id: String,
    pub sold_at: String,
    pub expires: String,
    pub status: String,
    pub note: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Stats {
    pub total_keys: u32,
    pub active_keys: u32,
    pub expiring_keys: u32,
    pub expired_keys: u32,
    pub total_customers: u32,
    pub new_customers: u32,
    pub repeat_customers: u32,
    pub expiring_customers: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    pub customers: Vec<Customer>,
    pub keys: Vec<LicenseKey>,
    pub stats: Stats,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveSnapshotInput {
    pub customers: Vec<Customer>,
    pub keys: Vec<LicenseKey>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IssueLicenseInput {
    pub customer_id: String,
    pub plan: String,
    pub start: String,
    pub days: u32,
    pub windows: u32,
    pub machine: String,
    pub note: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IssueLicenseResult {
    pub snapshot: Snapshot,
    pub key: LicenseKey,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct StoreEnvelope {
    schema_version: u32,
    exported_at: String,
    snapshot: Snapshot,
}

pub struct Database {
    conn: Mutex<Connection>,
}

const SCHEMA: &str = r#"
PRAGMA foreign_keys = ON;
CREATE TABLE IF NOT EXISTS app_meta (
    key TEXT PRIMARY KEY,
    value TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS customers (
    id TEXT PRIMARY KEY,
    code TEXT NOT NULL,
    name TEXT NOT NULL,
    contact_type TEXT NOT NULL,
    contact TEXT NOT NULL,
    backup TEXT NOT NULL DEFAULT '',
    gender TEXT NOT NULL DEFAULT '保密',
    age TEXT NOT NULL DEFAULT '',
    region TEXT NOT NULL DEFAULT '',
    game_account TEXT NOT NULL,
    server TEXT NOT NULL DEFAULT '',
    role TEXT NOT NULL DEFAULT '',
    note TEXT NOT NULL DEFAULT '',
    tags TEXT NOT NULL DEFAULT '[]',
    first_purchase TEXT NOT NULL,
    last_sold TEXT NOT NULL,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS licenses (
    id TEXT PRIMARY KEY,
    serial TEXT NOT NULL UNIQUE,
    plan TEXT NOT NULL,
    days INTEGER NOT NULL,
    windows INTEGER NOT NULL,
    machine TEXT NOT NULL,
    customer_id TEXT NOT NULL REFERENCES customers(id) ON DELETE CASCADE,
    sold_at TEXT NOT NULL,
    expires TEXT NOT NULL,
    note TEXT NOT NULL DEFAULT '',
    created_at TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_licenses_customer ON licenses(customer_id);
CREATE INDEX IF NOT EXISTS idx_licenses_expires ON licenses(expires);
CREATE INDEX IF NOT EXISTS idx_licenses_sold_at ON licenses(sold_at DESC);
"#;

fn db_error(error: rusqlite::Error) -> String {
    error.to_string()
}

fn today() -> NaiveDate {
    Local::now().date_naive()
}

fn now_string() -> String {
    Local::now().format("%Y-%m-%d %H:%M").to_string()
}

fn parse_date(value: &str) -> Result<NaiveDate, String> {
    NaiveDate::parse_from_str(value, "%Y-%m-%d").map_err(|_| format!("日期格式无效：{value}"))
}

fn status_for(expires: &str, current: NaiveDate) -> String {
    let expires_on = parse_date(expires).unwrap_or(NaiveDate::MIN);
    let remaining = (expires_on - current).num_days();
    if remaining < 0 {
        "已过期".into()
    } else if remaining <= 7 {
        "即将到期".into()
    } else {
        "在售中".into()
    }
}

fn serial_shape_ok(serial: &str) -> bool {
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
) -> Result<String, String> {
    let expires_on = parse_date(expires)?;
    let plan_kind = license_core::plan_for_days(days.min(u32::from(u16::MAX)) as u16);
    license_core::issue(
        &license_core::signing_secret(),
        plan_kind,
        windows as u8,
        expires_on,
        machine,
        nonce,
    )
    .map_err(|error| error.to_string())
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
            "客诉补发，走微信；偏好 PRO 365 套餐，交付前先确认机器码。",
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
}

fn seed_keys() -> Result<Vec<LicenseKey>, String> {
    let specs: [(&str, u32, u32, &str, &str, &str, &str, &str); 8] = [
        (
            "PRO 渠道版",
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
            "BASIC 30",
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
        .map(
            |(index, (plan, days, windows, machine, customer, sold_at, expires, note))| {
                let serial =
                    issue_serial(*days, *windows, expires, machine, (index as u16 + 1) * 7919)?;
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

fn insert_customer(conn: &Connection, customer: &Customer) -> Result<(), String> {
    let timestamp = now_string();
    let tags = serde_json::to_string(&customer.tags).map_err(|error| error.to_string())?;
    conn.execute(
        r#"INSERT INTO customers
           (id, code, name, contact_type, contact, backup, gender, age, region,
            game_account, server, role, note, tags, first_purchase, last_sold,
            created_at, updated_at)
           VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?17)"#,
        params![
            customer.id,
            customer.code,
            customer.name,
            customer.contact_type,
            customer.contact,
            customer.backup,
            customer.gender,
            customer.age,
            customer.region,
            customer.game_account,
            customer.server,
            customer.role,
            customer.note,
            tags,
            customer.first_purchase,
            customer.last_sold,
            timestamp,
        ],
    )
    .map_err(db_error)?;
    Ok(())
}

fn insert_license(conn: &Connection, key: &LicenseKey) -> Result<(), String> {
    conn.execute(
        r#"INSERT INTO licenses
           (id, serial, plan, days, windows, machine, customer_id, sold_at, expires,
            note, created_at)
           VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)"#,
        params![
            key.id,
            key.serial,
            key.plan,
            key.days,
            key.windows,
            key.machine,
            key.customer_id,
            key.sold_at,
            key.expires,
            key.note,
            now_string(),
        ],
    )
    .map_err(db_error)?;
    Ok(())
}

impl Database {
    pub fn open(path: &Path) -> Result<Self, String> {
        let conn = Connection::open(path).map_err(db_error)?;
        Self::from_connection(conn)
    }

    #[cfg(test)]
    pub fn open_in_memory() -> Result<Self, String> {
        let conn = Connection::open_in_memory().map_err(db_error)?;
        Self::from_connection(conn)
    }

    fn from_connection(conn: Connection) -> Result<Self, String> {
        conn.execute_batch(SCHEMA).map_err(db_error)?;
        let database = Self {
            conn: Mutex::new(conn),
        };
        database.seed_if_empty()?;
        Ok(database)
    }

    fn seed_if_empty(&self) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|_| "数据库锁不可用".to_string())?;
        let seeded: Option<String> = conn
            .query_row(
                "SELECT value FROM app_meta WHERE key = 'seeded'",
                [],
                |row| row.get(0),
            )
            .ok();
        if seeded.is_some() {
            return Ok(());
        }

        let customers = seed_customers();
        let keys = seed_keys()?;
        let transaction = conn.unchecked_transaction().map_err(db_error)?;
        for customer in &customers {
            insert_customer(&transaction, customer)?;
        }
        for key in &keys {
            insert_license(&transaction, key)?;
        }
        transaction
            .execute(
                "INSERT INTO app_meta (key, value) VALUES ('seeded', '1')",
                [],
            )
            .map_err(db_error)?;
        transaction.commit().map_err(db_error)?;
        Ok(())
    }

    pub fn snapshot(&self) -> Result<Snapshot, String> {
        let conn = self.conn.lock().map_err(|_| "数据库锁不可用".to_string())?;
        let current = today();
        let month_prefix = current.format("%Y-%m").to_string();

        let mut customer_stmt = conn
            .prepare(
                "SELECT id, code, name, contact_type, contact, backup, gender, age, region,
                        game_account, server, role, note, tags, first_purchase, last_sold
                 FROM customers ORDER BY rowid ASC",
            )
            .map_err(db_error)?;
        let mut customers = customer_stmt
            .query_map([], |row| {
                let tags_json: String = row.get(13)?;
                Ok(Customer {
                    id: row.get(0)?,
                    code: row.get(1)?,
                    name: row.get(2)?,
                    contact_type: row.get(3)?,
                    contact: row.get(4)?,
                    backup: row.get(5)?,
                    gender: row.get(6)?,
                    age: row.get(7)?,
                    region: row.get(8)?,
                    game_account: row.get(9)?,
                    server: row.get(10)?,
                    role: row.get(11)?,
                    note: row.get(12)?,
                    tags: serde_json::from_str(&tags_json).unwrap_or_default(),
                    first_purchase: row.get(14)?,
                    last_sold: row.get(15)?,
                    purchased_count: 0,
                    active_count: 0,
                    status: "未购".into(),
                })
            })
            .map_err(db_error)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(db_error)?;

        let mut key_stmt = conn
            .prepare(
                "SELECT id, serial, plan, days, windows, machine, customer_id, sold_at,
                        expires, note
                 FROM licenses ORDER BY sold_at DESC, rowid DESC",
            )
            .map_err(db_error)?;
        let keys = key_stmt
            .query_map([], |row| {
                let expires: String = row.get(8)?;
                Ok(LicenseKey {
                    id: row.get(0)?,
                    serial: row.get(1)?,
                    plan: row.get(2)?,
                    days: row.get::<_, i64>(3)? as u32,
                    windows: row.get::<_, i64>(4)? as u32,
                    machine: row.get(5)?,
                    customer_id: row.get(6)?,
                    sold_at: row.get(7)?,
                    status: status_for(&expires, current),
                    expires,
                    note: row.get(9)?,
                })
            })
            .map_err(db_error)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(db_error)?;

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

    pub fn save_snapshot(&self, input: &SaveSnapshotInput) -> Result<Snapshot, String> {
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

        let conn = self.conn.lock().map_err(|_| "数据库锁不可用".to_string())?;
        let transaction = conn.unchecked_transaction().map_err(db_error)?;
        transaction
            .execute("DELETE FROM licenses", [])
            .map_err(db_error)?;
        transaction
            .execute("DELETE FROM customers", [])
            .map_err(db_error)?;
        for customer in &input.customers {
            insert_customer(&transaction, customer)?;
        }
        for key in &input.keys {
            insert_license(&transaction, key)?;
        }
        transaction.commit().map_err(db_error)?;
        drop(conn);
        self.snapshot()
    }

    pub fn issue_license(&self, input: &IssueLicenseInput) -> Result<IssueLicenseResult, String> {
        let customer_id = input.customer_id.trim();
        let machine = input.machine.trim();
        if customer_id.is_empty() {
            return Err("请选择客户".into());
        }
        if machine.is_empty() {
            return Err("请填写机器码".into());
        }
        if input.days == 0 || input.days > 3650 {
            return Err("有效期需在 1 到 3650 天之间".into());
        }
        if input.windows == 0 || input.windows > 255 {
            return Err("窗口额度需在 1 到 255 之间".into());
        }

        let start = if input.start.trim().is_empty() {
            today()
        } else {
            parse_date(input.start.trim())?
        };
        let expires_on = start + Duration::days(i64::from(input.days) - 1);
        let expires = expires_on.format("%Y-%m-%d").to_string();
        let sold_at = now_string();
        let plan = if input.plan.trim().is_empty() {
            "自定义套餐".to_string()
        } else {
            input.plan.trim().to_string()
        };
        let note = input.note.trim().to_string();

        let conn = self.conn.lock().map_err(|_| "数据库锁不可用".to_string())?;
        let customer_exists: bool = conn
            .query_row(
                "SELECT 1 FROM customers WHERE id = ?1",
                params![customer_id],
                |_| Ok(true),
            )
            .unwrap_or(false);
        if !customer_exists {
            return Err("客户不存在".into());
        }

        let mut key = None;
        for attempt in 0..16u16 {
            let serial = issue_serial(
                input.days,
                input.windows,
                &expires,
                machine,
                nonce_for(customer_id, attempt),
            )?;
            let candidate = LicenseKey {
                id: serial.clone(),
                serial,
                plan: plan.clone(),
                days: input.days,
                windows: input.windows,
                machine: machine.to_string(),
                customer_id: customer_id.to_string(),
                sold_at: sold_at.clone(),
                expires: expires.clone(),
                status: String::new(),
                note: note.clone(),
            };
            match insert_license(&conn, &candidate) {
                Ok(()) => {
                    key = Some(candidate);
                    break;
                }
                Err(error) if error.contains("UNIQUE") => continue,
                Err(error) => return Err(error),
            }
        }
        let key = key.ok_or_else(|| "无法生成唯一的序列号，请重试".to_string())?;
        drop(conn);

        let snapshot = self.snapshot()?;
        let key = snapshot
            .keys
            .iter()
            .find(|item| item.serial == key.serial)
            .cloned()
            .ok_or_else(|| "密钥写入失败".to_string())?;
        Ok(IssueLicenseResult { snapshot, key })
    }

    pub fn delete_license(&self, id: &str) -> Result<Snapshot, String> {
        let conn = self.conn.lock().map_err(|_| "数据库锁不可用".to_string())?;
        conn.execute("DELETE FROM licenses WHERE id = ?1", params![id])
            .map_err(db_error)?;
        drop(conn);
        self.snapshot()
    }

    pub fn delete_customer(&self, id: &str) -> Result<Snapshot, String> {
        let conn = self.conn.lock().map_err(|_| "数据库锁不可用".to_string())?;
        let transaction = conn.unchecked_transaction().map_err(db_error)?;
        transaction
            .execute("DELETE FROM licenses WHERE customer_id = ?1", params![id])
            .map_err(db_error)?;
        transaction
            .execute("DELETE FROM customers WHERE id = ?1", params![id])
            .map_err(db_error)?;
        transaction.commit().map_err(db_error)?;
        drop(conn);
        self.snapshot()
    }

    pub fn export_store(&self) -> Result<String, String> {
        let snapshot = self.snapshot()?;
        let envelope = StoreEnvelope {
            schema_version: 1,
            exported_at: now_string(),
            snapshot,
        };
        serde_json::to_string_pretty(&envelope).map_err(|error| error.to_string())
    }

    pub fn import_store(&self, json: &str) -> Result<Snapshot, String> {
        let value: serde_json::Value =
            serde_json::from_str(json).map_err(|error| format!("密钥库 JSON 无效：{error}"))?;
        let snapshot_value = value.get("snapshot").cloned().unwrap_or(value);
        let snapshot: Snapshot = serde_json::from_value(snapshot_value)
            .map_err(|error| format!("密钥库内容无效：{error}"))?;
        self.save_snapshot(&SaveSnapshotInput {
            customers: snapshot.customers,
            keys: snapshot.keys,
        })
    }

    pub fn verify_serial(
        &self,
        serial: &str,
        machine_id: &str,
    ) -> Result<license_core::LicenseClaims, String> {
        license_core::verify_now(&license_core::signing_secret(), serial, machine_id)
            .map_err(|error| error.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn open() -> Database {
        Database::open_in_memory().unwrap()
    }

    #[test]
    fn seeds_a_demo_store() {
        let snapshot = open().snapshot().unwrap();
        assert_eq!(snapshot.customers.len(), 8);
        assert_eq!(snapshot.keys.len(), 8);
        assert_eq!(snapshot.stats.total_customers, 8);
        assert_eq!(snapshot.stats.total_keys, 8);
        assert!(
            snapshot
                .keys
                .iter()
                .all(|key| key.serial.split('-').count() == 8)
        );
    }

    #[test]
    fn issues_a_signed_license_and_persists_it() {
        let db = open();
        let before = db.snapshot().unwrap();
        let result = db
            .issue_license(&IssueLicenseInput {
                customer_id: "c1".into(),
                plan: "PRO 365".into(),
                start: "2026-12-01".into(),
                days: 365,
                windows: 5,
                machine: "AAAA-BBBB-CCCC-DDDD".into(),
                note: "unit test".into(),
            })
            .unwrap();

        assert_eq!(result.key.days, 365);
        assert_eq!(
            result.snapshot.stats.total_keys,
            before.stats.total_keys + 1
        );
        assert_eq!(result.key.serial.split('-').count(), 8);

        let claims = license_core::verify_now(
            &license_core::signing_secret(),
            &result.key.serial,
            "AAAA-BBBB-CCCC-DDDD",
        )
        .unwrap();
        assert_eq!(claims.windows, 5);
        assert_eq!(
            claims.expires_on,
            NaiveDate::from_ymd_opt(2027, 11, 30).unwrap()
        );

        let reloaded = db.snapshot().unwrap();
        assert!(
            reloaded
                .keys
                .iter()
                .any(|key| key.serial == result.key.serial)
        );
    }

    #[test]
    fn rejects_invalid_issue_inputs() {
        let db = open();
        let base = IssueLicenseInput {
            customer_id: "missing".into(),
            plan: "PRO".into(),
            start: "2026-12-01".into(),
            days: 365,
            windows: 5,
            machine: "AAAA".into(),
            note: String::new(),
        };
        assert!(db.issue_license(&base).is_err());

        assert!(
            db.issue_license(&IssueLicenseInput {
                customer_id: "c1".into(),
                machine: String::new(),
                ..base.clone()
            })
            .is_err()
        );
        assert!(
            db.issue_license(&IssueLicenseInput {
                customer_id: "c1".into(),
                days: 0,
                ..base
            })
            .is_err()
        );
    }

    #[test]
    fn saves_a_full_snapshot() {
        let db = open();
        let mut snapshot = db.snapshot().unwrap();
        snapshot.customers[0].name = "老张头".into();
        let removed = snapshot.keys[0].id.clone();
        snapshot.keys.retain(|key| key.id != removed);
        let saved = db
            .save_snapshot(&SaveSnapshotInput {
                customers: snapshot.customers.clone(),
                keys: snapshot.keys.clone(),
            })
            .unwrap();
        assert_eq!(saved.customers[0].name, "老张头");
        assert_eq!(saved.keys.len(), 7);
        assert!(!saved.keys.iter().any(|key| key.id == removed));
    }

    #[test]
    fn rejects_a_snapshot_with_unknown_customer() {
        let db = open();
        let mut snapshot = db.snapshot().unwrap();
        snapshot.keys[0].customer_id = "missing".into();
        assert!(
            db.save_snapshot(&SaveSnapshotInput {
                customers: snapshot.customers,
                keys: snapshot.keys,
            })
            .is_err()
        );
    }

    #[test]
    fn deletes_licenses_and_customers() {
        let db = open();
        let snapshot = db.snapshot().unwrap();
        let key_id = snapshot.keys[0].id.clone();
        let after_key = db.delete_license(&key_id).unwrap();
        assert_eq!(after_key.keys.len(), 7);
        assert!(!after_key.keys.iter().any(|key| key.id == key_id));

        let after_customer = db.delete_customer("c2").unwrap();
        assert_eq!(after_customer.customers.len(), 7);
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

    #[test]
    fn exports_and_imports_the_store() {
        let db = open();
        let json = db.export_store().unwrap();
        let target = Database::open_in_memory().unwrap();
        let imported = target.import_store(&json).unwrap();
        assert_eq!(imported.customers.len(), 8);
        assert_eq!(imported.keys.len(), 8);
        assert!(json.contains("\"schemaVersion\""));
    }

    #[test]
    fn verifies_a_serial_against_the_shared_secret() {
        let db = open();
        let result = db
            .issue_license(&IssueLicenseInput {
                customer_id: "c1".into(),
                plan: "TEST".into(),
                start: "2026-12-01".into(),
                days: 30,
                windows: 1,
                machine: "MACHINE-0001".into(),
                note: String::new(),
            })
            .unwrap();
        let claims = db
            .verify_serial(&result.key.serial, "machine 0001")
            .unwrap();
        assert_eq!(claims.windows, 1);
        assert!(
            db.verify_serial(&result.key.serial, "OTHER-MACHINE")
                .is_err()
        );
    }
}
