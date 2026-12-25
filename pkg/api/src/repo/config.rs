use crate::context::Ctx;
use crate::db::{AppReadTxn, AppWriteTxn};
use crate::error::Result;
use crate::model::Setting;
use derepo::{Model, save as save_row};

/// Weird: authenticating depends on settings. `App::setting` is easier to use.
pub async fn get(id: &str, txn: &AppReadTxn) -> Result<Option<Setting>> {
    Ok(Setting::try_get(id.to_string(), txn).await?)
}

pub async fn save(setting: &Setting, txn: &AppWriteTxn<'_>, _ctx: &Ctx) -> Result<()> {
    Ok(save_row(setting, txn).await?)
}

/// Goes back to the default.
pub async fn delete(id: &str, txn: &AppWriteTxn<'_>, _ctx: &Ctx) -> Result<()> {
    let id = id.to_string();
    txn.call(move |conn| conn.execute("DELETE FROM config WHERE id = ?", [id]))
        .await?;
    Ok(())
}
