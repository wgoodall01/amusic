//! Settings, for admins. What there is, and which values are valid, is in `config.rs`.

use crate::config::{
    ApiHost, ApiPort, SETTINGS, Setting, SettingInfo, SonosBootstrapHost, SonosDiscovery,
    SonosEnabled, TrustProxyHeaders,
};
use crate::context::{Ctx, Permission};
use crate::db::AppWriteTxn;
use crate::error::{Error, Result};
use crate::model::ConfigRow;
use crate::repo;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use utoipa::ToSchema;

/// A setting, or a row that isn't one.
#[derive(Debug, Serialize, ToSchema)]
pub struct ConfigEntry {
    #[schema(example = "session.expiry_ms")]
    pub id: String,
    /// Null if this version of amusic has no such setting.
    #[schema(required)]
    pub name: Option<String>,
    #[schema(required)]
    pub description: Option<String>,
    /// What it's set to, or its default.
    pub value: Value,
    pub default: Value,
    /// Whether it's set. If not, a later version may change it.
    pub is_set: bool,
    /// Why the value isn't used, and the default is.
    #[schema(required)]
    pub problem: Option<String>,
}

impl ConfigEntry {
    fn new(setting: &SettingInfo, set_to: Option<Value>) -> Self {
        let default = (setting.default)();
        Self {
            id: setting.id.into(),
            name: Some(setting.name.into()),
            description: Some(setting.description.into()),
            is_set: set_to.is_some(),
            problem: set_to.as_ref().and_then(|v| (setting.check)(v).err()),
            value: set_to.unwrap_or_else(|| default.clone()),
            default,
        }
    }

    fn unknown(row: ConfigRow) -> Self {
        Self {
            id: row.id,
            name: None,
            description: None,
            value: row.value,
            default: Value::Null,
            is_set: true,
            problem: Some("This version of amusic has no such setting".into()),
        }
    }
}

/// Every setting, and then the rows that aren't one.
pub async fn list(ctx: &Ctx) -> Result<Vec<ConfigEntry>> {
    ctx.require_permission(&[Permission::Admin]).await?;
    let txn = ctx.read_app().await?;
    let mut rows = repo::config::all(&txn).await?;
    let mut entries = Vec::new();
    for setting in SETTINGS {
        let row = rows.iter().position(|row| row.id == setting.id);
        let value = row.map(|i| rows.remove(i).value);
        entries.push(ConfigEntry::new(setting, value));
    }
    rows.sort_by(|a, b| a.id.cmp(&b.id));
    entries.extend(rows.into_iter().map(ConfigEntry::unknown));
    Ok(entries)
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct SetConfig {
    pub value: Value,
}

pub async fn set(id: String, input: SetConfig, ctx: &mut Ctx) -> Result<ConfigEntry> {
    ctx.require_permission(&[Permission::Admin]).await?;
    let setting = SettingInfo::find(&id).ok_or(Error::NotFound("setting"))?;
    (setting.check)(&input.value).map_err(Error::BadSetting)?;
    let row = ConfigRow {
        id,
        value: input.value,
    };
    let (txn, ctx) = ctx.write_app().await?;
    repo::config::save(&row, &txn, ctx).await?;
    txn.commit().await?;
    tracing::info!(id = setting.id, value = %row.value, "changed a setting");
    changed(setting.id, ctx).await?;
    Ok(ConfigEntry::new(setting, Some(row.value)))
}

/// Goes back to the default. Also works for a row that isn't a setting, which is then gone.
pub async fn reset(id: String, ctx: &mut Ctx) -> Result<()> {
    ctx.require_permission(&[Permission::Admin]).await?;
    let (txn, ctx) = ctx.write_app().await?;
    repo::config::delete(&id, &txn, ctx).await?;
    txn.commit().await?;
    tracing::info!(id, "put a setting back to its default");
    changed(&id, ctx).await
}

/// Most settings are read each time. This is for those that something has to be done about.
async fn changed(id: &str, ctx: &Ctx) -> Result<()> {
    let players = [
        ApiHost::ID,
        ApiPort::ID,
        SonosBootstrapHost::ID,
        SonosDiscovery::ID,
        SonosEnabled::ID,
    ];
    if players.contains(&id) {
        ctx.app().players.restart();
    }
    if id.starts_with("log.") || id == TrustProxyHeaders::ID {
        ctx.app().apply_settings().await?;
    }
    Ok(())
}

/// For a setting that has a place of its own in the app.
pub(super) async fn save<T: Setting>(value: &T, txn: &AppWriteTxn<'_>, ctx: &Ctx) -> Result<()> {
    let row = ConfigRow {
        id: T::ID.into(),
        value: serde_json::to_value(value).map_err(anyhow::Error::from)?,
    };
    repo::config::save(&row, txn, ctx).await
}

pub(super) async fn clear<T: Setting>(txn: &AppWriteTxn<'_>, ctx: &Ctx) -> Result<()> {
    repo::config::delete(T::ID, txn, ctx).await
}
