use crate::db::AppTxn;
use crate::error::Result;
use crate::model::Setting;
use derepo::Model;

/// Weird: authenticating depends on settings. `App::setting` is easier to use.
pub async fn get(id: &str, txn: &AppTxn) -> Result<Option<Setting>> {
    Ok(Setting::try_get(id.to_string(), txn).await?)
}
