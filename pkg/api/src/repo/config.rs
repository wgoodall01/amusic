use crate::context::Ctx;
use crate::db::{AppReadTxn, AppWriteTxn};
use crate::error::Result;
use crate::model::ConfigRow;
use derepo::{Model, save as save_row};

/// Weird: authenticating depends on settings. `App::setting` is easier to use.
pub async fn get(id: &str, txn: &AppReadTxn) -> Result<Option<ConfigRow>> {
    Ok(ConfigRow::try_get(id.to_string(), txn).await?)
}

/// Weird: the server checks them as it starts.
pub async fn all(txn: &AppReadTxn) -> Result<Vec<ConfigRow>> {
    // There are only as many as someone has changed
    let page = ConfigRow::list().page_size(1000).execute(txn).await?;
    Ok(page.records)
}

/// Weird: whoever starts the server can set some.
pub async fn weird_save(row: &ConfigRow, txn: &AppWriteTxn<'_>) -> Result<()> {
    Ok(save_row(row, txn).await?)
}

pub async fn save(row: &ConfigRow, txn: &AppWriteTxn<'_>, _ctx: &Ctx) -> Result<()> {
    Ok(save_row(row, txn).await?)
}

/// Goes back to the default.
pub async fn delete(id: &str, txn: &AppWriteTxn<'_>, _ctx: &Ctx) -> Result<()> {
    let id = id.to_string();
    txn.call(move |conn| conn.execute("DELETE FROM config WHERE id = ?", [id]))
        .await?;
    Ok(())
}
